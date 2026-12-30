// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassSearchOverlay.kt and GlassNavigationRail.kt (Apache-2.0).

use super::GlassSearchOverlay;
use crate::{EdgeBlendMode, GlassShadow, GlassShape, Palette, geometry::fill_squircle};
use egui::{Color32, Mesh, Rect, Shape, Stroke, TextureId, Ui, cache::ComputerMut};
use std::sync::{Arc, OnceLock};

#[derive(Clone)]
struct Pill {
    base: Option<Shape>,
    layers: [Option<Arc<Mesh>>; 3],
}

type Key = (
    [u32; 10],
    TextureId,
    Option<Color32>,
    bool,
    Option<egui::Id>,
    bool,
);
type Slot = Arc<OnceLock<Pill>>;

#[derive(Default)]
struct PillCache;

impl ComputerMut<Key, Slot> for PillCache {
    fn compute(&mut self, _: Key) -> Slot {
        // Backdrop tessellation needs the context outside the memory lock.
        Slot::default()
    }
}

impl GlassSearchOverlay<'_> {
    // The foreground renderer already reserves the default Float shadow.
    // A custom offset may leave visible ink beyond the action's hit target.
    pub(super) fn pill_bounds(&self, ui: &Ui, rect: Rect, glass: f32, scale: f32) -> Rect {
        if glass > 0.001
            && self.backdrop.is_some()
            && let Some(s) = self.effects.shadow
            && s != GlassShadow::FLOAT
            && s.color.a() > 0
            && s.radius.is_finite()
            && s.offset.is_finite()
        {
            let reach = (s.radius / 3.).max(1. / ui.pixels_per_point()) * scale;
            return rect.union(rect.translate(s.offset * (scale / 3.)).expand(reach));
        }
        rect
    }

    pub(super) fn pill(&self, ui: &Ui, rect: Rect, glass: f32, color: Color32) {
        self.scaled_pill(ui, rect, glass, color, 1.);
    }

    pub(super) fn scaled_pill(&self, ui: &Ui, rect: Rect, glass: f32, color: Color32, scale: f32) {
        let Some(texture) = self.backdrop.filter(|_| glass > 0.001) else {
            fill_squircle(ui.painter(), rect, rect.height() * 0.5, color);
            return;
        };
        let density = ui.pixels_per_point();
        let dark = self.effects.stroke.is_none() && Palette::of(ui).dark;
        let fill = self.threshold.map(|_| color);
        let build = || {
            // Cancel's graphicsLayer scales the stroke, shadow and fill together.
            let full = if scale == 1. {
                rect
            } else {
                Rect::from_center_size(rect.center(), rect.size() / scale)
            };
            let mut path = GlassShape::CAPSULE.contour(full, false);
            if path.len() < 3 {
                return Pill {
                    base: None,
                    layers: [None, None, None],
                };
            }
            let (mut edge, mut shadow) = self.effects.meshes(&path, full, density, dark);
            self.stroke_blend.apply_to_stroke(&mut edge);
            if scale != 1. {
                let center = rect.center();
                let shrink = |p: &mut egui::Pos2| *p = center + (*p - center) * scale;
                path.iter_mut().for_each(shrink);
                for v in edge.vertices.iter_mut().chain(&mut shadow.vertices) {
                    shrink(&mut v.pos);
                }
            }
            let face = crate::material::backdrop(ui.painter(), &path, texture, 1.);
            let shadow = (!shadow.vertices.is_empty()).then_some(shadow);
            let edge = (!edge.vertices.is_empty()).then_some(edge);
            Pill {
                base: fill.map(|color| Shape::convex_polygon(path, color, Stroke::NONE)),
                layers: [face, shadow, edge].map(|mesh| mesh.map(Arc::new)),
            }
        };
        // Cache only stationary geometry. Changing the scroll position
        // refreshes the source pixels, never the screen UVs or the rings.
        let mut pill = if scale == 1. && ui.opacity() == 1. && ui.is_enabled() {
            let screen = crate::material::backdrop_screen(ui.painter());
            let feather = ui.ctx().tessellation_options(|o| {
                if o.feathering {
                    o.feathering_size_in_pixels
                } else {
                    0.
                }
            });
            let bounds = [
                rect.left(),
                rect.top(),
                rect.right(),
                rect.bottom(),
                screen.left(),
                screen.top(),
                screen.right(),
                screen.bottom(),
                density,
                feather,
            ];
            let key = (
                bounds.map(f32::to_bits),
                texture,
                fill,
                dark,
                self.effects.key(),
                self.stroke_blend == EdgeBlendMode::SrcOver,
            );
            crate::presented::get::<Slot, PillCache, _>(ui.ctx(), key)
                .get_or_init(build)
                .clone()
        } else {
            build()
        };
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(glass);
        // A displaced shadow needs its solid centre behind the opaque base
        // and the backdrop. A centred hollow shadow follows the capture.
        if self
            .effects
            .shadow
            .is_some_and(|s| s.offset != egui::Vec2::ZERO)
            && let Some(shadow) = pill.layers[1].take()
        {
            painter.add(Shape::Mesh(shadow));
        }
        if let Some(base) = pill.base {
            ui.painter().add(base);
        }
        painter.extend(pill.layers.into_iter().flatten().map(Shape::Mesh));
    }
}
