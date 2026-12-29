// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassSearchOverlay.kt and GlassNavigationRail.kt (Apache-2.0).

use super::GlassSearchOverlay;
use crate::{EdgeStroke, GlassShadow, GlassShape, Palette, geometry::fill_squircle};
use egui::{Color32, Mesh, Rect, Shape, Stroke, TextureId, Ui, cache::ComputerMut};
use std::sync::{Arc, OnceLock};

#[derive(Clone)]
struct Pill {
    base: Option<Shape>,
    layers: [Option<Arc<Mesh>>; 3],
}

type Key = ([u32; 10], TextureId, Option<Color32>, bool, bool, bool);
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
    pub(super) fn pill(&self, ui: &Ui, rect: Rect, glass: f32, color: Color32) {
        let Some(texture) = self.backdrop.filter(|_| glass > 0.001) else {
            fill_squircle(ui.painter(), rect, rect.height() * 0.5, color);
            return;
        };
        let density = ui.pixels_per_point();
        let dark = self.stroke && Palette::of(ui).dark;
        let fill = self.threshold.map(|_| color);
        let build = || {
            let path = GlassShape::CAPSULE.contour(rect, false);
            if path.len() < 3 {
                return Pill {
                    base: None,
                    layers: [None, None, None],
                };
            }
            let face = crate::material::backdrop(ui.painter(), &path, texture, 1.);
            // GlassSearchOverlayDefaults uses the rail's Middle stroke and
            // the zero-offset Float shadow, even for the smaller action.
            let shadow = self
                .shadow
                .then(|| GlassShadow::FLOAT.hollow_mesh(&path, density, 1.));
            let edge = self.stroke.then(|| {
                crate::glass_effect::lighting(
                    &path,
                    rect,
                    density,
                    1.,
                    Some(EdgeStroke::middle(dark)),
                    None,
                )
            });
            Pill {
                base: fill.map(|color| Shape::convex_polygon(path, color, Stroke::NONE)),
                layers: [face, shadow, edge].map(|mesh| mesh.map(Arc::new)),
            }
        };
        // Cache only stationary geometry. Changing the scroll position
        // refreshes the source pixels, never the screen UVs or the rings.
        let pill = if ui.opacity() == 1. && ui.is_enabled() {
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
                self.stroke,
                self.shadow,
            );
            crate::presented::get::<Slot, PillCache, _>(ui.ctx(), key)
                .get_or_init(build)
                .clone()
        } else {
            build()
        };
        if let Some(base) = pill.base {
            ui.painter().add(base);
        }
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(glass);
        painter.extend(pill.layers.into_iter().flatten().map(Shape::Mesh));
    }
}
