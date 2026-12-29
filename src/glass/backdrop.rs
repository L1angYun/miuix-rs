// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from EdgeStrokeDrawing.kt and EdgeStrokeShader.kt (Apache-2.0).

//! Keep the contour, texture coordinates, rim and shadow mesh while the
//! bar stays in place. The host still supplies this frame's backdrop pixels.

use crate::{EdgeStroke, geometry::squircle_points_with_extension};
use egui::{
    Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureId, Vec2, cache::ComputerMut, vec2,
};
use std::{
    hash::Hash,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy)]
struct Key {
    bar: Rect,
    screen: Rect,
    texture: Option<TextureId>,
    radius: f32,
    extension: f32,
    stroke: Option<EdgeStroke>,
    edge_alpha: f32,
    density: f32,
    feather: f32,
}

impl Hash for Key {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.texture.hash(state);
        self.stroke.is_some().hash(state);
        if let Some(s) = self.stroke {
            std::mem::discriminant(&s.peak).hash(state);
            s.color.hash(state);
            [s.width, s.bevel].map(f32::to_bits).hash(state);
            for light in [s.primary, s.secondary] {
                light.color.hash(state);
                [light.x, light.y, light.z, light.intensity]
                    .map(f32::to_bits)
                    .hash(state);
            }
        }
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
            self.edge_alpha,
            self.density,
            self.feather,
        ]
        .map(f32::to_bits)
        .hash(state);
    }
}

#[derive(Default)]
struct Surfaces;

struct Geometry {
    fill: Fill,
    edges: Arc<Mesh>,
}

enum Fill {
    Backdrop(Arc<Mesh>),
    Solid(Arc<[Pos2]>),
}

type Slot = Arc<OnceLock<Option<Geometry>>>;

impl ComputerMut<Key, Slot> for Surfaces {
    fn compute(&mut self, _: Key) -> Slot {
        Slot::default()
    }
}

impl Geometry {
    fn build(key: Key) -> Option<Self> {
        let Key {
            bar,
            screen,
            texture,
            radius,
            extension,
            feather,
            ..
        } = key;
        let contour = squircle_points_with_extension(bar, radius, extension);
        if contour.len() < 3 {
            return None;
        }
        let edges = Arc::new(glass_edges(key, &contour));
        let fill = if let Some(texture) = texture {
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
            Fill::Backdrop(Arc::new(mesh))
        } else {
            Fill::Solid(contour.into())
        };
        Some(Geometry { fill, edges })
    }
}

pub(super) fn paint(
    painter: &Painter,
    bar: Rect,
    texture: Option<TextureId>,
    color: Color32,
    radius: f32,
    extension: f32,
    stroke: Option<EdgeStroke>,
) {
    if !painter.clip_rect().intersects(bar) || painter.opacity() == 0. {
        return;
    }
    let density = painter.pixels_per_point();
    let (screen, feather) = if texture.is_some() {
        let screen = painter.ctx().screen_rect();
        if !screen.is_positive() {
            return;
        }
        let feather = painter.ctx().tessellation_options(|options| {
            if options.feathering {
                options.feathering_size_in_pixels
            } else {
                0.
            }
        }) / density;
        (screen, feather)
    } else {
        (bar, 0.)
    };
    // Normal presets can fade after the mesh is built. An overbright
    // custom light needs opacity before its additive RGB saturates.
    let overbright = painter.opacity() < 1.
        && stroke.is_some_and(|s| {
            (0..3).any(|i| {
                let peak = f32::from(s.color[i])
                    + f32::from(s.primary.color[i]) * s.primary.intensity.max(0.)
                    + f32::from(s.secondary.color[i]) * s.secondary.intensity.max(0.);
                peak.round() > 255.
            })
        });
    let key = Key {
        bar,
        screen,
        texture,
        radius,
        extension,
        stroke,
        edge_alpha: if overbright { painter.opacity() } else { 1. },
        density,
        feather,
    };
    // Construct the rings outside the shared egui memory lock.
    let slot = crate::presented::get::<Slot, Surfaces, _>(painter.ctx(), key);
    if let Some(surface) = slot.get_or_init(|| Geometry::build(key)) {
        painter.add(match &surface.fill {
            Fill::Backdrop(mesh) => Shape::Mesh(mesh.clone()),
            Fill::Solid(points) => Shape::convex_polygon(points.to_vec(), color, Stroke::NONE),
        });
        if overbright {
            let mut edges = painter.clone();
            edges.set_opacity(1.);
            edges.add(Shape::Mesh(surface.edges.clone()));
        } else if !surface.edges.vertices.is_empty() {
            painter.add(Shape::Mesh(surface.edges.clone()));
        }
    }
}

