// SPDX-License-Identifier: GPL-3.0-only

//! Optional offscreen renderer for ordinary egui meshes and the font atlas.

use super::{
    BackdropSample, chain::Plan, effects::valid_image, screen_extent_px, valid_area,
    valid_transform,
};
use egui::{
    Color32, ColorImage, Mesh, Pos2, Rect, TextureHandle, TextureId, TextureOptions, Vec2,
    emath::TSTransform,
    epaint::{Primitive, Vertex},
    pos2, vec2,
};

/// A captured backdrop region whose filter has not run yet. It owns plain
/// image data, so the blur and glass optics can run on another thread before
/// the result is padded into a screen-sized image.
pub(crate) struct PendingBackdrop {
    region: ColorImage,
    bounds: Rect,
    screen_size: [usize; 2],
}

impl PendingBackdrop {
    /// Return the captured pixels and their original screen-pixel origin.
    /// A content mask can reuse this grid without a second viewport transform.
    pub(crate) fn into_region(self) -> (ColorImage, Pos2) {
        (self.region, self.bounds.min)
    }

    /// Run the filter on any thread, then pad the result into a screen-sized
    /// image suitable for `Context::load_texture`.
    /// Pass the unrounded padded extent alongside the integer crop origin.
    pub(crate) fn finish(mut self, filter: impl FnOnce(&mut ColorImage, Pos2, Vec2)) -> ColorImage {
        filter(&mut self.region, self.bounds.min, self.bounds.size());
        if self.region.size == self.screen_size {
            return self.region;
        }
        let mut image = ColorImage::filled(self.screen_size, Color32::TRANSPARENT);
        for (y, row) in self
            .region
            .pixels
            .chunks_exact(self.region.width())
            .enumerate()
        {
            let offset =
                (self.bounds.min.y as usize + y) * image.width() + self.bounds.min.x as usize;
            image.pixels[offset..offset + row.len()].copy_from_slice(row);
        }
        image
    }
}

