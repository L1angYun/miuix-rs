// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from IconButton.kt, FloatingActionButton.kt and MiuixIndication.kt (Apache-2.0).

//! Miuix-style glyph buttons and adaptive breadcrumb navigation.
//!
//! Buttons use egui's native click sense for pointer, Enter and Space
//! activation. All widgets respect `Ui::add_enabled` and disabled scopes.
//! Use a Miuix vector symbol or a glyph in the application's proportional font.

use crate::{
    Symbol,
    easing::folme_spring,
    geometry::fill_squircle,
    press_feedback::{Motion, PressInput},
    theme::Palette,
};
use egui::{
    Align2, Color32, CursorIcon, FontId, Rect, Response, Sense, StrokeKind, Ui, Vec2, Widget,
    WidgetInfo, WidgetType, vec2,
};

/// Accept either a native Miuix vector symbol or an application font glyph.
#[derive(Clone, Copy, Debug)]
pub enum ButtonIcon<'a> {
    Symbol(Symbol),
    Glyph(&'a str),
}

impl From<Symbol> for ButtonIcon<'_> {
    fn from(symbol: Symbol) -> Self {
        Self::Symbol(symbol)
    }
}

impl<'a> From<&'a str> for ButtonIcon<'a> {
    fn from(glyph: &'a str) -> Self {
        Self::Glyph(glyph)
    }
}

/// A compact, circular icon button with a default diameter of 40 points.
pub type IconButton<'a> = GlyphButton<'a, false>;

/// A circular primary action button with a default diameter of 60 points.
pub type FloatingActionButton<'a> = GlyphButton<'a, true>;

/// Shared implementation of the two glyph button variants.
#[must_use = "Add this widget with ui.add(...)"]
pub struct GlyphButton<'a, const FLOATING: bool> {
    icon: ButtonIcon<'a>,
    label: &'a str,
    primary: bool,
    ink: Option<Color32>,
    size: Vec2,
    fill: Option<Color32>,
    radius: Option<f32>,
    elevation: f32,
    held: bool,
}

impl<'a, const FLOATING: bool> GlyphButton<'a, FLOATING> {
    /// Creates a button with a visible glyph and an accessible name.
    pub fn new(glyph: &'a str, label: &'a str) -> Self {
        Self {
            icon: ButtonIcon::Glyph(glyph),
            label,
            primary: FLOATING,
            ink: None,
            size: Vec2::splat(if FLOATING { 60.0 } else { 40.0 }),
            fill: None,
            radius: None,
            elevation: if FLOATING { 4. } else { 0. },
            held: false,
        }
    }

    /// Use the native Miuix vector path at the standard 24 point icon size.
    pub fn symbol(symbol: Symbol, label: &'a str) -> Self {
        Self {
            icon: ButtonIcon::Symbol(symbol),
            ..Self::new("", label)
        }
    }

    /// Override the enabled icon tint, e.g. for buttons inside a colored toolbar.
    pub fn content_color(mut self, ink: Color32) -> Self {
        self.ink = Some(ink);
        self
    }

    /// Override the face color. An ordinary icon button is transparent by default.
    pub fn background_color(mut self, color: Color32) -> Self {
        self.fill = Some(color);
        self
    }

    /// Round the corners of a non-circular face in logical points.
    pub fn corner_radius(mut self, radius: f32) -> Self {
        if radius.is_finite() {
            self.radius = Some(radius.max(0.));
        }
        self
    }

    /// Retain the pressed indication, for example while a menu is open.
    pub fn hold_down(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    /// Uses the theme's primary background and contrasting foreground.
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// Sets the diameter of the button face in points.
    /// Non-finite values are ignored. Negative sizes collapse to zero.
    pub fn size(mut self, size: f32) -> Self {
        if size.is_finite() {
            self.size = Vec2::splat(size.max(0.0));
        }
        self
    }

    /// Set the requested width independently of the height.
    pub fn min_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.size.x = width.max(0.);
        }
        self
    }

    /// Set the requested height independently of the width.
    pub fn min_height(mut self, height: f32) -> Self {
        if height.is_finite() {
            self.size.y = height.max(0.);
        }
        self
    }
}

