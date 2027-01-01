// SPDX-License-Identifier: GPL-3.0-only

//! Keep visible masks in the presented frame cache. On a scroll reversal
//! reuse recently hidden textures without decoding or uploading them again.

use super::{Coverage, Symbol, SymbolRef};
use egui::{
    Color32, ColorImage, Context, Id, IdMap, Mesh, Rect, Shape, TextureHandle, TextureId,
    TextureOptions, Vec2, cache::CacheTrait,
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, OnceLock},
};

type Style = ([usize; 2], [u32; 2], u32, usize, Coverage);
#[derive(Clone, Copy, Eq, PartialEq, Hash)]
enum Geometry {
    Catalog(Symbol),
    Custom(Id),
}
type Key = (Geometry, Style);
struct Mask {
    texture: TextureHandle,
    footprint: Rect,
    // The CPU copy is needed by software backdrops that sample this mask
    // texture. The generated image cache is bounded, so keep it with the mask
    // and re-register it before drawing (see `with_mask`).
    image: Arc<ColorImage>,
}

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

    fn retire(&mut self, style: Style) {
        let count = self.visible.get_mut(&style).expect("acquired mask");
        *count -= 1;
        if *count == 0 {
            self.visible.remove(&style);
            self.hidden.retain(|((_, other), _)| *other != style);
        }
    }

    fn release(&mut self, slot: &mut Slot) {
        let key = slot.key;
        let Some(&count) = self.visible.get(&key.1) else {
            return;
        };
        // Allow one viewport either side of the remaining visible cells.
        let mut remaining = count * 2;
        if let Some(mask) = Arc::get_mut(&mut slot.mask).and_then(OnceLock::take) {
            self.hidden.push_front((key, mask));
        }

        let mut budget = PIXELS;
        self.hidden.retain(|((_, style), mask)| {
            // The integer footprint includes overhang beyond the layout box.
            let area = mask.footprint.area() as usize;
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

// Only visible masks need a quad. Rebuild its four vertices on each draw:
// tint, position and mirroring can all change without changing the texture.
#[derive(Default)]
pub(super) struct Quad(Option<Arc<Mesh>>);

impl Quad {
    pub(super) fn image(&mut self, id: TextureId, rect: Rect, uv: Rect, tint: Color32) -> Shape {
        let mesh = self
            .0
            .get_or_insert_with(|| Arc::new(Mesh::with_texture(id)));
        // A second draw in the same pass or a retained transition snapshot
        // still owns these vertices. Never change a previously submitted draw.
        let Some(buffer) = Arc::get_mut(mesh) else {
            return Shape::image(id, rect, uv, tint);
        };
        // Mesh::clear in epaint 0.32 also drops the vertex allocation.
        buffer.indices.clear();
        buffer.vertices.clear();
        buffer.add_rect_with_uv(rect, uv, tint);
        Shape::Mesh(mesh.clone())
    }
}

struct Slot {
    key: Key,
    mask: Arc<OnceLock<Mask>>,
    quad: Quad,
    frame: bool,
}

// Keep the same lifetime as a FrameCache, but allow mutable access to
// visible quads and the offscreen list under the existing context lock.
#[derive(Default)]
struct Slots {
    active: IdMap<Slot>,
    recent: Recent,
    frame: bool,
}

impl CacheTrait for Slots {
    fn update(&mut self) {
        // Count survivors before letting newly hidden masks compete for space.
        // Otherwise a retiring weight or DPI can evict other styles just before
        // all its masks are freed. Only scan twice when something disappeared.
        let frame = self.frame;
        self.frame = !frame;
        let mut changed = false;
        for slot in self.active.values().filter(|slot| slot.frame != frame) {
            self.recent.retire(slot.key.1);
            changed = true;
        }
        if changed {
            self.active.retain(|_, slot| {
                if slot.frame == frame {
                    return true;
                }
                self.recent.release(slot);
                false
            });
        }
    }

    fn len(&self) -> usize {
        self.active.len()
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl SymbolRef<'_> {
    pub(super) fn with_mask<R>(
        self,
        ctx: &Context,
        (dims, extent): ([usize; 2], Vec2),
        weight: f32,
        max: usize,
        mut coverage: Coverage,
        render: impl Fn(TextureId, Rect, &mut Quad) -> R,
    ) -> R {
        let weight = self.metrics().clamp_weight(weight);
        let geometry = match self {
            Self::Catalog(s) => Geometry::Catalog(s),
            Self::Custom(s) => Geometry::Custom(s.geometry),
        };
        let lookup = crate::presented::with_cache(
            ctx,
            |memory| {
                // Overhang can enlarge the raster, never shrink it. Large
                // masks always use area coverage, even for paint_vector.
                if dims[0].max(dims[1]) > super::VECTOR_MAX_SIDE {
                    coverage = Coverage::Area;
                } else if coverage == Coverage::Area
                    && memory
                        .data
                        .get_temp::<bool>(super::desktop_coverage_key())
                        .unwrap_or(false)
                {
                    coverage = Coverage::Vector;
                }
                let style = (
                    dims,
                    [extent.x.to_bits(), extent.y.to_bits()],
                    weight.to_bits(),
                    max,
                    coverage,
                );
                (geometry, style)
            },
            |slots: &mut Slots, key| {
                let slot = slots.active.entry(Id::new(key)).or_insert_with(|| Slot {
                    key,
                    mask: Arc::new(
                        slots
                            .recent
                            .acquire(key)
                            .map(OnceLock::from)
                            .unwrap_or_default(),
                    ),
                    quad: Quad::default(),
                    frame: slots.frame,
                });
                slot.frame = slots.frame;
                match slot.mask.get() {
                    Some(mask) => {
                        // A hidden mask can outlive its CPU image in the
                        // bounded generated cache. Re-register the image every
                        // time the texture is drawn so backdrops sampled later
                        // in this pass can resolve it again.
                        crate::generated_textures::remember_arc(
                            mask.texture.id(),
                            mask.image.clone(),
                        );
                        Ok(render(mask.texture.id(), mask.footprint, &mut slot.quad))
                    }
                    None => Err(slot.mask.clone()),
                }
            },
        );
        let pending = match lookup {
            Ok(output) => return output,
            Err(pending) => pending,
        };
        // Rasterization and load_texture must run outside the context lock.
        let mask = pending.get_or_init(|| {
            let (image, footprint) = self.rasterize_bounds(dims, extent, weight, max, coverage);
            let name = format!("miuix::{}@{dims:?}/{weight}", self.name());
            let image = Arc::new(image);
            // Both the renderer and the CPU resolver only read this mask.
            let texture = ctx.load_texture(name, image.clone(), TextureOptions::LINEAR);
            crate::generated_textures::remember_arc(texture.id(), image.clone());
            Mask {
                texture,
                footprint,
                image,
            }
        });
        // The first draw does not need a second lock to store its quad.
        render(mask.texture.id(), mask.footprint, &mut Quad::default())
    }
}
#[cfg(test)]
impl Symbol {
    pub(super) fn mask(
        self,
        ctx: &Context,
        dims: [usize; 2],
        extent: Vec2,
        weight: f32,
        max: usize,
        coverage: Coverage,
    ) -> (TextureId, Rect) {
        SymbolRef::Catalog(self).with_mask(
            ctx,
            (dims, extent),
            weight,
            max,
            coverage,
            |id, footprint, _| (id, footprint),
        )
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
                    icon.mask(
                        ctx,
                        [side; 2],
                        Vec2::splat(side as f32),
                        weight,
                        4096,
                        Coverage::Area,
                    )
                    .0,
                );
            }
        });
        (out, ids)
    }

    #[test]
    fn symbol_uploads_share_the_cached_raster_without_copying_pixels() {
        let ctx = Context::default();
        let (out, ids) = draw(&ctx, &Symbol::ALL[..32], 49, REGULAR);
        crate::presented::with_cache(
            &ctx,
            |_| (),
            |slots: &mut Slots, ()| {
                assert_eq!(slots.active.len(), ids.len());
                for slot in slots.active.values() {
                    let mask = slot.mask.get().unwrap();
                    let (_, delta) = out
                        .textures_delta
                        .set
                        .iter()
                        .find(|(id, _)| *id == mask.texture.id())
                        .unwrap();
                    assert!(delta.pos.is_none());
                    let egui::ImageData::Color(upload) = &delta.image;
                    assert!(Arc::ptr_eq(upload, &mask.image));
                }
            },
        );
        let (next, again) = draw(&ctx, &Symbol::ALL[..32], 49, REGULAR);
        assert_eq!(ids, again);
        assert!(
            next.textures_delta
                .set
                .iter()
                .all(|(id, _)| !ids.contains(id))
        );
    }

    #[test]
    fn moving_symbols_reuse_both_buffers_and_leave_held_draws_intact() {
        let ctx = Context::default();
        let draw = |y, tint, mirrored| {
            let rect = Rect::from_min_size(egui::pos2(8., y), Vec2::splat(28.));
            let out = ctx.run(Default::default(), |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                let placement = if mirrored {
                    super::super::Placement::Mirror
                } else {
                    super::super::Placement::Frame
                };
                SymbolRef::Catalog(Symbol::Back).paint_with_coverage(
                    &painter,
                    rect,
                    tint,
                    REGULAR,
                    placement,
                    Coverage::Area,
                );
            });
            let mesh = out
                .shapes
                .into_iter()
                .find_map(|item| match item.shape {
                    Shape::Mesh(m) => Some(m),
                    _ => None,
                })
                .unwrap();
            assert_eq!(mesh.calc_bounds(), rect);
            assert!(mesh.vertices.iter().all(|v| v.color == tint));
            assert_eq!(mesh.vertices[0].uv.x, f32::from(mirrored));
            mesh
        };
        let cold = draw(4., Color32::RED, false);
        let id = cold.texture_id;
        drop(cold);
        let warm = draw(12., Color32::RED, false);
        assert!(Arc::strong_count(&warm) > 1);
        let buffers = |mesh: &Arc<Mesh>| {
            (
                Arc::as_ptr(mesh),
                mesh.indices.as_ptr(),
                mesh.vertices.as_ptr(),
            )
        };
        let retained = buffers(&warm);
        drop(warm);
        let moving = draw(20., Color32::BLUE, true);
        assert_eq!(buffers(&moving), retained);
        let snapshot = (*moving).clone();
        let next = draw(28., Color32::GREEN, false);
        assert_eq!(next.texture_id, id);
        assert_ne!(buffers(&next), retained);
        assert_eq!(*moving, snapshot);
        drop((moving, next));
        let hidden = ctx.run(Default::default(), |_| {});
        assert!(hidden.textures_delta.free.contains(&id));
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
    fn desktop_opt_in_selects_vector_masks_for_regular_and_continuous_weights() {
        use crate::symbols::set_desktop_coverage;

        let ctx = Context::default();
        let sample = |ctx: &Context| {
            let (out, ids) = draw(ctx, &[Symbol::Add], 49, REGULAR);
            let (_, delta) = out
                .textures_delta
                .set
                .iter()
                .find(|(id, _)| *id == ids[0])
                .unwrap();
            let egui::epaint::ImageData::Color(image) = &delta.image;
            [image[(10, 22)].a(), image[(10, 26)].a()]
        };
        // The Add crossbar spans y=22.8421..26.1947 at 49px. In vector
        // mode both boundary rows cover a quarter of a pixel.
        assert_eq!(sample(&ctx), [40, 50]);
        set_desktop_coverage(&ctx, true);
        assert_eq!(sample(&ctx), [64, 64]);
        assert_eq!(sample(&Context::default()), [40, 50]);
        let weight = 417.25;
        let (_, ids) = draw(&ctx, &[Symbol::Add], 49, weight);
        let vector = Symbol::Add.mask(
            &ctx,
            [49; 2],
            Vec2::splat(49.),
            weight,
            4096,
            Coverage::Vector,
        );
        assert_eq!(ids[0], vector.0);
        let (same, _) = draw(&ctx, &[Symbol::Add], 49, weight);
        assert!(same.textures_delta.set.is_empty());
        set_desktop_coverage(&ctx, false);
        assert_eq!(sample(&ctx), [40, 50]);
    }

    #[test]
    fn large_font_masks_share_coverage_without_rounding_the_weight() {
        let ctx = Context::default();
        let mask = |side: usize, weight, coverage| {
            Symbol::Font
                .mask(
                    &ctx,
                    [side; 2],
                    Vec2::splat(side as f32),
                    weight,
                    4096,
                    coverage,
                )
                .0
        };
        let area = mask(168, REGULAR, Coverage::Area);
        assert_eq!(mask(168, REGULAR, Coverage::Vector), area);
        assert_ne!(mask(168, REGULAR + 0.25, Coverage::Vector), area);
        assert_ne!(
            mask(128, REGULAR, Coverage::Area),
            mask(128, REGULAR, Coverage::Vector)
        );
        super::super::set_desktop_coverage(&ctx, true);
        assert_eq!(mask(168, REGULAR, Coverage::Area), area);
    }

    #[test]
    fn retiring_a_whole_style_does_not_evict_another_styles_hidden_mask() {
        let ctx = Context::default();
        // One mask fits offscreen, two exceed the shared pixel budget.
        let frame = |show_second: bool, show_other_weight: bool| {
            let mut id = None;
            let output = ctx.run(Default::default(), |ctx| {
                let mask = |icon: Symbol, weight| {
                    icon.mask(
                        ctx,
                        [384; 2],
                        Vec2::splat(384.),
                        weight,
                        384,
                        Coverage::Area,
                    )
                    .0
                };
                mask(Symbol::Back, REGULAR);
                if show_second {
                    id = Some(mask(Symbol::Add, REGULAR));
                }
                if show_other_weight {
                    mask(Symbol::Back, REGULAR + 1.);
                    mask(Symbol::Add, REGULAR + 1.);
                }
            });
            (output, id)
        };
        let (_, original) = frame(true, true);
        let (hidden, _) = frame(false, true);
        assert!(!hidden.textures_delta.free.contains(&original.unwrap()));
        let (retired, _) = frame(false, false);
        assert!(!retired.textures_delta.free.contains(&original.unwrap()));
        let (back, restored) = frame(true, false);
        assert_eq!(restored, original);
        assert!(back.textures_delta.set.is_empty());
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

    #[test]
    fn reusing_a_hidden_mask_registers_its_cpu_image_again_after_cache_eviction() {
        let ctx = Context::default();
        // Reserve a high Managed texture id range. Every Context starts its
        // TextureManager ids at zero, while the generated image cache is keyed
        // by TextureId for the whole test process, so other tests running in
        // parallel must not share this mask's id.
        let _reserved = (0..2048)
            .map(|_| {
                ctx.load_texture(
                    "reserved",
                    ColorImage::filled([1, 1], Color32::TRANSPARENT),
                    TextureOptions::LINEAR,
                )
            })
            .collect::<Vec<_>>();
        let (_, first) = draw(&ctx, &[Symbol::Back, Symbol::Add], 29, REGULAR);
        let (back, add) = (first[0], first[1]);
        assert!(
            crate::generated_textures::generated_texture_images().contains_key(&back)
                && crate::generated_textures::generated_texture_images().contains_key(&add)
        );

        // Hide Add while Back keeps its style visible, so the recent cache
        // retains Add's texture handle and CPU copy.
        let (_, visible) = draw(&ctx, &[Symbol::Back], 29, REGULAR);
        assert_eq!(visible, vec![back]);
        for i in 0..=crate::generated_textures::CAPACITY as u64 {
            crate::generated_textures::remember(
                TextureId::User(1_000_000 + i),
                ColorImage::filled([2, 2], Color32::TRANSPARENT),
            );
        }
        let images = crate::generated_textures::generated_texture_images();
        assert!(!images.contains_key(&back) && !images.contains_key(&add));

        // Reusing the hidden mask must keep its texture id and re-register its
        // CPU copy for backdrops sampled later in the same pass.
        let (_, again) = draw(&ctx, &[Symbol::Back, Symbol::Add], 29, REGULAR);
        assert_eq!(again, vec![back, add]);
        let images = crate::generated_textures::generated_texture_images();
        assert!(images.contains_key(&back) && images.contains_key(&add));
        assert_eq!(images[&add].size, [29, 29]);
    }
}
