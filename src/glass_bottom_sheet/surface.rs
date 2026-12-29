// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of GlassBottomSheetSurface.kt (Apache-2.0).

use crate::{
    Colors, Palette,
    glass_effect::{EdgeStroke, GlassColorLayer, GlassEffect, GlassShape, GlassTarget, lighting},
    material::backdrop,
    sheets::{SheetPaint, sheet_background},
};
use egui::{Color32, Frame, InnerResponse, Rect, Shape, Stroke, TextureId, Ui, Vec2};

pub struct GlassBottomSheetDefaults;

impl GlassBottomSheetDefaults {
    pub const SCRIM_COLOR: Color32 = Color32::from_black_alpha(0x33);
    pub const INSIDE_MARGIN: Vec2 = Vec2::new(12., 0.);
    pub const CORNER_RADIUS: f32 = 28.;
    pub const MAX_WIDTH: f32 = 640.;
    pub const PROGRESSIVE_BLUR_RADIUS: f32 = 20.;
    pub const PROGRESSIVE_BLUR_OVERHANG: f32 = 18.;
    pub const BUTTON_SIZE: f32 = 44.;

    pub fn container_color(palette: Palette) -> Color32 {
        sheet_background(palette.into())
    }
}

/// A top-rounded, square-bottomed panel with an optional illuminated edge.
/// The host supplies the blurred dialog material in screen coordinates.
#[derive(Clone, Copy, Debug)]
#[must_use = "Paint the surface or install it on a GlassBottomSheet"]
pub struct GlassBottomSheetSurface {
    pub(super) texture: Option<TextureId>,
    pub(super) color: Option<Color32>,
    pub(super) radius: f32,
    stroke: Option<Option<EdgeStroke>>,
    layers: [Option<GlassColorLayer>; 3],
}

pub fn glass_bottom_sheet_surface(backdrop: Option<TextureId>) -> GlassBottomSheetSurface {
    GlassBottomSheetSurface {
        texture: backdrop,
        ..GlassBottomSheetSurface::new()
    }
}

impl Default for GlassBottomSheetSurface {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassBottomSheetSurface {
    pub const fn new() -> Self {
        Self {
            texture: None,
            color: None,
            radius: GlassBottomSheetDefaults::CORNER_RADIUS,
            stroke: None,
            layers: [None; 3],
        }
    }

    pub fn backdrop_texture(mut self, id: TextureId) -> Self {
        self.texture = Some(id);
        self
    }

    pub fn corner_radius(mut self, points: f32) -> Self {
        self.radius = points.max(0.);
        self
    }

    pub fn container_color(mut self, fallback: Color32) -> Self {
        self.color = Some(fallback);
        self
    }

    /// Override the theme's medium bloom, or pass `None` to omit it.
    pub fn stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.stroke = Some(stroke.into());
        self
    }

    /// Up to three ordered color layers. A manually sampled scrim occupies
    /// the first slot when the supplied texture excludes the window dim.
    pub fn material(mut self, layers: impl IntoIterator<Item = GlassColorLayer>) -> Self {
        let mut iter = layers.into_iter().fuse();
        self.layers = std::array::from_fn(|_| iter.next());
        self
    }

    pub fn paint(self, ui: &mut Ui, rect: Rect) {
        if !ui.is_rect_visible(rect) || !rect.is_positive() {
            return;
        }
        let slot = ui.painter().add(Shape::Noop);
        self.decorate(
            ui,
            SheetPaint {
                slot,
                rect,
                bottom: rect.bottom(),
                radius: self.radius,
                scrim: Color32::TRANSPARENT,
            },
        );
    }

    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let slot = ui.painter().add(Shape::Noop);
        let result = Frame::NONE.show(ui, content);
        let rect = result.response.rect;
        self.decorate(
            ui,
            SheetPaint {
                slot,
                rect,
                bottom: rect.bottom(),
                radius: self.radius,
                scrim: Color32::TRANSPARENT,
            },
        );
        result
    }

    pub(super) fn decorate(self, ui: &mut Ui, surface: SheetPaint) {
        let SheetPaint {
            slot,
            rect,
            bottom,
            radius,
            scrim,
        } = surface;
        if !rect.is_positive() {
            return;
        }
        // Use a single backdrop capture for the panel and any upward overscroll.
        let mut extended = rect;
        extended.max.y = extended.bottom().max(bottom);
        if !ui.is_rect_visible(extended) || !extended.intersect(ui.clip_rect()).is_positive() {
            return;
        }
        let p = Colors::of(ui);
        let shape = GlassShape::corners(radius, radius, 0., 0.);
        let fallback = || {
            self.color
                .unwrap_or_else(|| sheet_background(p))
                .to_opaque()
        };
        if let Some(id) = self.texture
            && (scrim.a() > 0 || self.layers[0].is_some())
        {
            let dim = (scrim.a() > 0).then_some(GlassColorLayer::SrcOver(scrim));
            GlassEffect::new()
                .shape(shape)
                .shading(false)
                .fill(fallback())
                .backdrop_texture(id)
                .material(dim.into_iter().chain(self.layers.into_iter().flatten()))
                .decorate(ui, extended, slot, GlassTarget::Body);
        } else {
            // A prepared texture or solid fallback needs just one shape.
            // Move the contour into the fill instead of cloning it for a layer.
            let path = shape.contour(extended, false);
            if path.len() < 3 {
                return;
            }
            let body = self
                .texture
                .and_then(|id| backdrop(ui.painter(), &path, id, 1.))
                .map(Shape::mesh)
                .unwrap_or_else(|| Shape::convex_polygon(path, fallback(), Stroke::NONE));
            ui.painter().set(slot, body);
        }
        let stroke = self
            .stroke
            .unwrap_or_else(|| Some(EdgeStroke::middle(p.dark)));
        if let Some(stroke) = stroke
            && stroke.width > 0.
            && ui.is_rect_visible(rect)
        {
            // Move the lower stroke below the panel's clip. The extra material
            // below the natural height must not gain a second pair of side edges.
            let mut edge = rect;
            edge.max.y += (stroke.width + stroke.bevel).max(0.) + 1.;
            // Draw lighting directly, without a transparent copy of the
            // entire panel underneath it.
            let path = shape.contour(edge, false);
            if path.len() >= 3 {
                let mesh = lighting(&path, edge, ui.pixels_per_point(), 1., Some(stroke), None);
                if !mesh.vertices.is_empty() {
                    ui.painter_at(rect).add(mesh);
                }
            }
        }
    }
}