impl GlyphButton<'_, true> {
    /// Override the floating button's primary fill, including transparent fills.
    pub fn container_color(self, color: Color32) -> Self {
        self.background_color(color)
    }

    /// Floating buttons use four points of elevation. Zero disables the shadow.
    pub fn shadow_elevation(mut self, points: f32) -> Self {
        if points.is_finite() {
            self.elevation = points.max(0.);
        }
        self
    }
}

fn fitted_edge(size: f32, available: Vec2) -> f32 {
    size.min(available.x).min(available.y).max(0.0)
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Indication {
    motion: Motion,
    active: [bool; 4],
    release: Option<f64>,
    spring: (f32, f32),
}

impl Indication {
    pub(crate) fn overlay(ui: &Ui, response: &Response, held: bool, p: Palette) -> Color32 {
        let id = response.id.with("icon.indication");
        if !response.enabled() {
            ui.data_mut(|d| d.remove::<Self>(id));
            return Color32::TRANSPARENT;
        }
        let frame = ui.ctx().cumulative_frame_nr();
        let (now, dt, key_up) = ui.input(|i| {
            (
                i.time,
                i.stable_dt,
                i.key_released(egui::Key::Enter) || i.key_released(egui::Key::Space),
            )
        });
        let mut s = ui.data(|d| d.get_temp::<Self>(id)).unwrap_or_default();
        if s.motion.frame.is_some_and(|last| frame > last + 1) {
            s = Self::default();
        }
        let down = s
            .motion
            .pressed(PressInput::read(response), response.rect, frame);
        // A completed press stays visible for 200 ms. Cancellations, including
        // drags away from the button, do not start a release timer.
        if down {
            s.release = None;
        }
        if response.clicked_by(egui::PointerButton::Primary)
            || s.motion.tap_frame == Some(frame)
            || (key_up && response.has_focus() && s.active[0] && !down && s.release.is_none())
        {
            s.release = Some(now + 0.2);
        }
        if let Some(end) = s.release {
            if end > now {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(end - now));
            } else {
                s.release = None;
            }
        }
        let active = [
            down || s.release.is_some(),
            held,
            response.hovered(),
            response.has_focus(),
        ];
        if let Some(i) = (0..4).find(|&i| s.active[i] != active[i]) {
            s.spring = match (i < 2, active[i]) {
                (true, true) => (0.99, 0.15),
                (true, false) => (0.99, 0.30),
                (false, true) => (1., 0.6),
                (false, false) => (0.96, 0.2),
            };
        }
        s.active = active;
        let [pressed, held, hover, focus] = active;
        let mut alpha = if held {
            20. / 255.
        } else if pressed {
            if p.dark { 36. / 255. } else { 20. / 255. }
        } else {
            0.
        };
        if hover {
            alpha += if p.dark { 0.06 } else { 0.08 };
        }
        if focus {
            alpha += if p.dark { 0.12 } else { 0.08 };
        }
        let target = vec2(alpha, 0.);
        let m = &mut s.motion;
        if ui.style().animation_time <= 0. {
            m.position = target;
            m.velocity = Vec2::ZERO;
        } else if m.frame != Some(frame) && (m.position != target || m.velocity != Vec2::ZERO) {
            let (damping, response) = s.spring;
            let stiffness = folme_spring::<f32>(damping, response, None).stiffness;
            if damping == 1. {
                // Critical damping is the zero-frequency limit of Motion::advance.
                let w = stiffness.sqrt();
                let x = m.position - target;
                let b = m.velocity + x * w;
                let decay = (-w * dt).exp();
                m.position = target + (x + b * dt) * decay;
                m.velocity = (m.velocity - b * (w * dt)) * decay;
                if (m.position - target).length_sq() < 1e-6
                    && m.velocity.length_sq() < 1e-6 * stiffness
                {
                    m.position = target;
                    m.velocity = Vec2::ZERO;
                }
            } else {
                m.advance(target, dt, damping, stiffness);
            }
        }
        m.frame = Some(frame);
        if m.position != target || m.velocity != Vec2::ZERO {
            ui.ctx().request_repaint();
        }
        ui.data_mut(|d| d.insert_temp(id, s));
        p.on_background
            .gamma_multiply(s.motion.position.x.clamp(0., 1.))
    }
}

