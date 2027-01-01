// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::{BarCorners, GlassNavigationBar};
use crate::{
    GlassEffect, GlassShape,
    glass_effect::{GlassFront, GlassTarget},
    material::clip::PreparedClip,
};
use egui::{Color32, Rect, Shape, Ui};
use std::sync::Arc;

impl<'a> GlassNavigationBar<'a> {
    /// Resolve a material on the final capsule, including during a trailing
    /// action transition. Height queries never invoke the renderer.
    ///
    /// The bar owns the shape, stroke, shadow and foreground. Effect stroke
    /// and content-blend callbacks are ignored. The bar's surface
    /// opacity multiplies the effect's alpha. The effect's own texture and
    /// fill take precedence over the bar's fallback texture and color.
    /// Use unshaded glass for the upstream bar, or leave shading on for
    /// refraction. Without this option the original cached surface is used.
    ///
    /// ```
    /// # fn show(ui: &mut egui::Ui, selected: &mut usize, source: &miuix::LayerBackdrop,
    /// #         texture: &mut Option<egui::TextureHandle>) {
    /// use miuix::{GlassDefaults, GlassEffect, GlassMaterial, GlassNavigationBar};
    /// let dark = ui.visuals().dark_mode;
    /// let effect = GlassEffect::new()
    ///     .style(GlassDefaults::style(dark))
    ///     .shading(false)
    ///     .software_backdrop(source, GlassMaterial::pured_thin_glass(dark), texture);
    /// ui.add(GlassNavigationBar::new(selected, &["Home", "Files"]).effect(effect));
    /// # }
    /// ```
    pub fn effect(mut self, effect: GlassEffect<'a>) -> Self {
        self.effect = Some(Box::new(effect));
        self
    }

    pub(super) fn effect_surface(
        &self,
        ui: &Ui,
        rect: Rect,
        effect: GlassEffect<'_>,
        fill: Color32,
        dark: bool,
        rtl: bool,
    ) -> (Option<Arc<PreparedClip>>, GlassFront) {
        if !ui.is_rect_visible(rect) {
            return Default::default();
        }
        let shape = match self.corners {
            BarCorners::Custom(shape) => shape,
            BarCorners::Uniform(radius) => GlassShape::new(radius.unwrap_or(rect.height() * 0.5)),
        }
        .extension(if self.squircle { self.extension } else { 1. });
        let slot = ui.painter().add(Shape::Noop);
        // ActionBar also reports the effective alpha when the host has
        // declined the material and there is no prepared texture.
        let target = if self.selected.is_none() || (self.fade_fallback && self.backdrop.is_none()) {
            GlassTarget::ActionBar(self.shadow, rtl)
        } else {
            GlassTarget::Bar(self.shadow, rtl)
        };
        let front = effect
            .bar_defaults(self.backdrop_texture, fill, self.surface_alpha)
            .shape(shape)
            .stroke(self.stroke.resolve(dark))
            .decorate_body(ui, rect, slot, target);
        // The pointer and content still need their clip at zero opacity.
        let clip = matches!(self.corners, BarCorners::Custom(_)).then(|| {
            super::backdrop::clip_only(
                ui.ctx(),
                rect,
                shape.radii(rect.size(), rtl),
                shape.extension,
            )
            // Keep an empty clip for degenerate contours rather than
            // exposing the entire rectangular hit area.
            .unwrap_or_else(|| Arc::new(PreparedClip::new(&[])))
        });
        (clip, front)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GlassActionBar, GlassDefaults, GlassMaterial, GlassNavigationLayout};
    use egui::{CentralPanel, Context, Frame, TextureId, UiBuilder, epaint::Primitive, pos2, vec2};
    use std::cell::Cell;

    fn texture_alpha(ctx: &Context, out: egui::FullOutput, id: TextureId) -> Option<u8> {
        ctx.tessellate(out.shapes, out.pixels_per_point)
            .iter()
            .filter_map(|entry| match &entry.primitive {
                Primitive::Mesh(mesh) if mesh.texture_id == id => {
                    mesh.vertices.iter().map(|v| v.color.a()).max()
                }
                _ => None,
            })
            .max()
    }

