// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 GlassDialog.kt, GlassDialogSurface.kt,
// GlassDialogButton.kt and layout/DialogMotion.kt.

//! Modal dialogs that sample one blurred page backdrop for the whole panel.
//! Actions and labels are painted on top without a second blur pass.
//!
//! ```
//! use miuix::glass_dialog::{GlassDialog, GlassDialogButton};
//! # fn demo(ctx: &egui::Context, open: &mut bool, texture: egui::TextureId) {
//! // Call every frame, including while the dialog is closing.
//! GlassDialog::new("Sync complete")
//!     .summary("Your changes are saved.")
//!     .backdrop_texture(texture)
//!     .show(ctx, open, |ui| {
//!         if ui.add(GlassDialogButton::new("Done").primary().width(ui.available_width())).clicked() {
//!             ui.close();
//!         }
//!     });
//! # }
//! ```

use crate::{
    Colors, Dialog, EdgeStroke, GlassSurface, MiuixIndication, Palette,
    geometry::{fill_squircle, squircle_points},
    typography::{TextStyles, paint_galley},
};
use egui::{
    Color32, Context, CursorIcon, Id, InnerResponse, Rect, Response, Shape, Stroke, TextureId, Ui,
    Vec2, Widget, WidgetInfo, WidgetType, emath::GuiRounding, text::TextWrapping, vec2,
};

/// Visual treatment for an action on a shared glass background.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassDialogButtonRole {
    #[default]
    Normal,
    Primary,
    Destructive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlassDialogButtonColors {
    pub color: Color32,
    pub content_color: Color32,
    pub disabled_color: Color32,
    pub disabled_content_color: Color32,
}

pub struct GlassDialogButtonDefaults;

impl GlassDialogButtonDefaults {
    pub const CORNER_RADIUS: f32 = 16.;
    pub const MIN_WIDTH: f32 = 0.;
    pub const MIN_HEIGHT: f32 = 50.;
    pub const INSIDE_MARGIN: Vec2 = Vec2::new(24., 0.);

    pub fn button_colors(p: Palette, role: GlassDialogButtonRole) -> GlassDialogButtonColors {
        Self::scheme_colors(&Colors::from(p), role)
    }

    fn dark(scheme: &Colors) -> bool {
        let [r, g, b, _] = egui::Rgba::from(scheme.background).to_rgba_unmultiplied();
        0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5
    }

    fn scheme_colors(scheme: &Colors, role: GlassDialogButtonRole) -> GlassDialogButtonColors {
        use GlassDialogButtonRole::{Destructive, Normal, Primary};
        let dark = Self::dark(scheme);
        let ink = scheme.on_background.to_opaque();
        let tonal = if !scheme.is_dynamic() {
            ink.gamma_multiply_u8(if dark { 36 } else { 15 })
        } else if dark {
            scheme.secondary_container.to_opaque().gamma_multiply(0.50)
        } else {
            crate::nav::mix_oklab(
                scheme.secondary_container,
                scheme.on_secondary_container,
                0.14,
            )
            .to_opaque()
            .gamma_multiply(0.72)
        };
        let (enabled, disabled) = match role {
            Normal => (
                ink.gamma_multiply(if dark { 0.8 } else { 0.9 }),
                ink.gamma_multiply(0.38),
            ),
            Primary => (scheme.on_primary, scheme.disabled_on_primary_button),
            Destructive => (scheme.error, scheme.error.to_opaque().gamma_multiply(0.3)),
        };
        GlassDialogButtonColors {
            color: if role == Primary {
                scheme.primary
            } else {
                tonal
            },
            content_color: enabled,
            disabled_color: if role == Primary {
                scheme.disabled_primary_button
            } else {
                tonal
            },
            disabled_content_color: disabled,
        }
    }

    pub fn pressed_color(p: Palette) -> Color32 {
        Self::scheme_pressed(&Colors::from(p))
    }

