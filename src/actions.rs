// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from IconButton.kt, FloatingActionButton.kt and MiuixIndication.kt (Apache-2.0).

//! Miuix-style glyph buttons and adaptive breadcrumb navigation.
//!
//! Buttons use egui's native click sense for pointer, Enter and Space
//! activation. All widgets respect `Ui::add_enabled` and disabled scopes.
//! Use a Miuix vector symbol, a font glyph, or a custom content slot.

use crate::{
    Squircle, Symbol,
    easing::folme_spring,
    geometry::squircle_points_with_extension,
    press_feedback::{Motion, PressInput},
    theme::Palette,
};
use egui::{
    Align2, Color32, CursorIcon, Direction, FontId, Layout, Rect, Response, Sense, Shape,
    StrokeKind, Ui, UiBuilder, Vec2, Widget, WidgetInfo, WidgetType, vec2,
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
pub type IconButton<'a, C = fn(&mut Ui)> = GlyphButton<'a, false, C>;

/// A circular primary action button with a default diameter of 60 points.
pub type FloatingActionButton<'a, C = fn(&mut Ui)> = GlyphButton<'a, true, C>;

#[derive(Clone, Copy, Debug)]
pub(crate) enum FaceContent<'a, C> {
    Icon(ButtonIcon<'a>),
    Custom(C),
}

/// Shared implementation of the two glyph button variants.
#[must_use = "Add this widget with ui.add(...)"]
pub struct GlyphButton<'a, const FLOATING: bool, C = fn(&mut Ui)> {
    content: FaceContent<'a, C>,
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
        Self::with_content(label, FaceContent::Icon(ButtonIcon::Glyph(glyph)))
    }

    /// Use the native Miuix vector path at the standard 24 point icon size.
    pub fn symbol(symbol: Symbol, label: &'a str) -> Self {
        Self::with_content(label, FaceContent::Icon(ButtonIcon::Symbol(symbol)))
    }

    /// Center custom content inside the button. The label supplies the
    /// accessible name and tooltip. Icons and text inherit the button tint.
    ///
    /// The slot runs only when visible. Give it a single decorative widget
    /// or use its painter for a composite graphic. The button owns activation.
    ///
    /// ```
    /// # fn example(ui: &mut egui::Ui) {
    /// use miuix::{FloatingActionButton, InfiniteProgressIndicator};
    /// ui.add(FloatingActionButton::custom("Uploading", |ui| {
    ///     let ink = ui.visuals().text_color();
    ///     ui.add(InfiniteProgressIndicator::new().color(ink));
    /// }).shadow_elevation(2.0));
    /// # }
    /// ```
    pub fn custom<C: FnOnce(&mut Ui)>(label: &'a str, content: C) -> GlyphButton<'a, FLOATING, C> {
        GlyphButton::with_content(label, FaceContent::Custom(content))
    }
}

