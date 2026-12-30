// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! The rail's outline and light rings do not move when its contents scroll.

use crate::{EdgeStroke, GlassShadow, GlassShape, GlassSurface, Palette};
use egui::{Mesh, Pos2, Rect, Shape, TextureId, Ui, cache::ComputerMut};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Effects {
    // Omitted uses the theme. An explicit None removes the edge.
    pub(crate) stroke: Option<Option<EdgeStroke>>,
    pub(crate) shadow: Option<GlassShadow>,
    pub(super) alpha: f32,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            stroke: None,
            shadow: Some(GlassShadow::FLOAT),
            alpha: 1.,
        }
    }
}

impl Effects {
    // GlassSearchOverlayDefaults inherits the rail's Middle lights.
    pub(crate) fn meshes(self, path: &[Pos2], rect: Rect, scale: f32, dark: bool) -> (Mesh, Mesh) {
        let stroke = self
            .stroke
            .unwrap_or_else(|| Some(EdgeStroke::middle(dark)));
        let edge = stroke
            .filter(|s| self.alpha > 0. && s.width.is_finite() && s.width > 0.)
            .map_or_else(Mesh::default, |s| {
                crate::glass_effect::lighting(path, rect, scale, self.alpha, Some(s), None)
            });
        let shadow = self
            .shadow
            .filter(|_| self.alpha > 0.)
            .map_or_else(Mesh::default, |s| {
                if s.offset == egui::Vec2::ZERO {
                    s.hollow_mesh(path, scale, self.alpha)
                } else {
                    s.mesh(path, scale, self.alpha)
                }
            });
        (edge, shadow)
    }

    pub(crate) fn key(self) -> Option<egui::Id> {
        // The default edge depends only on the theme bit already in Key.
        // Hash the complete custom lights, including their hue and direction.
        if self == Self::default() {
            return None;
        }
        let stroke = self.stroke.map(|custom| {
            custom.map(|s| {
                let lights = [s.primary, s.secondary].map(|light| {
                    (
                        [light.x, light.y, light.z, light.intensity].map(f32::to_bits),
                        light.color,
                    )
                });
                (
                    s.width.to_bits(),
                    s.bevel.to_bits(),
                    s.color,
                    s.peak as u8,
                    lights,
                )
            })
        });
        let shadow = self.shadow.map(|s| {
            (
                [s.offset.x, s.offset.y, s.radius, s.dispersion].map(f32::to_bits),
                s.color,
            )
        });
        Some(egui::Id::new((stroke, shadow, self.alpha.to_bits())))
    }
}

#[derive(Clone)]
struct Rings {
    path: Arc<Vec<Pos2>>,
    edge: Arc<Mesh>,
    shadow: Arc<Mesh>,
}

type Key = ([u32; 6], bool, bool, Option<egui::Id>);
type Slot = Arc<OnceLock<Rings>>;

#[derive(Default)]
struct RingCache;

impl ComputerMut<Key, Slot> for RingCache {
    fn compute(&mut self, _: Key) -> Slot {
        // Build the meshes after releasing the context's memory lock.
        Slot::default()
    }
}

fn rings(ui: &Ui, rect: Rect, radius: f32, rtl: bool, dark: bool, effects: Effects) -> Rings {
    let scale = ui.pixels_per_point();
    let build = || {
        let path = GlassShape::new(radius).contour(rect, rtl);
        let (edge, shadow) = effects.meshes(&path, rect, scale, dark);
        Rings {
            path: Arc::new(path),
            edge: Arc::new(edge),
            shadow: Arc::new(shadow),
        }
    };
    // egui mutates mesh colors and positions for fades and layer transforms.
    // Keep those meshes uniquely owned so Arc::make_mut needs no deep copy.
    if ui.opacity() < 1.
        || !ui.is_enabled()
        || ui.ctx().layer_transform_to_global(ui.layer_id()).is_some()
    {
        return build();
    }
    let bounds = [
        rect.left(),
        rect.top(),
        rect.right(),
        rect.bottom(),
        radius,
        scale,
    ];
    let key = (bounds.map(f32::to_bits), rtl, dark, effects.key());
    crate::presented::get::<Slot, RingCache, _>(ui.ctx(), key)
        .get_or_init(build)
        .clone()
}

