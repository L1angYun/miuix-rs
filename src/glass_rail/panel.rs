// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! The rail's outline and light rings do not move when its contents scroll.

use crate::{EdgeStroke, GlassShadow, GlassShape, GlassSurface, Palette};
use egui::{Mesh, Pos2, Rect, Shape, TextureId, Ui, cache::ComputerMut};
use std::sync::{Arc, OnceLock};

#[derive(Clone)]
struct Rings {
    path: Arc<Vec<Pos2>>,
    edge: Arc<Mesh>,
    shadow: Arc<Mesh>,
}

type Key = ([u32; 6], bool, bool);
type Slot = Arc<OnceLock<Rings>>;

#[derive(Default)]
struct RingCache;

impl ComputerMut<Key, Slot> for RingCache {
    fn compute(&mut self, _: Key) -> Slot {
        // Build the meshes after releasing the context's memory lock.
        Slot::default()
    }
}

fn rings(ui: &Ui, rect: Rect, radius: f32, rtl: bool, dark: bool) -> Rings {
    let scale = ui.pixels_per_point();
    let build = || {
        let path = GlassShape::new(radius).contour(rect, rtl);
        let edge = crate::glass_effect::lighting(
            &path,
            rect,
            scale,
            1.,
            Some(EdgeStroke::middle(dark)),
            None,
        );
        let shadow = GlassShadow::FLOAT.hollow_mesh(&path, scale, 1.);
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
    let key = (bounds.map(f32::to_bits), rtl, dark);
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
) -> Arc<Vec<Pos2>> {
    let Rings { path, edge, shadow } = rings(ui, rect, radius, rtl, palette.dark);
    let mut surface = GlassSurface::new().shadow(false);
    if let Some(texture) = texture {
        surface = surface.backdrop_texture(texture);
    }
    // The host captures the scene at the first backdrop mesh. The edge and
    // hollow shadow must follow that capture and precede all row feedback.
    let face = surface.popup_face_with_edge(ui.painter(), palette, rect, &path, edge);
    ui.painter()
        .add(Shape::Vec(vec![face, Shape::Mesh(shadow)]));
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
                            let path = paint(ui, rect, 20., false, palette, texture);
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
                    let normal = rings(ui, rect, 22., true, false);
                    for (bounds, radius) in [(rect.translate(vec2(0.25, 0.)), 22.), (rect, 21.9)] {
                        let changed = rings(ui, bounds, radius, true, false);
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
