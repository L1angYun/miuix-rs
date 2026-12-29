// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassTabRow.kt and GlassOverlays.kt (Apache-2.0).

use super::{EdgeStroke, GlassShadow, GlassTabRow, mix_oklab, previous_frame, publish};
use crate::{GlassRim, GlassShape, glass_effect::lighting, glass_style::GlassDefaults};
use egui::{Color32, Id, Mesh, Pos2, Rect, Shape, Stroke, TextureId, Ui};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) enum Edge {
    Theme,
    Custom(Option<EdgeStroke>),
    Off,
}

pub(super) struct Face {
    // Selected pills omit the base, even during a selection crossfade.
    pub rest: Option<Color32>,
    pub unselected: Color32,
    pub fill: Color32,
    pub overlay: Color32,
    pub ramp: f32,
    pub rim: f32,
    pub dark: bool,
}

type Layer<K> = Option<(K, Arc<Mesh>)>;

// One previous set per visible pill, independent of the selection and
// caption. A changing ramp or scroll offset replaces the previous geometry.
// Only the backdrop mesh is retained, never the pixels of the sampled page.
#[derive(Clone)]
struct Geometry {
    rect: Rect,
    density: f32,
    contour: Arc<Vec<Pos2>>,
    shadow: Layer<f32>,
    backdrop: Layer<(TextureId, Rect, f32, f32)>,
    bloom: Layer<(EdgeStroke, f32)>,
    rim: Layer<(Option<EdgeStroke>, Color32, f32)>,
}

fn mesh<K: PartialEq>(
    layer: &mut Layer<K>,
    retain: bool,
    key: K,
    build: impl FnOnce() -> Mesh,
) -> Arc<Mesh> {
    if let Some((k, mesh)) = layer
        && *k == key
    {
        return mesh.clone();
    }
    let mesh = Arc::new(build());
    if retain {
        *layer = Some((key, mesh.clone()));
    }
    mesh
}

impl Face {
    // GlassTabRow draws the material's bloom under the selection, then a
    // separate resting rim over the fill, indication and label.
    pub(super) fn paint(
        self,
        tabs: &GlassTabRow<'_>,
        ui: &Ui,
        id: Id,
        rect: Rect,
    ) -> Option<Shape> {
        let density = ui.pixels_per_point();
        let painter = ui.painter();
        // Fades and layer transforms mutate egui meshes. Keep these uniquely
        // owned so the painter doesn't have to copy every vertex and index.
        let retain = ui.is_enabled()
            && ui.opacity() == 1.
            && ui.ctx().layer_transform_to_global(ui.layer_id()).is_none();
        let mut geometry = retain
            .then(|| previous_frame::<Geometry>(ui, id))
            .flatten()
            .filter(|g| g.rect == rect && g.density == density)
            .unwrap_or_else(|| Geometry {
                rect,
                density,
                contour: Arc::new(GlassShape::CAPSULE.contour(rect, false)),
                shadow: None,
                backdrop: None,
                bloom: None,
                rim: None,
            });
        let path = &geometry.contour;
        if path.len() < 3 {
            return None;
        }
        let shadow = tabs.alpha
            * if tabs.texture.is_some() {
                self.ramp
            } else {
                1.
            };
        if tabs.shadow && shadow > 0. {
            painter.add(Shape::Mesh(mesh(
                &mut geometry.shadow,
                retain,
                shadow,
                || GlassShadow::FLOAT.hollow_mesh(path, density, shadow),
            )));
        } else {
            geometry.shadow = None;
        }

        // The host captures the backdrop at the texture marker. Composite
        // the resting fill afterwards, compensating the texture opacity for
        // that layer even when the caller supplies a translucent track.
        let rest = self
            .rest
            .unwrap_or(Color32::TRANSPARENT)
            .gamma_multiply(1. - self.ramp);
        if let Some(texture) = tabs.texture
            && self.ramp > 0.
            && ui.ctx().screen_rect().is_positive()
        {
            let opacity = self.ramp / (1. - rest.a() as f32 / 255.).max(self.ramp);
            let feather = ui.ctx().tessellation_options(|o| {
                if o.feathering {
                    o.feathering_size_in_pixels
                } else {
                    0.
                }
            });
            let key = (texture, ui.ctx().screen_rect(), feather, opacity);
            painter.add(Shape::Mesh(mesh(
                &mut geometry.backdrop,
                retain,
                key,
                || crate::material::backdrop(painter, path, texture, opacity).unwrap_or_default(),
            )));
        } else {
            geometry.backdrop = None;
        }
        let fill = |color: Color32| {
            if color.a() > 0 {
                painter.add(Shape::convex_polygon(
                    path.as_ref().clone(),
                    color,
                    Stroke::NONE,
                ));
            }
        };
        fill(rest);
        let stroke = match tabs.edge {
            Edge::Theme => Some(EdgeStroke::middle(self.dark)),
            Edge::Custom(stroke) => stroke.filter(|s| s.width > 0.),
            Edge::Off => None,
        };
        let bloom = tabs.alpha * self.ramp;
        if let Some(stroke) = stroke
            && bloom > 0.
        {
            let key = (stroke, bloom);
            painter.add(Shape::Mesh(mesh(&mut geometry.bloom, retain, key, || {
                lighting(path, rect, density, bloom, Some(stroke), None)
            })));
        } else {
            geometry.bloom = None;
        }
        // Only the settled unselected body follows the glass ramp. During
        // selection changes Kotlin draws the animated fill at its own alpha.
        if self.rest.is_some() && self.fill == self.unselected {
            fill(self.fill.gamma_multiply(self.ramp));
        } else {
            fill(self.fill);
        }
        fill(self.overlay);

        let alpha = tabs.alpha * self.rim * (1. - self.ramp);
        let edge = if alpha > 0.001 {
            let surface = self
                .rest
                .map_or(self.fill, |rest| mix_oklab(rest, self.fill, self.ramp));
            // A rim without a stroke uses an immutable full-alpha brush.
            // Fused drawGlassEdge includes alpha in its own shader key.
            let strength = if stroke.is_none() { 1. } else { alpha };
            let key = (stroke, surface, strength);
            let mut light = mesh(&mut geometry.rim, retain, key, || {
                let rim = GlassRim::from(GlassDefaults::STYLE);
                lighting(path, rect, density, strength, stroke, Some((rim, surface)))
            });
            if strength != alpha {
                for vertex in &mut Arc::make_mut(&mut light).vertices {
                    vertex.color = vertex.color.gamma_multiply(alpha);
                }
            }
            Some(Shape::Mesh(light))
        } else {
            geometry.rim = None;
            None
        };
        if retain {
            publish(ui, id, geometry);
        }
        edge
    }
}
