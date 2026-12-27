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
    Dialog, GlassSurface, Palette,
    easing::{DecelerateEasing, folme_spring},
    geometry::{fill_squircle, squircle_points},
    motion::spring,
    typography::TextStyles,
};
use egui::{
    Align2, Color32, Context, CursorIcon, Frame, Id, InnerResponse, Margin, Modal, Rect, Response,
    ScrollArea, Sense, Shape, Stroke, TextureId, Ui, Vec2, Widget, WidgetInfo, WidgetType,
    emath::TSTransform, text::TextWrapping, vec2,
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
        use GlassDialogButtonRole::{Destructive, Normal, Primary};
        let ink = p.on_background.to_opaque();
        let tonal = ink.gamma_multiply_u8(if p.dark { 36 } else { 15 });
        let error = if p.dark {
            Color32::from_rgb(0xf1, 0x25, 0x22)
        } else {
            Color32::from_rgb(0xe9, 0x46, 0x34)
        };
        let (enabled, disabled) = match role {
            Normal => (
                ink.gamma_multiply(if p.dark { 0.8 } else { 0.9 }),
                ink.gamma_multiply(0.38),
            ),
            Primary => (p.on_primary, p.disabled_on_primary_button),
            Destructive => (error, error.gamma_multiply(0.3)),
        };
        GlassDialogButtonColors {
            color: if role == Primary { p.primary } else { tonal },
            content_color: enabled,
            disabled_color: if role == Primary {
                p.disabled_primary
            } else {
                tonal
            },
            disabled_content_color: disabled,
        }
    }

    pub fn pressed_color(p: Palette) -> Color32 {
        p.on_background
            .to_opaque()
            .gamma_multiply_u8(if p.dark { 36 } else { 31 })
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
        let p = Palette::of(ui);
        let colors = self
            .colors
            .unwrap_or_else(|| D::button_colors(p, self.role));
        let (fill, ink) = if crate::nav::paint_enabled(ui) {
            (colors.color, colors.content_color)
        } else {
            (colors.disabled_color, colors.disabled_content_color)
        };
        let text = TextStyles::default().button;
        let mut job = text.layout_job(ui, self.label, ink, f32::INFINITY);
        let limit = self
            .width
            .unwrap_or(f32::INFINITY)
            .max(self.minimum.x)
            .min(ui.available_width())
            .max(1.);
        let pad = self.margin.x.min((limit * 0.25).max(0.));
        job.wrap = TextWrapping::truncate_at_width((limit - 2. * pad).max(1.));
        let label = ui.painter().layout_job(job);
        let natural = label.size() + self.margin * 2.;
        let size = vec2(
            self.width
                .unwrap_or(natural.x)
                .max(self.minimum.x)
                .min(limit),
            natural.y.max(self.minimum.y),
        );
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });
        let cropped = label.elided;
        let painter = ui.painter();
        fill_squircle(painter, rect, self.radius, fill);
        let pos = rect.center() - label.size() * 0.5 + vec2(0., text.top_offset(ui));
        ui.painter_at(rect).galley(pos, label, ink);
        if response.enabled() {
            let target = if response.is_pointer_button_down_on() || response.clicked() {
                1.
            } else if response.hovered() {
                0.4
            } else {
                0.
            };
            let alpha = spring(ui, response.id.with("press"), target).clamp(0., 1.);
            if alpha > 0. {
                let tint = self.pressed.unwrap_or_else(|| D::pressed_color(p));
                fill_squircle(painter, rect, self.radius, tint.gamma_multiply(alpha));
            }
            if response.has_focus() {
                painter.add(Shape::closed_line(
                    squircle_points(rect.expand(2.), self.radius + 2.),
                    Stroke::new(1.5_f32, p.primary),
                ));
            }
        }
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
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
    pub const MATERIAL_ALPHA: f32 = 0.72;

    pub fn is_large_screen(size: Vec2) -> bool {
        size.x >= 840. && size.y >= 480.
    }

    pub fn container_color(p: Palette) -> Color32 {
        p.background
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
            alpha: GlassDialogDefaults::MATERIAL_ALPHA,
            stroke: true,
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
    pub fn stroke(mut self, enabled: bool) -> Self {
        self.stroke = enabled;
        self
    }
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.alpha = alpha.clamp(0., 1.);
        }
        self
    }
    fn material(self, ui: &Ui) -> GlassSurface {
        let p = Palette::of(ui);
        let surface = GlassSurface::new()
            .corner_radius(self.radius)
            .shadow(false)
            .stroke(self.stroke && self.backdrop.is_some())
            .content_color(p.on_background);
        if let Some(texture) = self.backdrop {
            surface.backdrop_texture(texture).surface_alpha(self.alpha)
        } else {
            surface.fill(
                self.color
                    .unwrap_or_else(|| GlassDialogDefaults::container_color(p))
                    .to_opaque(),
            )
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

#[derive(Clone, Copy)]
struct Motion {
    open: bool,
    at: f64,
    position: f32,
    velocity: f32,
    dim: f32,
    from: f32,
    dim_from: f32,
    interrupted: bool,
    height: f32,
}

impl Motion {
    fn entering(now: f64, height: f32) -> Self {
        Self {
            open: true,
            at: now,
            position: 0.,
            velocity: 0.,
            dim: 0.,
            from: 0.,
            dim_from: 0.,
            interrupted: false,
            height,
        }
    }

    fn target(&mut self, open: bool, now: f64) {
        if self.open != open {
            self.interrupted = self.position < 0.999;
            self.open = open;
            self.from = self.position;
            self.dim_from = self.dim;
            self.at = now;
        }
    }

    fn advance(&mut self, now: f64, dt: f32, centered: bool, animate: bool) {
        let elapsed = (now - self.at).max(0.) as f32;
        let end = if self.open { 1. } else { 0. };
        let dim_t = (elapsed / 0.10).min(1.);
        self.dim = self.dim_from + (end - self.dim_from) * dim_t;
        if !animate {
            self.position = end;
            self.dim = end;
            self.velocity = 0.;
        } else if centered && !self.open {
            let t = (elapsed / 0.20).min(1.);
            self.position = self.from * (1. - DecelerateEasing::new(1.5).transform(t));
            self.velocity = 0.;
        } else {
            let (ratio, response) = match (self.open, centered) {
                (true, true) => (0.8, 0.3),
                (true, false) => (0.84, 0.3),
                (false, _) => (0.97, if self.interrupted { 0.45 } else { 0.33 }),
            };
            // Analytic damped oscillator. Retain the current velocity on a
            // reversal, including a dismissal during the opening rebound.
            let spec = folme_spring(ratio, response, Some(0.001_f32));
            let omega = spec.stiffness.sqrt();
            let decay = spec.damping_ratio * omega;
            let frequency = (spec.stiffness - decay * decay).sqrt();
            let (s, c) = (frequency * dt).sin_cos();
            let envelope = (-decay * dt).exp();
            let x = self.position - end;
            let v = self.velocity;
            self.position = end + envelope * (x * c + (v + decay * x) * s / frequency);
            self.velocity = envelope * (v * c - (decay * v + spec.stiffness * x) * s / frequency);
            if (self.position - end).abs() < 0.001 && self.velocity.abs() < omega * 0.001 {
                self.position = end;
                self.velocity = 0.;
            }
        }
    }

    fn moving(self) -> bool {
        let end = if self.open { 1. } else { 0. };
        self.position != end || self.dim != end || self.velocity != 0.
    }

    fn scale(self, length_px: f32, back: f32) -> f32 {
        let start = (1. - 60. / length_px.max(1.)).max(0.8);
        (start + (1. - start) * self.position) * (1. - 0.2 * back)
    }
}

#[derive(Clone, Copy)]
struct Stored {
    motion: Motion,
    time: f64,
    back: f32,
    cancel_from: f32,
    cancel_time: f64,
}

impl Stored {
    /// Keep a committed gesture's offset during exit. A cancelled gesture
    /// instead restores both the presentation and scrim over 150 ms.
    fn gesture(&mut self, now: f64, progress: f32, animate: bool) -> f32 {
        if progress > 0. || !animate {
            self.cancel_from = progress;
            self.cancel_time = now;
            self.back = progress;
        } else if self.motion.open && self.back > 0. {
            let t = ((now - self.cancel_time) / 0.15).clamp(0., 1.) as f32;
            self.back = self.cancel_from * (1. - t * t * (3. - 2. * t));
        }
        self.back
    }
}

/// Returned on every frame, including the final frame of a dismissal.
#[derive(Debug)]
pub struct GlassDialogResponse<R> {
    pub inner: Option<R>,
    /// Current bounds after the entrance, dismissal and back transformations.
    pub rect: Option<Rect>,
    /// True on the frame when a click, Escape or the content changed the flag.
    pub dismiss_requested: bool,
    /// True once, when the last visible frame has completed.
    pub finished: bool,
}

/// Adaptive modal dialog. On compact windows it slides up from the lower
/// edge. Windows at least 840 × 480 points use a centered scale and fade.
#[must_use = "Call show every frame, even during dismissal"]
pub struct GlassDialog<'a> {
    title: &'a str,
    id: Id,
    summary: Option<&'a str>,
    title_color: Option<Color32>,
    summary_color: Option<Color32>,
    surface: GlassDialogSurface,
    max_width: f32,
    inside: Vec2,
    outside: Vec2,
    centered: Option<bool>,
    dim_color: Color32,
    before_scrim: Option<fn(&Ui)>,
    dim: bool,
    dismissible: bool,
    back: f32,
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
        use GlassDialogDefaults as D;
        Self {
            title,
            id: Id::new(("miuix_glass_dialog", title)),
            summary: None,
            title_color: None,
            summary_color: None,
            surface: GlassDialogSurface::new(),
            max_width: D::MAX_WIDTH,
            inside: D::INSIDE_MARGIN,
            outside: D::OUTSIDE_MARGIN,
            centered: None,
            dim_color: D::SCRIM_COLOR,
            before_scrim: None,
            dim: true,
            dismissible: true,
            back: 0.,
        }
    }

    pub fn id(mut self, id: Id) -> Self {
        self.id = id;
        self
    }
    pub fn summary(mut self, summary: &'a str) -> Self {
        self.summary = Some(summary);
        self
    }
    pub fn title_color(mut self, color: Color32) -> Self {
        self.title_color = Some(color);
        self
    }
    pub fn summary_color(mut self, color: Color32) -> Self {
        self.summary_color = Some(color);
        self
    }
    pub fn surface(mut self, surface: GlassDialogSurface) -> Self {
        self.surface = surface;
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
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.surface = self.surface.surface_alpha(alpha);
        self
    }
    pub fn max_width(mut self, points: f32) -> Self {
        if points.is_finite() {
            self.max_width = points.max(1.);
        }
        self
    }
    pub fn inside_margin(mut self, margin: Vec2) -> Self {
        if margin.is_finite() {
            self.inside = margin.max(Vec2::ZERO);
        }
        self
    }
    pub fn outside_margin(mut self, margin: Vec2) -> Self {
        if margin.is_finite() {
            self.outside = margin.max(Vec2::ZERO);
        }
        self
    }
    pub fn large_screen(mut self, enabled: bool) -> Self {
        self.centered = Some(enabled);
        self
    }
    pub fn enable_window_dim(mut self, enabled: bool) -> Self {
        self.dim = enabled;
        self
    }
    pub fn dim_color(mut self, color: Color32) -> Self {
        self.dim_color = color;
        self
    }
    /// Mark the end of the backdrop in a renderer which samples the current
    /// draw list. A precomputed backdrop already excludes this dialog's scrim.
    pub fn before_scrim(mut self, capture: fn(&Ui)) -> Self {
        self.before_scrim = Some(capture);
        self
    }
    /// Outside taps and Escape are ignored when disabled. Content can still use `ui.close()`.
    pub fn allow_dismiss(mut self, enabled: bool) -> Self {
        self.dismissible = enabled;
        self
    }
    /// Optional host-provided predictive back gesture. Set the open flag
    /// to false on commitment or return this value to zero on cancellation.
    pub fn back_progress(mut self, fraction: f32) -> Self {
        if fraction.is_finite() {
            self.back = fraction.clamp(0., 1.);
        }
        self
    }

    /// Supply the current visibility flag every frame. The dialog retains
    /// its contents through the exit and removes its own animation state.
    pub fn show<R>(
        self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> GlassDialogResponse<R> {
        let screen = ctx.screen_rect();
        let centered = self
            .centered
            .unwrap_or_else(|| GlassDialogDefaults::is_large_screen(screen.size()));
        let width = (screen.width() - 2. * self.outside.x).clamp(1., self.max_width);
        let max_h = (screen.height() - 2. * self.outside.y)
            .max(1.)
            .min(if centered {
                (screen.height() * 2. / 3.).max(1.)
            } else {
                f32::INFINITY
            });
        let key = self.id.with("motion");
        let now = ctx.input(|i| i.time);
        let animate = ctx.style().animation_time > 0.;
        let mut result = GlassDialogResponse {
            inner: None,
            rect: None,
            dismiss_requested: false,
            finished: false,
        };
        let previous = ctx.data(|data| data.get_temp::<Stored>(key));
        if previous.is_none() && !*open {
            return result;
        }
        let mut stored = previous.unwrap_or_else(|| Stored {
            motion: Motion::entering(now, max_h),
            time: now,
            back: 0.,
            cancel_from: 0.,
            cancel_time: now,
        });
        // Never charge an idle frame interval to a newly requested exit.
        let dt = if stored.motion.open == *open {
            (now - stored.time).max(0.) as f32
        } else {
            0.
        };
        stored.time = now;
        stored.motion.target(*open, now);
        let requested_back = if self.dismissible { self.back } else { 0. };
        let back = stored.gesture(now, requested_back, animate);
        if *open && requested_back == 0. && back > 0. {
            ctx.request_repaint();
        }
        let motion = &mut stored.motion;
        motion.advance(now, dt, centered, animate);
        if !*open && !motion.moving() {
            ctx.data_mut(|d| d.remove::<Stored>(key));
            result.finished = true;
            return result;
        }

        let scrim = if self.dim {
            self.dim_color.gamma_multiply(motion.dim * (1. - back))
        } else {
            Color32::TRANSPARENT
        };
        let align = if centered {
            Align2::CENTER_CENTER
        } else {
            Align2::CENTER_BOTTOM
        };
        let offset = if centered {
            0.
        } else {
            (1. - motion.position + back) * (motion.height + self.outside.y) - self.outside.y
        };
        let area = Modal::default_area(self.id)
            .anchor(align, vec2(0., offset))
            .default_size(vec2(width, max_h))
            .fade_in(false)
            .constrain(false);
        let modal = Modal::new(self.id)
            .area(area)
            .frame(Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                // Record on this modal's own layer, after the page and any
                // lower dialogs, but before dimming the area behind the panel.
                if let Some(capture) = self.before_scrim
                    && self.surface.backdrop.is_some()
                    && self.surface.alpha > 0.
                    && !ui.is_sizing_pass()
                    && (!centered || motion.position > 0.)
                {
                    capture(ui);
                }
                ui.painter().rect_filled(screen, 0., scrim);
                if !*open {
                    ui.disable();
                }
                if centered {
                    ui.multiply_opacity(motion.position.clamp(0., 1.));
                }
                let p = Palette::of(ui);
                ui.set_width(width);
                ui.set_max_height(max_h);
                let layer = ui.layer_id();
                let start = ctx.graphics_mut(|g| g.entry(layer).next_idx());
                let margin = Margin::symmetric(
                    self.inside.x.min((width - 1.) / 2.) as i8,
                    self.inside.y.min((max_h - 1.) / 2.) as i8,
                );
                let available = (max_h - 2. * f32::from(margin.top)).max(1.);
                let panel = self.surface.show(ui, |ui| {
                    Frame::NONE
                        .inner_margin(margin)
                        .show(ui, |ui| {
                            ScrollArea::vertical()
                                .id_salt("dialog_content")
                                .min_scrolled_height(1.)
                                .max_height(available)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    let heading = TextStyles::default();
                                    let title = self.title_color.unwrap_or(p.on_background);
                                    let summary = self.summary_color.unwrap_or_else(|| {
                                        p.on_background.to_opaque().gamma_multiply(0.8)
                                    });
                                    ui.scope(|ui| {
                                        ui.spacing_mut().item_spacing.y = 0.;
                                        for (text, style, color) in [
                                            (self.title, heading.title4, title),
                                            (self.summary.unwrap_or(""), heading.body1, summary),
                                        ] {
                                            if !text.is_empty() {
                                                let mut job = style.layout_job(
                                                    ui,
                                                    text,
                                                    color,
                                                    ui.available_width(),
                                                );
                                                job.halign = egui::Align::Center;
                                                ui.vertical_centered(|ui| {
                                                    ui.label(job);
                                                });
                                                ui.add_space(12.);
                                            }
                                        }
                                    });
                                    content(ui)
                                })
                                .inner
                        })
                        .inner
                });
                let rect = panel.response.rect;
                let scale = if centered {
                    motion.scale(rect.size().max_elem() * ui.pixels_per_point(), back)
                } else {
                    1.
                };
                let shown = if scale != 1. {
                    let transform = TSTransform::new(rect.center().to_vec2() * (1. - scale), scale);
                    // Only transform the panel, never the modal scrim. Correct the
                    // screen-space UVs of the backing texture after scaling.
                    ctx.graphics_mut(|graphics| {
                        let list = graphics.entry(layer);
                        list.transform_range(start, list.next_idx(), transform);
                        if let Some(id) = self.surface.backdrop
                            && screen.is_positive()
                        {
                            list.mutate_shape(start, |shape| {
                                align_backdrop(&mut shape.shape, id, screen)
                            });
                        }
                    });
                    transform.mul_rect(rect)
                } else {
                    rect
                };
                (panel.inner, rect.height(), shown)
            });
        let close = modal.response.should_close() || (self.dismissible && modal.should_close());
        if *open && close {
            *open = false;
            result.dismiss_requested = true;
            motion.target(false, now);
        }
        let (body, height, shown) = modal.inner;
        motion.height = height.max(1.);
        result.inner = Some(body);
        result.rect = Some(shown);
        if !*open && !animate {
            ctx.data_mut(|data| data.remove::<Stored>(key));
            result.finished = true;
            ctx.request_repaint();
        } else {
            if motion.moving() || result.dismiss_requested {
                ctx.request_repaint();
            }
            ctx.data_mut(|data| data.insert_temp(key, stored));
        }
        result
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
    fn adaptive_layout_and_motion_follow_the_dialog_thresholds() {
        assert!(!GlassDialogDefaults::is_large_screen(vec2(839., 900.)));
        assert!(!GlassDialogDefaults::is_large_screen(vec2(850., 479.)));
        assert!(GlassDialogDefaults::is_large_screen(vec2(840., 480.)));
        let mut state = Motion::entering(0., 300.);
        assert_eq!(state.scale(120., 0.), 0.8);
        assert!((state.scale(600., 0.) - 0.9).abs() < 1e-6);
        state.advance(0.05, 0.05, true, true);
        assert!((state.dim - 0.5).abs() < 1e-6);
        assert!(state.position > 0. && state.position < 1.);
        state.advance(1., 0.95, true, true);
        assert!(!state.moving());
        assert!((state.scale(600., 1.) - 0.8).abs() < 1e-6);
        state.target(false, 1.);
        state.advance(1.11, 0.11, true, true);
        assert_eq!(state.dim, 0.);
        assert!(state.moving());
        state.advance(1.21, 0.10, true, true);
        assert!(!state.moving());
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
