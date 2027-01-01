// SPDX-License-Identifier: GPL-3.0-only
//! Recycle small, whole picker-row textures. Keep the original bitmap
//! dimensions for layout, cache identity and UVs, including negative bearings.

use super::{CACHE_SIZE, Color32, ColorImage, Id, Mask, Pos2, Rect, TextureHandle, TextureOptions};
use egui::{
    Context, TextureId, ViewportId, cache::CacheTrait, epaint::ImageDelta, pos2, util::IdTypeMap,
};
use std::collections::VecDeque;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(super) struct Use {
    pub owner: ViewportId,
    pub outline_em: f32,
    pass: u64,
}

// At most 64 KiB per slot. A large line retains the original one-off
// allocation and competes for the same 32-entry, 2 MiB cache budget.
pub(super) fn extent(size: [usize; 2], slot: Option<Use>) -> [usize; 2] {
    if slot.is_some() && size.into_iter().all(|n| (1..=128).contains(&n)) {
        size.map(|n| n.next_power_of_two())
    } else {
        size
    }
}

pub(super) fn uv(size: [usize; 2], slot: Option<Use>) -> Rect {
    let [w, h] = extent(size, slot);
    let end = if [w, h] == size {
        pos2(1., 1.)
    } else {
        pos2(size[0] as f32 / w as f32, size[1] as f32 / h as f32)
    };
    Rect::from_min_max(Pos2::ZERO, end)
}

fn row(src: &ColorImage, y: usize) -> &[Color32] {
    let start = y.min(src.height() - 1) * src.width();
    &src.pixels[start..start + src.width()]
}

// A standalone LINEAR texture clamps at its edge. Duplicate the right
// column and bottom row even if only the guard itself needs rewriting.
fn guarded(src: &ColorImage, [x, y]: [usize; 2], size: [usize; 2]) -> ColorImage {
    let mut out = ColorImage::filled(size, Color32::TRANSPARENT);
    let n = size[0].min(src.width() - x);
    for dy in 0..size[1].min(src.height() + 1 - y) {
        let source = row(src, y + dy);
        let target = &mut out.pixels[dy * size[0]..][..size[0]];
        target[..n].copy_from_slice(&source[x..x + n]);
        if size[0] > n {
            target[n] = source[src.width() - 1];
        }
    }
    out
}

impl Use {
    pub(super) fn new(ctx: &Context, outline_em: f32) -> Self {
        Self {
            owner: ctx.viewport_id(),
            outline_em,
            pass: ctx.cumulative_pass_nr(),
        }
    }

    pub(super) fn upload(self, ctx: &Context, id: Id, mut pixels: ColorImage) -> TextureHandle {
        let size = extent(pixels.size, Some(self));
        if size.into_iter().all(|n| (1..=128).contains(&n)) {
            let textures = ctx.tex_manager();
            let reused = ctx.memory_mut(|memory| {
                let cache = memory.data.get_temp_mut_or_default::<Vec<Mask>>(id);
                if cache.len() < CACHE_SIZE {
                    return None;
                }
                // RecordedTextures owns an additional handle while a dialog,
                // popup or navigation capture can replay the old pixels.
                // Hold one write lock across both ownership check and update.
                let mut manager = textures.write();
                let index = cache.iter().rposition(|m| {
                    m.idle != 0
                        && m.slot.is_some_and(|stamp| {
                            stamp.owner == self.owner && stamp.pass != self.pass
                        })
                        && manager
                            .meta(m.texture.id())
                            .is_some_and(|meta| meta.retain_count == 1 && meta.size == size)
                })?;
                let patch_size = std::array::from_fn(|i| (pixels.size[i] + 1).min(size[i]));
                let texture = cache[index].texture.id();
                let delta = if size[0].max(size[1]) <= 64 {
                    // Take the raster only after committing to reuse this slot.
                    memory.caches.cache::<Recent>().patch(
                        texture,
                        std::mem::take(&mut pixels),
                        patch_size,
                    )
                } else {
                    Some(ImageDelta::partial(
                        [0, 0],
                        guarded(&pixels, [0, 0], patch_size),
                        TextureOptions::LINEAR,
                    ))
                };
                if let Some(delta) = delta {
                    manager.set(texture, delta);
                }
                drop(manager);
                Some(cache.remove(index).texture)
            });
            if let Some(texture) = reused {
                return texture;
            }
        }
        let pixels = if pixels.size == size {
            pixels
        } else {
            guarded(&pixels, [0, 0], size)
        };
        ctx.load_texture("miuix::glyph-mask", pixels, TextureOptions::LINEAR)
    }
}

