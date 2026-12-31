// SPDX-License-Identifier: GPL-3.0-only

//! CPU copies of textures this crate generates in memory (symbol masks and
//! other procedurally rendered surfaces). The software backdrop rasterizer
//! cannot read GPU textures, so hosts can merge these images into the texture
//! resolver passed to [`crate::glass_effect::StyledGlassMaterialRequest::texture_with`].

use egui::{Color32, ColorImage, TextureId};
use std::{
    collections::{HashMap, VecDeque},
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
    id: TextureId,
    image: Arc<ColorImage>,
    bytes: usize,
}

impl StoredImage {
    fn new(id: TextureId, image: Arc<ColorImage>) -> Self {
        let bytes = image.pixels.len() * std::mem::size_of::<Color32>();
        Self { id, image, bytes }
    }
}

type ImageQueue = Mutex<VecDeque<StoredImage>>;
static IMAGES: LazyLock<ImageQueue> = LazyLock::new(|| Mutex::new(VecDeque::new()));
#[cfg(test)]
pub(crate) fn remember(id: TextureId, image: ColorImage) {
    store(id, Arc::new(image));
}

pub(crate) fn remember_arc(id: TextureId, image: Arc<ColorImage>) {
    store(id, image);
}

fn store(id: TextureId, image: Arc<ColorImage>) {
    let mut images = IMAGES.lock().unwrap_or_else(|err| err.into_inner());
    images.retain(|entry| entry.id != id);
    images.push_back(StoredImage::new(id, image));
    evict(&mut images, id);
}

fn evict(images: &mut VecDeque<StoredImage>, keep: TextureId) {
    evict_with(images, keep, CAPACITY, BYTE_BUDGET);
}

// Drop the oldest entries first, so recently drawn masks and current glass
// outputs survive a burst of unrelated registrations. The image that was just
// stored is never dropped here: it was explicitly requested for this pass and
// the next request can replace it. If every other entry is needed for the same
// reason, memory stays bounded by those callers instead.
fn evict_with(images: &mut VecDeque<StoredImage>, keep: TextureId, capacity: usize, budget: usize) {
    let mut bytes: usize = images.iter().map(|entry| entry.bytes).sum();
    while images.len() > capacity || bytes > budget {
        let Some(index) = images.iter().position(|entry| entry.id != keep) else {
            break;
        };
        if let Some(removed) = images.remove(index) {
            bytes -= removed.bytes;
        }
    }
}

/// Remove an image before mutating its backing page, so the page can update
/// its CPU copy in place. Call [`remember_arc`] afterwards.
pub(crate) fn take(id: TextureId) -> Option<Arc<ColorImage>> {
    let mut images = IMAGES.lock().unwrap_or_else(|err| err.into_inner());
    let index = images.iter().position(|entry| entry.id == id)?;
    images.remove(index).map(|entry| entry.image)
}

/// CPU images of the generated textures still retained by this process.
pub fn generated_texture_images() -> HashMap<TextureId, Arc<ColorImage>> {
    IMAGES
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .iter()
        .map(|entry| (entry.id, entry.image.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: usize, height: usize) -> Arc<ColorImage> {
        Arc::new(ColorImage::filled([width, height], Color32::TRANSPARENT))
    }

    #[test]
    fn eviction_drops_the_oldest_entries_and_keeps_the_newest() {
        // 2x2 RGBA = 16 bytes per stored image.
        let mut images = VecDeque::new();
        for id in 0..4u64 {
            images.push_back(StoredImage::new(TextureId::User(id), image(2, 2)));
        }
        let newest = TextureId::User(3);
        assert_eq!(images.len(), 4);

        // The entry cap removes User(0), not the newest entry.
        evict_with(&mut images, newest, 3, usize::MAX);
        assert_eq!(images.len(), 3);
        assert!(images.iter().all(|entry| entry.id != TextureId::User(0)));
        assert_eq!(images.back().unwrap().id, newest);

        // The byte budget removes the oldest remaining entry, User(1).
        evict_with(&mut images, newest, 3, 32);
        assert_eq!(images.len(), 2);
        assert!(images.iter().all(|entry| entry.id != TextureId::User(1)));
        assert_eq!(images.back().unwrap().id, newest);

        // The newest entry is kept even when it alone exceeds the budget.
        evict_with(&mut images, newest, 3, 1);
        assert_eq!(images.len(), 1);
        assert_eq!(images.back().unwrap().id, newest);
    }
}
