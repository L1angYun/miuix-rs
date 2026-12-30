// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from EdgeStrokeDrawing.kt, EdgeStrokeShader.kt and GlassOverlays.kt (Apache-2.0).

//! Keep the contour, texture coordinates, rim and shadow mesh while the
//! bar stays in place. The host still supplies this frame's backdrop pixels.

use crate::{
    EdgeStroke, GlassShadow, geometry::squircle_points_with_corners, material::clip::PreparedClip,
};
use egui::{
    Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureId, Vec2, cache::ComputerMut, vec2,
};
use std::{
    hash::Hash,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy)]
pub(super) struct Outline {
    /// Physical corners, clockwise from the top left.
    pub radii: [f32; 4],
    pub extension: f32,
    pub custom: bool,
}

#[derive(Clone, Copy)]
struct Key {
    bar: Rect,
    screen: Rect,
    texture: Option<TextureId>,
    outline: Outline,
    fill_color: Color32,
    stroke: Option<EdgeStroke>,
    shadow: Option<GlassShadow>,
    edge_alpha: f32,
    density: f32,
    feather: f32,
}

impl Hash for Key {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.texture.hash(state);
        self.outline.custom.hash(state);
        if self.outline.custom {
            self.fill_color.hash(state);
            for r in &self.outline.radii[1..] {
                r.to_bits().hash(state);
            }
        }
        // The default preset is constant and shares the rim's existing mesh.
        match self.shadow {
            None => 0_u8.hash(state),
            Some(s) if s == GlassShadow::FLOAT => 1_u8.hash(state),
            Some(s) => {
                2_u8.hash(state);
                s.color.hash(state);
                [s.offset.x, s.offset.y, s.radius, s.dispersion]
                    .map(f32::to_bits)
                    .hash(state);
            }
        }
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
            self.outline.radii[0],
            self.outline.extension,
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
    clip: Option<Arc<PreparedClip>>,
    fill: Fill,
    edges: Option<Arc<Mesh>>,
    shadow: Option<Arc<Mesh>>,
}

enum Fill {
    Cached(Arc<Mesh>),
    Solid(Arc<[Pos2]>),
}

type Slot = Arc<OnceLock<Option<Geometry>>>;

impl ComputerMut<Key, Slot> for Surfaces {
    fn compute(&mut self, _: Key) -> Slot {
        Slot::default()
    }
}

// A hidden material may still clip live actions. Its clip depends only
// on physical geometry, even if the backdrop texture changes every frame.
type ClipKey = ([u32; 4], [u32; 4], u32);
type ClipSlot = Arc<OnceLock<Option<Arc<PreparedClip>>>>;

impl ComputerMut<ClipKey, ClipSlot> for Surfaces {
    fn compute(&mut self, _: ClipKey) -> ClipSlot {
        ClipSlot::default()
    }
}

