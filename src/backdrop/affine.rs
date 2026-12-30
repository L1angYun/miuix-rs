// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from LayerBackdrop.kt and internal/InverseLayerScope.kt (Apache-2.0).

use super::{
    BackdropEffects, BackdropPipeline, BackdropSample, LayerBackdrop,
    effects::valid_image,
    software::{PixelGrid, triangle},
    valid_area, valid_transform,
};
use egui::{
    Color32, ColorImage, Mesh, Pos2, Rect, TextureId, Ui, Vec2,
    epaint::{Primitive, Vertex},
    pos2, vec2,
};

#[derive(Clone, Copy, Debug)]
struct Matrix {
    x: Vec2,
    y: Vec2,
}

impl Matrix {
    fn map(self, p: Vec2) -> Vec2 {
        self.x * p.x + self.y * p.y
    }

    fn inverse(self) -> Option<Self> {
        let det = self.x.x * self.y.y - self.y.x * self.x.y;
        if !det.is_finite() || det == 0. {
            return None;
        }
        let x = vec2(self.y.y, -self.x.y) / det;
        let y = vec2(-self.y.x, self.x.x) / det;
        (x.is_finite() && y.is_finite()).then_some(Self { x, y })
    }
}

fn corners(r: Rect) -> [Pos2; 4] {
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

// The ordinary software scissor rounds its two endpoints before testing
// integer pixel indices. At an exact half pixel this excludes a center on
// the lower bound and includes one on the upper bound.
fn in_clip(r: Rect, p: Pos2) -> bool {
    p.x > r.min.x && p.x <= r.max.x && p.y > r.min.y && p.y <= r.max.y
}

/// An extra planar consumer transform, after ordinary egui layer placement.
/// The origin is the *placed* top left. Resolve any pivot or translation into
/// that position once. Rotation is clockwise in screen coordinates.
#[derive(Clone, Copy, Debug)]
pub struct BackdropTransform {
    forward: Matrix,
    inverse: Matrix,
}

impl BackdropTransform {
    /// Rotate in degrees, then scale along the parent axes. Reflections are
    /// allowed. A collapsed panel or a non-finite transform has no drawable area.
    pub fn new(scale: Vec2, rotation_z: f32) -> Option<Self> {
        if !scale.is_finite() || !rotation_z.is_finite() {
            return None;
        }
        let (s, c) = f64::from(rotation_z).to_radians().sin_cos();
        let (s, c) = (s as f32, c as f32);
        // Compose Matrix[i, j] addresses column i, row j.
        let forward = Matrix {
            x: vec2(c * scale.x, s * scale.y),
            y: vec2(-s * scale.x, c * scale.y),
        };
        Some(Self {
            forward,
            inverse: forward.inverse()?,
        })
    }

    /// Project a local offset into consumer layer points.
    pub fn position(self, origin: Pos2, local: Vec2) -> Pos2 {
        origin + self.forward.map(local)
    }

    /// Inverse position for a host recording a reduced layer. Both positions
    /// are in the same consumer coordinate system. Do not round the origin.
    /// The software path records at full resolution before its box prefilter.
    pub fn recording_position(self, origin: Pos2, point: Pos2, downscale: f32) -> Option<Pos2> {
        if !downscale.is_finite() {
            return None;
        }
        let p = self
            .inverse
            .map((point - origin) / downscale.max(1.))
            .to_pos2();
        p.is_finite().then_some(p)
    }

    /// Rasterize the recorded meshes directly in panel coordinates, apply
    /// effects there and return the matching textured quadrilateral. The UI
    /// clip is applied when painting the quad, after the filter sees its halo.
    /// With no extra transform the quad uses the ordinary visible region's
    /// pixel-aligned endpoints, including the viewport and egui layer zoom.
    /// Unsupported visible callbacks, missing textures and oversized regions
    /// return `None`. The padded recording and output must each fit the device
    /// limit and 4096 pixels per side. Only the backdrop is drawn.
    ///
    /// ```
    /// # fn panel(ui: &egui::Ui, source: &miuix::LayerBackdrop, rect: egui::Rect)
    /// #     -> Option<egui::TextureHandle> {
    /// use miuix::{BackdropEffects, BackdropTransform};
    /// let transform = BackdropTransform::new(egui::vec2(1.2, 0.9), 15.)?;
    /// let effects = BackdropEffects::new().blur(egui::Vec2::splat(6.));
    /// let quad = transform.render(ui, source, rect, &effects, |_| None)?;
    /// let mut mesh = quad.mesh(egui::TextureId::default());
    /// let texture = ui.ctx().load_texture("panel", quad.image, egui::TextureOptions::LINEAR);
    /// mesh.texture_id = texture.id();
    /// ui.painter().add(mesh);
    /// Some(texture)
    /// # }
    /// ```
    pub fn render<'a>(
        self,
        ui: &Ui,
        source: &LayerBackdrop,
        rect: Rect,
        effects: &BackdropEffects,
        mut texture: impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<BackdropQuad> {
        if !valid_area(rect) {
            return None;
        }
        if self.forward.x == vec2(1., 0.) && self.forward.y == vec2(0., 1.) {
            // The ordinary rasterizer rounds both endpoints in physical
            // viewport pixels. Starting a local grid at rect.min would shift
            // the blur phase and can even change the number of texels.
            return source.sample_with_transform(ui, rect, effects, |sample, consumer| {
                let sample = BackdropSample {
                    to_consumer: consumer * sample.to_consumer,
                    source_rect: consumer * sample.source_rect,
                    rect: consumer * rect,
                    ..sample
                };
                let grid = PixelGrid::new(&sample, consumer.scaling)?;
                let visible = grid.surface.intersect(grid.screen);
                let size = visible.max.round() - visible.min.round();
                if size.max_elem() > super::MAX_OFFSCREEN_PX {
                    return None;
                }
                let region = sample.render_layers(
                    &BackdropPipeline::default(),
                    consumer,
                    effects.plan(),
                    texture,
                )?;
                Some(BackdropQuad {
                    points: corners(consumer.inverse() * region.rect),
                    image: region.image,
                })
            });
        }
        let points = corners(rect).map(|p| self.position(rect.min, p - rect.min));
        if !points.iter().all(|p| p.is_finite()) {
            return None;
        }
        // Check the transformed footprint, not the unrotated layout box.
        source.sample_with_transform(
            ui,
            Rect::from_points(&points),
            effects,
            |sample, consumer| {
                let density = sample.pixels_per_point * consumer.scaling;
                let size = (rect.size() * density).round();
                let limit =
                    (sample.ctx.input(|i| i.max_texture_side) as f32).min(super::MAX_OFFSCREEN_PX);
                if !density.is_finite()
                    || !size.is_finite()
                    || size.min_elem() < 1.
                    || size.max_elem() > limit
                {
                    return None;
                }
                // As in BackdropClip, tessellate at the viewport density. Account
                // for layer zoom once, including the fractional pixel phase.
                let sample = BackdropSample {
                    to_consumer: consumer * sample.to_consumer,
                    source_rect: consumer * sample.source_rect,
                    ..sample
                };
                if !valid_transform(sample.to_consumer) || !valid_area(sample.source_rect) {
                    return None;
                }
                let origin = consumer * rect.min;
                let scale = size / (rect.size() * consumer.scaling);
                if !origin.is_finite() || !scale.is_finite() || scale.min_elem() <= 0. {
                    return None;
                }
                let grid = Grid {
                    transform: self,
                    origin,
                    scale,
                };
                let input = sample.source_rect.intersect(sample.screen_rect);
                let visible = input.intersect(consumer * ui.clip_rect());
                let panel = Rect::from_min_size(Pos2::ZERO, size);
                // The outer check tested the two screen axes. Test the two
                // panel axes too, excluding empty corners of a rotated AABB.
                if !valid_area(visible) || !grid.project(visible).intersect(panel).is_positive() {
                    return None;
                }
                let reach = effects.padding(density);
                if !reach.is_finite() {
                    return None;
                }
                let padding = if reach == Vec2::ZERO {
                    reach
                } else {
                    reach.ceil() + Vec2::splat(1.)
                };
                // A transformed recording cannot clamp a rectangular halo to
                // the source AABB. Moving one corner would also change the
                // prefilter's origin.
                let bounds = panel.expand2(padding);
                let bounds = Rect::from_min_max(bounds.min.round(), bounds.max.round());
                if !valid_area(bounds)
                    || bounds.size().max_elem() > limit
                    || !bounds.intersect(panel).is_positive()
                {
                    return None;
                }
                let mut image = ColorImage::filled(
                    [bounds.width() as usize, bounds.height() as usize],
                    Color32::TRANSPARENT,
                );
                grid.draw(&sample, input, bounds, &mut image, &mut texture)?;
                effects.apply_region(&mut image, density, panel.translate(-bounds.min.to_vec2()));
                if bounds != panel {
                    let mut out = ColorImage::filled(
                        [size.x as usize, size.y as usize],
                        Color32::TRANSPARENT,
                    );
                    let visible = panel.intersect(bounds);
                    let width = visible.width() as usize;
                    let offset = visible.min - bounds.min;
                    for row in 0..visible.height() as usize {
                        let src = (row + offset.y as usize) * image.width() + offset.x as usize;
                        let dst =
                            (row + visible.min.y as usize) * out.width() + visible.min.x as usize;
                        out.pixels[dst..dst + width]
                            .copy_from_slice(&image.pixels[src..src + width]);
                    }
                    image = out;
                }
                // A tint or final blur can turn clear pixels outside the
                // recording into opaque colors. The source clip is distinct
                // from nested command clips, which can blur into each other.
                if !effects.passes().is_empty() || effects.noise_coefficient() > 0. {
                    grid.clip_output(input, &mut image);
                }
                Some(BackdropQuad { image, points })
            },
        )
    }
}

// Transform the existing tessellated geometry once. This avoids rasterizing
// an axis-aligned page and then resampling that bitmap for each consumer.
struct Grid {
    transform: BackdropTransform,
    origin: Pos2,
    scale: Vec2,
}

// Each screen coordinate is monotone along a scanline, even under reflection.
// A half-plane rejecting the first pixel but not the last rejects a prefix.
// Probe the original f32 centers instead of rounding an analytic intersection.
fn visible_span(
    input: Rect,
    width: usize,
    mut screen: impl FnMut(usize) -> Pos2,
) -> std::ops::Range<usize> {
    let a = screen(0);
    let b = screen(width - 1);
    if !a.is_finite() || !b.is_finite() {
        // Extreme finite transforms can still overflow intermediate products.
        let Some(start) = (0..width).find(|&x| in_clip(input, screen(x))) else {
            return 0..0;
        };
        let end = (start..width)
            .rfind(|&x| in_clip(input, screen(x)))
            .unwrap_or(start);
        return start..end + 1;
    }
    let code = |p: Pos2| {
        u8::from(p.x <= input.min.x)
            | (u8::from(p.x > input.max.x) << 1)
            | (u8::from(p.y <= input.min.y) << 2)
            | (u8::from(p.y > input.max.y) << 3)
    };
    let (left, right) = (code(a), code(b));
    if left & right != 0 {
        return 0..0;
    }
    // Gallop inward first so trimming a single pixel remains constant cost.
    // The opposite endpoint is known not to share any of these rejected sides.
    let mut trim = |sides: u8, reverse: bool| -> usize {
        if sides == 0 {
            return 0;
        }
        let mut outside = |i: usize| {
            let x = if reverse { width - 1 - i } else { i };
            code(screen(x)) & sides != 0
        };
        let (mut lo, mut hi) = (1, 1);
        while hi < width - 1 && outside(hi) {
            lo = hi + 1;
            hi = (hi * 2).min(width - 1);
        }
        while lo < hi {
            let mid = (lo + hi) / 2;
            if outside(mid) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    };
    let start = trim(left, false);
    let end = width - trim(right, true);
    start.min(end)..end
}

impl Grid {
    fn screen(&self, local: Vec2) -> Pos2 {
        self.transform.position(self.origin, local / self.scale)
    }

    // If a screen ULP exceeds a projected half-pixel, adding the origin
    // can put many distinct centers exactly on the same clip edge. Compare
    // relative to the origin on that axis only. Preserve ordinary f32 ties.
    fn clip_grid(&self) -> Self {
        let m = self.transform.forward;
        let step = (m.x / self.scale.x).abs().max((m.y / self.scale.y).abs());
        let axis = |origin: f32, pitch: f32| {
            if origin.abs().next_up() - origin.abs() > 0.5 * pitch {
                0.
            } else {
                origin
            }
        };
        Self {
            origin: pos2(axis(self.origin.x, step.x), axis(self.origin.y, step.y)),
            ..*self
        }
    }

    fn clip_output(&self, input: Rect, image: &mut ColorImage) {
        let grid = self.clip_grid();
        let shift = grid.origin - self.origin;
        let input = Rect::from_min_max(input.min + shift, input.max + shift);
        let width = image.width();
        let last = width as f32 - 0.5;
        let height = image.height() as f32 - 0.5;
        let inside = |x, y| in_clip(input, grid.screen(vec2(x, y)));
        // The projected source is convex. Interior rows need no per-pixel
        // test, and a fully covered panel needs no scan at all.
        let covered = |y| inside(0.5, y) && inside(last, y);
        if covered(0.5) && covered(height) {
            return;
        }
        for (y, row) in image.pixels.chunks_exact_mut(width).enumerate() {
            let y = y as f32 + 0.5;
            let span = visible_span(input, width, |x| grid.screen(vec2(x as f32 + 0.5, y)));
            row[..span.start].fill(Color32::TRANSPARENT);
            row[span.end..].fill(Color32::TRANSPARENT);
        }
    }

    fn local(&self, p: Pos2) -> Vec2 {
        self.transform.inverse.map(p - self.origin) * self.scale
    }

    fn project(&self, rect: Rect) -> Rect {
        Rect::from_points(&corners(rect).map(|p| self.local(p).to_pos2()))
    }

    fn draw<'a>(
        &self,
        sample: &BackdropSample<'_>,
        input: Rect,
        bounds: Rect,
        image: &mut ColorImage,
        texture: &mut impl FnMut(TextureId) -> Option<&'a ColorImage>,
    ) -> Option<()> {
        let target = Rect::from_min_size(Pos2::ZERO, bounds.size());
        let local = |p: Pos2| p.to_vec2() + bounds.min.to_vec2();
        let footprint = Rect::from_points(&corners(target).map(|p| self.screen(local(p))));
        let crop = footprint.intersect(input);
        if !valid_area(crop) {
            return None;
        }
        let grid = self.clip_grid();
        let shift = grid.origin - self.origin;
        let atlas = sample.ctx.fonts(|f| f.texture_atlas());
        for job in sample.primitives_in(Some(crop)) {
            let clip = job.clip_rect.intersect(crop);
            if !valid_area(clip) {
                continue;
            }
            let scissor = |r: Rect| {
                self.project(r)
                    .translate(-bounds.min.to_vec2())
                    .intersect(target)
            };
            let area = scissor(clip);
            if !area.is_positive() {
                continue;
            }
            let mut mesh = match job.primitive {
                Primitive::Callback(cb) => {
                    let hit = cb.rect.intersect(clip);
                    if hit.is_positive() && scissor(hit).is_positive() {
                        return None;
                    }
                    continue;
                }
                Primitive::Mesh(m) => m,
            };
            let hit = mesh.calc_bounds().intersect(clip);
            if !hit.is_positive() || !scissor(hit).is_positive() {
                continue;
            }
            if !mesh.is_valid() {
                return None;
            }
            for v in &mut mesh.vertices {
                v.pos = (self.local(v.pos) - bounds.min.to_vec2()).to_pos2();
            }
            // The transformed bounding box is a coarse scissor only.
            // Test every covered pixel in the original clip coordinate
            // system, preserving half-open edges even under reflection.
            let full = shift == Vec2::ZERO && clip.contains_rect(footprint);
            let clip = Rect::from_min_max(clip.min + shift, clip.max + shift);
            let area = area.expand(0.5).intersect(target);
            let mut draw = |texels: &ColorImage| {
                if !valid_image(texels) {
                    return None;
                }
                for indices in mesh.triangles() {
                    let vertices = indices.map(|i| mesh.vertices[i as usize]);
                    triangle(image, area, vertices, texels, |p| {
                        full || in_clip(clip, grid.screen(local(p)))
                    });
                }
                Some(())
            };
            if mesh.texture_id == TextureId::default() {
                draw(atlas.lock().image())?;
            } else {
                draw(texture(mesh.texture_id)?)?;
            }
        }
        Some(())
    }
}

/// A filtered image in local orientation, paired with its placement.
pub struct BackdropQuad {
    pub image: ColorImage,
    /// Top left, top right, bottom right, bottom left in consumer points.
    pub points: [Pos2; 4],
}

impl BackdropQuad {
    /// Draw with a texture containing [Self::image] and linear sampling.
    pub fn mesh(&self, texture: TextureId) -> Mesh {
        let mut mesh = Mesh::with_texture(texture);
        let uv = corners(Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)));
        mesh.vertices
            .extend(self.points.into_iter().zip(uv).map(|(pos, uv)| Vertex {
                pos,
                uv,
                color: Color32::WHITE,
            }));
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Id, LayerId, Order, RawInput, UiBuilder, ViewportId, emath::TSTransform};

    fn frame(density: f32, mut draw: impl FnMut(&mut Ui, Rect)) {
        let screen = Rect::from_min_size(pos2(10., 20.), Vec2::splat(64.));
        let mut input = RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(density);
        let _ = Context::default().run(input, |ctx| {
            let mut ui = Ui::new(
                ctx.clone(),
                Id::new("page"),
                UiBuilder::new().max_rect(screen),
            );
            draw(&mut ui, screen);
        });
    }

    #[test]
    fn reflected_quarter_turn_retains_pixel_centers_at_large_origins() {
        let transform = BackdropTransform::new(vec2(-1., 1.), 90.).unwrap();
        let color = Color32::from_rgba_premultiplied(12, 34, 56, 78);
        // At 2^27 an f32 step is 16 points. The clip edges are exact,
        // but adding the origin to a half-pixel center erases its fraction.
        let far = 134_217_728.;
        for origin in [pos2(far, 0.), pos2(0., -far), pos2(far, far)] {
            let grid = Grid {
                transform,
                origin,
                scale: Vec2::splat(1.),
            };
            let input = Rect::from_min_size(origin + vec2(16., 0.), Vec2::splat(16.));
            let mut image = ColorImage::filled([32, 32], color);
            grid.clip_output(input, &mut image);
            // The reflection and rotation exchange x and y.
            for y in 0..32 {
                for x in 0..32 {
                    let expected = if x < 16 && y >= 16 {
                        color
                    } else {
                        Color32::TRANSPARENT
                    };
                    assert_eq!(image[(x, y)], expected, "origin={origin:?}, x={x}, y={y}");
                }
            }
        }
    }

    #[test]
    fn output_spans_match_individual_pixel_centers_and_keep_rgba() {
        for width in [1, 2, 3, 17, 257] {
            let height = 31;
            let center = vec2(width as f32, height as f32) / 2.;
            for angle in [0., 30., 45., 90., 135., 209.25, 270., 359.875] {
                for axes in [vec2(1., 1.), vec2(-1.5, 0.75), vec2(0.5, -2.)] {
                    let transform = BackdropTransform::new(axes, angle).unwrap();
                    let scale = if axes.x == 1. { axes } else { vec2(1.75, 1.25) };
                    let grid = Grid {
                        origin: Pos2::ZERO - transform.forward.map(center / scale),
                        scale,
                        transform,
                    };
                    for input in [
                        Rect::from_min_max(pos2(-7., -3.), pos2(5., 11.)),
                        Rect::from_min_max(pos2(-0.5, -0.5), pos2(0.5, 0.5)),
                        Rect::from_min_max(pos2(8.125, -25.), pos2(14.25, -21.)),
                    ] {
                        let color = Color32::from_rgba_premultiplied(69, 31, 27, 93);
                        let mut image = ColorImage::filled([width, height], color);
                        grid.clip_output(input, &mut image);
                        for y in 0..height {
                            for x in 0..width {
                                let p = grid.screen(vec2(x as f32 + 0.5, y as f32 + 0.5));
                                let expected = if in_clip(input, p) {
                                    color
                                } else {
                                    Color32::TRANSPARENT
                                };
                                assert_eq!(
                                    image[(x, y)],
                                    expected,
                                    "x={x} y={y} width={width} angle={angle} scale={axes:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn wide_reflected_clip_bounds_the_number_of_screen_projections() {
        let grid = Grid {
            transform: BackdropTransform::new(vec2(-1., 1.), 0.).unwrap(),
            origin: pos2(4096., 0.),
            scale: Vec2::splat(1.),
        };
        for (left, right, expected, budget) in [
            (2032., 2064., 2032..2064, 48),
            (0., 4096., 0..4096, 2),
            (1., 4095., 1..4095, 4),
            (4097., 4100., 0..0, 2),
        ] {
            let input = Rect::from_min_max(pos2(left, 0.), pos2(right, 256.));
            let mut calls = 0;
            let actual = visible_span(input, 4096, |x| {
                calls += 1;
                grid.screen(vec2(x as f32 + 0.5, 100.5))
            });
            assert_eq!(actual, expected);
            assert!(calls <= budget, "projected {calls} centers for {input:?}");
        }
        let input = Rect::from_min_max(Pos2::ZERO, pos2(4., 1.));
        assert_eq!(
            visible_span(input, 5, |x| match x {
                0 => pos2(f32::NAN, 0.5),
                4 => pos2(f32::INFINITY, 0.5),
                _ => pos2(x as f32, 0.5),
            }),
            1..4
        );
    }

    #[test]
    fn inverse_preserves_compose_column_order_and_fractional_origin() {
        let a = BackdropTransform::new(vec2(2., 3.), 90.).unwrap();
        let origin = pos2(10.125, 20.625);
        let screen = pos2(6.125, 29.625);
        assert_eq!(a.position(origin, vec2(3., 2.)), screen);
        assert_eq!(
            a.recording_position(origin, screen, 2.),
            Some(pos2(1.5, 1.))
        );
        assert_eq!(
            a.recording_position(origin, screen, 0.5),
            Some(pos2(3., 2.))
        );
        assert!(a.recording_position(origin, screen, f32::NAN).is_none());
        for angle in [-730., -31., 0., 43., 180., 270.] {
            let t = BackdropTransform::new(vec2(-1.75, 0.625), angle).unwrap();
            for point in [vec2(-17.5, 2.5), vec2(0.125, -0.375), vec2(25.375, 61.125)] {
                let p = t.position(origin, point);
                let q = t.recording_position(origin, p, 1.75).unwrap();
                assert!((q.to_vec2() - point / 1.75).length() < 0.00002);
            }
        }
        assert!(BackdropTransform::new(vec2(0., 1.), 0.).is_none());
        assert!(BackdropTransform::new(vec2(1., 0.), 45.).is_none());
        assert!(BackdropTransform::new(Vec2::splat(1.), f32::INFINITY).is_none());
        assert!(BackdropTransform::new(vec2(f32::NAN, 1.), 30.).is_none());
    }

    #[test]
    fn rotated_footprint_reaches_source_outside_layout_and_maps_back_to_quad() {
        frame(1., |ui, _| {
            let source = LayerBackdrop::new(Id::new("vertical"));
            let t = BackdropTransform::new(vec2(1., 2.), 90.).unwrap();
            let rect = Rect::from_min_size(pos2(34., 40.), vec2(6., 4.));
            let src = Rect::from_min_size(pos2(30., 40.), vec2(4., 12.));
            let effects = BackdropEffects::new();
            source.record(ui, src, |ui| {
                assert!(t.render(ui, &source, rect, &effects, |_| None).is_none());
                let mut mesh = Mesh::default();
                mesh.add_colored_rect(Rect::from_min_max(src.min, pos2(34., 46.)), Color32::RED);
                mesh.add_colored_rect(Rect::from_min_max(pos2(30., 46.), src.max), Color32::GREEN);
                ui.painter().add(mesh);
            });
            assert!(source.sample(ui, rect, &effects, |_| Some(())).is_none());
            let quad = t.render(ui, &source, rect, &effects, |_| None).unwrap();
            assert_eq!(quad.image.size, [6, 4]);
            for y in 0..4 {
                for x in 0..6 {
                    assert_eq!(
                        quad.image[(x, y)],
                        if x < 3 { Color32::RED } else { Color32::GREEN }
                    );
                }
            }
            assert_eq!(
                quad.points,
                [
                    pos2(34., 40.),
                    pos2(34., 52.),
                    pos2(30., 52.),
                    pos2(30., 40.)
                ]
            );
            let mesh = quad.mesh(TextureId::User(7));
            assert!(mesh.is_valid());
            assert_eq!(mesh.texture_id, TextureId::User(7));
            assert_eq!(mesh.vertices[2].uv, pos2(1., 1.));
            assert_eq!(mesh.vertices[3].pos, src.min);
        });
    }

    #[test]
    fn nested_clip_is_not_the_rotated_bounding_box_even_when_reflected() {
        frame(1.75, |ui, screen| {
            let source = LayerBackdrop::new(Id::new("clip"));
            let clip = Rect::from_min_max(pos2(31.625, 44.), pos2(39.25, 59.75));
            let id = TextureId::User(55);
            source.record(ui, screen, |ui| {
                ui.painter().with_clip_rect(clip).image(
                    id,
                    screen,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            });
            let layer = LayerId::new(Order::Foreground, Id::new("consumer"));
            let consumer = ui.new_child(UiBuilder::new().layer_id(layer));
            let zoom = TSTransform::new(vec2(-12., -14.), 1.5);
            ui.ctx().set_transform_layer(layer, zoom);
            let rect = Rect::from_min_size(pos2(30.25, 40.5), vec2(16., 8.));
            let t = BackdropTransform::new(vec2(-1., 1.), 45.).unwrap();
            let effects = BackdropEffects::new();
            assert!(
                t.render(&consumer, &source, rect, &effects, |_| None)
                    .is_none()
            );
            let blue = ColorImage::filled([1, 1], Color32::BLUE);
            let quad = t
                .render(&consumer, &source, rect, &effects, |key| {
                    assert_eq!(key, id);
                    Some(&blue)
                })
                .unwrap();
            assert_eq!(quad.image.size, [42, 21]);
            let mut hits = 0;
            for y in 0..21 {
                for x in 0..42 {
                    let dx = x as f32 + 0.5;
                    let dy = y as f32 + 0.5;
                    let q = zoom * rect.min
                        + vec2(dy - dx, dx + dy) * (std::f32::consts::FRAC_1_SQRT_2 / 1.75);
                    let expected = if clip.contains(q) {
                        hits += 1;
                        Color32::BLUE
                    } else {
                        Color32::TRANSPARENT
                    };
                    assert_eq!(quad.image[(x, y)], expected, "pixel ({x}, {y}) at {q:?}");
                }
            }
            assert!(hits > 0 && hits < 42 * 21);
        });
    }

    #[test]
    fn empty_corner_and_oversize_skip_texture_access_and_callbacks_fail_closed() {
        frame(1., |ui, screen| {
            let source = LayerBackdrop::new(Id::new("skip"));
            let t = BackdropTransform::new(Vec2::splat(1.), 45.).unwrap();
            let effects = BackdropEffects::new();
            let panel = Rect::from_min_size(pos2(41., 35.), Vec2::splat(12.));
            let corner = Rect::from_min_size(pos2(33., 35.25), Vec2::splat(1.));
            source.record(ui, corner, |ui| {
                ui.painter()
                    .image(TextureId::User(3), corner, corner, Color32::WHITE);
            });
            assert!(
                t.render(ui, &source, panel, &effects, |_| panic!("outside diamond"))
                    .is_none()
            );
            let callback = egui::Shape::Callback(egui::PaintCallback {
                rect: screen,
                callback: std::sync::Arc::new(()),
            });
            source.record_with_underlay(ui, screen, [callback], |_| {});
            assert!(t.render(ui, &source, panel, &effects, |_| None).is_none());
            let huge = Rect::from_min_size(panel.min, Vec2::splat(1_000_000.));
            assert!(t.render(ui, &source, huge, &effects, |_| None).is_none());
        });
    }

    #[test]
    fn exact_half_pixel_clip_matches_the_single_software_region() {
        frame(1., |ui, screen| {
            let source = LayerBackdrop::new(Id::new("half-pixel"));
            let panel = Rect::from_min_size(pos2(26., 36.), Vec2::splat(12.));
            let clip = Rect::from_min_max(pos2(26.5, 36.5), pos2(33.5, 42.5));
            source.record(ui, screen, |ui| {
                let mut page = Mesh::default();
                page.add_colored_rect(screen, Color32::WHITE);
                ui.painter().with_clip_rect(clip).add(page);
            });
            let effects = BackdropEffects::new();
            let expected = source
                .sample(ui, panel, &effects, |s| {
                    s.render_region(&Default::default(), |_| None)
                })
                .unwrap();
            let actual = BackdropTransform::new(Vec2::splat(1.), 0.)
                .unwrap()
                .render(ui, &source, panel, &effects, |_| None)
                .unwrap();
            assert_eq!(expected.image[(0, 1)], Color32::TRANSPARENT);
            assert_eq!(expected.image[(7, 6)], Color32::WHITE);
            assert_eq!(actual.image.pixels, expected.image.pixels);
        });
    }

    #[test]
    fn oblique_source_limits_post_filter_alpha_and_keeps_the_light_dark_phase() {
        frame(1., |ui, screen| {
            let source = LayerBackdrop::new(Id::new("oblique"));
            let input = Rect::from_min_max(pos2(40., 38.), pos2(52., 44.));
            let panel = Rect::from_min_size(pos2(46.125, 36.625), Vec2::splat(12.));
            source.record(ui, input, |ui| {
                let mut page = Mesh::default();
                page.add_colored_rect(screen.with_max_x(46.), Color32::WHITE);
                page.add_colored_rect(screen.with_min_x(46.), Color32::BLACK);
                ui.painter().add(page);
            });
            // The projected center is (46.125 ± sqrt(2)*(x-y),
            // 36.625 + (x+y+1)/(2*sqrt(2))). Exactly 76 of 144 centers are
            // inside the recording. Both reflections keep the same support.
            let inside = |x: i32, y: i32| (x - y).abs() <= 4 && (3..=19).contains(&(x + y));
            for sign in [-1, 1] {
                let transform = BackdropTransform::new(vec2(sign as f32 * 2., 0.5), 45.).unwrap();
                for blur in [false, true] {
                    let mut effects = BackdropEffects::new().tint(Color32::from_black_alpha(64));
                    if blur {
                        effects = effects.blur(Vec2::splat(2.));
                    }
                    let pad = if blur { 10 } else { 0 };
                    let mut reference = ColorImage::filled([12 + 2 * pad; 2], Color32::TRANSPARENT);
                    let mut hits = 0;
                    for y in 0..12 {
                        for x in 0..12 {
                            if inside(x, y) {
                                hits += 1;
                                reference[(x as usize + pad, y as usize + pad)] =
                                    if (x - y) * sign < 0 {
                                        Color32::WHITE
                                    } else {
                                        Color32::BLACK
                                    };
                            }
                        }
                    }
                    assert_eq!(hits, 76);
                    // Apply the ordinary single-image filter to the hand
                    // constructed input, without the affine rasterizer.
                    effects.apply(&mut reference, 1.);
                    let actual = transform
                        .render(ui, &source, panel, &effects, |_| None)
                        .unwrap();
                    assert_eq!(actual.image.size, [12, 12]);
                    for y in 0..12 {
                        for x in 0..12 {
                            let expected = if inside(x as i32, y as i32) {
                                reference[(x + pad, y + pad)]
                            } else {
                                Color32::TRANSPARENT
                            };
                            assert_eq!(
                                actual.image[(x, y)],
                                expected,
                                "sign={sign} blur={blur} at ({x},{y})"
                            );
                        }
                    }
                }
            }
        });
    }

    #[test]
    fn tiled_replay_of_a_transformed_quad_matches_the_single_scissored_image() {
        frame(2., |ui, screen| {
            let page = LayerBackdrop::new(Id::new("page"));
            let input = Rect::from_min_max(pos2(24., 32.), pos2(64., 50.));
            page.record(ui, input, |ui| {
                let mut mesh = Mesh::default();
                mesh.add_colored_rect(screen.with_max_x(48.), Color32::WHITE);
                mesh.add_colored_rect(screen.with_min_x(48.), Color32::BLACK);
                ui.painter().add(mesh);
            });
            let transform = BackdropTransform::new(vec2(1.5, 0.75), 90.).unwrap();
            let panel = Rect::from_min_size(pos2(68., 30.), Vec2::splat(32.));
            let quad = transform
                .render(
                    ui,
                    &page,
                    panel,
                    &BackdropEffects::new().tint(Color32::from_black_alpha(64)),
                    |_| None,
                )
                .unwrap();
            assert_eq!(quad.image.size, [64, 64]);
            let id = TextureId::User(42);
            let source = LayerBackdrop::new(Id::new("placed"));
            source.record(ui, screen, |ui| {
                ui.painter().add(quad.mesh(id));
            });
            // At 2x, a 64-pixel boundary from x=16 falls on the source
            // transition at x=48. Scissoring must not rescale the UVs.
            let pipeline = crate::BackdropPipeline {
                clip_rect: Rect::from_min_max(pos2(16., 32.), pos2(70., 52.)),
                ..Default::default()
            };
            let saved = ui.ctx().input(|i| i.max_texture_side);
            source
                .sample(ui, screen, &BackdropEffects::new(), |s| {
                    let full = s.render_region(&pipeline, |_| Some(&quad.image))?;
                    assert_eq!(full.image.size, [108, 40]);
                    assert_eq!(full.image[(2, 20)], Color32::TRANSPARENT);
                    assert!(full.image[(58, 20)].r() > 170);
                    assert_eq!(full.image[(70, 20)], Color32::BLACK);
                    let mut seen = 0usize;
                    let mut resolutions = 0;
                    ui.ctx().input_mut(|i| i.max_texture_side = 64);
                    let result = s.render_tiles(
                        &pipeline,
                        |key| {
                            assert_eq!(key, id);
                            resolutions += 1;
                            Some(&quad.image)
                        },
                        |tile| {
                            let offset = ((tile.rect.min - full.rect.min) * 2.).round();
                            assert_eq!(offset, vec2(seen as f32, 0.));
                            assert_eq!(tile.image.size, [(108 - seen).min(64), 40]);
                            for y in 0..40 {
                                for x in 0..tile.image.width() {
                                    assert_eq!(tile.image[(x, y)], full.image[(seen + x, y)]);
                                }
                            }
                            seen += tile.image.width();
                        },
                    );
                    ui.ctx().input_mut(|i| i.max_texture_side = saved);
                    result?;
                    assert_eq!((seen, resolutions), (108, 1));
                    Some(())
                })
                .unwrap();
        });
    }

    #[test]
    fn identity_uses_the_visible_region_endpoints_for_size_and_placement() {
        frame(1.75, |ui, screen| {
            let source = LayerBackdrop::new(Id::new("physical-endpoints"));
            source.record(ui, screen, |ui| {
                let mut page = Mesh::default();
                page.add_colored_rect(screen, Color32::BLACK);
                page.add_colored_rect(screen.with_max_x(39.), Color32::WHITE);
                ui.painter().add(page);
            });
            let panel = Rect::from_min_max(pos2(26., 36.), pos2(41.25, 51.75));
            let identity = BackdropTransform::new(Vec2::splat(1.), 0.).unwrap();
            let effects = BackdropEffects::new().blur(vec2(2., 1.));
            let ordinary = source
                .sample(ui, panel, &effects, |sample| {
                    sample.render_region(&BackdropPipeline::default(), |_| None)
                })
                .unwrap();
            // Horizontal endpoints 45.5 and 72.1875 round to 46 and 72.
            // Rounding the width instead would incorrectly give 27.
            assert_eq!(ordinary.image.size, [26, 28]);
            let quad = identity
                .render(ui, &source, panel, &effects, |_| None)
                .unwrap();
            assert_eq!(quad.points, corners(ordinary.rect));
            assert_eq!(quad.image, ordinary.image);

            // A pointwise effect has the same reference on the parent layer.
            // Only placement maps back to child points after rasterization.
            let layer = LayerId::new(Order::Foreground, Id::new("zoomed-panel"));
            let child = ui.new_child(UiBuilder::new().layer_id(layer));
            let zoom = TSTransform::new(vec2(-4., -6.), 1.5);
            ui.ctx().set_transform_layer(layer, zoom);
            let effects = BackdropEffects::new().tint(Color32::from_black_alpha(32));
            let ordinary = source
                .sample(ui, zoom * panel, &effects, |sample| {
                    sample.render_region(&BackdropPipeline::default(), |_| None)
                })
                .unwrap();
            let quad = identity
                .render(&child, &source, panel, &effects, |_| None)
                .unwrap();
            assert_eq!(quad.points, corners(zoom.inverse() * ordinary.rect));
            assert_eq!(quad.image, ordinary.image);
        });
    }

    #[test]
    fn aligned_identity_matches_existing_filtered_capture_including_halo() {
        for density in [1., 1.75] {
            frame(density, |ui, screen| {
                let source = LayerBackdrop::new(Id::new("halo"));
                let t = BackdropTransform::new(Vec2::splat(1.), 0.).unwrap();
                let panel = Rect::from_min_size(pos2(26., 36.), Vec2::splat(16.));
                let effects = BackdropEffects::new().blur(Vec2::splat(2.));
                source.record(ui, screen, |ui| {
                    let mut page = Mesh::default();
                    page.add_colored_rect(screen, Color32::BLACK);
                    page.add_colored_rect(
                        Rect::from_min_max(screen.min, pos2(26., screen.max.y)),
                        Color32::WHITE,
                    );
                    ui.painter().add(page);
                });
                let expected = source
                    .sample(ui, panel, &effects, |s| {
                        s.render_region(&Default::default(), |_| None)
                    })
                    .unwrap();
                let actual = t.render(ui, &source, panel, &effects, |_| None).unwrap();
                assert!(actual.image[(0, 3)].r() > 0);
                assert_eq!(actual.image.pixels, expected.image.pixels);
            });
        }
    }
}