    fn scheme_pressed(scheme: &Colors) -> Color32 {
        scheme
            .on_background
            .to_opaque()
            .gamma_multiply_u8(if Self::dark(scheme) { 36 } else { 31 })
    }
}

/// A glass dialog action. Supports pointer clicks, keyboard focus, Enter and Space.
#[must_use = "Add the button with ui.add(...)"]
pub struct GlassDialogButton<'a> {
    label: &'a str,
    role: GlassDialogButtonRole,
    width: Option<f32>,
    minimum: Vec2,
    margin: Vec2,
    radius: f32,
    colors: Option<GlassDialogButtonColors>,
    pressed: Option<Color32>,
}

impl<'a> GlassDialogButton<'a> {
    pub fn new(label: &'a str) -> Self {
        use GlassDialogButtonDefaults as D;
        Self {
            label,
            role: GlassDialogButtonRole::Normal,
            width: None,
            minimum: vec2(D::MIN_WIDTH, D::MIN_HEIGHT),
            margin: D::INSIDE_MARGIN,
            radius: D::CORNER_RADIUS,
            colors: None,
            pressed: None,
        }
    }
    pub fn role(mut self, role: GlassDialogButtonRole) -> Self {
        self.role = role;
        self
    }
    pub fn primary(self) -> Self {
        self.role(GlassDialogButtonRole::Primary)
    }
    pub fn destructive(self) -> Self {
        self.role(GlassDialogButtonRole::Destructive)
    }
    pub fn width(mut self, points: f32) -> Self {
        self.width = points.is_finite().then_some(points.max(1.));
        self
    }
    pub fn min_width(mut self, points: f32) -> Self {
        if points.is_finite() {
            self.minimum.x = points.max(0.);
        }
        self
    }
    pub fn min_height(mut self, points: f32) -> Self {
        if points.is_finite() {
            self.minimum.y = points.max(0.);
        }
        self
    }
    pub fn corner_radius(mut self, points: f32) -> Self {
        self.radius = points.max(0.);
        self
    }
    pub fn inside_margin(mut self, margin: Vec2) -> Self {
        if margin.is_finite() {
            self.margin = margin.max(Vec2::ZERO);
        }
        self
    }
    pub fn colors(mut self, colors: GlassDialogButtonColors) -> Self {
        self.colors = Some(colors);
        self
    }
    pub fn pressed_color(mut self, color: Color32) -> Self {
        self.pressed = Some(color);
        self
    }
}

impl Widget for GlassDialogButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        use GlassDialogButtonDefaults as D;
        let p = Colors::of(ui);
        let colors = self
            .colors
            .unwrap_or_else(|| D::scheme_colors(&p, self.role));
        let (fill, ink) = if crate::nav::paint_enabled(ui) {
            (colors.color, colors.content_color)
        } else {
            (colors.disabled_color, colors.disabled_content_color)
        };
        // Compose rounds each defaultMinSize and padding constraint before
        // stacking actions. Two half-pixel heights must not share a rounding.
        let (minimum, margin) = if crate::typography::uses_platform_metrics(ui) {
            let scale = ui.pixels_per_point();
            (
                self.minimum.round_to_pixels(scale),
                self.margin.round_to_pixels(scale),
            )
        } else {
            (self.minimum, self.margin)
        };
        let text = TextStyles::of(ui).button;
        let mut job = text.layout_job(ui, self.label, ink, f32::INFINITY);
        let limit = self
            .width
            .unwrap_or(f32::INFINITY)
            .max(minimum.x)
            .min(ui.available_width())
            .max(1.);
        let pad = margin.x.min((limit * 0.25).max(0.));
        job.wrap = TextWrapping::truncate_at_width((limit - 2. * pad).max(1.));
        let label = ui.painter().layout_job(job);
        let natural = label.size() + margin * 2.;
        let size = vec2(
            self.width.unwrap_or(natural.x).max(minimum.x).min(limit),
            natural.y.max(minimum.y),
        );
        let (rect, mut response) =
            ui.allocate_exact_size(size, crate::actions::icon_button_sense(ui));
        crate::controls::cancel_press(ui, &mut response);
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });
        let cropped = label.elided;
        let painter = ui.painter();
        fill_squircle(painter, rect, self.radius, fill);
        // GlassDialogButton supplies the press alpha only. The indication's
        // own hover and focus contributions and release hold still apply.
        let pressed = self.pressed.unwrap_or_else(|| D::scheme_pressed(&p));
        let tint = MiuixIndication {
            color: pressed.to_opaque(),
            press_alpha: f32::from(pressed.a()) / 255.,
            ..Default::default()
        }
        .overlay(ui, &response, false);
        fill_squircle(painter, rect, self.radius, tint);
        let pos = rect.center() - label.size() * 0.5 + text.galley_offset(ui, &label);
        paint_galley(&ui.painter_at(rect), pos, label, ink);
        if response.enabled() {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
            if response.has_focus() {
                painter.add(Shape::closed_line(
                    squircle_points(rect.expand(2.), self.radius + 2.),
                    Stroke::new(1.5_f32, p.primary),
                ));
            }
        }
        if cropped {
            response.on_hover_text(self.label)
        } else {
            response
        }
    }
}

