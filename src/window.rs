// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 MiuixCaptionBar.kt, MiuixCaptionButton.kt
// and CaptionButton{Minimize,Maximize,Close}.kt.

//! Window captions with host-controlled window actions and portable vector icons.
//!
//! ```
//! use miuix::{MiuixCaptionBar, WindowAction};
//!
//! fn caption(ui: &mut egui::Ui, maximized: bool) -> Option<WindowAction> {
//!     MiuixCaptionBar::new()
//!         .maximized(maximized)
//!         .show(ui, |ui| ui.label("Downloads"))
//!         .and_then(|bar| bar.action)
//! }
//! ```

mod geometry;
pub(crate) mod insets;
pub use geometry::*;
pub use insets::{DisplayCutoutSource, NavSystemCornerSource, WindowInsets};
#[cfg(test)]
mod tests;
use crate::Palette;
use egui::{
    Align, Align2, Color32, FontFamily, FontId, Id, Key, Layout, Painter, PointerButton, Pos2,
    Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, Widget, WidgetInfo, WidgetType,
    vec2,
};

/// Standard caption button width in logical points.
pub const MIUIX_CAPTION_BUTTON_WIDTH: f32 = 46.;

/// Default caption bar and button height in logical points.
pub const MIUIX_CAPTION_BAR_HEIGHT: f32 = 32.;

/// Requests for the window host. No platform operations are performed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowAction {
    Minimize,
    Maximize,
    Restore,
    Close,
    /// Begin moving the window with the primary pointer.
    Drag,
}

impl WindowAction {
    pub const fn maximize_or_restore(maximized: bool) -> Self {
        if maximized {
            Self::Restore
        } else {
            Self::Maximize
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Minimize => "Minimize",
            Self::Maximize => "Maximize",
            Self::Restore => "Restore",
            Self::Close => "Close",
            Self::Drag => "Move window",
        }
    }
}

/// Logical edge occupied by the caption controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptionButtonsAlign {
    Start,
    #[default]
    End,
}

/// Caption interaction and the result of its content closure.
pub struct CaptionResponse<R = ()> {
    pub inner: R,
    pub response: Response,
    pub action: Option<WindowAction>,
}

fn caption_ink(dark: bool) -> Color32 {
    if dark {
        Color32::WHITE
    } else {
        Color32::from_gray(31)
    }
}

fn button_colors(
    dark: bool,
    close: bool,
    enabled: bool,
    hovered: bool,
    pressed: bool,
) -> (Color32, Color32) {
    let tint = |alpha| {
        if dark {
            Color32::from_white_alpha(alpha)
        } else {
            Color32::from_black_alpha(alpha)
        }
    };
    if !enabled {
        return (Color32::TRANSPARENT, tint(97));
    }
    if close && (hovered || pressed) {
        let fill = if pressed {
            Color32::from_rgb(198, 40, 40)
        } else {
            Color32::from_rgb(229, 57, 53)
        };
        return (fill, Color32::WHITE);
    }
    let fill = if pressed {
        tint(if dark { 41 } else { 31 })
    } else if hovered {
        tint(if dark { 20 } else { 15 })
    } else {
        Color32::TRANSPARENT
    };
    (fill, caption_ink(dark))
}

fn paint_icon(
    painter: &Painter,
    rect: Rect,
    ink: Color32,
    action: WindowAction,
    font: Option<&FontFamily>,
) {
    if let Some(font) = font {
        let glyph = match action {
            WindowAction::Minimize => '\u{E921}',
            WindowAction::Maximize => '\u{E922}',
            WindowAction::Restore => '\u{E923}',
            WindowAction::Close => '\u{E8BB}',
            WindowAction::Drag => return,
        };
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::new(10., font.clone()),
            ink,
        );
        return;
    }

    // Coordinates follow the upstream 16-point fallback canvases.
    let point = |x, y| rect.min + vec2(x, y);
    let block = |x, y, w, h| {
        painter.rect_filled(Rect::from_min_size(point(x, y), vec2(w, h)), 0., ink);
    };
    let stroke = Stroke::new(1_f32, ink);
    match action {
        WindowAction::Minimize => block(3., 7.5, 10., 1.),
        WindowAction::Maximize => {
            painter.rect_stroke(
                Rect::from_min_size(point(3.5, 3.5), Vec2::splat(9.)),
                0.,
                stroke,
                StrokeKind::Middle,
            );
        }
        WindowAction::Restore => {
            // Exposed parts of the back window, followed by the hollow front.
            block(5., 3., 8., 1.);
            block(12., 4., 1., 7.);
            block(10., 10., 2., 1.);
            block(5., 4., 1., 2.);
            block(3., 5., 8., 1.);
            block(3., 6., 1., 6.);
            block(10., 6., 1., 6.);
            block(3., 12., 8., 1.);
        }
        WindowAction::Close => {
            painter.line_segment([point(4., 4.), point(12., 12.)], stroke);
            painter.line_segment([point(12., 4.), point(4., 12.)], stroke);
        }
        WindowAction::Drag => {}
    }
}

