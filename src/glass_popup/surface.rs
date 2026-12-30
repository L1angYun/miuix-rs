// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassPopupSurface.kt and GlassPopup.kt (Apache-2.0).

use crate::{
    Colors, EdgeStroke, GlassColorBlendMode, GlassDefaults, GlassMaterial, GlassMaterialLayer,
    GlassMaterialRequest, GlassShadow, GlassShape, GlassStyle, GlassSurface,
    StyledGlassMaterialRequest,
};
use egui::{Color32, Context, Rect, TextureId, Ui};

pub(super) type Resolve<'a> = Box<dyn FnOnce(GlassPopupFrame) -> GlassSurface + 'a>;

/// Material bounds and corner radius in window points for one animation sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassPopupFrame {
    pub rect: Rect,
    pub corner_radius: f32,
}

/// Settled panel bounds and the opening edge selected before clamping.
///
/// ```
/// fn layout(button: &egui::Response, host: egui::Rect, intrinsic: egui::Vec2)
///     -> miuix::GlassPopupPlacement
/// {
///     let limits = miuix::GlassPopupSizing::default()
///         .constrained(host, button.ctx.pixels_per_point());
///     miuix::place_glass_popup(
///         miuix::glass_popup::anchor_bounds(button), host, limits.measure(intrinsic),
///         egui::Align::Max, false, limits.safe_margin,
///     )
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassPopupPlacement {
    pub rect: Rect,
    /// True when the panel follows the trigger's top edge and opens downward.
    pub align_top: bool,
}

/// Appearance shared by custom and built-in glass menus. The material
/// renderer receives the current panel bounds on every visible paint pass.
/// Keep its texture alive across frames and capture the page behind the menu.
///
/// ```
/// fn menu(ui: &mut egui::Ui, page: &miuix::LayerBackdrop,
///         texture: &mut Option<egui::TextureHandle>) {
///     let button = ui.button("Menu");
///     let visuals = miuix::GlassPopupVisuals::of(ui);
///     miuix::GlassPopup::new(&button)
///         .surface_with(|frame| {
///             let request = visuals.material_request(ui.ctx(), frame, false);
///             visuals.surface(request.texture(ui, page, texture))
///         })
///         .show(|ui| {
///             if ui.button("Done").clicked() { ui.close(); }
///         });
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassPopupVisuals {
    pub style: GlassStyle,
    pub alpha: f32,
    pub stroke: Option<EdgeStroke>,
    pub shadow: Option<GlassShadow>,
    pub material: Option<GlassMaterial>,
    pub container_color: Color32,
}

impl GlassPopupVisuals {
    /// Use the local background luminance for the edge and base material.
    /// Dynamic themes replace the third color pass with a 72% container tint.
    pub fn of(ui: &Ui) -> Self {
        let colors = Colors::of(ui);
        let dark = super::dark_background(colors.background);
        let mut material = GlassMaterial::popup_view_glass(dark);
        if colors.is_dynamic()
            && let Some(second) = material.layers().nth(1)
        {
            let mut tint =
                GlassMaterialLayer::new(colors.surface_container, GlassColorBlendMode::SrcOver);
            tint.srgba[3] = 184;
            material = material.with_overlays(second, Some(tint));
        }
        Self {
            style: GlassDefaults::STYLE,
            alpha: 1.,
            stroke: Some(EdgeStroke::small(dark)),
            shadow: Some(GlassShadow::REGULAR),
            material: Some(material),
            container_color: colors.surface_container,
        }
    }

    fn opacity(&self) -> f32 {
        if self.alpha.is_finite() {
            self.alpha.clamp(0., 1.)
        } else {
            1.
        }
    }

    /// An unshaded screen-space request. Without a material, the style
    /// supplies the blur radius and the color pass is transparent.
    pub fn material_request(
        &self,
        ctx: &Context,
        frame: GlassPopupFrame,
        right_to_left: bool,
    ) -> StyledGlassMaterialRequest {
        GlassMaterialRequest {
            material: self.material.unwrap_or_else(|| {
                GlassMaterial::new(
                    self.style.blur.small / GlassDefaults::SOURCE_DENSITY,
                    GlassMaterialLayer::from_argb(0, GlassColorBlendMode::SrcOver),
                )
            }),
            underlay: None,
            alpha: self.opacity(),
            noise_coefficient: GlassDefaults::NOISE_COEFFICIENT,
            pixels_per_point: ctx.pixels_per_point(),
            rect: frame.rect,
            screen_rect: ctx.screen_rect(),
            shape: GlassShape::new(frame.corner_radius),
            right_to_left,
            shading: false,
        }
        .with_style(self.style)
    }