/// Geometry and color defaults from DialogDefaults and GlassDialogDefaults.
pub struct GlassDialogDefaults;

impl GlassDialogDefaults {
    pub const SCRIM_COLOR: Color32 = Color32::from_black_alpha(0x33);
    pub const MAX_WIDTH: f32 = 420.;
    pub const CORNER_RADIUS: f32 = 32.;
    pub const OUTSIDE_MARGIN: Vec2 = Vec2::splat(12.);
    pub const INSIDE_MARGIN: Vec2 = Vec2::splat(24.);
    /// Alpha of the dynamic theme's third tint layer, already applied by
    /// the backdrop renderer. The finished dialog surface is opaque.
    pub const MATERIAL_ALPHA: f32 = 0.72;

    pub fn is_large_screen(size: Vec2) -> bool {
        size.x >= 840. && size.y >= 480.
    }

    pub fn container_color(p: Palette) -> Color32 {
        Colors::from(p).background
    }

    /// Small edge lights follow the actual background luminance.
    pub fn stroke(colors: &Colors) -> EdgeStroke {
        EdgeStroke::small(GlassDialogButtonDefaults::dark(colors))
    }
}

/// Dialog-specific surface. Without a page texture the solid fallback stays opaque.
#[derive(Clone, Copy, Debug)]
#[must_use = "Call show or paint on the surface"]
pub struct GlassDialogSurface {
    backdrop: Option<TextureId>,
    color: Option<Color32>,
    radius: f32,
    alpha: f32,
    stroke: bool,
    stroke_style: Option<EdgeStroke>,
    pub(crate) capture: Option<fn(&egui::Painter, Color32)>,
}

