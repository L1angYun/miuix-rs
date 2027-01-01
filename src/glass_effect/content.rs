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
        mut texture: impl FnMut(TextureId) -> Option<&'t ColorImage>,
    ) -> Option<ColorImage> {
        let mask = |dst: Color32, src: Color32| dst.gamma_multiply_u8(src.a());
        let plain = BackdropEffects::new();
        if self.surface.screen_rect != self.content.screen_rect
            || self.surface.source_rect != self.content.source_rect
            || self.surface.rect != self.content.rect
            || self.surface.pixels_per_point != self.content.pixels_per_point
            || self.surface.effects != &plain
            || self.content.effects != &plain
        {
            return self.blend(texture, mask);
        }

        // The two isolated paint layers share the screen's pixel grid.
        // Avoid a second screen allocation and a round trip from the
        // integer crop back to points, which can shift a fractional edge.
        let surface = self.surface.pending_image_with(&mut texture)?;
        let (content, origin) = self.content.pending_image_with(texture)?.into_region();
        let mut aligned = false;
        let image = surface.finish(|region, offset, _| {
            if offset != origin || region.size != content.size {
                return;
            }
            for (dst, src) in region.pixels.iter_mut().zip(content.pixels) {
                *dst = mask(*dst, src);
            }
            aligned = true;
        });
        aligned.then_some(image)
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

#[test]
fn dst_in_preserves_single_pixel_alpha_strips_at_fractional_scissors() {
    use egui::{Context, Id, RawInput, pos2, vec2};

    let screen = Rect::from_min_size(pos2(3.125, 7.625), vec2(53.25, 43.25));
    let _ = Context::default().run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            let effects = BackdropEffects::new();
            for density in [1., 1.25, 1.37, 2.625] {
                let point = |x, y| screen.min + vec2(x, y) / density;
                // The scissor includes a pixel only when its center is inside.
                // Both sides of the half-pixel threshold must preserve the
                // last visible alpha and leave the following pixel clear.
                for (tail, x, y) in [(0.25, 24, 17), (0.75, 25, 18)] {
                    let panel =
                        Rect::from_min_max(point(5.25, 4.75), point(25. + tail, 18. + tail));
                    let fill = |clip_rect, color| ClippedShape {
                        clip_rect,
                        shape: Shape::rect_filled(screen, 0, color),
                    };
                    let column = Color32::from_white_alpha(91);
                    let row = Color32::from_white_alpha(160);
                    let surface = [fill(panel, Color32::BLUE)];
                    let content = [
                        fill(panel.with_min_x(point(x as f32, 0.).x), column),
                        fill(panel.with_min_y(point(0., y as f32).y), row),
                    ];
                    let sample = |shapes| BackdropSample {
                        ctx,
                        source_id: Id::new("alpha-strips"),
                        shapes,
                        to_consumer: Default::default(),
                        source_rect: panel,
                        rect: panel,
                        screen_rect: screen,
                        pixels_per_point: density,
                        effects: &effects,
                    };
                    let layers = GlassContentLayers {
                        surface: sample(&surface[..]),
                        content: sample(&content[..]),
                    };
                    let actual = layers.dst_in(|_| None).unwrap();
                    let full = layers
                        .blend(|_| None, |d, s| d.gamma_multiply_u8(s.a()))
                        .unwrap();
                    assert_eq!(actual, full, "density={density}, tail={tail}");
                    let blue = |alpha| Color32::BLUE.gamma_multiply_u8(alpha);
                    assert_eq!(actual[(x, 10)], blue(column.a()));
                    assert_eq!(actual[(12, y)], blue(row.a()));
                    assert_eq!(actual[(x, y)], blue(column.blend(row).a()));
                    for at in [(x - 1, y - 1), (x + 1, y), (x, y + 1)] {
                        assert_eq!(actual[at], Color32::TRANSPARENT);
                    }
                }
            }
        },
    );
}

#[test]
fn dst_in_applies_custom_mask_effects_before_multiplying_alpha() {
    use egui::{Context, Id, RawInput, pos2, vec2};
    let screen = Rect::from_min_size(pos2(0., 0.), vec2(16., 16.));
    let _ = Context::default().run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            let surface = [ClippedShape {
                clip_rect: screen,
                shape: Shape::rect_filled(screen, 0, Color32::BLUE),
            }];
            let plain = BackdropEffects::new();
            let tint = BackdropEffects::new().tint(Color32::from_white_alpha(89));
            let sample = |shapes, effects| BackdropSample {
                ctx,
                source_id: Id::new("filtered-mask"),
                shapes,
                to_consumer: Default::default(),
                source_rect: screen,
                rect: screen,
                screen_rect: screen,
                pixels_per_point: 1.,
                effects,
            };
            let layers = GlassContentLayers {
                surface: sample(&surface[..], &plain),
                content: sample(&[], &tint),
            };
            let image = layers.dst_in(|_| None).unwrap();
            assert_eq!(image[(8, 8)], Color32::BLUE.gamma_multiply_u8(89));
        },
    );
}
