// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the isolated content layer in DrawBackdropModifier.kt (Apache-2.0).

use crate::backdrop::{BackdropEffects, BackdropSample};
use egui::{
    Color32, ColorImage, Rect, Shape, TextureId, Ui, epaint::ClippedShape, layers::ShapeIdx,
};

/// Isolated destination and source for [super::GlassEffect::content_blend_with].
/// Both use the panel's screen coordinates. The outer shadow and front lights
/// are drawn separately and never participate in the content blend.
pub struct GlassContentLayers<'a> {
    pub surface: BackdropSample<'a>,
    pub content: BackdropSample<'a>,
}

impl GlassContentLayers<'_> {
    /// Keep the material wherever the composited children provide coverage.
    /// Supply the host's CPU textures by ID. Missing textures and unsupported
    /// draw commands return `None`, leaving the normal source-over path intact.
    pub fn dst_in<'t>(
        &self,
        texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
    ) -> Option<ColorImage> {
        self.blend(texture, |dst, src| dst.gamma_multiply_u8(src.a()))
    }

    /// Blend two software-rendered layers once per pixel, after overlapping
    /// children have been composited. Arguments are premultiplied (dst, src).
    pub fn blend<'t>(
        &self,
        mut texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
        mut combine: impl FnMut(Color32, Color32) -> Color32,
    ) -> Option<ColorImage> {
        let mut surface = self.surface.image_with(&mut texture)?;
        let content = self.content.image_with(texture)?;
        for (dst, src) in surface.pixels.iter_mut().zip(content.pixels) {
            *dst = combine(*dst, src);
        }
        Some(surface)
    }
}

pub(super) type BlendContent<'a> = dyn FnOnce(GlassContentLayers<'_>) -> Option<TextureId> + 'a;

pub(super) fn composite(
    ui: &Ui,
    rect: Rect,
    slot: ShapeIdx,
    end: ShapeIdx,
    surface: &[Shape],
    blend: Box<BlendContent<'_>>,
) -> Option<Shape> {
    let ctx = ui.ctx();
    let layer = ui.layer_id();
    let clip_rect = ui.clip_rect().intersect(rect);
    let screen_rect = ctx.screen_rect();
    if !screen_rect.is_positive() || !clip_rect.is_positive() {
        return None;
    }
    let surface: Vec<_> = surface
        .iter()
        .cloned()
        .map(|shape| ClippedShape { clip_rect, shape })
        .collect();
    let start = slot.0 + 1;
    let content = ctx.graphics(|g| {
        let list = g.get(layer)?;
        Some(
            list.all_entries()
                .take(end.0)
                .skip(start)
                .cloned()
                .collect::<Vec<_>>(),
        )
    })?;
    let effects = BackdropEffects::new();
    let id = ui.id().with(("miuix.glass", slot.0));
    let sample = |shapes, source_id| BackdropSample {
        ctx,
        source_id,
        shapes,
        to_consumer: Default::default(),
        source_rect: clip_rect,
        rect,
        screen_rect,
        pixels_per_point: ui.pixels_per_point(),
        effects: &effects,
    };
    // Call outside the graphics lock. An unsupported operation must leave
    // both the original children and the original material untouched.
    let texture = blend(GlassContentLayers {
        surface: sample(&surface, id.with("surface")),
        content: sample(&content, id.with("content")),
    })?;
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        for i in start..end.0 {
            list.mutate_shape(ShapeIdx(i), |entry| entry.shape = Shape::Noop);
        }
    });
    // The surface already contains the antialiased contour. A second
    // contour mask would attenuate the boundary twice.
    let uv = Rect::from_min_max(
        ((rect.min - screen_rect.min) / screen_rect.size()).to_pos2(),
        ((rect.max - screen_rect.min) / screen_rect.size()).to_pos2(),
    );
    Some(Shape::image(texture, rect, uv, Color32::WHITE))
}