impl BackdropSample<'_> {
    /// Render and upload a screen-space texture suitable for glass widgets.
    /// Keep the handle until all consumers have submitted their shapes.
    pub fn texture(&self) -> Option<TextureHandle> {
        let image = self.image()?;
        Some(
            self.ctx
                .load_texture("miuix.backdrop", image, TextureOptions::LINEAR),
        )
    }

    /// Render a screen-sized image at the current pixel density. Only the
    /// consumer and its filter padding are populated. Supports egui shapes
    /// and text. A missing texture, paint callback or oversized target returns
    /// `None` so the caller can fall back to a normal surface.
    pub fn image(&self) -> Option<ColorImage> {
        self.image_with(|_| None)
    }

    /// Like [Self::image], with additional CPU textures supplied by the host.
    /// Sampling uses bilinear filtering and clamped edges.
    pub fn image_with<'a>(
        &self,
        texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<ColorImage> {
        let pending = self.pending_image_with(texture)?;
        Some(pending.finish(|image, origin, extent| {
            let density = self.pixels_per_point;
            let to_pixels = TSTransform::new(-self.screen_rect.min.to_vec2() * density, density);
            let surface = (to_pixels * self.rect).translate(-origin.to_vec2());
            self.effects
                .apply_recording(image, density, surface, Vec2::ZERO, true, extent);
        }))
    }

    /// Capture the same padded region as [Self::image_with] without
    /// running its filter. The caller finishes the capture later, possibly on
    /// another thread, so expensive optics never stall the UI frame.
    pub(crate) fn pending_image_with<'a>(
        &self,
        mut texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<PendingBackdrop> {
        let density = self.pixels_per_point;
        let view = self.screen_rect;
        let screen = Rect::from_min_size(Pos2::ZERO, screen_extent_px(view, density));
        let pixels = TSTransform::new(-view.min.to_vec2() * density, density);
        let grid = PixelGrid::on_grid(self, 1., pixels, screen)?;
        let screen_size = grid.image_size(grid.screen.size())?;
        // Unlike a viewport scissor, a screen texture must cover the entire
        // requested extent. Keep the original trailing edge for every level.
        let padding = grid.padding(self.effects.plan());
        let crop = grid.surface.expand2(padding).intersect(grid.input);
        let end = crop.max.ceil();
        let origin = crop.min.round().min(end - Vec2::splat(1.));
        let bounds = Rect::from_min_max(origin, crop.max);
        let mut region = self.capture_region(&grid, bounds, Vec2::ZERO, &mut texture)?;
        // Blur reads only complete source texels. Ordinary content, including
        // DstIn masks, keeps every rasterized center and its own alpha. Only a
        // missing center at the physical screen edge needs extending for UVs.
        let reaches = self.source_rect.max.min(self.rect.max);
        let extend = |axis: usize| {
            if padding != Vec2::ZERO {
                crop.max[axis] < end[axis]
            } else {
                reaches[axis] >= view.max[axis] && crop.max[axis].round() < end[axis]
            }
        };
        let [w, h] = region.size;
        if w > 1 && extend(0) {
            for row in region.pixels.chunks_exact_mut(w) {
                row[w - 1] = row[w - 2];
            }
        }
        if h > 1 && extend(1) {
            region
                .pixels
                .copy_within((h - 2) * w..(h - 1) * w, (h - 1) * w);
        }
        Some(PendingBackdrop {
            region,
            bounds,
            screen_size,
        })
    }

    pub(super) fn filter_bounds(
        &self,
        grid: &PixelGrid,
        visible: Rect,
        plan: Plan<'_>,
    ) -> Option<(Rect, Vec2)> {
        // A scissor may reduce the input, but cannot change the phase of its
        // box prefilter or dither. Preserve the full recording's origin.
        let padding = grid.padding(plan);
        let padded = |rect: Rect| {
            let crop = rect.expand2(padding).intersect(grid.input);
            Rect::from_min_max(crop.min.round(), crop.max.round())
        };
        let full = padded(grid.surface);
        if visible == grid.surface {
            return full.is_positive().then_some((full, Vec2::ZERO));
        }
        let mut bounds = padded(visible);
        if !bounds.is_positive() {
            return None;
        }
        if padding != Vec2::ZERO && bounds != full {
            let step = plan.tile_step(grid.effect_density);
            if step.max_elem() > 1. {
                // Include the complete neighbouring cells needed by bilinear
                // replay. The source boundary itself still clamps the taps.
                let extra = step - Vec2::splat(1.);
                let lo = ((bounds.min - full.min - extra) / step).floor();
                let hi = ((bounds.max - full.min + extra) / step).ceil();
                bounds =
                    Rect::from_min_max(full.min + lo * step, full.min + hi * step).intersect(full);
            }
        }
        Some((bounds, bounds.min - full.min))
    }

    pub(super) fn filtered<'a>(
        &self,
        grid: &PixelGrid,
        (bounds, offset): (Rect, Vec2),
        plan: Plan<'_>,
        source_over: bool,
        texture: &mut impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<ColorImage> {
        let mut region = self.capture_region(grid, bounds, offset, texture)?;
        // The scissor rounds its endpoints on the viewport grid. A rounded-up
        // source edge still has to stop the filter at the last full texel.
        // Only the complete padded recording can impose such a stop, never
        // a tile boundary inside that recording.
        let end = grid
            .surface
            .expand2(grid.padding(plan))
            .max
            .min(grid.input.max);
        let recording = Rect::from_min_max(bounds.min, bounds.max.min(end));
        plan.apply_tile(
            &mut region,
            grid.effect_density,
            grid.surface,
            recording,
            offset,
            source_over,
        );
        Some(region)
    }

    fn capture_region<'a>(
        &self,
        grid: &PixelGrid,
        bounds: Rect,
        offset: Vec2,
        texture: &mut impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<ColorImage> {
        let size = grid.image_size(bounds.size())?;
        let mut region = ColorImage::filled(size, Color32::TRANSPARENT);
        self.draw_into(&mut region, grid.raster(bounds, offset), texture)?;
        Some(region)
    }

    pub(super) fn draw_into<'a>(
        &self,
        region: &mut ColorImage,
        raster: Raster,
        texture: &mut impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<()> {
        let bounds = raster.clip;
        if !bounds.is_positive() {
            return Some(());
        }
        let atlas = self.ctx.fonts(|f| f.texture_atlas());
        let transform = raster.transform;
        for command in self.primitives_in(Some(transform.inverse() * bounds)) {
            let mapped = transform * command.clip_rect;
            let clip = Rect::from_min_max(mapped.min.round(), mapped.max.round()).intersect(bounds);
            if !clip.is_positive() {
                continue;
            }
            let mesh = match command.primitive {
                Primitive::Callback(cb) if !(transform * cb.rect).intersect(clip).is_positive() => {
                    continue;
                }
                Primitive::Callback(_) => return None,
                Primitive::Mesh(mesh) => mesh,
            };
            if !(transform * mesh.calc_bounds())
                .intersect(clip)
                .is_positive()
            {
                continue;
            }
            if mesh.texture_id == TextureId::default() {
                draw(region, &mesh, clip, raster, atlas.lock().image())?;
            } else {
                draw(region, &mesh, clip, raster, texture(mesh.texture_id)?)?;
            }
        }
        Some(())
    }
}