/// A standalone caption control. Use `ui.add(button).clicked()` to
/// dispatch its action, or [MiuixCaptionBar] for the complete title row.
#[must_use = "Add the caption button to a Ui"]
pub struct MiuixCaptionButton<'a> {
    pub action: WindowAction,
    pub label: &'a str,
    pub size: Vec2,
    pub dark: bool,
    /// Optional registered Segoe Fluent Icons or MDL2-compatible font.
    pub icon_font: Option<&'a FontFamily>,
}

impl MiuixCaptionButton<'_> {
    pub fn new(action: WindowAction, dark: bool) -> Self {
        Self {
            action,
            label: action.label(),
            size: vec2(MIUIX_CAPTION_BUTTON_WIDTH, MIUIX_CAPTION_BAR_HEIGHT),
            dark,
            icon_font: None,
        }
    }
}

impl Widget for MiuixCaptionButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let sense = if self.action == WindowAction::Drag {
            Sense::drag()
        } else {
            Sense::click()
        };
        let (rect, response) = ui.allocate_exact_size(self.size.max(Vec2::ZERO), sense);
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });
        if rect.is_positive() && ui.is_rect_visible(rect) {
            let (fill, ink) = button_colors(
                self.dark,
                self.action == WindowAction::Close,
                response.enabled(),
                response.hovered(),
                response.is_pointer_button_down_on(),
            );
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0., fill);
            let icon = Rect::from_center_size(rect.center(), Vec2::splat(16.));
            paint_icon(&painter, icon, ink, self.action, self.icon_font);
        }
        response
    }
}

/// Register a draggable caption spacer before painting its interactive children.
/// Only the first spacer in each viewport participates in a pass. A primary
/// press over a child belongs to that child for its entire duration.
pub fn window_draggable_area(
    ui: &Ui,
    id: Id,
    rect: Rect,
    maximized: bool,
    can_maximize: bool,
) -> Option<WindowAction> {
    if !ui.is_enabled() || !rect.is_positive() {
        return None;
    }
    let key = Id::new(("miuix::caption-area", ui.ctx().viewport_id()));
    let pass = ui.ctx().cumulative_pass_nr();
    let last = ui.data(|d| d.get_temp::<(u64, Id, Option<Pos2>)>(key));
    if last.is_some_and(|(when, _, _)| when == pass) {
        return None;
    }
    let mut origin = match last {
        Some((when, owner, pos)) if owner == id && when.wrapping_add(1) == pass => pos,
        _ => None,
    };
    // Using click sense here avoids egui assigning the background drag to
    // a click-only child, e.g. an action in the middle of the title bar.
    let background = ui.interact(rect, id, Sense::click() - Sense::focusable_noninteractive());
    let double_click = can_maximize && background.double_clicked_by(PointerButton::Primary);
    let action = ui.input(|input| {
        let p = &input.pointer;
        if !input.focused || input.key_pressed(Key::Escape) || input.multi_touch().is_some() {
            origin = None;
        } else if double_click {
            origin = None;
            return Some(WindowAction::maximize_or_restore(maximized));
        } else if !p.primary_down() || !p.has_pointer() {
            origin = None;
        } else if p.primary_pressed() {
            origin = p
                .press_origin()
                .filter(|_| background.is_pointer_button_down_on());
        } else if let (Some(start), Some(pos)) = (origin, p.interact_pos())
            && start != pos
            && p.is_decidedly_dragging()
        {
            origin = None;
            return Some(WindowAction::Drag);
        }
        None
    });
    ui.data_mut(|d| d.insert_temp(key, (pass, id, origin)));
    action
}

/// Full-width caption bar with a draggable, clipped title region. The host
/// handles actions and supplies the current maximized state on each frame.
#[derive(Clone, Debug, Default)]
#[must_use = "Call show on the caption bar"]
pub struct MiuixCaptionBar {
    properties: MiuixWindowProperties,
    color: Option<Color32>,
    ink: Option<Color32>,
    align: CaptionButtonsAlign,
    reserved: Option<f32>,
    maximized: bool,
    disable_close: bool,
    font: Option<FontFamily>,
}

