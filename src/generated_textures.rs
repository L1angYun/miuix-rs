// SPDX-License-Identifier: GPL-3.0-only

//! CPU copies of textures this crate generates in memory (symbol masks and
//! other procedurally rendered surfaces). The software backdrop rasterizer
//! cannot read GPU textures, so hosts can merge these images into the texture
//! resolver passed to [`crate::glass_effect::StyledGlassMaterialRequest::texture_with`].

use egui::{ColorImage, TextureId};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
};

/// Bound both the number of retained CPU images and their total pixel memory.
/// Symbol masks and glyph pages are small, while software glass outputs can be
/// hundreds of kilobytes each. A count limit alone would either retain a large
/// amount of screen-sized images or let a burst of large outputs evict many
/// small symbol masks.
pub(crate) const CAPACITY: usize = 1024;
const BYTE_BUDGET: usize = 64 * 1024 * 1024;

struct StoredImage {
    image: Arc<ColorImage>,
    older: Option<TextureId>,
    newer: Option<TextureId>,
}

// Every visible symbol renews its raster once per draw, even on a mask
// cache hit. Link the registration order by ID so renewal touches only
// the two neighbors and the previous tail under the shared lock.
#[derive(Default)]
struct Images {
    entries: HashMap<TextureId, StoredImage>,
    oldest: Option<TextureId>,
    newest: Option<TextureId>,
    bytes: usize,
}

fn bytes(image: &ColorImage) -> usize {
    std::mem::size_of_val(image.pixels.as_slice())
}

impl Images {
    fn unlink(&mut self, old: &StoredImage) {
        if let Some(id) = old.older {
            self.entries.get_mut(&id).unwrap().newer = old.newer;
        } else {
            self.oldest = old.newer;
        }
        if let Some(id) = old.newer {
            self.entries.get_mut(&id).unwrap().older = old.older;
        } else {
            self.newest = old.older;
        }
        self.bytes -= bytes(&old.image);
    }

    fn take(&mut self, id: TextureId) -> Option<Arc<ColorImage>> {
        let old = self.entries.remove(&id)?;
        self.unlink(&old);
        Some(old.image)
    }

    fn store(&mut self, id: TextureId, image: Arc<ColorImage>) {
        let weight = bytes(&image);
        if self.newest == Some(id) {
            let latest = self.entries.get_mut(&id).unwrap();
            self.bytes -= bytes(&latest.image);
            latest.image = image;
        } else {
            let next = StoredImage {
                image,
                older: self.newest,
                newer: None,
            };
            if let Some(old) = self.entries.insert(id, next) {
                // Replacing a non-tail entry never changes the current tail.
                self.unlink(&old);
            }
            if let Some(last) = self.newest {
                self.entries.get_mut(&last).unwrap().newer = Some(id);
            } else {
                self.oldest = Some(id);
            }
            self.newest = Some(id);
        }
        self.bytes += weight;
        self.evict(CAPACITY, BYTE_BUDGET);
    }

    fn evict(&mut self, capacity: usize, budget: usize) {
        // The newest image must remain available for the current draw,
        // even if this one image alone exceeds the budget.
        while self.entries.len() > 1 && (self.entries.len() > capacity || self.bytes > budget) {
            let _ = self.take(self.oldest.unwrap());
        }
    }
}

static IMAGES: LazyLock<Mutex<Images>> = LazyLock::new(|| Mutex::new(Images::default()));
#[cfg(test)]
pub(crate) fn remember(id: TextureId, image: ColorImage) {
    remember_arc(id, Arc::new(image));
}

pub(crate) fn remember_arc(id: TextureId, image: Arc<ColorImage>) {
    IMAGES
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .store(id, image);
}

/// Remove an image before mutating its backing page, so the page can update
/// its CPU copy in place. Call [`remember_arc`] afterwards.
pub(crate) fn take(id: TextureId) -> Option<Arc<ColorImage>> {
    IMAGES
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .take(id)
}