pub(super) fn paint(
    ui: &Ui,
    rect: Rect,
    radius: f32,
    rtl: bool,
    palette: Palette,
    texture: Option<TextureId>,
    effects: Effects,
) -> Arc<Vec<Pos2>> {
    let Rings { path, edge, shadow } = rings(ui, rect, radius, rtl, palette.dark, effects);
    if effects.alpha == 0. {
        return path;
    }
    let mut surface = GlassSurface::new()
        .shadow(false)
        .surface_alpha(effects.alpha);
    if let Some(texture) = texture {
        surface = surface.backdrop_texture(texture);
    }
    // The host captures the scene at the first backdrop mesh. The edge and
    // hollow shadow must follow that capture and precede all row feedback.
    let face = surface.popup_face_with_edge(ui.painter(), palette, rect, &path, edge);
    let shape = if shadow.vertices.is_empty() {
        face
    } else if effects.shadow.is_some_and(|s| s.offset != egui::Vec2::ZERO) {
        // A displaced shadow needs a solid silhouette behind the face.
        // Its inner edge no longer coincides with the panel's contour.
        Shape::Vec(vec![Shape::Mesh(shadow), face])
    } else {
        Shape::Vec(vec![face, Shape::Mesh(shadow)])
    };
    ui.painter().add(shape);
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Frame, RawInput, ViewportId, pos2, vec2};

    #[test]
    fn live_material_and_clip_match_the_uncached_panel_even_during_fades() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(pos2(12., 12.), vec2(250., 480.));
        let render = |palette: Palette, texture: Option<TextureId>, opacity, width| {
            let clip = rect.shrink2(vec2(0., width / 100.));
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            ui.set_opacity(opacity);
                            ui.shrink_clip_rect(clip);
                            let path =
                                paint(ui, rect, 20., false, palette, texture, Effects::default());
                            assert_eq!(*path, crate::geometry::squircle_points(rect, 20.));

                            // Original uncached order, including the backdrop capture boundary.
                            let shape = GlassShape::new(20.);
                            let mut surface = GlassSurface::new()
                                .shape(shape)
                                .shadow(false)
                                .edge_stroke(EdgeStroke::middle(palette.dark));
                            if let Some(texture) = texture {
                                surface = surface.backdrop_texture(texture);
                            }
                            let face = surface.popup_face(ui.painter(), palette, rect);
                            let shadow = GlassShadow::FLOAT.hollow_mesh(
                                &shape.contour(rect, false),
                                ui.pixels_per_point(),
                                1.,
                            );
                            ui.painter()
                                .add(Shape::Vec(vec![face, Shape::mesh(shadow)]));
                        });
                },
            );
            let mut panels = out.shapes.iter().filter(|entry| {
                matches!(&entry.shape, Shape::Vec(parts)
                if matches!(parts.as_slice(), [Shape::Vec(_), Shape::Mesh(_)]))
            });
            let actual = panels.next().unwrap();
            let reference = panels.next().unwrap();
            assert_eq!(actual.clip_rect, clip);
            assert!(actual.shape == reference.shape);
            let Shape::Vec(parts) = &actual.shape else {
                unreachable!()
            };
            let [Shape::Vec(face), Shape::Mesh(shadow)] = parts.as_slice() else {
                panic!("rail draw order")
            };
            let Shape::Mesh(edge) = &face[1] else {
                panic!("missing edge")
            };
            (edge.clone(), shadow.clone())
        };
        let (edge, shadow) = render(Palette::LIGHT, None, 1., 800.);
        let tinted = Palette {
            surface_container: egui::Color32::RED,
            ..Palette::LIGHT
        };
        for (texture, width) in [
            (None, 800.),
            (Some(TextureId::User(7)), 800.),
            (Some(TextureId::User(8)), 720.),
        ] {
            let (e, s) = render(tinted, texture, 1., width);
            assert!(Arc::ptr_eq(&edge, &e) && Arc::ptr_eq(&shadow, &s));
        }
        let (faded, _) = render(tinted, None, 0.45, 720.);
        assert!(!Arc::ptr_eq(&faded, &edge));
        let (dark, _) = render(Palette::DARK, None, 1., 800.);
        assert!(
            dark.vertices
                .iter()
                .zip(&edge.vertices)
                .any(|(a, b)| a.color != b.color)
        );
    }

    #[test]
    fn custom_light_and_shadow_parameters_are_part_of_the_ring_cache_key() {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = Rect::from_min_size(pos2(12., 12.), vec2(250., 480.));
                let sample = |effects| rings(ui, rect, 20., false, false, effects);
                let original = sample(Effects::default());
                let mut stroke = EdgeStroke::middle(false);
                stroke.primary.color = egui::Color32::RED;
                let tint = Effects {
                    stroke: Some(Some(stroke)),
                    ..Effects::default()
                };
                let red = sample(tint);
                assert_ne!(original.edge.vertices, red.edge.vertices);
                stroke.primary.x = 0.9;
                let moved = sample(Effects {
                    stroke: Some(Some(stroke)),
                    ..tint
                });
                assert_ne!(red.edge.vertices, moved.edge.vertices);
                let shifted = GlassShadow {
                    offset: vec2(3., 15.),
                    dispersion: 0.8,
                    ..GlassShadow::FLOAT
                };
                let raised = sample(Effects {
                    shadow: Some(shifted),
                    ..tint
                });
                assert_eq!(
                    *raised.shadow,
                    shifted.mesh(&raised.path, ui.pixels_per_point(), 1.)
                );
                let faint = sample(Effects {
                    alpha: 0.25,
                    ..tint
                });
                assert_ne!(faint.edge.vertices, red.edge.vertices);
                assert_ne!(faint.shadow.vertices, red.shadow.vertices);
                let bare = sample(Effects {
                    stroke: Some(None),
                    shadow: None,
                    ..tint
                });
                assert!(bare.shadow.vertices.is_empty() && bare.edge.vertices.is_empty());
                assert!(Arc::ptr_eq(
                    &original.edge,
                    &sample(Effects::default()).edge
                ));
                assert!(Arc::ptr_eq(&red.shadow, &sample(tint).shadow));
            });
        });
    }

    #[test]
    fn exact_geometry_and_density_invalidate_the_rings_and_idle_frames_evict_them() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(pos2(10., 12.), vec2(400., 44.));
        let sample = |scale| {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut captured = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let normal = rings(ui, rect, 22., true, false, Effects::default());
                    for (bounds, radius) in [(rect.translate(vec2(0.25, 0.)), 22.), (rect, 21.9)] {
                        let changed = rings(ui, bounds, radius, true, false, Effects::default());
                        assert!(!Arc::ptr_eq(&normal.path, &changed.path));
                        assert_eq!(
                            *changed.path,
                            crate::geometry::squircle_points(bounds, radius)
                        );
                    }
                    captured = Some(normal);
                });
            });
            captured.unwrap()
        };
        let a = sample(1.);
        let b = sample(1.25);
        assert!(!Arc::ptr_eq(&a.edge, &b.edge));
        let weak = Arc::downgrade(&b.shadow);
        drop(b);
        assert!(weak.upgrade().is_some());
        let _ = ctx.run(RawInput::default(), |_| {});
        assert!(weak.upgrade().is_none());
    }
}