    #[test]
    fn effect_clip_survives_material_changes_but_tracks_physical_corners() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(pos2(32., 32.), vec2(240., 54.));
        let render = |rtl, enabled, extension| {
            let mut result = None;
            let _ = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let mut page = 0;
                    let bar = GlassNavigationBar::new(&mut page, &["A", "B"])
                        .shape(GlassShape::corners(0., 20., 0., 0.).extension(extension));
                    let effect = GlassEffect::new().enabled(enabled);
                    result = bar
                        .effect_surface(ui, rect, effect, Color32::WHITE, false, rtl)
                        .0;
                });
            });
            result.unwrap()
        };
        let first = render(false, false, 1.1);
        assert!(first.contains(rect.left_top()));
        assert!(Arc::ptr_eq(&first, &render(false, true, 1.1)));
        let flipped = render(true, true, 1.1);
        assert!(!flipped.contains(rect.left_top()));
        let circular = render(true, true, 1.);
        assert!(!Arc::ptr_eq(&flipped, &circular));
        let retired = Arc::downgrade(&circular);
        drop(circular);
        let _ = ctx.run(Default::default(), |_| {});
        assert!(retired.upgrade().is_none());
    }

    #[test]
    fn material_sees_the_actual_rtl_capsule_once_after_reserving_the_action() {
        let ctx = Context::default();
        let seen = Cell::new(None);
        let style = GlassDefaults::style(true);
        let shape = GlassShape::corners(2., 10., 12., 4.).extension(1.4);
        let material = GlassMaterial::dialog_glass(false);
        let texture = TextureId::User(63);
        let out = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let rect = Rect::from_min_size(pos2(20., 20.), vec2(300., 54.));
                let mut parent = ui.new_child(
                    crate::Squircle::new(false).attach(
                        UiBuilder::new()
                            .max_rect(rect)
                            .ui_stack_info(crate::menus::direction_info(true)),
                    ),
                );
                GlassNavigationLayout::new("group", vec2(48., 48.)).show_at(
                    &mut parent,
                    rect,
                    true,
                    |ui| {
                        assert!(!crate::Squircle::of(ui).enabled());
                        let effect = GlassEffect::new()
                            .style(style)
                            .alpha(0.5)
                            .styled_material_with(material, |_, request| {
                                assert!(seen.replace(Some(request)).is_none());
                                Some(texture)
                            });
                        let mut selected = 0;
                        let bar = GlassNavigationBar::new(&mut selected, &["A", "B"])
                            .effect(effect)
                            .horizontal_margin(0.)
                            .default_window_insets_padding(false)
                            .surface_alpha(0.5)
                            .squircle_enabled(true)
                            .shape(shape);
                        assert_eq!(bar.height(ui), 54.);
                        assert!(seen.get().is_none());
                        ui.add(bar);
                    },
                    |_| (),
                );
            });
        });
        let styled = seen.get().unwrap();
        assert_eq!(styled.style, style);
        let request = styled.request;
        assert!(request.right_to_left);
        assert_eq!(request.shape, shape);
        assert_eq!(request.material, material);
        assert_eq!(
            request.rect,
            Rect::from_min_size(pos2(80., 20.), vec2(240., 54.))
        );
        assert_eq!(request.alpha, 0.25);
        // The returned texture already contains both opacity factors.
        assert_eq!(texture_alpha(&ctx, out, texture), Some(255));
    }

    #[test]
    fn declined_action_material_fades_the_prepared_fallback_once() {
        let ctx = Context::default();
        let texture = TextureId::User(64);
        let called = Cell::new(false);
        let out = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let effect =
                    GlassEffect::new()
                        .shading(false)
                        .styled_material_with(None, |_, request| {
                            called.set(true);
                            assert!(!request.request.shading);
                            assert_eq!(request.request.alpha, 0.5);
                            None
                        });
                let _ = GlassActionBar::new(&["Move"])
                    .backdrop_texture(texture)
                    .surface_alpha(0.5)
                    .effect(effect)
                    .show(ui);
            });
        });
        assert!(called.get());
        assert_eq!(
            texture_alpha(&ctx, out, texture),
            Some(Color32::WHITE.gamma_multiply(0.5).a())
        );
    }
}
