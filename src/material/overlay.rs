// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassOverlays.kt and EdgeStrokeDrawing.kt (Apache-2.0).

//! One immutable mesh per visible shadow and edge. Keep the live backdrop,
//! fill, child content and press feedback out of these slots.

use super::{EdgeStroke, GlassShadow, GlassShape, GlassSurface};
use egui::{Mesh, Painter, Pos2, Rect, Shape, cache::ComputerMut};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Layer {
    Hollow,
    Shadow(GlassShadow),
    Stroke(EdgeStroke),
}

impl Layer {
    fn build(self, path: &[Pos2], rect: Rect, density: f32, alpha: f32) -> Mesh {
        match self {
            Self::Hollow => GlassSurface::hollow_shadow(path, density),
            Self::Shadow(shadow) => shadow.mesh(path, density, alpha),
            Self::Stroke(stroke) => {
                crate::glass_effect::lighting(path, rect, density, alpha, Some(stroke), None)
            }
        }
    }

    fn can_fade(self) -> bool {
        let Self::Stroke(s) = self else { return true };
        // Overbright additive lights must be scaled before 8-bit saturation.
        // Each normalized light contributes at most its own intensity.
        (0..3).all(|i| {
            let peak = f32::from(s.color[i])
                + f32::from(s.primary.color[i]) * s.primary.intensity.max(0.)
                + f32::from(s.secondary.color[i]) * s.secondary.intensity.max(0.);
            peak.round() <= 255.
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Style {
    shape: GlassShape,
    rtl: bool,
    layer: Layer,
    alpha: f32,
}

#[derive(Default)]
struct Overlays;

type Bounds = ([u32; 5], bool);
type Slot = Arc<Mutex<Option<(Style, Arc<Mesh>)>>>;

impl ComputerMut<Bounds, Slot> for Overlays {
    fn compute(&mut self, _: Bounds) -> Slot {
        // Generate the rings outside egui's memory lock. Replacing a style
        // at the same bounds does not leave a trail of animation frames.
        Slot::default()
    }
}

impl GlassSurface {
    pub(super) fn overlay(
        self,
        painter: &Painter,
        rect: Rect,
        path: &[Pos2],
        layer: Layer,
    ) -> Option<Shape> {
        let density = painter.pixels_per_point();
        let alpha = if layer.can_fade() { 1. } else { self.alpha };
        let build = || layer.build(path, rect, density, alpha);
        let mut mesh = if self.fallback_shape.is_some() {
            // A host callback can change its path without changing identity.
            Arc::new(build())
        } else {
            let bounds = [
                rect.left(),
                rect.top(),
                rect.right(),
                rect.bottom(),
                density,
            ];
            let key = (bounds.map(f32::to_bits), matches!(layer, Layer::Stroke(_)));
            let style = Style {
                shape: self.shape,
                rtl: self.rtl.unwrap_or_default(),
                layer,
                alpha,
            };
            let slot = crate::presented::get::<Slot, Overlays, _>(painter.ctx(), key);
            let mut entry = slot.lock().unwrap_or_else(|e| e.into_inner());
            match &*entry {
                Some((cached, mesh)) if *cached == style => Arc::clone(mesh),
                _ => {
                    let mesh = Arc::new(build());
                    *entry = Some((style, Arc::clone(&mesh)));
                    mesh
                }
            }
        };
        if mesh.vertices.is_empty() {
            return None;
        }
        if self.alpha != alpha {
            for v in &mut Arc::make_mut(&mut mesh).vertices {
                v.color = v.color.gamma_multiply(self.alpha);
            }
        }
        Some(Shape::Mesh(mesh))
    }
}