impl Geometry {
    fn build(key: Key) -> Option<Self> {
        let Key {
            bar,
            screen,
            texture,
            outline,
            feather,
            ..
        } = key;
        let mut contour = squircle_points_with_corners(bar, outline.radii, outline.extension);
        if contour.len() < 3 {
            return None;
        }
        let clip = outline
            .custom
            .then(|| Arc::new(PreparedClip::new(&contour)));
        // A zero-radius rectangle has only four diagonal normals. Use
        // the same straight-edge anchors as GlassShape::RECTANGLE so
        // horizontal light cannot spill across the entire top edge.
        let square = outline.radii == [0.; 4];
        let edges = if outline.custom || square {
            crate::glass_effect::lighting(
                &contour,
                bar,
                key.density,
                key.edge_alpha,
                key.stroke,
                None,
            )
        } else {
            glass_edges(key, &contour)
        };
        let edges = (!edges.vertices.is_empty()).then(|| Arc::new(edges));
        let shadow = key
            .shadow
            // With a texture, bypassing the combined ring also moves its
            // hollow shadow here. Plain bars already painted the default shadow.
            .filter(|s| outline.custom || (square && texture.is_some()) || *s != GlassShadow::FLOAT)
            .map(|s| {
                let mesh = if texture.is_some() && s.offset == Vec2::ZERO {
                    s.hollow_mesh(&contour, key.density, 1.)
                } else {
                    s.mesh(&contour, key.density, 1.)
                };
                Arc::new(mesh)
            });
        let fill = if texture.is_some() || outline.custom {
            // Custom faces share their exact chords with the child clip.
            // Refine only the textured capsule, after building rim and shadow.
            if !outline.custom && outline.radii[0] >= bar.size().min_elem() * 0.5 {
                crate::geometry::refine_glass_capsule(
                    &mut contour,
                    bar,
                    outline.extension,
                    key.density,
                );
            }
            let mut path = egui::epaint::tessellator::Path::default();
            path.add_line_loop(&contour);
            let id = texture.unwrap_or_default();
            let mut mesh = Mesh::with_texture(id);
            // Derive UVs from the final positions of both antialiasing rings.
            path.fill_with_uv(
                feather,
                key.fill_color,
                id,
                |pos| {
                    if texture.is_some() {
                        ((pos - screen.min) / screen.size()).to_pos2()
                    } else {
                        egui::epaint::WHITE_UV
                    }
                },
                &mut mesh,
            );
            Fill::Cached(Arc::new(mesh))
        } else {
            Fill::Solid(contour.into())
        };
        Some(Geometry {
            clip,
            fill,
            edges,
            shadow,
        })
    }
}

pub(super) fn clip_only(
    ctx: &egui::Context,
    bar: Rect,
    radii: [f32; 4],
    extension: f32,
) -> Option<Arc<PreparedClip>> {
    let key = (
        [bar.left(), bar.top(), bar.right(), bar.bottom()].map(f32::to_bits),
        radii.map(f32::to_bits),
        extension.to_bits(),
    );
    let slot = crate::presented::get::<ClipSlot, Surfaces, _>(ctx, key);
    slot.get_or_init(|| {
        let path = squircle_points_with_corners(bar, radii, extension);
        (path.len() >= 3).then(|| Arc::new(PreparedClip::new(&path)))
    })
    .clone()
}

#[derive(Clone, Copy)]
pub(super) struct UniformClip {
    pub bar: Rect,
    pub radius: f32,
    pub extension: f32,
}

impl UniformClip {
    // The uniform silhouette is monotone within each quadrant.
    pub fn contains(self, b: Rect) -> bool {
        if !b.is_positive() {
            return true;
        }
        let center = self.bar.center();
        let midpoint = b.center();
        let far = egui::pos2(
            if midpoint.x < center.x {
                b.left()
            } else {
                b.right()
            },
            if midpoint.y < center.y {
                b.top()
            } else {
                b.bottom()
            },
        );
        crate::geometry::contains_uniform(self.bar, far, self.radius, self.extension)
    }

    pub fn icon(self, ui: &egui::Ui, draw: impl FnOnce()) {
        self.paint(ui, false, draw);
    }

    pub fn badge(self, ui: &egui::Ui, draw: impl FnOnce()) {
        self.paint(ui, true, draw);
    }