// Compare the effective rectangles, including the one-texel clamped edges.
// Beyond the old guard there may be arbitrary pixels from an earlier reuse.
fn changed(
    old: &ColorImage,
    next: &ColorImage,
    [w, h]: [usize; 2],
) -> Option<([usize; 2], [usize; 2])> {
    let pixel = |r: &[Color32], x: usize| r[x.min(r.len() - 1)];
    let known = w.min(old.width() + 1);
    let differs = |&y: &usize| {
        if y > old.height() || known < w {
            return true;
        }
        let (a, b) = (row(old, y), row(next, y));
        a[..w - 1] != b[..w - 1] || pixel(a, w - 1) != pixel(b, w - 1)
    };
    let top = (0..h).find(differs)?;
    if h > old.height() + 1 {
        return Some(([0, top], [w, h - top]));
    }
    let bottom = (top + 1..h).rfind(differs).unwrap_or(top) + 1;
    // Once a column is inside the dirty rectangle there is no need to
    // compare it again. Unrelated digits usually span the width quickly.
    let mut left = known;
    let mut right = if known < w { w } else { 0 };
    for y in top..bottom {
        if left == 0 && right == w {
            break;
        }
        let (a, b) = (row(old, y), row(next, y));
        let different = |&x: &usize| pixel(a, x) != pixel(b, x);
        if let Some(x) = (0..left).find(different) {
            left = x;
        }
        if let Some(x) = (right..w).rfind(different) {
            right = x + 1;
        }
    }
    Some(([left, top], [right - left, bottom - top]))
}

// Managed IDs increase monotonically within this context. Keep only the
// original rasters of small recycled slots, never TextureHandles. At most
// 32 * 64 * 64 RGBA texels, no copies on cold allocations or mask hits.
#[derive(Default)]
struct Recent(VecDeque<(TextureId, ColorImage, u8)>);

impl CacheTrait for Recent {
    fn update(&mut self) {
        self.0.retain_mut(|(_, _, age)| {
            *age += 1;
            *age < 16
        });
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl Recent {
    fn patch(&mut self, id: TextureId, next: ColorImage, size: [usize; 2]) -> Option<ImageDelta> {
        let previous = self
            .0
            .iter()
            .position(|entry| entry.0 == id)
            .and_then(|i| self.0.remove(i));
        let bounds = if let Some((_, old, _)) = previous {
            changed(&old, &next, size)
        } else {
            Some(([0, 0], size))
        };
        let delta = bounds.map(|(pos, size)| {
            ImageDelta::partial(pos, guarded(&next, pos, size), TextureOptions::LINEAR)
        });
        if self.0.len() == CACHE_SIZE {
            self.0.pop_front();
        }
        self.0.push_back((id, next, 0));
        delta
    }
}

// Pressure from more rows than slots must not make an earlier mesh
// unrecordable before its enclosing layer has had a chance to retain it.
#[derive(Clone, Default)]
struct Spill(Vec<TextureHandle>);

pub(super) fn evict(cache: &mut Vec<Mask>, keep: usize) -> Vec<TextureHandle> {
    cache
        .drain(keep..)
        .filter(|m| m.idle == 0)
        .map(|m| m.texture)
        .collect()
}

pub(super) fn retain_spill(d: &mut IdTypeMap, spill: Vec<TextureHandle>) {
    if !spill.is_empty() {
        d.get_temp_mut_or_default::<Spill>(Id::NULL).0.extend(spill);
    }
}

pub(super) fn release_spill(d: &mut IdTypeMap) {
    d.remove::<Spill>(Id::NULL);
}
