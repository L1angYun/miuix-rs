// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Keep the contour, texture coordinates, rim and shadow mesh while the
//! bar stays in place. The host still supplies this frame's backdrop pixels.

use crate::geometry::squircle_points_with_extension;
use egui::{Color32, Mesh, Painter, Rect, Shape, TextureId, Vec2, cache::ComputerMut, vec2};
use std::{hash::Hash, sync::Arc};

#[derive(Clone, Copy)]
struct Key {
    bar: Rect,
    screen: Rect,
    texture: TextureId,
    radius: f32,
    extension: f32,
    dark: bool,
    stroke: f32,
    density: f32,
    feather: f32,
}

impl Hash for Key {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.texture.hash(state);
        self.dark.hash(state);
        [
            self.bar.min.x,
            self.bar.min.y,
            self.bar.max.x,
            self.bar.max.y,
            self.screen.min.x,
            self.screen.min.y,
            self.screen.max.x,
            self.screen.max.y,
            self.radius,
            self.extension,
            self.stroke,
            self.density,
            self.feather,
        ]
        .map(f32::to_bits)
        .hash(state);
    }
}

#[derive(Default)]
struct Surfaces;

#[derive(Clone)]
struct Geometry {
    fill: Arc<Mesh>,
    edges: Arc<Mesh>,
}

impl ComputerMut<Key, Option<Geometry>> for Surfaces {
    fn compute(&mut self, key: Key) -> Option<Geometry> {
        let Key {
            bar,
            screen,
            texture,
            radius,
            extension,
            dark,
            stroke,
            density,
            feather,
        } = key;
        let contour = squircle_points_with_extension(bar, radius, extension);
        if contour.len() < 3 {
            return None;
        }
        let mut path = egui::epaint::tessellator::Path::default();
        path.add_line_loop(&contour);
        let mut mesh = Mesh::with_texture(texture);
        // Derive UVs from the final positions of both antialiasing rings.
        path.fill_with_uv(
            feather,
            Color32::WHITE,
            texture,
            |pos| ((pos - screen.min) / screen.size()).to_pos2(),
            &mut mesh,
        );
        Some(Geometry {
            fill: Arc::new(mesh),
            edges: Arc::new(glass_edges(
                density,
                bar,
                &contour,
                radius,
                extension > 1.0,
                dark,
                stroke,
            )),
        })
    }
}

pub(super) fn paint(
    painter: &Painter,
    bar: Rect,
    texture: TextureId,
    radius: f32,
    extension: f32,
    dark: bool,
    stroke: f32,
) {
    let screen = painter.ctx().screen_rect();
    if !screen.is_positive() || !painter.clip_rect().intersects(bar) {
        return;
    }
    let density = painter.pixels_per_point();
    let feather = painter.ctx().tessellation_options(|options| {
        if options.feathering {
            options.feathering_size_in_pixels
        } else {
            0.
        }
    }) / density;
    let key = Key {
        bar,
        screen,
        texture,
        radius,
        extension,
        dark,
        stroke,
        density,
        feather,
    };
    if let Some(surface) = crate::presented::get::<_, Surfaces, _>(painter.ctx(), key) {
        painter.add(Shape::Mesh(surface.fill));
        painter.add(Shape::Mesh(surface.edges));
    }
}