    fn paint(self, ui: &egui::Ui, badge: bool, draw: impl FnOnce()) {
        let layer = ui.layer_id();
        let first = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
        draw();
        let overflow = ui.ctx().graphics_mut(|g| {
            let list = g.entry(layer);
            if list.all_entries().skip(first.0).all(|item| {
                self.contains(item.shape.visual_bounding_rect().intersect(item.clip_rect))
            }) {
                return None;
            }
            if !badge {
                return Some(first);
            }

            // BadgedBox lays out against the icon, independently of the
            // viewport. Preserve the native path and galley in the flat
            // strip with a scissor. Only the side strips need polygons.
            let half = self.bar.size() * 0.5;
            let span = crate::geometry::corner_span(
                self.radius.min(half.min_elem()),
                half,
                self.extension,
            );
            let flat = self.bar.shrink2(vec2(span.x, 0.));
            if !flat.is_positive() {
                return Some(first);
            }
            let sides = [
                Rect::from_min_max(self.bar.min, flat.left_bottom()),
                Rect::from_min_max(flat.right_top(), self.bar.max),
            ];
            let end = list.next_idx();
            for i in first.0..end.0 {
                let mut copies = [None, None];
                list.mutate_shape(egui::layers::ShapeIdx(i), |entry| {
                    let bounds = entry.shape.visual_bounding_rect();
                    for (side, copy) in sides.into_iter().zip(&mut copies) {
                        let region = entry.clip_rect.intersect(side);
                        if region.intersect(bounds).is_positive() {
                            *copy = Some((region, entry.shape.clone()));
                        }
                    }
                    entry.clip_rect = entry.clip_rect.intersect(flat);
                });
                for (clip, shape) in copies.into_iter().flatten() {
                    list.add(clip, shape);
                }
            }
            (list.next_idx() != end).then_some(end)
        });
        if let Some(first) = overflow {
            self.clip_from(ui, first);
        }
    }

    pub fn clip_from(self, ui: &egui::Ui, first: egui::layers::ShapeIdx) {
        if let Some(clip) = clip_only(ui.ctx(), self.bar, [self.radius; 4], self.extension) {
            clip.children(ui, first, self.bar);
        }
    }
}