impl<'a, const FLOATING: bool, C> GlyphButton<'a, FLOATING, C> {
    fn with_content(label: &'a str, content: FaceContent<'a, C>) -> Self {
        Self {
            content,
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

impl<C> GlyphButton<'_, true, C> {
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

/// Animated overlay for a press target. Use [crate::Button::indication_style]
/// or [crate::Surface::indication_style] to override an existing control's
/// theme tint. For a custom target use [Self::overlay].
///
/// Sample once per frame with the target's own response. Paint the result
/// between the background and content. A successful release retains the
/// press tint for 200 ms. A cancelled gesture has no release hold.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{Colors, MiuixIndication};
/// let (rect, hit) = ui.allocate_exact_size(egui::vec2(80., 40.), egui::Sense::click());
/// let tint = MiuixIndication::from_colors(Colors::of(ui)).overlay(ui, &hit, false);
/// ui.painter().rect_filled(rect, 8., tint);
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MiuixIndication {
    pub color: Color32,
    pub press_alpha: f32,
    pub hover_alpha: f32,
    pub focus_alpha: f32,
}

impl Default for MiuixIndication {
    fn default() -> Self {
        Self {
            color: Color32::BLACK,
            press_alpha: 20. / 255.,
            hover_alpha: 0.08,
            focus_alpha: 0.08,
        }
    }
}

impl MiuixIndication {
    /// Prefer [Self::from_colors] for a full theme. In a legacy palette,
    /// the surface supplies the background color role.
    pub fn from_palette(p: Palette) -> Self {
        Self::from_colors(p.into())
    }

    /// Match the contrast of the actual background, including scoped colors.
    pub fn from_colors(colors: crate::Colors) -> Self {
        let [r, g, b, _] = egui::Rgba::from(colors.background).to_rgba_unmultiplied();
        let dark = 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5;
        Self {
            color: colors.on_background,
            press_alpha: if dark { 36. / 255. } else { 20. / 255. },
            hover_alpha: if dark { 0.06 } else { 0.08 },
            focus_alpha: if dark { 0.12 } else { 0.08 },
        }
    }

    /// A held target keeps its lighter press tint while a menu is open.
    /// Hover and keyboard focus each contribute independently.
    #[must_use]
    pub fn overlay(self, ui: &Ui, response: &Response, held: bool) -> Color32 {
        Indication::sample_style(ui, response, || self, IndicationSource::Button { held }).0
    }

    fn alpha(self, [pressed, held, hovered, focused]: [bool; 4]) -> f32 {
        let mut alpha = if held {
            20. / 255.
        } else if pressed {
            self.press_alpha
        } else {
            0.
        };
        if hovered {
            alpha += self.hover_alpha;
        }
        if focused {
            alpha += self.focus_alpha;
        }
        if alpha.is_nan() {
            0.
        } else {
            alpha.clamp(0., 1.)
        }
    }
}

// Compose FloatSpringSpec uses a 0.01 displacement threshold. With a
// subcritical spring, the remaining amplitude includes the velocity term.
// Stopping on raw alpha alone would cut a reversing animation short.
fn indication_settled(x: f32, v: f32, damping: f32, stiffness: f32) -> bool {
    let decay = damping * stiffness.sqrt();
    let frequency_sq = stiffness - decay * decay;
    let quadrature = v + x * decay;
    frequency_sq > 0. && quadrature * quadrature <= (0.01 * 0.01 - x * x) * frequency_sq
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Indication {
    motion: Motion,
    active: [bool; 4],
    pointer_origin: Option<egui::Pos2>,
    release: Option<f64>,
    spring: (f32, f32),
}

pub(crate) enum IndicationSource {
    Button { held: bool },
    GlassHeader,
    Preference { held: bool, hovered: bool },
    Toggle { hovered: bool, dragging: bool },
}

impl Indication {
    pub(crate) fn overlay(ui: &Ui, response: &Response, held: bool, p: Palette) -> Color32 {
        Self::sample(ui, response, p, IndicationSource::Button { held }).0
    }

    // A style changes only the ink and target alpha. Both routes use
    // sample_style with the same response id, hold and animation state.
    pub(crate) fn overlay_with_style(
        ui: &Ui,
        response: &Response,
        held: bool,
        palette: Palette,
        style: Option<MiuixIndication>,
    ) -> Color32 {
        match style {
            Some(style) => style.overlay(ui, response, held),
            None => Self::overlay(ui, response, held, palette),
        }
    }

    pub(crate) fn overlay_with_hover(
        ui: &Ui,
        response: &Response,
        held: bool,
        p: Palette,
        hovered: bool,
    ) -> Color32 {
        Self::sample(
            ui,
            response,
            p,
            IndicationSource::Preference { held, hovered },
        )
        .0
    }

    // Keep the physical press separate from the 200 ms release hold:
    // the track remains tinted while the thumb can already shrink.
    pub(crate) fn sample(
        ui: &Ui,
        response: &Response,
        p: Palette,
        source: IndicationSource,
    ) -> (Color32, bool) {
        let header = matches!(source, IndicationSource::GlassHeader);
        let style = || {
            if header {
                // GlassIconButton.kt uses the header's pressed overlay and
                // suppresses hover, retaining MiuixIndication's focus alpha.
                MiuixIndication {
                    color: if p.dark {
                        Color32::WHITE
                    } else {
                        Color32::BLACK
                    },
                    press_alpha: if p.dark { 0.14 } else { 0.10 },
                    hover_alpha: 0.,
                    ..Default::default()
                }
            } else {
                crate::Colors::installed(ui).map_or_else(
                    || MiuixIndication::from_palette(p),
                    MiuixIndication::from_colors,
                )
            }
        };
        Self::sample_style(ui, response, style, source)
    }

    fn sample_style(
        ui: &Ui,
        response: &Response,
        style: impl FnOnce() -> MiuixIndication,
        source: IndicationSource,
    ) -> (Color32, bool) {
        let (held, hovered, dragging) = match source {
            IndicationSource::Button { held } => (held, response.hovered(), false),
            IndicationSource::GlassHeader => (false, false, false),
            IndicationSource::Preference { held, hovered } => (held, hovered, false),
            IndicationSource::Toggle { hovered, dragging } => (false, hovered, dragging),
        };
        let id = response.id.with("icon.indication");
        let glass_header = matches!(source, IndicationSource::GlassHeader);
        // A navigation shield blocks new interactions but does not remove
        // the outgoing header. Let its completed press finish behind search.
        if !(response.enabled() || glass_header && crate::nav::paint_enabled(ui)) {
            ui.data_mut(|d| d.remove::<Self>(id));
            return (Color32::TRANSPARENT, false);
        }
        // PointerGone clears latest_pos but retains interact_pos for hit
        // testing this frame. End hover without cancelling a completed press.
        let hovered = hovered && ui.input(|i| i.pointer.has_pointer());
        // Most controls in a scrolling settings list have no active indication.
        // Leave those rows out of the press recognizer and animation store.
        let previous = ui.data(|d| d.get_temp::<Self>(id));
        if previous.is_none()
            && !hovered
            && !held
            && !response.has_focus()
            && !response.is_pointer_button_down_on()
            && !response.clicked()
        {
            return (Color32::TRANSPARENT, false);
        }
        let frame = ui.ctx().cumulative_frame_nr();
        let (now, dt, key_up) = ui.input(|i| {
            (
                i.time,
                i.stable_dt,
                i.key_released(egui::Key::Enter) || i.key_released(egui::Key::Space),
            )
        });
        let mut s = previous.unwrap_or_default();
        if s.motion.frame.is_some_and(|last| frame > last + 1) {
            s = Self::default();
        }
        let input = if dragging || !response.enabled() {
            // The thumb or an overlaid page owns this interaction.
            PressInput::default()
        } else {
            PressInput::read(response)
        };
        let held_release = matches!(source, IndicationSource::Button { .. })
            && input.held_release(response, &mut s.pointer_origin);
        let down = s.motion.pressed(input, response.rect, frame);
        // A completed press stays visible for 200 ms. Cancellations, including
        // drags away from the button, do not start a release timer.
        if down {
            s.release = None;
        }
        if response.enabled()
            && (held_release
                || response.clicked_by(egui::PointerButton::Primary)
                || s.motion.tap_frame == Some(frame)
                || (key_up && response.has_focus() && s.active[0] && !down && s.release.is_none()))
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
            hovered,
            response.enabled() && response.has_focus(),
        ];
        if let Some(i) = (0..4).find(|&i| s.active[i] != active[i]) {
            if !matches!(source, IndicationSource::Button { .. }) {
                // Start at play time zero, without integrating the previous interval.
                s.motion.frame = Some(frame);
            }
            if dragging && i == 0 && !active[0] {
                // The switch thumb cancels the track press. MiuixIndication
                // cancels its animation job before starting PressExitSpring
                // at the current alpha, without the incoming press velocity.
                s.motion.velocity = Vec2::ZERO;
            }
            s.spring = match (i < 2, active[i]) {
                (true, true) => (0.99, 0.15),
                (true, false) => (0.99, 0.30),
                (false, true) => (1., 0.6),
                (false, false) => (0.96, 0.2),
            };
        }
        s.active = active;
        // Resolve scoped colors and linear luminance only for active rows.
        let style = style();
        let target = vec2(style.alpha(active), 0.);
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
                if indication_settled(m.position.x - target.x, m.velocity.x, damping, stiffness) {
                    m.position = target;
                    m.velocity = Vec2::ZERO;
                }
            }
        }
        m.frame = Some(frame);
        if m.position != target || m.velocity != Vec2::ZERO {
            ui.ctx().request_repaint();
        }
        if !active.contains(&true) && m.position == Vec2::ZERO && m.velocity == Vec2::ZERO {
            ui.data_mut(|d| d.remove::<Self>(id));
            return (Color32::TRANSPARENT, false);
        }
        ui.data_mut(|d| d.insert_temp(id, s));
        (
            style
                .color
                .gamma_multiply(s.motion.position.x.clamp(0., 1.)),
            down,
        )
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
            Squircle::of(ui).fill(&painter, face, radius, color);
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

pub(crate) fn icon_button_sense(ui: &Ui) -> Sense {
    // egui's directional focus search runs at the end of the pass. A disabled
    // click target would keep its previously focusable ID in that search,
    // even after surrender_focus. Hover preserves allocation and skips it.
    if ui.is_enabled() {
        Sense::click()
    } else {
        Sense::hover()
    }
}

pub(crate) fn button_content_ui(ui: &mut Ui, face: Rect, ink: Color32) -> Ui {
    let direction = if crate::controls::reading_rtl(ui) {
        Direction::RightToLeft
    } else {
        Direction::LeftToRight
    };
    let mut body = ui.new_child(
        UiBuilder::new()
            .id_salt(ui.next_auto_id())
            .max_rect(face)
            .layout(Layout::centered_and_justified(direction))
            .ui_stack_info(crate::text::content_scope()),
    );
    body.shrink_clip_rect(face);
    body.style_mut().interaction.selectable_labels = false;
    body.visuals_mut().override_text_color = Some(ink);
    body
}

fn paint_content(
    ui: &mut Ui,
    face: Rect,
    radius: f32,
    ink: Color32,
    content: impl FnOnce(&mut Ui),
) {
    let mut body = button_content_ui(ui, face, ink);
    // Only the content is clipped. The shadow, indication and focus ring
    // are already painted, and interior widgets keep their native shapes.
    let first = (radius > 0.).then(|| ui.painter().add(Shape::Noop));
    content(&mut body);
    if let Some(first) = first {
        let extension = if radius >= face.size().min_elem() * 0.5 {
            1.
        } else {
            Squircle::of(ui).extension()
        };
        let path = squircle_points_with_extension(face, radius, extension);
        crate::material::clip::surface(ui, first, face, &path);
    }
}

impl<const FLOATING: bool, C: FnOnce(&mut Ui)> Widget for GlyphButton<'_, FLOATING, C> {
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
            let response = ui.allocate_exact_size(size, Sense::hover()).1;
            if matches!(self.content, FaceContent::Custom(_)) {
                ui.skip_ahead_auto_ids(1);
            }
            return response;
        }
        let (rect, mut response) = ui.allocate_exact_size(size, icon_button_sense(ui));
        // Filter before semantics and indication. A synthesized release can
        // arrive one frame after cancellation and must not start the hold.
        crate::controls::cancel_press(ui, &mut response);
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
            match self.content {
                FaceContent::Custom(content) => paint_content(ui, rect, radius, fg, content),
                FaceContent::Icon(ButtonIcon::Symbol(symbol)) => {
                    let size = 24_f32.min(side);
                    symbol.paint_button(
                        ui,
                        &ui.painter_at(rect),
                        Rect::from_center_size(rect.center(), Vec2::splat(size)),
                        fg,
                    );
                }
                FaceContent::Icon(ButtonIcon::Glyph(glyph)) => {
                    ui.painter_at(rect).text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        glyph,
                        FontId::proportional(side * if FLOATING { 0.46 } else { 0.52 }),
                        fg,
                    );
                }
            }
        } else if matches!(self.content, FaceContent::Custom(_)) {
            // Reserve the child UI's ID without building it or scheduling
            // hidden animations. Sibling IDs remain stable while scrolling.
            ui.skip_ahead_auto_ids(1);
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