impl Default for GlassDialogSurface {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassDialogSurface {
    pub const fn new() -> Self {
        Self {
            backdrop: None,
            color: None,
            radius: GlassDialogDefaults::CORNER_RADIUS,
            alpha: 1.,
            stroke: true,
            stroke_style: None,
            capture: None,
        }
    }
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.backdrop = Some(texture);
        self
    }
    pub fn container_color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }
    pub fn corner_radius(mut self, points: f32) -> Self {
        self.radius = points.max(0.);
        self
    }
    /// Toggle illumination without forgetting a custom style.
    pub fn stroke(mut self, enabled: bool) -> Self {
        self.stroke = enabled;
        self
    }
    /// Replace the theme's small edge lights or pass `None` to omit them.
    pub fn edge_stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.stroke_style = stroke.into();
        self.stroke = self.stroke_style.is_some();
        self
    }
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.alpha = alpha.clamp(0., 1.);
        }
        self
    }
    pub(crate) fn active_backdrop(self) -> Option<TextureId> {
        self.backdrop.filter(|_| self.alpha > 0.)
    }
    fn material(self, ui: &Ui) -> GlassSurface {
        let p = Colors::of(ui);
        // GlassPanel also paints the requested stroke on the opaque fallback.
        let stroke = self.stroke.then(|| {
            self.stroke_style
                .unwrap_or_else(|| GlassDialogDefaults::stroke(&p))
        });
        let surface = GlassSurface::new()
            .corner_radius(self.radius)
            .shadow(false)
            .edge_stroke(stroke)
            .content_color(p.on_background);
        if let Some(texture) = self.backdrop {
            surface.backdrop_texture(texture).surface_alpha(self.alpha)
        } else {
            surface.fill(self.color.unwrap_or(p.background).to_opaque())
        }
    }
    pub fn paint(self, ui: &Ui, rect: Rect) {
        self.material(ui).paint(ui, rect);
    }
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.material(ui).show(ui, content)
    }
}

/// Build a dialog surface for a standalone overlay or a custom host.
pub fn glass_dialog_surface(backdrop: Option<TextureId>) -> GlassDialogSurface {
    GlassDialogSurface {
        backdrop,
        ..GlassDialogSurface::new()
    }
}

/// The shared dialog response. During dismissal the last captured panel is
/// painted without re-running the content callback or registering input.
pub type GlassDialogResponse<R> = crate::DialogResponse<R>;

/// Adaptive modal dialog. On compact windows it slides up from the lower
/// edge. Windows at least 840 × 480 points use a centered scale and fade.
#[must_use = "Call show every frame, even during dismissal"]
pub struct GlassDialog<'a> {
    host: Dialog<'a>,
    surface: GlassDialogSurface,
    before_scrim: Option<fn(&Ui)>,
}

impl<'a> Dialog<'a> {
    /// Construct the glass presentation of the standard Miuix dialog.
    pub fn glass(title: &'a str) -> GlassDialog<'a> {
        GlassDialog::new(title)
    }
}

impl<'a> GlassDialog<'a> {
    /// Pass an empty string to omit the title. Use a unique id for dynamic or repeated titles.
    pub fn new(title: &'a str) -> Self {
        Self {
            host: Dialog::new(title)
                .id(Id::new(("miuix_glass_dialog", title)))
                .dim_color(GlassDialogDefaults::SCRIM_COLOR),
            surface: GlassDialogSurface::new(),
            before_scrim: None,
        }
    }