pub(super) fn paint(
    painter: &Painter,
    bar: Rect,
    texture: Option<TextureId>,
    color: Color32,
    outline: Outline,
    stroke: Option<EdgeStroke>,
    shadow: Option<GlassShadow>,
) -> Option<Arc<PreparedClip>> {
    let visible = painter.clip_rect().intersects(bar);
    if painter.opacity() == 0. {
        if !outline.custom || !visible {
            return None;
        }
        return clip_only(painter.ctx(), bar, outline.radii, outline.extension);
    }
    let density = painter.pixels_per_point();
    // A displaced shadow may still be visible after the face leaves the clip.
    if !visible
        && !shadow.is_some_and(|s| {
            (outline.custom || s != GlassShadow::FLOAT)
                && painter.clip_rect().intersects(
                    bar.translate(s.offset / 3.)
                        .expand((s.radius / 3.).max(1. / density)),
                )
        })
    {
        return None;
    }
    let (screen, feather) = if texture.is_some() || outline.custom {
        let screen = if texture.is_some() {
            crate::material::backdrop_screen(painter)
        } else {
            bar
        };
        if !screen.is_positive() {
            return None;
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
    // The texture mask, shadow and rim already stop at the shorter
    // half-axis. A radius tween beyond it must not rebuild the dense face.
    let mut outline = outline;
    if !outline.custom && texture.is_some() {
        let limit = bar.size().min_elem() * 0.5;
        if limit > 0. && outline.radii[0] > limit {
            outline.radii = [limit; 4];
        }
    }
    let key = Key {
        bar,
        screen,
        texture,
        outline,
        fill_color: if outline.custom && texture.is_none() {
            color
        } else {
            Color32::WHITE
        },
        stroke,
        shadow,
        edge_alpha: if overbright { painter.opacity() } else { 1. },
        density,
        feather,
    };
    // Construct the rings outside the shared egui memory lock.
    let slot = crate::presented::get::<Slot, Surfaces, _>(painter.ctx(), key);
    let surface = slot.get_or_init(|| Geometry::build(key)).as_ref()?;
    let fill = || {
        if visible {
            painter.add(match &surface.fill {
                Fill::Cached(mesh) => Shape::Mesh(mesh.clone()),
                Fill::Solid(points) => Shape::convex_polygon(points.to_vec(), color, Stroke::NONE),
            });
        }
    };
    if let Some(mesh) = &surface.shadow {
        // Keep a centred shadow out of the live texture capture. A translated
        // silhouette needs its solid centre painted behind the face.
        if texture.is_some() && shadow.is_some_and(|s| s.offset == Vec2::ZERO) {
            fill();
            painter.add(Shape::Mesh(mesh.clone()));
        } else {
            painter.add(Shape::Mesh(mesh.clone()));
            fill();
        }
    } else {
        fill();
    }
    if visible && let Some(mesh) = &surface.edges {
        if overbright {
            let mut edges = painter.clone();
            edges.set_opacity(1.);
            edges.add(Shape::Mesh(mesh.clone()));
        } else {
            painter.add(Shape::Mesh(mesh.clone()));
        }
    }
    surface.clip.clone()
}

// GlassShadows.Float and the configured bloom stroke. Sample their distance
// profiles along the contour normals, outside the captured backdrop.
fn glass_edges(key: Key, contour: &[Pos2]) -> Mesh {
    let Key {
        density,
        bar,
        stroke,
        ..
    } = key;
    let draw_shadow = key.texture.is_some() && key.shadow == Some(GlassShadow::FLOAT);
    if !draw_shadow && stroke.is_none() {
        return Mesh::default();
    }
    let radius = key.outline.radii[0];
    let smoothing = key.outline.extension > 1.;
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
    let mut samples = [(0., 0, 0., 0., 0., 0.); 6 + MAX_STEPS];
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
        // Depth only varies across rings, not around the contour.
        let z2 = (bevel * bevel - depth * depth).max(0.);
        *sample = (
            d,
            (255. * shadow * key.edge_alpha).round() as u8,
            flat,
            masked,
            z2,
            if stroke.is_some() && masked > 0. {
                -z2.sqrt()
            } else {
                0.
            },
        );
    }
    let stroke = stroke.map(EdgeStroke::prepare);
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
        for (j, &(d, shadow, flat, coverage, z2, depth_z)) in profile.iter().enumerate() {
            // egui's premultiplied blending adds RGB and attenuates the
            // destination by alpha. This combines the additive rim and shade.
            // The two vertices spanning a straight edge represent the
            // whole strip. Its depth, like its direction, follows the SDF
            // gradient even where the adjacent corner chord tilts away.
            let offset = local + gradient * d;
            let delta = (offset + (fold - half)).abs();
            let [r, g, b] = if let Some(rim) = &stroke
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
                rim.sample(n, depth_z / magnitude, flat)
                    .map(|light| (light * coverage).round() as u8)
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
    use crate::geometry::squircle_points_with_extension;
    use egui::{Context, LayerId, RawInput, pos2};

    #[test]
    fn compact_capsule_reuses_dense_face_and_rim_until_the_outline_changes() {
        let ctx = Context::default();
        let density = 1.75;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(720., 1563.) / density);
        let bar = Rect::from_min_max(pos2(42., 1431.) / density, pos2(678., 1526.) / density);
        let limit = bar.height() * 0.5;
        let draw = |radius, extension| {
            let mut input = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .entry(input.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(density);
            let out = ctx.run(input, |ctx| {
                let _ = paint(
                    &ctx.layer_painter(LayerId::background()),
                    bar,
                    Some(TextureId::User(7)),
                    Color32::WHITE,
                    Outline {
                        radii: [radius; 4],
                        extension,
                        custom: false,
                    },
                    Some(EdgeStroke::middle(false)),
                    Some(GlassShadow::FLOAT),
                );
            });
            out.shapes
                .into_iter()
                .filter_map(|c| match c.shape {
                    Shape::Mesh(m) => Some(m),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let first = draw(limit, 1.1);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].vertices.len(), 2 * (4 * 66 + 2));
        // Compare against a cold build that bypasses normalization.
        let raw = Geometry::build(Key {
            bar,
            screen: crate::material::backdrop_screen(&ctx.layer_painter(LayerId::background())),
            texture: Some(TextureId::User(7)),
            outline: Outline {
                radii: [50.; 4],
                extension: 1.1,
                custom: false,
            },
            fill_color: Color32::WHITE,
            stroke: Some(EdgeStroke::middle(false)),
            shadow: Some(GlassShadow::FLOAT),
            edge_alpha: 1.,
            density,
            feather: 1. / density,
        })
        .unwrap();
        let Fill::Cached(face) = raw.fill else {
            panic!("textured face")
        };
        assert!(first[0] == face, "face changed after radius normalization");
        assert!(
            first[1] == raw.edges.unwrap(),
            "rim changed after radius normalization"
        );
        for radius in [limit, limit + 0.25, 50., f32::INFINITY, limit] {
            let next = draw(radius, 1.1);
            assert_eq!(next.len(), first.len());
            for (a, b) in first.iter().zip(&next) {
                assert!(Arc::ptr_eq(a, b));
            }
        }
        assert_ne!(first[0].vertices, draw(limit, 1.)[0].vertices);
        let inset = draw(limit - 1., 1.1);
        assert!(inset[0].vertices.len() < first[0].vertices.len());
        let rebuilt = draw(limit, 1.1);
        assert!(!Arc::ptr_eq(&first[0], &rebuilt[0]));
        assert_eq!(*first[0], *rebuilt[0]);
    }

    #[test]
    fn compact_glass_face_matches_the_dense_mask_at_all_eight_pixel_phases() {
        let density = 1.75;
        let texture = TextureId::User(7);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(720., 1563.) / density);
        for axis in 0..2 {
            for phase in 0..8 {
                let mut shift = Vec2::ZERO;
                shift[axis] = phase as f32 / 8.;
                let bar = Rect::from_min_max(
                    (pos2(42., 1431.) + shift) / density,
                    (pos2(678., 1526.) + shift) / density,
                );
                let key = Key {
                    bar,
                    screen,
                    texture: Some(texture),
                    outline: Outline {
                        radii: [bar.height() * 0.5; 4],
                        extension: 1.1,
                        custom: false,
                    },
                    fill_color: Color32::WHITE,
                    stroke: Some(EdgeStroke::middle(false)),
                    shadow: Some(GlassShadow::FLOAT),
                    edge_alpha: 1.,
                    density,
                    feather: 1. / density,
                };
                let surface = Geometry::build(key).unwrap();
                let Fill::Cached(face) = surface.fill else {
                    panic!("textured face")
                };
                // The isolated mask probe increased the profile's 18 chords
                // to 66 by exact binary scaling before the one-pixel feather.
                let scaled = Rect::from_min_max(bar.min * 16., bar.max * 16.);
                let mut dense = crate::geometry::squircle_points(scaled, scaled.height() * 0.5);
                assert_eq!(dense.len(), 4 * 66 + 2);
                for point in &mut dense {
                    *point = *point / 16.;
                }
                let mut path = egui::epaint::tessellator::Path::default();
                path.add_line_loop(&dense);
                let mut expected = Mesh::with_texture(texture);
                path.fill_with_uv(
                    key.feather,
                    Color32::WHITE,
                    texture,
                    |p| ((p - screen.min) / screen.size()).to_pos2(),
                    &mut expected,
                );
                assert_eq!(*face, expected, "axis={axis} phase={phase}");
                let regular = crate::geometry::squircle_points(bar, bar.height() * 0.5);
                assert_eq!(regular.len(), 4 * 18 + 2);
                assert_eq!(*surface.edges.unwrap(), glass_edges(key, &regular));
            }
        }
    }

    fn render_shadow(
        ctx: &Context,
        bar: Rect,
        textured: bool,
        shadow: Option<GlassShadow>,
        rim: bool,
        alpha: f32,
    ) -> Vec<Shape> {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 160.))),
            ..Default::default()
        };
        input
            .viewports
            .entry(input.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(1.75);
        ctx.run(input, |ctx| {
            let mut selected = 0;
            let mut style = crate::GlassNavigationBar::new(&mut selected, &["A", "B"])
                .corner_radius(18.)
                .corner_extension(1.4)
                .surface_alpha(alpha);
            assert_eq!(style.shadow, Some(GlassShadow::FLOAT));
            if textured {
                style = style.backdrop_texture(TextureId::User(99));
            }
            if !rim {
                style = style.edge_stroke(None);
            }
            let _ = super::super::surface(
                &ctx.layer_painter(LayerId::background()),
                bar,
                Color32::BLACK,
                false,
                &style.shadow_style(shadow),
                false,
            );
        })
        .shapes
        .into_iter()
        .map(|e| e.shape)
        .collect()
    }

    #[test]
    fn overflowing_badge_retains_native_center_and_clips_curved_end() {
        let ctx = Context::default();
        let bar = Rect::from_min_size(pos2(12., 20.), vec2(144., 54.));
        let badge = Rect::from_min_size(bar.right_top() + vec2(-42., -6.), vec2(40., 24.));
        let mask = UniformClip {
            bar,
            radius: bar.height() * 0.5,
            extension: 1.,
        };
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    mask.badge(ui, || {
                        crate::glass::fill_capsule(ui.painter(), badge, Color32::RED, false)
                    });
                });
        });
        let center=out.shapes.iter().find(|entry| matches!(&entry.shape,Shape::Path(path) if path.fill==Color32::RED && Rect::from_points(&path.points)==badge)).unwrap();
        let tangent = bar.right() - mask.radius;
        assert_eq!(center.clip_rect.top(), bar.top());
        assert_eq!(center.clip_rect.right(), tangent);
        let mut visible = false;
        let cap = pos2(tangent, bar.center().y);
        for job in ctx.tessellate(out.shapes, out.pixels_per_point) {
            if job.clip_rect.left() != tangent {
                continue;
            }
            if let egui::epaint::Primitive::Mesh(mesh) = job.primitive {
                for vertex in &mesh.vertices {
                    if vertex.pos.x > tangent && vertex.color == Color32::RED {
                        visible = true;
                        assert!(vertex.pos.distance(cap) <= mask.radius + 0.001);
                    }
                }
            }
        }
        assert!(visible);
    }

    #[test]
    fn zero_radius_uses_the_same_flat_lighting_and_hollow_shadow_as_a_rectangle() {
        let ctx = Context::default();
        let bar = Rect::from_min_size(pos2(16., 32.), vec2(320., 54.));
        let mut stroke = EdgeStroke::middle(false);
        stroke.peak = crate::EdgePeak::Dual;
        stroke.primary = crate::EdgeLightSource::new(1., 0.7, 0., 1.);
        stroke.secondary.intensity = 0.;
        stroke.color = Color32::TRANSPARENT;
        let draw = |custom| {
            let out = ctx.run(Default::default(), |ctx| {
                let _ = paint(
                    &ctx.layer_painter(LayerId::background()),
                    bar,
                    Some(TextureId::User(7)),
                    Color32::WHITE,
                    Outline {
                        radii: [0.; 4],
                        extension: 1.1,
                        custom,
                    },
                    Some(stroke),
                    Some(GlassShadow::FLOAT),
                );
            });
            out.shapes
                .into_iter()
                .map(|entry| match entry.shape {
                    Shape::Mesh(m) => m,
                    _ => panic!("textured rectangle"),
                })
                .collect::<Vec<_>>()
        };
        let simple = draw(false);
        let explicit = draw(true);
        assert_eq!(simple.len(), 3);
        assert_eq!(simple, explicit);
        let light = &simple[2];
        assert!(light.vertices.iter().any(|v| v.color.r() > 0));
        let mut anchors = 0;
        for v in &light.vertices {
            if v.pos.y == bar.top() + 0.5 && v.pos.x > bar.left() + 1. && v.pos.x < bar.right() - 1.
            {
                assert_eq!(v.color, Color32::TRANSPARENT);
                anchors += 1;
            }
        }
        assert_eq!(anchors, 2);
    }

    #[test]
    fn hidden_material_keeps_only_the_clip_until_its_last_presented_use() {
        let ctx = Context::default();
        let bar = Rect::from_min_size(pos2(16., 32.), vec2(320., 54.));
        let draw = |texture, radii| {
            let mut clip = None;
            let out = ctx.run(Default::default(), |ctx| {
                let mut painter = ctx.layer_painter(LayerId::background());
                painter.set_opacity(0.);
                clip = paint(
                    &painter,
                    bar,
                    texture,
                    Color32::BLACK,
                    Outline {
                        radii,
                        extension: 1.1,
                        custom: true,
                    },
                    Some(EdgeStroke::middle(false)),
                    Some(GlassShadow::FLOAT),
                );
            });
            assert!(out.shapes.is_empty());
            clip.unwrap()
        };
        let radii = [0., 20., 0., 0.];
        let first = draw(None, radii);
        assert!(first.contains(bar.left_top()));
        let second = draw(Some(TextureId::User(7)), radii);
        assert!(Arc::ptr_eq(&first, &second));
        let retired = Arc::downgrade(&second);
        drop(first);
        drop(second);
        let flipped = draw(Some(TextureId::User(7)), [20., 0., 0., 0.]);
        assert!(!flipped.contains(bar.left_top()));
        assert!(retired.upgrade().is_none());
        let last = Arc::downgrade(&flipped);
        drop(flipped);
        let _ = ctx.run(Default::default(), |_| {});
        assert!(last.upgrade().is_none());
    }

    #[test]
    fn disabling_capsule_shadow_drops_only_the_shadow() {
        let ctx = Context::default();
        let bar = Rect::from_min_size(pos2(40., 46.), vec2(280., 54.));
        for textured in [false, true] {
            let draw = |shadow, rim| render_shadow(&ctx, bar, textured, shadow, rim, 1.);
            let float = draw(Some(GlassShadow::FLOAT), false);
            if textured {
                let [Shape::Mesh(face), Shape::Mesh(rings)] = float.as_slice() else {
                    panic!("default texture and combined edge mesh");
                };
                assert_eq!(face.texture_id, TextureId::User(99));
                assert!(rings.vertices.iter().any(|v| v.color.a() > 0));
            } else {
                assert!(matches!(float.as_slice(), [Shape::Rect(_), Shape::Path(_)]));
            }
            let flat = draw(None, false);
            if textured {
                assert!(
                    matches!(flat.as_slice(), [Shape::Mesh(m)] if m.texture_id == TextureId::User(99))
                );
            } else {
                assert!(matches!(flat.as_slice(), [Shape::Path(_)]));
            }
            let rim = draw(None, true);
            let [_, Shape::Mesh(rim)] = rim.as_slice() else {
                panic!("only face and rim");
            };
            assert!(rim.vertices.iter().all(|v| v.color.a() == 0));
            assert!(rim.vertices.iter().any(|v| v.color.r() > 0));
        }
    }

    #[test]
    fn custom_shadows_track_capture_order_fade_and_cache_identity() {
        let ctx = Context::default();
        let bar = Rect::from_min_size(pos2(40., 46.), vec2(280., 54.));
        let contour = squircle_points_with_extension(bar, 18., 1.4);
        let draw = |shadow: GlassShadow, alpha, textured| {
            let shapes = render_shadow(&ctx, bar, textured, Some(shadow), false, alpha);
            let [first, second] = shapes.as_slice() else {
                panic!("face and shadow");
            };
            let (shadow_mesh, face) = if textured && shadow.offset == Vec2::ZERO {
                (second, first)
            } else {
                (first, second)
            };
            if textured {
                assert!(matches!(face, Shape::Mesh(m) if m.texture_id == TextureId::User(99)));
            } else {
                assert!(matches!(face, Shape::Path(_)));
            }
            let Shape::Mesh(mesh) = shadow_mesh else {
                panic!("missing shadow");
            };
            assert!(mesh.is_valid());
            mesh.clone()
        };
        let base = GlassShadow {
            color: Color32::from_rgba_premultiplied(91, 36, 24, 120),
            offset: vec2(-6., 12.),
            radius: 48.,
            dispersion: 0.5,
        };
        let mesh = draw(base, 1., true);
        assert!(Arc::ptr_eq(&mesh, &draw(base, 1., true)));
        let reference = base.mesh(&contour, 1.75, 1.);
        assert_eq!(mesh.vertices, reference.vertices);
        assert_eq!(mesh.indices, reference.indices);
        assert_eq!(draw(base, 1., false).vertices, mesh.vertices);
        let faded = draw(base, 0.5, true);
        assert_eq!(faded.vertices[0].color, base.color.gamma_multiply(0.5));
        assert_eq!(mesh.vertices[0].color, base.color);
        for shadow in [
            GlassShadow {
                color: Color32::BLUE,
                ..base
            },
            GlassShadow {
                offset: vec2(6., 12.),
                ..base
            },
            GlassShadow {
                offset: vec2(-6., 6.),
                ..base
            },
            GlassShadow {
                radius: 72.,
                ..base
            },
            GlassShadow {
                dispersion: 0.75,
                ..base
            },
        ] {
            assert_ne!(mesh.vertices, draw(shadow, 1., true).vertices);
        }
        let centred = GlassShadow {
            offset: Vec2::ZERO,
            ..base
        };
        let hollow = centred.hollow_mesh(&contour, 1.75, 1.);
        assert_eq!(draw(centred, 1., true).indices, hollow.indices);
    }

    #[test]
    fn displaced_shadow_can_reach_clip_without_drawing_the_face() {
        let ctx = Context::default();
        let bar = Rect::from_min_size(pos2(-320., 46.), vec2(280., 54.));
        let shadow = GlassShadow {
            offset: vec2(180., 0.),
            ..GlassShadow::FLOAT
        };
        let shapes = render_shadow(&ctx, bar, true, Some(shadow), true, 1.);
        let [Shape::Mesh(mesh)] = shapes.as_slice() else {
            panic!("only shadow in clip");
        };
        assert_eq!(mesh.texture_id, TextureId::default());
        assert!(
            mesh.vertices
                .iter()
                .any(|v| v.pos.x > 0. && v.color.a() > 0)
        );
        assert!(render_shadow(&ctx, bar, true, None, true, 1.).is_empty());
    }

    #[test]
    fn solid_rim_cache_tracks_both_lights_bevel_color_and_peak() {
        let ctx = Context::default();
        let mesh = |stroke, opacity| {
            let out = ctx.run(Default::default(), |ctx| {
                let mut painter = ctx.layer_painter(LayerId::background());
                painter.set_opacity(opacity);
                let rect = Rect::from_min_size(pos2(15., 15.), vec2(210., 54.));
                let _ = paint(
                    &painter,
                    rect,
                    None,
                    Color32::BLACK,
                    Outline {
                        radii: [27.; 4],
                        extension: 1.1,
                        custom: false,
                    },
                    stroke,
                    Some(GlassShadow::FLOAT),
                );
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
                    let _ = paint(
                        &painter,
                        bar,
                        Some(TextureId::User(id)),
                        Color32::WHITE,
                        Outline {
                            radii: [26.; 4],
                            extension: 1.,
                            custom: false,
                        },
                        Some(EdgeStroke::middle(dark)),
                        Some(GlassShadow::FLOAT),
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