fn paint_face(
    ui: &Ui,
    response: &Response,
    face: Rect,
    radius: f32,
    background: Color32,
    foreground: Color32,
    overlay: Color32,
) {
    let edge = face.size().min_elem();
    let radius = radius.min(face.width().min(face.height()) * 0.5);
    let painter = ui.painter_at(face);

    let fill = |color| {
        if face.width() == face.height() && radius >= face.width() * 0.5 {
            painter.circle_filled(face.center(), radius, color);
        } else if radius >= edge * 0.5 {
            painter.rect_filled(face, radius, color);
        } else {
            fill_squircle(&painter, face, radius, color);
        }
    };
    if background.a() > 0 {
        fill(background);
    }
    if overlay.a() > 0 {
        fill(overlay);
    }
    if response.enabled() && response.has_focus() && edge > 6.0 {
        painter.rect_stroke(
            face.shrink(1.5),
            (radius - 1.5).max(0.0),
            (1.5, foreground),
            StrokeKind::Inside,
        );
    }
}

impl<const FLOATING: bool> Widget for GlyphButton<'_, FLOATING> {
    fn ui(self, ui: &mut Ui) -> Response {
        let mut available = ui.available_size();
        // A plain horizontal egui row starts at interact_size.y (usually
        // 18pt) and grows to fit its children. Explicit slot bounds still win.
        if ui.layout().is_horizontal() && available.y == ui.spacing().interact_size.y {
            available.y = self.size.y;
        }
        let size = if self.size.x == self.size.y {
            Vec2::splat(fitted_edge(self.size.x, available))
        } else {
            self.size.min(available).max(Vec2::ZERO)
        };
        let side = size.min_elem();
        if side < 4. {
            return ui.allocate_exact_size(size, Sense::hover()).1;
        }
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });

        if ui.is_rect_visible(rect) {
            let p = Palette::of(ui);
            let (bg, fg) = if !response.enabled() {
                (
                    if self.primary {
                        p.disabled
                    } else {
                        Color32::TRANSPARENT
                    },
                    p.disabled_text,
                )
            } else if self.primary {
                (p.primary, self.ink.unwrap_or(p.on_primary))
            } else {
                (Color32::TRANSPARENT, self.ink.unwrap_or(p.on_surface))
            };
            let radius = self
                .radius
                .unwrap_or(if FLOATING { side * 0.5 } else { 40. });
            if self.elevation > 0. && response.enabled() {
                ui.painter().add(crate::toolbar::shadow(
                    rect,
                    radius,
                    self.elevation * 2.5,
                    26,
                ));
            }
            let overlay = Indication::overlay(ui, &response, self.held, p);
            paint_face(
                ui,
                &response,
                rect,
                radius,
                self.fill.unwrap_or(bg),
                fg,
                overlay,
            );
            let painter = ui.painter_at(rect);
            match self.icon {
                ButtonIcon::Symbol(symbol) => {
                    let size = 24_f32.min(side);
                    symbol.paint(
                        &painter,
                        Rect::from_center_size(rect.center(), Vec2::splat(size)),
                        fg,
                    );
                }
                ButtonIcon::Glyph(glyph) => {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        glyph,
                        FontId::proportional(side * if FLOATING { 0.46 } else { 0.52 }),
                        fg,
                    );
                }
            }
        }
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(self.label)
    }
}

mod breadcrumb;
pub use breadcrumb::{
    BreadcrumbBar, BreadcrumbBarColors, BreadcrumbBarState, BreadcrumbItem, join_to_path,
};

#[cfg(test)]
use egui::pos2;

#[cfg(test)]
mod button_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_buttons_keep_upstream_diameters_and_accessible_hit_rects() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let icon = ui.add(IconButton::symbol(Symbol::Edit, "Edit"));
                let fab = ui.add(FloatingActionButton::symbol(Symbol::Link, "GitHub"));
                assert_eq!(icon.rect.size(), Vec2::splat(40.));
                assert_eq!(fab.rect.size(), Vec2::splat(60.));
                assert!(!icon.rect.intersects(fab.rect));
                assert!(icon.sense.senses_click() && fab.sense.senses_click());
            });
        });
    }

    #[test]
    fn button_respects_both_available_dimensions() {
        assert_eq!(fitted_edge(64.0, vec2(90.0, 24.0)), 24.0);
        assert_eq!(fitted_edge(40.0, vec2(18.0, 80.0)), 18.0);
        assert_eq!(fitted_edge(40.0, vec2(-2.0, 80.0)), 0.0);
    }
}