impl MiuixCaptionBar {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn properties(mut self, properties: MiuixWindowProperties) -> Self {
        self.properties = properties;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        if height.is_finite() {
            self.properties.caption_bar_height = height.max(0.0);
        }
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    pub fn content_color(mut self, color: Color32) -> Self {
        self.ink = Some(color);
        self
    }

    pub fn dark(mut self, dark: bool) -> Self {
        self.properties.caption_button_is_dark_theme = Some(dark);
        self
    }

    pub fn maximized(mut self, maximized: bool) -> Self {
        self.maximized = maximized;
        self
    }

    pub fn moveable(mut self, moveable: bool) -> Self {
        self.properties.moveable = moveable;
        self
    }

    pub fn buttons_align(mut self, align: CaptionButtonsAlign) -> Self {
        self.align = align;
        self
    }

    /// Leave space for native buttons instead of drawing custom controls.
    /// A width of zero hides the controls without reserving any space.
    pub fn reserve_buttons(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.reserved = Some(width.max(0.0));
        }
        self
    }

    pub fn buttons_enabled(mut self, minimize: bool, maximize: bool, close: bool) -> Self {
        self.properties.minimize_button_enabled = minimize;
        self.properties.maximize_or_restore_button_enabled = maximize;
        self.disable_close = !close;
        self
    }

    pub fn icon_font(mut self, font: FontFamily) -> Self {
        self.font = Some(font);
        self
    }

    pub fn window_info(&self) -> MiuixWindowInfo {
        MiuixWindowInfo {
            caption_bar_height: self.properties.caption_bar_height,
            caption_buttons_align: self.align,
            caption_buttons_full_width: if self.properties.caption_buttons_visible {
                self.reserved.unwrap_or(3.0 * MIUIX_CAPTION_BUTTON_WIDTH)
            } else {
                0.0
            },
        }
    }

    /// Height zero suppresses the title and all controls, as in fullscreen.
    pub fn show<R>(
        self,
        ui: &mut Ui,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<CaptionResponse<R>> {
        let metrics = self.window_info();
        let size = metrics
            .caption_rect(ui.available_rect_before_wrap())?
            .size();
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let rtl = ui.layout().prefer_right_to_left();
        let geometry = metrics.caption_bar(rect, rtl)?;
        let title = geometry.content_rect;
        let buttons = geometry.buttons_rect;
        let props = self.properties;
        let dark = props
            .caption_button_is_dark_theme
            .unwrap_or_else(|| Palette::of(ui).dark);
        if let Some(fill) = self.color {
            ui.painter().rect_filled(rect, 0., fill);
        }
        let mut action = if props.moveable {
            window_draggable_area(
                ui,
                response.id.with("caption_drag"),
                title,
                self.maximized,
                props.maximize_or_restore_button_enabled,
            )
        } else {
            None
        };
        let layout = if rtl {
            Layout::right_to_left(Align::Center)
        } else {
            Layout::left_to_right(Align::Center)
        };
        let mut child = ui.new_child(UiBuilder::new().max_rect(title).layout(layout));
        child.shrink_clip_rect(title);
        child.visuals_mut().override_text_color =
            Some(self.ink.unwrap_or_else(|| caption_ink(dark)));
        child.style_mut().interaction.selectable_labels = false;
        let inner = content(&mut child);
        if self.reserved.is_none() && buttons.is_positive() {
            let controls_layout = Layout {
                cross_align: Align::Min,
                ..layout
            };
            let mut controls =
                ui.new_child(UiBuilder::new().max_rect(buttons).layout(controls_layout));
            controls.shrink_clip_rect(buttons);
            controls.spacing_mut().item_spacing.x = 0.0;
            // Avoid applying disabled opacity a second time to the 38% glyph.
            controls.visuals_mut().disabled_alpha = 1.0;
            let height = props
                .caption_button_height
                .unwrap_or(rect.height())
                .max(0.0)
                .min(rect.height());
            let size = vec2(buttons.width() / 3.0, height);
            for (kind, enabled) in [
                (WindowAction::Minimize, props.minimize_button_enabled),
                (
                    WindowAction::maximize_or_restore(self.maximized),
                    props.maximize_or_restore_button_enabled,
                ),
                (WindowAction::Close, !self.disable_close),
            ] {
                let button = MiuixCaptionButton {
                    size,
                    icon_font: self.font.as_ref(),
                    ..MiuixCaptionButton::new(kind, dark)
                };
                if controls.add_enabled(enabled, button).clicked() && enabled {
                    action = Some(kind);
                }
            }
        }
        Some(CaptionResponse {
            inner,
            response,
            action,
        })
    }
}