// All tiles evaluate edge functions and barycentric weights in the same
// input frame. The clip locates the rasterized pixels within that frame.
#[derive(Clone, Copy)]
pub(super) struct Raster {
    transform: TSTransform,
    clip: Rect,
}

pub(super) struct PixelGrid {
    pub to_pixels: TSTransform,
    // Layer-local radii include zoom. egui's font atlas and tessellator use
    // the viewport density, even for text on transformed layers.
    effect_density: f32,
    pub screen: Rect,
    pub surface: Rect,
    pub input: Rect,
    pub limit: f32,
}

impl PixelGrid {
    // The host's texture limit is per axis. ColorImage also needs a
    // representable contiguous allocation, including when a small crop
    // will only be padded to the full screen later by PendingBackdrop.
    pub(super) fn image_size(&self, extent: Vec2) -> Option<[usize; 2]> {
        let size = extent.ceil();
        if !size.is_finite() || size.min_elem() < 1. || size.max_elem() > self.limit {
            return None;
        }
        let (width, height) = (size.x as usize, size.y as usize);
        std::alloc::Layout::array::<Color32>(width.checked_mul(height)?).ok()?;
        Some([width, height])
    }

    fn padding(&self, plan: Plan<'_>) -> Vec2 {
        // Pointwise ramps (including zero-radius tints) have no spatial
        // dependencies. Never request an adjacent texture just for them.
        let reach = plan.padding(self.effect_density);
        if reach != Vec2::ZERO {
            reach + Vec2::splat(1.)
        } else {
            Vec2::ZERO
        }
    }

    pub fn new(sample: &BackdropSample<'_>, layer_scale: f32) -> Option<Self> {
        // egui rounds each viewport and scissor endpoint in target pixels.
        // Subtracting a fractional screen origin before rounding shifts the crop.
        let pixels = TSTransform::from_scaling(sample.pixels_per_point);
        let mut screen = pixels * sample.screen_rect;
        let extent = screen_extent_px(sample.screen_rect, sample.pixels_per_point);
        for axis in 0..2 {
            if screen.min[axis].fract() == 0. && extent[axis].fract() == 0. {
                screen.max[axis] = screen.min[axis] + extent[axis];
            }
        }
        Self::on_grid(sample, layer_scale, pixels, screen)
    }

    fn on_grid(
        sample: &BackdropSample<'_>,
        layer_scale: f32,
        to_pixels: TSTransform,
        screen: Rect,
    ) -> Option<Self> {
        let density = sample.pixels_per_point;
        let effect_density = density * layer_scale;
        if !effect_density.is_finite()
            || effect_density <= 0.
            || !valid_area(sample.screen_rect)
            || !valid_area(sample.rect)
            || !valid_area(sample.source_rect)
            || !valid_transform(sample.to_consumer)
        {
            return None;
        }
        let mut surface = to_pixels * sample.rect;
        let mut input = (to_pixels * sample.source_rect).intersect(screen);
        // A flush surface or input must end at that very same pixel,
        // including when mapping from a nonzero screen origin.
        for axis in 0..2 {
            if sample.rect.max[axis] == sample.screen_rect.max[axis] {
                surface.max[axis] = screen.max[axis];
            }
            if sample.source_rect.max[axis] >= sample.screen_rect.max[axis] {
                input.max[axis] = screen.max[axis];
            }
        }
        if !valid_area(screen) || !valid_area(surface) || !input.intersect(surface).is_positive() {
            return None;
        }
        let limit = sample.ctx.input(|i| i.max_texture_side) as f32;
        Some(Self {
            to_pixels,
            effect_density,
            screen,
            surface,
            input,
            limit,
        })
    }