// GlassShadows.Float and GlassEdgeStrokes.Middle. Sample their distance
// profiles along the contour normals, outside the captured backdrop.
fn glass_edges(
    density: f32,
    bar: Rect,
    contour: &[egui::Pos2],
    radius: f32,
    smoothing: bool,
    dark: bool,
    stroke: f32,
) -> Mesh {
    let reach = (24. / 3. * density).max(1.);
    // EdgeStrokeDrawing.kt biases both measures by half a physical pixel.
    let bevel = 1.5 * stroke * density + 0.5;
    let width = (stroke * density + 0.5).max(0.75);
    let rim = crate::EdgeStroke::middle(dark);
    let (primary, secondary) = (rim.primary.intensity, rim.secondary.intensity);
    let light1 = vec2(-0.3, -0.2).normalized();
    let light2 = vec2(0.2, 0.1).normalized();
    let lighting = |axis: Vec2| {
        primary * (-axis.y * axis.dot(light1)).max(0.).powi(2)
            + secondary * (axis.y * axis.dot(light2)).max(0.).powi(2)
    };
    // EdgeStrokeDrawing.kt passes the measured surface size in pixels.
    // Only rimNormal folds around the floored centre. Keep the silhouette,
    // stroke band and shadow on their original contour.
    let half = bar.size() * (0.5 * density);
    let tolerance = (bar.min.to_vec2().abs().max(bar.max.to_vec2().abs())
        * (2.0 * density * f32::EPSILON))
        .min(Vec2::splat(0.001));
    let fold = (half + tolerance).floor();
    let outer = (radius * density).min(half.min_elem()).max(bevel);
    let corner = half - Vec2::splat(outer);
    let smooth = |x: f32| {
        let t = x.clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    // Sample at pixel centres as well as boundaries. The fold can extend
    // the light past the nominal bevel on the positive side of either axis.
    const MAX_STEPS: usize = 32;
    let extent = if stroke > 0.0 {
        (bevel + (half - fold).length()).min(half.min_elem())
    } else {
        0.5
    };
    let steps = (extent * 2.).ceil().clamp(1., MAX_STEPS as f32) as usize;
    let step = (extent / steps as f32).max(0.5);
    let distances = [reach, reach * 0.75, reach * 0.5, 0.5, 0.25, 0.];
    let mut samples = [(0., 0, 0., 0., 0.); 6 + MAX_STEPS];
    let profile = &mut samples[..distances.len() + steps];
    let inside = (1..=steps).map(|i| -(i as f32 * step).min(extent));
    for (sample, d) in profile.iter_mut().zip(distances.into_iter().chain(inside)) {
        let coverage = (0.5 - d).clamp(0., 1.);
        let shadow = 0.05 * (1. - d / reach).min(1.).powi(2) * (1. - coverage);
        let depth = smooth(1. + d / bevel);
        // EdgeStrokeDrawing reads the stored eight-bit alpha. The shader
        // applies SDF coverage, then the parent clips the lit layer again.
        let flat = f32::from(rim.color.a()) * smooth(d + width).powi(2);
        let masked = coverage * coverage;
        *sample = (
            d,
            (255. * shadow).round() as u8,
            masked * flat,
            255. * masked,
            (bevel * bevel - depth * depth).max(0.),
        );
    }
    let stride = profile.len() as u32;
    let n = contour.len();
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(n * profile.len());
    mesh.reserve_triangles(n * (profile.len() - 1) * 2);
    for (i, &point) in contour.iter().enumerate() {
        let before = (point - contour[(i + n - 1) % n]).normalized();
        let after = (contour[(i + 1) % n] - point).normalized();
        let normal = (before + after).normalized().rot90();
        let local = (point - bar.min) * density - fold;
        // At a tangent, the long straight segment has a constant SDF
        // gradient. Do not interpolate the next chord's slope across it.
        let gradient = if (before.y == 0. || after.y == 0.) && radius > 0. {
            vec2(0., normal.y.signum())
        } else if (before.x == 0. || after.x == 0.) && radius > 0. {
            vec2(normal.x.signum(), 0.)
        } else {
            normal
        };
        let aligned = lighting(gradient);
        for (j, &(d, shadow, flat, coverage, z2)) in profile.iter().enumerate() {
            // egui's premultiplied blending adds RGB and attenuates the
            // destination by alpha. This combines the additive rim and shade.
            let white = if stroke > 0.0 && coverage > 0.0 {
                // EdgeStrokeShader.kt: the reference travels outer - bevel
                // along the folded radius. Both lights have zero z, so the
                // squared gate needs only the normal's projected length.
                let offset = local + normal * d;
                let radial = (offset.abs() - corner).max(Vec2::ZERO);
                let length = radial.length();
                let xy2 = (length - (outer - bevel)).max(0.).powi(2);
                let projection = xy2 / (xy2 + z2).max(1e-12);
                let light = if smoothing || length <= 0.0001 {
                    aligned
                } else {
                    lighting(
                        vec2(radial.x.copysign(offset.x), radial.y.copysign(offset.y)) / length,
                    )
                };
                (flat + coverage * light * projection.powi(2)).round() as u8
            } else {
                0
            };
            let color = Color32::from_rgba_premultiplied(white, white, white, shadow);
            mesh.colored_vertex(point + normal * (d / density), color);
            if j > 0 {
                let a = i as u32 * stride + j as u32;
                let b = ((i + 1) % n) as u32 * stride + j as u32;
                mesh.add_triangle(a - 1, b - 1, b);
                mesh.add_triangle(a - 1, b, a);
            }
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, LayerId, RawInput, pos2};

    #[test]
    fn backdrop_geometry_tracks_texture_viewport_theme_and_opacity() {
        let ctx = Context::default();
        let draw = |id, width, dark, opacity| {
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 120.))),
                    ..Default::default()
                },
                |ctx| {
                    let mut painter = ctx.layer_painter(LayerId::background());
                    painter.multiply_opacity(opacity);
                    let bar = Rect::from_min_size(pos2(16., 48.), vec2(280., 52.));
                    paint(&painter, bar, TextureId::User(id), 26., 1., dark, 0.8);
                },
            );
            out.shapes
                .into_iter()
                .filter_map(|c| match c.shape {
                    Shape::Mesh(m) => Some(m),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let first = draw(5, 360., false, 1.);
        let next = draw(5, 360., false, 1.);
        assert_eq!(first.len(), 2);
        for (a, b) in first.iter().zip(&next) {
            assert!(Arc::ptr_eq(a, b));
        }
        let faded = draw(5, 360., false, 0.5);
        assert_ne!(faded[0].vertices, first[0].vertices);
        let restored = draw(5, 360., false, 1.);
        assert!(Arc::ptr_eq(&restored[0], &first[0]));
        let resized = draw(5, 720., false, 1.);
        assert_ne!(resized[0].vertices, first[0].vertices);
        let dark = draw(5, 720., true, 1.);
        assert_ne!(dark[1].vertices, resized[1].vertices);
        let replaced = draw(6, 720., true, 1.);
        assert_eq!(replaced[0].texture_id, TextureId::User(6));
        let reference = Arc::downgrade(&replaced[1]);
        drop(replaced);
        let _ = ctx.run(Default::default(), |_| {});
        assert!(reference.upgrade().is_none());
    }
}