// GlassShadows.Float and the configured bloom stroke. Sample their distance
// profiles along the contour normals, outside the captured backdrop.
fn glass_edges(key: Key, contour: &[Pos2]) -> Mesh {
    let Key {
        density,
        bar,
        radius,
        stroke,
        ..
    } = key;
    let draw_shadow = key.texture.is_some();
    if !draw_shadow && stroke.is_none() {
        return Mesh::default();
    }
    let smoothing = key.extension > 1.;
    let reach = (24. / 3. * density).max(1.);
    // EdgeStrokeDrawing.kt biases both measures by half a physical pixel.
    let limit = bar.size().min_elem() * density * 0.5;
    let bevel = (stroke.map_or(0., |s| s.bevel) * density + 0.5).max(0.5);
    let width = (stroke.map_or(0., |s| s.width) * density + 0.5)
        .min(limit)
        .max(0.75);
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
    let extent = if stroke.is_some() {
        (bevel + (half - fold).length()).max(width).min(limit)
    } else {
        0.5
    };
    let steps = (extent * 2.).ceil().clamp(1., MAX_STEPS as f32) as usize;
    let step = (extent / steps as f32).max(0.5);
    let distances = [reach, reach * 0.75, reach * 0.5, 0.5, 0.25, 0.];
    let distances = if draw_shadow {
        &distances[..]
    } else {
        &distances[3..]
    };
    let mut samples = [(0., 0, 0., 0., 0.); 6 + MAX_STEPS];
    let profile = &mut samples[..distances.len() + steps];
    let inside = (1..=steps).map(|i| -(i as f32 * step).min(extent));
    for (sample, d) in profile
        .iter_mut()
        .zip(distances.iter().copied().chain(inside))
    {
        let coverage = (0.5 - d).clamp(0., 1.);
        let shadow = if draw_shadow {
            0.05 * (1. - d / reach).min(1.).powi(2) * (1. - coverage)
        } else {
            0.
        };
        let depth = smooth(1. + d / bevel);
        // EdgeStrokeDrawing reads the stored eight-bit alpha. The shader
        // applies SDF coverage, then the parent clips the lit layer again.
        let flat = smooth(d + width).powi(2);
        let masked = coverage * coverage * key.edge_alpha;
        *sample = (
            d,
            (255. * shadow * key.edge_alpha).round() as u8,
            flat,
            masked,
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
        for (j, &(d, shadow, flat, coverage, z2)) in profile.iter().enumerate() {
            // egui's premultiplied blending adds RGB and attenuates the
            // destination by alpha. This combines the additive rim and shade.
            // The two vertices spanning a straight edge represent the
            // whole strip. Its depth, like its direction, follows the SDF
            // gradient even where the adjacent corner chord tilts away.
            let offset = local + gradient * d;
            let delta = (offset + (fold - half)).abs();
            let [r, g, b] = if let Some(rim) = stroke
                && coverage > 0.0
                && (delta.x >= corner.x || delta.y >= corner.y)
            {
                // EdgeStrokeShader.kt: the reference travels outer - bevel
                // along the folded radius. Small and Big have negative-Z
                // lights, so the depth component must survive normalization.
                let radial = (offset.abs() - corner).max(Vec2::ZERO);
                let length = radial.length();
                let xy = (length - (outer - bevel)).max(0.);
                let magnitude = (xy * xy + z2).sqrt().max(1e-6);
                let axis = if smoothing || length <= 0.0001 {
                    gradient
                } else {
                    vec2(radial.x.copysign(offset.x), radial.y.copysign(offset.y)) / length
                };
                let n = axis * (xy / magnitude);
                let z = -z2.sqrt() / magnitude;
                let primary = rim.primary.strength(n, z, rim.peak, -1.);
                let secondary = rim.secondary.strength(n, z, rim.peak, 1.);
                std::array::from_fn(|i| {
                    let light = f32::from(rim.color[i]) * flat
                        + f32::from(rim.primary.color[i]) * primary
                        + f32::from(rim.secondary.color[i]) * secondary;
                    (light * coverage).round() as u8
                })
            } else {
                [0; 3]
            };
            let color = Color32::from_rgba_premultiplied(r, g, b, shadow);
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
    fn solid_rim_cache_tracks_both_lights_bevel_color_and_peak() {
        let ctx = Context::default();
        let mesh = |stroke, opacity| {
            let out = ctx.run(Default::default(), |ctx| {
                let mut painter = ctx.layer_painter(LayerId::background());
                painter.set_opacity(opacity);
                let rect = Rect::from_min_size(pos2(15., 15.), vec2(210., 54.));
                paint(&painter, rect, None, Color32::BLACK, 27., 1.1, stroke);
            });
            out.shapes.into_iter().find_map(|entry| match entry.shape {
                Shape::Mesh(m) => Some(m),
                _ => None,
            })
        };
        let base = EdgeStroke::middle(false);
        let mut colored = base;
        colored.color = Color32::from_rgba_premultiplied(19, 0, 0, 19);
        colored.primary.color = Color32::GREEN;
        colored.secondary.color = Color32::BLUE;
        let mut tilted = colored;
        tilted.primary.x = 0.8;
        let mut behind = colored;
        behind.secondary.z = -0.5;
        let mut dim = colored;
        dim.secondary.intensity = 0.;
        let mut wide = colored;
        wide.bevel = 2.;
        let mut dual = colored;
        dual.peak = crate::EdgePeak::Dual;
        let first = mesh(Some(colored), 1.).unwrap();
        assert!(first.vertices.iter().all(|v| v.color.a() == 0));
        assert!(first.vertices.iter().any(|v| v.color.g() != v.color.b()));
        for stroke in [base, tilted, behind, dim, wide, dual] {
            let other = mesh(Some(stroke), 1.).unwrap();
            assert_ne!(other.vertices, first.vertices);
        }
        assert!(mesh(None, 1.).is_none());
        let mut bright = colored;
        bright.primary.intensity = 100.;
        let faded = mesh(Some(bright), 0.5).unwrap();
        assert!(faded.vertices.iter().any(|v| v.color.g() == 255));
        let restored = mesh(Some(base), 1.).unwrap();
        assert!(Arc::ptr_eq(&restored, &mesh(Some(base), 1.).unwrap()));
    }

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
                    paint(
                        &painter,
                        bar,
                        Some(TextureId::User(id)),
                        Color32::WHITE,
                        26.,
                        1.,
                        Some(EdgeStroke::middle(dark)),
                    );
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