    pub fn id(mut self, id: Id) -> Self {
        self.host = self.host.id(id);
        self
    }
    pub fn summary(mut self, summary: &'a str) -> Self {
        self.host = self.host.summary(summary);
        self
    }
    pub fn title_color(mut self, color: Color32) -> Self {
        self.host = self.host.title_color(color);
        self
    }
    pub fn summary_color(mut self, color: Color32) -> Self {
        self.host = self.host.summary_color(color);
        self
    }
    pub fn surface(mut self, surface: GlassDialogSurface) -> Self {
        self.surface = GlassDialogSurface {
            capture: self.surface.capture,
            ..surface
        };
        self
    }
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.surface = self.surface.backdrop_texture(texture);
        self
    }
    pub fn container_color(mut self, color: Color32) -> Self {
        self.surface = self.surface.container_color(color);
        self
    }
    pub fn corner_radius(mut self, points: f32) -> Self {
        self.surface = self.surface.corner_radius(points);
        self
    }
    pub fn stroke(mut self, enabled: bool) -> Self {
        self.surface = self.surface.stroke(enabled);
        self
    }
    /// Override the dialog's edge lights or disable them with `None`.
    pub fn edge_stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.surface = self.surface.edge_stroke(stroke);
        self
    }
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.surface = self.surface.surface_alpha(alpha);
        self
    }
    pub fn max_width(mut self, points: f32) -> Self {
        if points.is_finite() {
            self.host = self.host.max_width(points.max(1.));
        }
        self
    }
    pub fn inside_margin(mut self, margin: Vec2) -> Self {
        if margin.is_finite() {
            self.host = self.host.inside_margin(margin);
        }
        self
    }
    pub fn outside_margin(mut self, margin: Vec2) -> Self {
        if margin.is_finite() {
            self.host = self.host.outside_margin(margin);
        }
        self
    }
    /// Apply the top safe area and bottom system bar or keyboard inset.
    pub fn window_insets(mut self, top: f32, bottom: f32) -> Self {
        self.host = self.host.window_insets(top, bottom);
        self
    }
    pub fn horizontal_insets(mut self, left: f32, right: f32) -> Self {
        self.host = self.host.horizontal_insets(left, right);
        self
    }
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.host = self.host.default_window_insets_padding(enabled);
        self
    }
    /// Disable when the content has its own scroll viewport and pinned actions.
    pub fn scrollable(mut self, enabled: bool) -> Self {
        self.host = self.host.scrollable(enabled);
        self
    }
    pub fn min_body_height(mut self, points: f32) -> Self {
        self.host = self.host.min_body_height(points);
        self
    }
    pub fn large_screen(mut self, enabled: bool) -> Self {
        self.host = self.host.large_screen(enabled);
        self
    }
    pub fn enable_window_dim(mut self, enabled: bool) -> Self {
        self.host = self.host.enable_window_dim(enabled);
        self
    }
    pub fn dim_color(mut self, color: Color32) -> Self {
        self.host = self.host.dim_color(color);
        self
    }
    /// Mark the end of the backdrop in a renderer which samples the current
    /// draw list. A precomputed backdrop already excludes this dialog's scrim.
    pub fn before_scrim(mut self, capture: fn(&Ui)) -> Self {
        self.before_scrim = Some(capture);
        self.surface.capture = None;
        self
    }
    /// Capture the page and apply this frame's premultiplied scrim to the
    /// blur input with SrcAtop. Also called during an animated exit. Replaces
    /// the static marker supplied by [Self::before_scrim].
    pub fn capture_backdrop(mut self, capture: fn(&egui::Painter, Color32)) -> Self {
        self.before_scrim = None;
        self.surface.capture = Some(capture);
        self
    }
    /// Outside taps, Escape and Back are ignored when disabled. Content can still use `ui.close()`.
    pub fn allow_dismiss(mut self, enabled: bool) -> Self {
        self.host = self.host.allow_dismiss(enabled);
        self
    }
    /// Optional host-provided predictive back gesture. Set the open flag
    /// to false on commitment or return this value to zero on cancellation.
    pub fn back_progress(mut self, fraction: f32) -> Self {
        self.host = self.host.back_progress(fraction);
        self
    }

    /// Select the root viewport (default) or the nearest scaffold for [Self::show_in_ui].
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.host = self.host.render_in_root_scaffold(root);
        self
    }

    /// Like [Self::show], with access to the caller's scaffold for local dialogs.
    pub fn show_in_ui<R>(
        self,
        ui: &Ui,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> GlassDialogResponse<R> {
        self.host
            .glass_surface(self.surface, self.before_scrim)
            .show_in_ui(ui, open, content)
    }

    /// Supply the current visibility flag every frame. The dialog retains
    /// its contents through the exit and removes its own animation state.
    pub fn show<R>(
        self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> GlassDialogResponse<R> {
        self.host
            .glass_surface(self.surface, self.before_scrim)
            .show_open(ctx, open, content)
    }
}

pub(crate) fn align_backdrop(shape: &mut Shape, texture: TextureId, screen: Rect) {
    match shape {
        Shape::Mesh(mesh) if mesh.texture_id == texture => {
            for v in &mut std::sync::Arc::make_mut(mesh).vertices {
                v.uv = ((v.pos - screen.min) / screen.size()).to_pos2();
            }
        }
        Shape::Vec(shapes) => {
            for child in shapes {
                align_backdrop(child, texture, screen);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Event, Modifiers, PointerButton, Pos2, RawInput};

    #[test]
    fn roles_match_the_light_and_dark_actions() {
        use GlassDialogButtonRole::{Destructive, Normal, Primary};
        for p in [Palette::LIGHT, Palette::DARK] {
            let color = |role| GlassDialogButtonDefaults::button_colors(p, role);
            let tonal = color(Normal);
            let primary = color(Primary);
            let destructive = color(Destructive);
            assert_eq!(tonal.color.a(), if p.dark { 36 } else { 15 });
            assert_eq!(tonal.color, tonal.disabled_color);
            assert_eq!(primary.color, p.primary);
            assert_eq!(primary.disabled_color, p.disabled_primary);
            assert_eq!(primary.disabled_content_color, p.disabled_on_primary_button);
            assert_eq!(destructive.color, tonal.color);
            assert_eq!(
                destructive.content_color,
                if p.dark {
                    Color32::from_rgb(241, 37, 34)
                } else {
                    Color32::from_rgb(233, 70, 52)
                }
            );
            assert_eq!(
                GlassDialogButtonDefaults::pressed_color(p).a(),
                if p.dark { 36 } else { 31 }
            );
        }
    }

    #[test]
    fn actions_use_the_dynamic_tonal_fill_error_and_disabled_button_roles() {
        use GlassDialogButtonRole::{Destructive, Normal, Primary};
        for dark in [false, true] {
            let mut scheme = Colors::platform_dynamic(dark);
            scheme.error = Color32::GREEN;
            scheme.disabled_primary_button = Color32::RED;
            let color = |role| GlassDialogButtonDefaults::scheme_colors(&scheme, role);
            let tonal = color(Normal);
            assert_eq!(tonal.color.a(), if dark { 128 } else { 184 });
            assert_eq!(tonal.disabled_color, tonal.color);
            assert_eq!(color(Destructive).content_color, Color32::GREEN);
            assert_eq!(color(Primary).disabled_color, Color32::RED);
        }
    }

    fn input(size: Vec2, time: f64, events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(time),
            events,
            ..Default::default()
        }
    }

    fn click(pos: Pos2) -> Vec<Event> {
        let press = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos), press(true), press(false)]
    }

    #[test]
    fn button_keeps_minimum_height_and_disabled_semantics() {
        let ctx = Context::default();
        let frame = |t, events, enabled| {
            let mut result = None;
            let _ = ctx.run(input(vec2(480., 600.), t, events), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let r = ui.add_enabled(enabled, GlassDialogButton::new("Undo").width(140.));
                    result = Some((r.rect, r.clicked(), r.enabled()));
                });
            });
            result.unwrap()
        };
        let (r, _, _) = frame(0., vec![], true);
        assert_eq!(r.size(), vec2(140., 50.));
        assert!(frame(0.1, click(r.center()), true).1);
        let (_, clicked, enabled) = frame(0.2, click(r.center()), false);
        assert!(!clicked && !enabled);
    }

    #[test]
    fn interrupted_press_cannot_dismiss_the_glass_dialog_on_release() {
        for delayed in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut open = true;
            let mut frame = |time, events| {
                let mut action = None;
                let mut dismissed = false;
                let _ = ctx.run(input(vec2(900., 640.), time, events), |ctx| {
                    let result = GlassDialog::new("Confirm").show(ctx, &mut open, |ui| {
                        let hit = ui.add(GlassDialogButton::new("Exit").destructive());
                        action = Some(hit.rect.center());
                        if hit.clicked() {
                            ui.close();
                        }
                    });
                    dismissed |= result.dismiss_requested;
                });
                (action.unwrap(), dismissed)
            };
            frame(0., vec![]);
            let pos = frame(0.1, vec![]).0;
            let mut down = click(pos);
            let release = down.pop().unwrap();
            assert!(!frame(0.2, down).1);
            let mut interruption = vec![Event::WindowFocused(false), Event::WindowFocused(true)];
            if delayed {
                assert!(!frame(0.21, std::mem::take(&mut interruption)).1);
            }
            interruption.push(release);
            assert!(!frame(0.22, interruption).1);
            assert!(frame(0.3, click(pos)).1);
        }
    }

    #[test]
    fn glass_action_keeps_the_release_tint_and_uses_independent_hover_alpha() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let frame = |time, events| {
            let mut pos = Pos2::ZERO;
            let out = ctx.run(input(vec2(480., 600.), time, events), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let button = GlassDialogButton::new("Exit")
                        .pressed_color(Color32::from_rgba_premultiplied(96, 0, 0, 96));
                    pos = ui.add(button).rect.center();
                });
            });
            let alpha = out.shapes.iter().find_map(|entry| match &entry.shape {
                Shape::Path(path)
                    if path.fill.r() > 0 && path.fill.g() == 0 && path.fill.b() == 0 =>
                {
                    Some(path.fill.a())
                }
                _ => None,
            });
            (pos, alpha)
        };
        let pos = frame(0., vec![]).0;
        assert_eq!(frame(0.1, vec![Event::PointerMoved(pos)]).1, Some(20));
        frame(0.2, click(pos));
        assert_eq!(frame(0.3, vec![Event::PointerGone]).1, Some(96));
        assert_eq!(frame(0.41, vec![]).1, None);
    }

    #[test]
    fn action_rows_round_independently_before_the_dialog_is_measured() {
        for (scale, platform) in [(1.75_f32, true), (1.25, true), (1.75, false)] {
            let ctx = crate::typography::test_metrics_context(platform);
            let mut raw = input(vec2(420., 600.), 0., vec![]);
            raw.viewports
                .entry(raw.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(scale);
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(crate::typography::uses_platform_metrics(ui), platform);
                    ui.spacing_mut().item_spacing.y = 12.;
                    let first = ui.add(GlassDialogButton::new("Open")).rect;
                    let last = ui.add(GlassDialogButton::new("Confirm").primary()).rect;
                    let row = GlassDialogButtonDefaults::MIN_HEIGHT * scale;
                    let expected = if platform { 2. * row.round() } else { 2. * row };
                    assert_eq!(
                        ((last.bottom() - first.top() - 12.) * scale).round(),
                        expected
                    );
                    for action in [first, last] {
                        assert_eq!((2. * action.height() * scale).round(), expected);
                    }
                });
            });
        }
    }

    #[test]
    fn dialog_edge_follows_background_and_preserves_explicit_styles_across_toggles() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(egui::pos2(12., 24.), vec2(200., 120.));
        let path = crate::GlassShape::new(32.).contour(rect, false);
        let reference =
            |stroke| crate::glass_effect::lighting(&path, rect, 1., 1., Some(stroke), None);
        let edge = |surface: GlassDialogSurface| {
            let out = ctx.run(input(vec2(320., 240.), 0., vec![]), |ctx| {
                CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        surface.paint(ui, rect);
                    });
            });
            out.shapes.into_iter().find_map(|entry| {
                let Shape::Vec(parts) = entry.shape else {
                    return None;
                };
                parts.into_iter().find_map(|s| match s {
                    Shape::Mesh(m) if m.texture_id == TextureId::default() => Some(m),
                    _ => None,
                })
            })
        };
        for (gray, dark) in [(187, true), (188, false)] {
            let mut colors = Colors::fixed(!dark);
            colors.background = Color32::from_gray(gray);
            colors.apply(&ctx);
            let small = reference(EdgeStroke::small(dark));
            let custom = EdgeStroke {
                color: Color32::RED,
                ..EdgeStroke::big(dark)
            };
            let expected = reference(custom);
            for texture in [None, Some(TextureId::User(91))] {
                let base = glass_dialog_surface(texture);
                assert_eq!(edge(base).as_deref(), Some(&small));
                let dialog = Dialog::glass("").surface(base).edge_stroke(Some(custom));
                assert_eq!(edge(dialog.surface).as_deref(), Some(&expected));
                let hidden = dialog.stroke(false);
                assert!(edge(hidden.surface).is_none());
                assert_eq!(
                    edge(hidden.stroke(true).surface).as_deref(),
                    Some(&expected)
                );
                assert!(edge(base.edge_stroke(None)).is_none());
                let zero = EdgeStroke {
                    width: 0.,
                    ..custom
                };
                assert!(edge(base.edge_stroke(zero)).is_none());
            }
        }
    }

    #[test]
    fn adaptive_layout_follows_the_dialog_thresholds() {
        assert!(!GlassDialogDefaults::is_large_screen(vec2(839., 900.)));
        assert!(!GlassDialogDefaults::is_large_screen(vec2(850., 479.)));
        assert!(GlassDialogDefaults::is_large_screen(vec2(840., 480.)));
    }

    #[test]
    fn transformed_mesh_samples_screen_coordinates() {
        let id = TextureId::User(10);
        let mut mesh = egui::Mesh::with_texture(id);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: egui::pos2(80., 55.),
            uv: Pos2::ZERO,
            color: Color32::WHITE,
        });
        let mut shape = Shape::mesh(mesh);
        align_backdrop(
            &mut shape,
            id,
            Rect::from_min_size(egui::pos2(30., 5.), vec2(200., 100.)),
        );
        let Shape::Mesh(mesh) = shape else {
            panic!("missing backdrop");
        };
        assert_eq!(mesh.vertices[0].uv, egui::pos2(0.25, 0.5));
    }

    #[test]
    fn reduced_motion_closes_immediately_and_notifies_only_once() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut open = true;
        let mut frame = |time, close| {
            let mut result = None;
            let _ = ctx.run(input(vec2(400., 720.), time, vec![]), |ctx| {
                result = Some(
                    Dialog::glass("Test")
                        .summary("Details")
                        .allow_dismiss(false)
                        .container_color(Color32::WHITE)
                        .corner_radius(44.)
                        .show(ctx, &mut open, |ui| {
                            if close {
                                ui.close();
                            }
                            ui.label("Body");
                            42
                        }),
                );
            });
            result.unwrap()
        };
        frame(0., false);
        let shown = frame(0.1, false);
        assert_eq!(shown.inner, Some(42));
        let rect = shown.rect.unwrap();
        assert!((rect.width() - 376.).abs() < 1.);
        assert!((rect.bottom() - 708.).abs() < 1.);
        let closing = frame(0.2, true);
        assert!(closing.dismiss_requested && closing.finished);
        let hidden = frame(0.3, false);
        assert!(hidden.inner.is_none() && !hidden.finished);
        assert!(!open);
    }

    #[test]
    fn reopening_interrupts_the_exit_and_final_close_finishes_once() {
        let ctx = Context::default();
        let frame = |time, visible| {
            let mut open = visible;
            let mut result = None;
            let _ = ctx.run(input(vec2(900., 640.), time, vec![]), |ctx| {
                result = Some(GlassDialog::new("Save changes").show(ctx, &mut open, |ui| {
                    ui.label("Body");
                }));
            });
            result.unwrap()
        };
        frame(0., true);
        frame(0.6, true);
        assert!(!frame(0.7, false).finished);
        assert!(frame(0.8, true).inner.is_some());
        assert!(frame(1.5, true).inner.is_some());
        frame(1.6, false);
        assert!(frame(1.9, false).finished);
        assert!(!frame(2., false).finished);
    }
}