    pub fn local(&self, bounds: Rect) -> Raster {
        // Unfiltered overlays use the visible panel without a filter halo.
        let origin = self.surface.intersect(self.screen).min.round();
        self.raster(bounds, bounds.min - origin)
    }

    fn raster(&self, bounds: Rect, offset: Vec2) -> Raster {
        // Filtered inputs already carry the offset from the complete padded
        // recording. A single full input keeps its original local transform.
        let origin = bounds.min - offset;
        Raster {
            transform: TSTransform::from_translation(-origin.to_vec2()) * self.to_pixels,
            // The allocation rounds outwards, but the scissor still follows
            // egui's pixel-center rule. Do not draw a neighboring primitive
            // solely because a final, unpopulated texel was allocated.
            clip: Rect::from_min_size(offset.to_pos2(), bounds.size().round()),
        }
    }
}

fn draw(
    target: &mut ColorImage,
    mesh: &Mesh,
    clip: Rect,
    raster: Raster,
    image: &ColorImage,
) -> Option<()> {
    if !mesh.is_valid() || !valid_image(image) {
        return None;
    }
    for indices in mesh.triangles() {
        let vertices = indices.map(|index| {
            let mut vertex = mesh.vertices[index as usize];
            vertex.pos = raster.transform * vertex.pos;
            vertex
        });
        triangle_at(
            target,
            clip,
            vertices,
            image,
            raster.clip.min.to_vec2(),
            |_| true,
        );
    }
    Some(())
}

fn edge(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    let v = b - a;
    let w = p - a;
    v.x * w.y - v.y * w.x
}

// Consistent winding and the top-left rule ensure adjacent triangles shade
// shared pixels exactly once, including translucent panels and text quads.
pub(super) fn triangle(
    target: &mut ColorImage,
    clip: Rect,
    vertices: [Vertex; 3],
    image: &ColorImage,
    visible: impl Fn(Pos2) -> bool,
) {
    triangle_at(target, clip, vertices, image, Vec2::ZERO, visible);
}

fn triangle_at(
    target: &mut ColorImage,
    clip: Rect,
    mut vertices: [Vertex; 3],
    image: &ColorImage,
    offset: Vec2,
    visible: impl Fn(Pos2) -> bool,
) {
    let area = edge(vertices[0].pos, vertices[1].pos, vertices[2].pos);
    if !area.is_finite() || area == 0. {
        return;
    }
    if area < 0. {
        vertices.swap(1, 2);
    }
    let [a, b, c] = vertices;
    let bounds = Rect::from_points(&[a.pos, b.pos, c.pos]).intersect(clip);
    if !bounds.is_positive() {
        return;
    }
    let edges = [(b.pos, c.pos), (c.pos, a.pos), (a.pos, b.pos)];
    let inclusive = edges.map(|(p, q)| q.y < p.y || (p.y == q.y && q.x > p.x));
    let uniform = a.color == b.color && b.color == c.color;
    let constant = a.uv == b.uv && b.uv == c.uv;
    let texel = constant.then(|| bilinear(image, a.uv));

    // Shift the loop indices only. Translating f32 vertices separately
    // per tile can change an edge from exactly zero to positive.
    let first = pos2(0.5, 0.5) + offset;
    let lo = (bounds.min - first).ceil();
    let hi = (bounds.max - first).ceil();
    let columns = lo.x as usize..(hi.x as usize).min(target.width());
    for y in lo.y as usize..(hi.y as usize).min(target.height()) {
        for x in columns.clone() {
            let p = first + vec2(x as f32, y as f32);
            let coords = edges.map(|(from, to)| edge(from, to, p));
            if (0..3).any(|i| coords[i] < 0. || (coords[i] == 0. && !inclusive[i])) || !visible(p) {
                continue;
            }
            let [u, v, w] = coords.map(|value| value / area.abs());
            let tint = if uniform {
                a.color
            } else {
                let [r, g, b, a] = [0, 1, 2, 3].map(|i| {
                    (a.color[i] as f32 * u + b.color[i] as f32 * v + c.color[i] as f32 * w).round()
                        as u8
                });
                Color32::from_rgba_premultiplied(r, g, b, a)
            };
            let sample = texel
                .unwrap_or_else(|| bilinear(image, a.uv + (b.uv - a.uv) * v + (c.uv - a.uv) * w));
            let dst = &mut target[(x, y)];
            *dst = dst.blend(tint * sample);
        }
    }
}

