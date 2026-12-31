// SPDX-License-Identifier: GPL-3.0-only

//! Optional offscreen renderer for ordinary egui meshes and the font atlas.

use super::{BackdropSample, chain::Plan, effects::valid_image, valid_area, valid_transform};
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
    full: bool,
    screen_size: [usize; 2],
}

impl PendingBackdrop {
    /// Run the filter on any thread, then pad the result into a screen-sized
    /// image suitable for `Context::load_texture`.
    pub(crate) fn finish(mut self, filter: impl FnOnce(&mut ColorImage, Pos2)) -> ColorImage {
        filter(&mut self.region, self.bounds.min);
        if self.full {
            return self.region;
        }
        let mut image = ColorImage::filled(self.screen_size, Color32::TRANSPARENT);
        for (y, row) in self
            .region
            .pixels
            .chunks_exact(self.region.width())
            .enumerate()
        {
            let offset = (self.bounds.min.y as usize + y) * image.width()
                + self.bounds.min.x as usize;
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
        self.image_with_filter(texture, |image, origin| {
            let density = self.pixels_per_point;
            let to_pixels = TSTransform::new(-self.screen_rect.min.to_vec2() * density, density);
            let surface = (to_pixels * self.rect).translate(-origin.to_vec2());
            self.effects.apply_region(image, density, surface);
        })
    }

    // Glass reuses this capture and its padding, but combines its own optics
    // with the blur before upscaling. The origin is in physical screen pixels.
    pub(crate) fn image_with_filter<'a>(
        &self,
        mut texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
        filter: impl FnOnce(&mut ColorImage, Pos2),
    ) -> Option<ColorImage> {
        // A standalone screen image maps the exact screen_rect to UV 0..1.
        // Unlike a region drawn back into the viewport, it has its own origin.
        let density = self.pixels_per_point;
        let view = self.screen_rect;
        let screen = Rect::from_min_size(Pos2::ZERO, (view.size() * density).round());
        let pixels = TSTransform::new(-view.min.to_vec2() * density, density);
        let grid = PixelGrid::on_grid(self, 1., pixels, screen)?;
        let size = grid.screen.size();
        if size.max_elem() > grid.limit {
            return None;
        }
        let (bounds, offset) = self.filter_bounds(&grid, grid.surface, self.effects.plan())?;
        let mut region = self.capture_region(&grid, bounds, offset, &mut texture)?;
        filter(&mut region, bounds.min);
        if bounds == grid.screen {
            return Some(region);
        }
        let mut image =
            ColorImage::filled([size.x as usize, size.y as usize], Color32::TRANSPARENT);
        for (y, row) in region.pixels.chunks_exact(region.width()).enumerate() {
            let offset = (bounds.min.y as usize + y) * image.width() + bounds.min.x as usize;
            image.pixels[offset..offset + row.len()].copy_from_slice(row);
        }
        Some(image)
    }

    /// Capture the same padded region as [Self::image_with_filter] without
    /// running its filter. The caller finishes the capture later, possibly on
    /// another thread, so expensive optics never stall the UI frame.
    pub(crate) fn pending_image_with<'a>(
        &self,
        mut texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<PendingBackdrop> {
        let density = self.pixels_per_point;
        let view = self.screen_rect;
        let screen = Rect::from_min_size(Pos2::ZERO, (view.size() * density).round());
        let pixels = TSTransform::new(-view.min.to_vec2() * density, density);
        let grid = PixelGrid::on_grid(self, 1., pixels, screen)?;
        let size = grid.screen.size();
        if size.max_elem() > grid.limit {
            return None;
        }
        let (bounds, offset) = self.filter_bounds(&grid, grid.surface, self.effects.plan())?;
        let region = self.capture_region(&grid, bounds, offset, &mut texture)?;
        Some(PendingBackdrop {
            region,
            bounds,
            full: bounds == grid.screen,
            screen_size: [size.x as usize, size.y as usize],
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
        let reach = plan.padding(grid.effect_density);
        // Pointwise ramps (including zero-radius tints) have no spatial
        // dependencies. Never request an adjacent texture just for them.
        let padding = if reach != Vec2::ZERO {
            reach + Vec2::splat(1.)
        } else {
            Vec2::ZERO
        };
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
        if reach != Vec2::ZERO && bounds != full {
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
        plan.apply_tile(
            &mut region,
            grid.effect_density,
            grid.surface,
            bounds.min.to_vec2(),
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
        if bounds.size().max_elem() > grid.limit {
            return None;
        }
        let extent = bounds.size();
        let mut region =
            ColorImage::filled([extent.x as usize, extent.y as usize], Color32::TRANSPARENT);
        self.draw_into(&mut region, grid.raster(bounds, offset), texture)?;
        Some(region)
    }

    pub(super) fn draw_into<'a>(
        &self,
        region: &mut ColorImage,
        raster: Raster,
        texture: &mut impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<()> {
        let extent = vec2(region.width() as f32, region.height() as f32);
        let atlas = self.ctx.fonts(|f| f.texture_atlas());
        let bounds = Rect::from_min_size(raster.offset.to_pos2(), extent);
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
// input frame. The offset locates this buffer within that frame.
#[derive(Clone, Copy)]
pub(super) struct Raster {
    transform: TSTransform,
    offset: Vec2,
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
    pub fn new(sample: &BackdropSample<'_>, layer_scale: f32) -> Option<Self> {
        // egui rounds each viewport and scissor endpoint in target pixels.
        // Subtracting a fractional screen origin before rounding shifts the crop.
        let pixels = TSTransform::from_scaling(sample.pixels_per_point);
        Self::on_grid(sample, layer_scale, pixels, pixels * sample.screen_rect)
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
        let surface = to_pixels * sample.rect;
        let input = (to_pixels * sample.source_rect).intersect(screen);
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
            offset,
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
        triangle_at(target, clip, vertices, image, raster.offset, |_| true);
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