    /// Use the finished screen-space texture or an opaque fallback. The
    /// material already includes alpha. Apply it once to each decoration.
    pub fn surface(&self, texture: Option<TextureId>) -> GlassSurface {
        let alpha = self.opacity();
        let surface = GlassSurface::new()
            .fill(self.container_color.to_opaque())
            .edge_stroke(self.stroke.map(|mut stroke| {
                stroke.color = stroke.color.gamma_multiply(alpha);
                stroke
            }))
            .shadow_style(self.shadow.map(|mut shadow| {
                shadow.color = shadow.color.gamma_multiply(alpha);
                shadow
            }));
        texture.map_or(surface, |id| surface.backdrop_texture(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GlassDropdownPopup, GlassPopupSizing, place_glass_popup};
    use egui::{Align, CentralPanel, RawInput, Shape, pos2, vec2};

    #[test]
    fn constrained_measurement_never_rounds_past_either_safe_margin() {
        let host = Rect::from_min_size(pos2(28., 14.), vec2(157.3, 97.7));
        let limits = GlassPopupSizing::default().constrained(host, 1.5);
        assert!((limits.maximum() * 1.5 - vec2(199., 110.)).length() < 1e-4);
        assert_eq!(limits.measure(vec2(20., 300.)), limits.maximum());
        let empty = GlassPopupSizing::default().constrained(Rect::NOTHING, 0.);
        assert_eq!(empty.maximum(), egui::Vec2::ZERO);
    }

    #[test]
    fn a_live_dropdown_reports_the_measured_surface_and_paints_an_opaque_fallback() {
        let ctx = Context::default();
        let colors = Colors::platform_dynamic(false);
        colors.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let host = Rect::from_min_size(pos2(34., 30.), vec2(328., 380.));
        let anchor = Rect::from_min_size(pos2(270., 309.), vec2(40., 32.));
        let sizing = GlassPopupSizing {
            max_height: 116.,
            ..Default::default()
        };
        let expected = place_glass_popup(
            anchor,
            host,
            vec2(222., 116.),
            Align::Max,
            false,
            sizing.safe_margin,
        );
        assert!(!expected.align_top);
        let mut frames = Vec::new();
        let mut output = None;
        for _ in 0..2 {
            output = Some(ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let button = ui.button("Menu");
                    let visuals = GlassPopupVisuals {
                        alpha: 0.25,
                        stroke: None,
                        shadow: None,
                        container_color: Color32::GREEN,
                        ..GlassPopupVisuals::of(ui)
                    };
                    let _ = GlassDropdownPopup::new(&button)
                        .open(true)
                        .sizing(sizing)
                        .width(222.)
                        .window_bounds(host)
                        .value_anchor(anchor)
                        .corner_radius(19.)
                        .surface_with(|frame| {
                            frames.push(frame);
                            let request = visuals.material_request(ctx, frame, true);
                            assert_eq!(request.style, visuals.style);
                            let r = request.request;
                            assert!(r.right_to_left && !r.shading);
                            assert_eq!(r.alpha, 0.25);
                            assert_eq!(r.rect, frame.rect);
                            assert_eq!(r.shape, GlassShape::new(19.));
                            let tint = r.material.layers().nth(2).unwrap();
                            assert_eq!(tint.mode, GlassColorBlendMode::SrcOver);
                            assert_eq!(tint.srgba[3], 184);
                            visuals.surface(None)
                        })
                        .show_content(|ui| ui.set_min_height(400.));
                });
            }));
        }
        let frame = frames.last().unwrap();
        assert_eq!(frame.rect, expected.rect);
        assert_eq!(frame.corner_radius, 19.);
        fn green(shape: &Shape) -> bool {
            match shape {
                Shape::Vec(parts) => parts.iter().any(green),
                Shape::Path(path) => path.fill == Color32::GREEN,
                _ => false,
            }
        }
        assert!(output.unwrap().shapes.iter().any(|s| green(&s.shape)));
    }
}