pub(super) fn bilinear(image: &ColorImage, uv: Pos2) -> Color32 {
    let size = vec2(image.width() as f32, image.height() as f32);
    bilinear_at(image, uv.to_vec2() * size)
}

pub(super) fn bilinear_at(image: &ColorImage, center: Vec2) -> Color32 {
    let size = vec2(image.width() as f32, image.height() as f32);
    let p = (center - Vec2::splat(0.5))
        .max(Vec2::ZERO)
        .min(size - Vec2::splat(1.));
    let x = p.x as usize;
    let y = p.y as usize;
    let row = |iy: usize| {
        let next = (x + 1).min(image.width() - 1);
        image[(x, iy)].lerp_to_gamma(image[(next, iy)], p.x.fract())
    };
    row(y).lerp_to_gamma(row((y + 1).min(image.height() - 1)), p.y.fract())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::{
        BackdropEffects, BackdropPipeline, BackdropTransform, BlurBlendMode, LayerBackdrop,
    };
    use egui::{Context, Id, RawInput, Ui, UiBuilder};

    fn frame(screen: Rect, density: f32, mut run: impl FnMut(&mut Ui)) {
        let mut input = RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(density);
        let _ = Context::default().run(input, |ctx| {
            let mut ui = Ui::new(
                ctx.clone(),
                Id::new("edge"),
                UiBuilder::new().max_rect(screen),
            );
            run(&mut ui);
        });
    }

    #[test]
    fn integer_viewports_survive_noninteger_density_without_gaining_or_losing_an_edge() {
        let density = 1.2;
        let pixels = vec2(390., 480.);
        let screen = Rect::from_min_size(Pos2::ZERO, pixels / density);
        // One round-trip lands above an integer, the other just below it.
        assert!(screen.width() * density > pixels.x);
        assert!(screen.height() * density < pixels.y);
        assert_eq!(screen_extent_px(screen, density), pixels);
        let fractional =
            Rect::from_min_size(Pos2::ZERO, vec2(pixels.x.next_up(), pixels.y.next_down()));
        assert_eq!(screen_extent_px(fractional, 1.), fractional.size());
        frame(screen, density, |ui| {
            let page = LayerBackdrop::new(Id::new("corner"));
            page.record(ui, screen, |ui| {
                let mut mesh = Mesh::default();
                let corner =
                    Rect::from_min_max(screen.max - Vec2::splat(0.75 / density), screen.max);
                mesh.add_colored_rect(corner, Color32::GREEN);
                ui.painter().add(mesh);
            });
            page.sample(ui, screen, &BackdropEffects::new(), |sample| {
                let grid = PixelGrid::new(&sample, 1.)?;
                assert_eq!(grid.surface.max, pixels.to_pos2());
                assert_eq!(grid.input.max, pixels.to_pos2());
                let pending = sample.pending_image_with(|_| None)?;
                let image = pending.finish(|_, origin, extent| {
                    assert_eq!(origin, Pos2::ZERO);
                    assert_eq!(extent, pixels);
                });
                assert_eq!(image.size, [390, 480]);
                assert_eq!(image[(389, 479)], Color32::GREEN);
                Some(())
            })
            .unwrap();
        });
    }

    #[test]
    fn translated_viewport_recovers_exact_pixel_endpoints_without_snapping_neighbors() {
        let density = 1.2;
        let pixels = vec2(480., 40.);
        let view = Rect::from_min_size(pos2(120., 120.), pixels / density);
        assert!(view.width() * density > pixels.x);
        assert!(view.height() * density < pixels.y);
        assert_eq!(screen_extent_px(view, density), pixels);
        let next = Rect::from_min_max(view.min, pos2(view.max.x.next_up(), view.max.y.next_down()));
        assert_eq!(screen_extent_px(next, density), next.size() * density);
        frame(view, density, |ui| {
            let page = LayerBackdrop::new(Id::new("translated")).background(Color32::BLUE);
            page.record(ui, view, |_| {});
            page.sample(ui, view, &BackdropEffects::new(), |sample| {
                let pending = sample.pending_image_with(|_| None)?;
                let image = pending.finish(|_, origin, extent| {
                    assert_eq!(origin, Pos2::ZERO);
                    assert_eq!(extent, pixels);
                });
                assert_eq!(image.size, [480, 40]);
                Some(())
            })
            .unwrap();
        });
    }

    #[test]
    fn pending_capture_checks_screen_allocation_even_for_a_small_crop() {
        let view = Rect::from_min_size(Pos2::ZERO, Vec2::splat(16.));
        frame(view, 1., |ui| {
            let page = LayerBackdrop::new(Id::new("small")).background(Color32::BLUE);
            page.record(ui, view, |_| {});
            page.sample(ui, view, &BackdropEffects::new(), |sample| {
                let ctx = sample.ctx;
                let saved = ctx.input(|i| i.max_texture_side);
                ctx.input_mut(|i| i.max_texture_side = usize::MAX);
                // The first square fits the pixel count but overflows the
                // byte layout. The second overflows the pixel count too.
                for shift in [usize::BITS / 2 - 1, usize::BITS / 2] {
                    let size = Vec2::splat((1_usize << shift) as f32);
                    let oversized = BackdropSample {
                        screen_rect: Rect::from_min_size(Pos2::ZERO, size),
                        ..sample
                    };
                    assert!(oversized.pending_image_with(|_| None).is_none());
                }
                ctx.input_mut(|i| i.max_texture_side = saved);
                Some(())
            })
            .unwrap();
        });
    }

    #[test]
    fn unfiltered_content_keeps_the_last_rasterized_alpha_on_both_axes() {
        let screen = Rect::from_min_size(pos2(8., 12.), vec2(48., 48.));
        let right = Color32::from_white_alpha(73);
        let bottom = Color32::from_black_alpha(112);
        for density in [1., 1.25, 1.5] {
            let panel = Rect::from_min_size(
                screen.min + vec2(5., 7.) / density,
                vec2(8.75, 6.75) / density,
            );
            frame(screen, density, |ui| {
                let page = LayerBackdrop::new(Id::new("mask"));
                page.record(ui, panel, |ui| {
                    let mut mesh = Mesh::default();
                    mesh.add_colored_rect(panel.with_min_x(panel.left() + 8. / density), right);
                    mesh.add_colored_rect(panel.with_min_y(panel.top() + 6. / density), bottom);
                    ui.painter().add(mesh);
                });
                page.sample(ui, panel, &BackdropEffects::new(), |sample| {
                    for (view, expected) in [(screen, pos2(5., 7.)), (panel, Pos2::ZERO)] {
                        let layer = BackdropSample {
                            screen_rect: view,
                            ..sample
                        };
                        let (crop, origin) = layer.pending_image_with(|_| None)?.into_region();
                        assert_eq!(origin, expected);
                        assert_eq!(crop.size, [9, 7]);
                        assert_eq!(crop[(8, 3)], right);
                        assert_eq!(crop[(2, 6)], bottom);
                        assert_eq!(crop[(7, 5)], Color32::TRANSPARENT);
                        let full = layer.image()?;
                        assert_eq!(full[(origin.x as usize + 8, origin.y as usize + 3)], right);
                        assert_eq!(full[(origin.x as usize + 2, origin.y as usize + 6)], bottom);
                    }
                    Some(())
                })
                .unwrap();
            });
        }
    }

    #[test]
    fn interior_subpixel_tail_neither_duplicates_coverage_nor_reads_the_next_texture() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::splat(48.));
        let panel = Rect::from_min_size(pos2(2., 3.), vec2(8.25, 6.25));
        frame(screen, 1., |ui| {
            let page = LayerBackdrop::new(Id::new("clip")).background(Color32::BLUE);
            page.record(ui, screen, |ui| {
                ui.painter().image(
                    TextureId::User(42),
                    screen.with_min_x(panel.right()),
                    Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.)),
                    Color32::WHITE,
                );
            });
            page.sample(ui, panel, &BackdropEffects::new(), |sample| {
                let pending = sample.pending_image_with(|_| panic!("outside the scissor"))?;
                let (crop, origin) = pending.into_region();
                assert_eq!(origin, panel.min);
                assert_eq!(crop.size, [9, 7]);
                assert_eq!(crop[(7, 5)], Color32::BLUE);
                assert_eq!(crop[(8, 5)], Color32::TRANSPARENT);
                assert_eq!(crop[(7, 6)], Color32::TRANSPARENT);
                Some(())
            })
            .unwrap();
        });
    }

    #[test]
    fn rotated_mesh_keeps_the_full_input_edge_rule_across_tiles() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::splat(256.));
        let input = RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let _ = Context::default().run(input, |ctx| {
            let mut ui = Ui::new(
                ctx.clone(),
                Id::new("root"),
                UiBuilder::new().max_rect(screen),
            );
            let page = LayerBackdrop::new(Id::new("page")).background(Color32::WHITE);
            page.record(&mut ui, screen, |ui| {
                ui.painter()
                    .rect_filled(screen.with_min_x(92.), 0, Color32::BLUE);
            });
            let effects = BackdropEffects::new();
            let panel = Rect::from_min_size(pos2(24.1, 16.1), vec2(201., 16.));
            let quad = BackdropTransform::new(Vec2::splat(1.), 45.)
                .unwrap()
                .render(&ui, &page, panel, &effects, |_| None)
                .unwrap();
            let id = TextureId::User(7);
            let texture = |key: TextureId| (key == id).then_some(&quad.image);
            let source = LayerBackdrop::new(Id::new("quad"));
            source.record(&mut ui, screen, |ui| {
                ui.painter().add(quad.mesh(id));
            });
            let limit = ctx.input(|i| i.max_texture_side);
            // On the full screen, pixels (64,56)..(71,63) lie exactly on an
            // excluded edge. A panel starting at x=64 has its own input origin.
            for (rect, x, expected) in [
                (screen, 64, Color32::TRANSPARENT),
                (screen.with_min_x(64.), 0, Color32::WHITE),
            ] {
                source
                    .sample(&ui, rect, &effects, |sample| {
                        for pipeline in [
                            BackdropPipeline::default(),
                            BackdropPipeline {
                                content: sample.shapes,
                                content_blend: BlurBlendMode::Src,
                                ..Default::default()
                            },
                        ] {
                            let full = sample.render_region(&pipeline, texture)?;
                            for i in 0..8 {
                                assert_eq!(full.image[(x + i, 56 + i)], expected);
                            }
                            assert_eq!(full.image[(x, 57)], Color32::WHITE);
                            ctx.input_mut(|i| i.max_texture_side = 64);
                            let mut count = 0;
                            let result = sample.render_tiles(&pipeline, texture, |tile| {
                                let at = tile.rect.min - full.rect.min;
                                for y in 0..tile.image.height() {
                                    for x in 0..tile.image.width() {
                                        let p = (at.x as usize + x, at.y as usize + y);
                                        assert_eq!(tile.image[(x, y)], full.image[p], "at {p:?}");
                                    }
                                }
                                count += 1;
                            });
                            ctx.input_mut(|i| i.max_texture_side = limit);
                            result?;
                            assert_eq!(count, (full.image.width() / 64) * 4);
                        }
                        Some(())
                    })
                    .unwrap();
            }
        });
    }
}
