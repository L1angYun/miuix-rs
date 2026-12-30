// SPDX-License-Identifier: GPL-3.0-only
//! Recycle small, whole picker-row textures. Keep the original bitmap
//! dimensions for layout, cache identity and UVs, including negative bearings.

use super::{CACHE_SIZE, Color32, ColorImage, Id, Mask, Pos2, Rect, TextureHandle, TextureOptions};
use egui::{Context, ViewportId, epaint::ImageDelta, pos2, util::IdTypeMap};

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

// A standalone LINEAR texture clamps at its edge. Duplicate the right
// column and bottom row when an inset edge would instead read old pixels.
fn guarded(src: &ColorImage, size: [usize; 2]) -> ColorImage {
    let [w, h] = src.size;
    let mut out = ColorImage::filled(size, Color32::TRANSPARENT);
    for y in 0..size[1].min(h + 1) {
        let start = y.min(h - 1) * w;
        let row = &mut out.pixels[y * size[0]..][..size[0]];
        row[..w].copy_from_slice(&src.pixels[start..start + w]);
        if size[0] > w {
            row[w] = row[w - 1];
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

    pub(super) fn upload(self, ctx: &Context, id: Id, pixels: ColorImage) -> TextureHandle {
        let size = extent(pixels.size, Some(self));
        if size.into_iter().all(|n| (1..=128).contains(&n)) {
            let textures = ctx.tex_manager();
            let reused = ctx.data_mut(|d| {
                let cache = d.get_temp_mut_or_default::<Vec<Mask>>(id);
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
                let patch = guarded(&pixels, patch_size);
                manager.set(
                    cache[index].texture.id(),
                    ImageDelta::partial([0, 0], patch, TextureOptions::LINEAR),
                );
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
            guarded(&pixels, size)
        };
        ctx.load_texture("miuix::glyph-mask", pixels, TextureOptions::LINEAR)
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