/// CPU images of the generated textures still retained by this process.
pub fn generated_texture_images() -> HashMap<TextureId, Arc<ColorImage>> {
    IMAGES
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .entries
        .iter()
        .map(|(&id, entry)| (id, entry.image.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;

    fn image(width: usize, height: usize) -> Arc<ColorImage> {
        Arc::new(ColorImage::filled([width, height], Color32::TRANSPARENT))
    }

    #[test]
    fn eviction_drops_the_oldest_entries_and_keeps_the_newest() {
        // 2x2 RGBA = 16 bytes per stored image.
        let mut images = Images::default();
        for id in 0..4u64 {
            images.store(TextureId::User(id), image(2, 2));
        }
        let newest = TextureId::User(3);
        assert_eq!(images.entries.len(), 4);

        // The entry cap removes User(0), not the newest entry.
        images.evict(3, usize::MAX);
        assert_eq!(images.entries.len(), 3);
        assert!(!images.entries.contains_key(&TextureId::User(0)));
        assert_eq!(images.newest, Some(newest));

        // The byte budget removes the oldest remaining entry, User(1).
        images.evict(3, 32);
        assert_eq!(images.entries.len(), 2);
        assert!(!images.entries.contains_key(&TextureId::User(1)));
        assert_eq!(images.newest, Some(newest));

        // The newest entry is kept even when it alone exceeds the budget.
        images.evict(3, 1);
        assert_eq!(images.entries.len(), 1);
        assert_eq!(images.newest, Some(newest));
    }

    #[test]
    fn repeated_registration_and_page_removal_match_a_fifo_with_renewal() {
        let mut cache = Images::default();
        let mut expected: Vec<(TextureId, Arc<ColorImage>)> = Vec::new();
        for step in 0..2048usize {
            // Repeat an existing ID, replace the newest with a different
            // size, and remove both present and absent pages.
            let number = (step / 2 * 7 % 13) as u64;
            let id = if step % 7 == 0 {
                TextureId::User(number)
            } else {
                TextureId::Managed(number)
            };
            if step % 5 == 0 {
                let old = expected
                    .iter()
                    .position(|entry| entry.0 == id)
                    .map(|i| expected.remove(i).1);
                let actual = cache.take(id);
                assert_eq!(old.is_some(), actual.is_some());
                if let (Some(a), Some(b)) = (old, actual) {
                    assert!(Arc::ptr_eq(&a, &b));
                }
            } else {
                let pixels = image(1 + step % 11, 1 + step % 3);
                expected.retain(|entry| entry.0 != id);
                expected.push((id, pixels.clone()));
                cache.store(id, pixels);
                let budget = if step % 17 == 0 { 32 } else { 3072 };
                cache.evict(11, budget);
                while expected.len() > 1
                    && (expected.len() > 11
                        || expected
                            .iter()
                            .map(|(_, img)| img.pixels.len() * 4)
                            .sum::<usize>()
                            > budget)
                {
                    expected.remove(0);
                }
            }
            assert_eq!(
                cache.bytes,
                expected
                    .iter()
                    .map(|(_, img)| img.pixels.len() * 4)
                    .sum::<usize>()
            );
            assert_eq!(cache.entries.len(), expected.len());
            assert_eq!(cache.oldest, expected.first().map(|e| e.0));
            assert_eq!(cache.newest, expected.last().map(|e| e.0));
            let mut prior = None;
            for (index, (id, pixels)) in expected.iter().enumerate() {
                let entry = &cache.entries[id];
                assert!(Arc::ptr_eq(pixels, &entry.image));
                assert_eq!(entry.older, prior);
                assert_eq!(entry.newer, expected.get(index + 1).map(|e| e.0));
                prior = Some(*id);
            }
        }
    }

    #[test]
    #[ignore = "microbenchmark the repeated symbol registrations without a GPU or global state"]
    fn time_visible_symbol_renewals() {
        use std::{collections::VecDeque, hint::black_box, time::Instant};
        for count in [8usize, 64, CAPACITY] {
            let mask = image(49, 49);
            let mut cache = Images::default();
            let mut queue = VecDeque::new();
            for i in 0..count {
                let id = TextureId::Managed(i as u64);
                cache.store(id, mask.clone());
                queue.push_back((id, mask.clone(), bytes(&mask)));
            }
            let visible = count.min(48);
            let runs = 256;
            for round in 0..6 {
                let mut elapsed = [0; 2];
                for sample in 0..2 {
                    let variant = (sample + round) % 2;
                    let start = Instant::now();
                    for _ in 0..runs {
                        for i in count - visible..count {
                            let id = TextureId::Managed(i as u64);
                            if variant == 0 {
                                // Old warm path with no evictions.
                                queue.retain(|e| e.0 != id);
                                queue.push_back((id, mask.clone(), bytes(&mask)));
                                black_box(queue.iter().map(|e| e.2).sum::<usize>());
                            } else {
                                cache.store(id, mask.clone());
                                black_box(cache.bytes);
                            }
                        }
                    }
                    elapsed[variant] = start.elapsed().as_nanos() / (runs * visible) as u128;
                }
                assert_eq!(cache.entries.len(), queue.len());
                assert_eq!(cache.bytes, count * bytes(&mask));
                println!(
                    "entries={count} visible={visible} round={round} queue_ns={} indexed_ns={}",
                    elapsed[0], elapsed[1]
                );
            }
        }
    }
}
