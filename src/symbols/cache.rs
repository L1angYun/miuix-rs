// SPDX-License-Identifier: GPL-3.0-only

//! Keep visible masks in the presented frame cache. On a scroll reversal
//! reuse recently hidden textures without decoding or uploading them again.

use super::{Symbol, clamp_weight};
use egui::{Context, Rect, TextureHandle, TextureId, TextureOptions, Vec2, cache::ComputerMut};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, OnceLock},
};

type Style = ([usize; 2], [u32; 2], u32, usize);
type Key = (Symbol, Style);
type Mask = (TextureHandle, Rect);

// Bound offscreen storage across all sizes and weights in this context.
// One 512² RGBA page in texels, plus a handle limit for tiny symbols.
const PIXELS: usize = 512 * 512;
const HANDLES: usize = 128;

#[derive(Default)]
struct Recent {
    visible: HashMap<Style, usize>,
    hidden: VecDeque<(Key, Mask)>,
}

impl Recent {
    fn acquire(&mut self, key: Key) -> Option<Mask> {
        *self.visible.entry(key.1).or_default() += 1;
        let index = self.hidden.iter().position(|(k, _)| *k == key)?;
        self.hidden.remove(index).map(|(_, mask)| mask)
    }

    fn release(&mut self, key: Key, mask: Option<Mask>) {
        let count = self.visible.get_mut(&key.1).expect("acquired mask");
        *count -= 1;
        // Allow one viewport either side of the current one. Retire a
        // whole style as soon as its last visible cell goes away, e.g.
        // on a weight slider change, DPI change or leaving the page.
        let mut remaining = *count * 2;
        if remaining == 0 {
            self.visible.remove(&key.1);
        } else if let Some(mask) = mask {
            self.hidden.push_front((key, mask));
        }

        let mut budget = PIXELS;
        self.hidden.retain(|((_, style), (_, footprint))| {
            // The integer footprint includes overhang beyond the layout box.
            let area = footprint.area() as usize;
            if area > budget {
                return false;
            }
            if *style == key.1 {
                if remaining == 0 {
                    return false;
                }
                remaining -= 1;
            }
            budget -= area;
            true
        });
        self.hidden.truncate(HANDLES);
    }
}

struct Slot {
    key: Key,
    mask: OnceLock<Mask>,
    recent: Arc<Mutex<Recent>>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut recent = self.recent.lock().unwrap_or_else(|e| e.into_inner());
        recent.release(self.key, self.mask.take());
    }
}

#[derive(Default)]
struct Slots(Arc<Mutex<Recent>>);

impl ComputerMut<Key, Arc<Slot>> for Slots {
    fn compute(&mut self, key: Key) -> Arc<Slot> {
        // Only frame-cache misses and evictions need the secondary lock.
        let mut recent = self.0.lock().unwrap_or_else(|e| e.into_inner());
        Arc::new(Slot {
            key,
            mask: recent.acquire(key).map(OnceLock::from).unwrap_or_default(),
            recent: self.0.clone(),
        })
    }
}

impl Symbol {
    pub(super) fn mask(
        self,
        ctx: &Context,
        dims: [usize; 2],
        extent: Vec2,
        weight: f32,
        max: usize,
    ) -> (TextureId, Rect) {
        let weight = clamp_weight(weight);
        let style = (
            dims,
            [extent.x.to_bits(), extent.y.to_bits()],
            weight.to_bits(),
            max,
        );
        let slot = crate::presented::get::<Arc<Slot>, Slots, _>(ctx, (self, style));
        // Rasterization and load_texture must run outside the context lock.
        let (texture, footprint) = slot.mask.get_or_init(|| {
            let (image, footprint) = self.rasterize_bounds(dims, extent, weight, max);
            let texture = ctx.load_texture(
                format!("miuix::{self:?}@{dims:?}/{weight}"),
                image,
                TextureOptions::LINEAR,
            );
            (texture, footprint)
        });
        (texture.id(), *footprint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbols::REGULAR;

    fn draw(
        ctx: &Context,
        icons: &[Symbol],
        side: usize,
        weight: f32,
    ) -> (egui::FullOutput, Vec<TextureId>) {
        let mut ids = Vec::new();
        let out = ctx.run(Default::default(), |ctx| {
            ids.clear();
            for &icon in icons {
                ids.push(
                    icon.mask(ctx, [side; 2], Vec2::splat(side as f32), weight, 4096)
                        .0,
                );
            }
        });
        (out, ids)
    }

    #[test]
    fn scroll_reversal_reuses_exact_masks_and_weight_changes_release_the_old_grid() {
        let ctx = Context::default();
        let grid = |first: usize, weight| draw(&ctx, &Symbol::ALL[first..first + 12], 49, weight);
        let (_, top) = grid(0, REGULAR);
        let (scroll, lower) = grid(4, REGULAR);
        assert_eq!(scroll.textures_delta.set.len(), 4);
        assert!(scroll.textures_delta.free.is_empty());
        assert_eq!(top[4..], lower[..8]);
        let (back, ids) = grid(0, REGULAR);
        assert_eq!(ids, top);
        assert!(back.textures_delta.set.is_empty());
        assert!(back.textures_delta.free.is_empty());

        let (changed, new) = grid(0, REGULAR + 0.25);
        for id in top.iter().chain(&lower) {
            assert!(changed.textures_delta.free.contains(id));
        }
        assert_eq!(changed.textures_delta.set.len(), new.len());
        let hidden = ctx.run(Default::default(), |_| {});
        assert!(new.iter().all(|id| hidden.textures_delta.free.contains(id)));
    }

    #[test]
    fn offscreen_limits_never_evict_visible_textures() {
        for (side, count) in [(8, HANDLES + 4), (128, PIXELS / (128 * 128) + 4)] {
            let ctx = Context::default();
            let (_, old) = draw(&ctx, &Symbol::ALL[..count], side, REGULAR);
            let (_, visible) = draw(&ctx, &Symbol::ALL[count..2 * count], side, REGULAR);
            let manager = ctx.tex_manager();
            {
                let textures = manager.read();
                let retained = old
                    .iter()
                    .filter_map(|&id| textures.meta(id))
                    .collect::<Vec<_>>();
                assert!(!retained.is_empty() && retained.len() < old.len());
                assert!(retained.len() <= HANDLES);
                assert!(retained.iter().map(|meta| meta.bytes_used()).sum::<usize>() <= PIXELS * 4);
                assert!(visible.iter().all(|&id| textures.meta(id).is_some()));
            }
            let (_, single) = draw(&ctx, &Symbol::ALL[count..count + 1], side, REGULAR);
            assert_eq!(single[0], visible[0]);
            let textures = manager.read();
            let live = old
                .iter()
                .chain(&visible)
                .filter(|&&id| textures.meta(id).is_some())
                .count();
            assert!(live <= 3);
        }
    }
}
