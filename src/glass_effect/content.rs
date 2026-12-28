// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the isolated content layer in DrawBackdropModifier.kt (Apache-2.0).

use crate::backdrop::{BackdropEffects, BackdropSample};
use egui::{
    Color32, ColorImage, Rect, Shape, TextureId, Ui, emath::TSTransform, epaint::ClippedShape,
    layers::ShapeIdx,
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
        mut texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
    ) -> Option<ColorImage> {
        let mask = |dst: Color32, src: Color32| dst.gamma_multiply_u8(src.a());
        if self.surface.screen_rect != self.content.screen_rect
            || self.surface.source_rect != self.content.source_rect
            || self.surface.pixels_per_point != self.content.pixels_per_point
        {
            return self.blend(texture, mask);
        }

        // DstIn cannot create coverage outside the destination. Render the
        // mask only over the common clip, avoiding a second screen-sized
        // image. Match the pixel grid used by BackdropSample::image_with.
        let mut surface = self.surface.image_with(&mut texture)?;
        let density = self.surface.pixels_per_point;
        let screen = self.surface.screen_rect;
        let to_pixels = TSTransform::new(-screen.min.to_vec2() * density, density);
        let screen_pixels =
            Rect::from_min_size(egui::Pos2::ZERO, (screen.size() * density).round());
        let clip = (to_pixels * self.surface.source_rect).intersect(screen_pixels);
        let origin = clip.min.round();
        let end = clip.max.round();
        let content = BackdropSample {
            screen_rect: to_pixels.inverse() * Rect::from_min_max(origin, end),
            ..self.content
        }
        .image_with(texture)?;
        let x = origin.x as usize;
        let y = origin.y as usize;
        let width = surface.width();
        let extent = end - origin;
        if content.size != [extent.x as usize, extent.y as usize] {
            return None;
        }
        for (i, row) in content.pixels.chunks_exact(content.width()).enumerate() {
            let start = (y + i) * width + x;
            for (dst, &src) in surface.pixels[start..start + row.len()].iter_mut().zip(row) {
                *dst = mask(*dst, src);
            }
        }
        Some(surface)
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
        if surface.size != content.size {
            return None;
        }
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

#[test]
fn cropped_dst_in_matches_a_screen_mask_at_fractional_panel_bounds() {
    use super::GlassEffect;
    use egui::{CentralPanel, Context, Frame, RawInput, pos2, vec2};
    let screen = Rect::from_min_size(pos2(12.0, 24.0), vec2(96.0, 76.0));
    let panel = Rect::from_min_size(pos2(31.25, 39.75), vec2(51.0, 34.5));
    let mut called = false;
    let _ = Context::default().run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                GlassEffect::new()
                    .fill(Color32::BLUE)
                    .content_blend_with(|layers| {
                        let actual = layers.dst_in(|_| None).expect("cropped mask");
                        let full = layers
                            .blend(|_| None, |d, s| d.gamma_multiply_u8(s.a()))
                            .expect("reference mask");
                        assert_eq!(actual.size, full.size);
                        assert_eq!(actual.pixels, full.pixels);
                        assert!(actual.pixels.iter().any(|p| p.a() > 0));
                        called = true;
                        Some(TextureId::User(4))
                    })
                    .paint_with(ui, panel, |p| {
                        p.rect_filled(panel.shrink(3.0), 5.0, Color32::from_white_alpha(120));
                        p.circle_filled(panel.center(), 12.0, Color32::from_white_alpha(180));
                    });
            });
        },
    );
    assert!(called);
}
