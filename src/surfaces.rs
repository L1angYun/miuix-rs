// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the UI metrics and interactions from compose-miuix-ui/miuix.

//! Miuix buttons, grouped settings, segmented tabs, and modal dialogs.

use std::time::Duration;

use egui::{
    Align, Align2, Color32, Context, CursorIcon, EventFilter, FontId, Frame, Id, InnerResponse,
    Key, Layout, Margin, Modifiers, Rect, Response, Sense, Shape, Stroke, Ui, UiBuilder, Widget,
    WidgetInfo, WidgetType,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use crate::{
    geometry::{fill_squircle, squircle_points, squircle_shape},
    motion::spring,
    press_feedback::PressFeedbackType,
    theme::{Colors, Palette},
    toolbar::Surface,
    typography::TextStyle,
};

fn width_or(requested: Option<f32>, fallback: f32) -> f32 {
    requested
        .filter(|w| w.is_finite() && *w > 0.0)
        .unwrap_or(fallback)
}

// A truncating single line for narrow windows. Keep the full title available on hover.
fn line(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32, anchor: Align2) -> bool {
    if rect.width() <= 0.0 {
        return true;
    }
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.sections[0].format.extra_letter_spacing = -0.16;
    job.wrap = TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    let elided = galley.elided;
    let pos = anchor.align_size_within_rect(galley.size(), rect).min;
    ui.painter().with_clip_rect(rect).galley(pos, galley, color);
    elided
}

// Press, hover and focus are cumulative, as in MiuixIndication.
fn feedback(ui: &Ui, response: &Response) -> Color32 {
    feedback_with_hold(ui, response, false)
}

fn feedback_with_hold(ui: &Ui, response: &Response, held: bool) -> Color32 {
    let dark = ui.visuals().dark_mode;
    let mut target = 0.0;
    if response.enabled() {
        if response.hovered() && (!held || response.sense.senses_click()) {
            target += if dark { 0.06 } else { 0.08 };
        }
        if response.has_focus() {
            target += if dark { 0.12 } else { 0.08 };
        }
        if held
            || response.is_pointer_button_down_on()
            || response.clicked()
            || crate::list_popup::present(response)
        {
            target += if dark { 36.0 / 255.0 } else { 20.0 / 255.0 };
        }
    }
    let alpha = spring(ui, response.id.with("indication"), target).clamp(0.0, 1.0);
    let alpha = (alpha * 255.0).round() as u8;
    if dark {
        Color32::from_white_alpha(alpha)
    } else {
        Color32::from_black_alpha(alpha)
    }
}

fn paint_feedback(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    let tint = feedback(ui, response);
    if tint.a() > 0 {
        fill_squircle(ui.painter(), rect, radius, tint);
    }
}

fn outline(ui: &Ui, rect: Rect, radius: f32, stroke: Stroke) {
    let points = squircle_points(rect, radius);
    if points.len() >= 3 {
        ui.painter().add(Shape::closed_line(points, stroke));
    }
}

fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.enabled() && response.has_focus() {
        outline(
            ui,
            rect.expand(2.75),
            radius + 2.75,
            Stroke::new(1.5_f32, Palette::of(ui).primary),
        );
    }
}

/// A regular or primary text action. Use `ui.add_enabled(false, ...)` to disable it.
#[must_use = "add this button with ui.add(...)"]
pub struct Button<'a> {
    label: &'a str,
    primary: bool,
    width: Option<f32>,
    min_height: f32,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            primary: false,
            width: None,
            min_height: 46.5,
        }
    }

    pub fn min_height(mut self, height: f32) -> Self {
        if height.is_finite() {
            self.min_height = height.max(46.5);
        }
        self
    }

    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// Requests a fixed width in logical points, including the side padding.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
}

impl Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = Palette::of(ui);
        let (bg, fg) = match (crate::nav::paint_enabled(ui), self.primary) {
            (false, true) => (p.disabled_primary, p.disabled_on_primary_button),
            (false, false) => (
                p.disabled_secondary_variant,
                p.disabled_on_secondary_variant,
            ),
            (true, true) => (p.primary, p.on_primary),
            (true, false) => (p.secondary_variant, p.on_secondary_variant),
        };
        let galley = ui.painter().layout_no_wrap(
            self.label.to_owned(),
            TextStyle::new(17.).control_font_id(ui),
            fg,
        );
        let natural_width = (galley.size().x + 32.0).max(58.0);
        let width = width_or(self.width, natural_width).min(ui.available_width().max(1.0));
        // Use the 20.5-point text line and two 13-point insets across host fonts.
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, self.min_height), Sense::click());
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });
        if ui.is_rect_visible(rect) {
            fill_squircle(ui.painter(), rect, 16.0, bg);
            paint_feedback(ui, &response, rect, 16.0);
            focus_ring(ui, &response, rect, 16.0);
            if galley.size().x <= width - 8.0 {
                let pos = rect.center() - galley.size() * 0.5;
                ui.painter().galley(pos, galley, fg);
            } else if line(
                ui,
                rect.shrink2(vec2(4.0, 0.0)),
                self.label,
                TextStyle::new(17.).control_font_id(ui),
                fg,
                Align2::CENTER_CENTER,
            ) {
                response = response.on_hover_text(self.label);
            }
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

/// Full-width surface for grouping rows. Its default inner padding and row spacing are zero.
#[derive(Clone, Copy, Default)]
pub struct Card {
    padding: i8,
    feedback: PressFeedbackType,
    indication: bool,
    held: bool,
}

impl Card {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn padding(mut self, padding: i8) -> Self {
        self.padding = padding.max(0);
        self
    }

    /// Sink or tilt the card on press. A non-None effect enables clicks on
    /// the returned response without intercepting interactive children.
    pub fn press_feedback(mut self, feedback: PressFeedbackType) -> Self {
        self.feedback = feedback;
        self
    }

    /// Enable the clickable card's hover and press tint. Off by default.
    pub fn show_indication(mut self, show: bool) -> Self {
        self.indication = show;
        self
    }

    /// Keep the press effect active after a long press until dismissed.
    pub fn hold_down(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        // A basic card supplies content color to its children. Preserve the
        // inherited text color for applications using the legacy palette.
        let (background, foreground) = match Colors::installed(ui) {
            Some(c) => (c.surface_container, Some(c.on_surface_container)),
            None => (Palette::of(ui).surface, None),
        };
        let body = |ui: &mut Ui| {
            if let Some(color) = foreground {
                ui.visuals_mut().override_text_color = Some(color);
            }
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            content(ui)
        };
        if self.feedback != PressFeedbackType::None || self.indication {
            return Surface::new()
                .color(background)
                .corner_radius(16.)
                .padding(egui::Vec2::splat(f32::from(self.padding)))
                .clickable(self.indication)
                .press_feedback(self.feedback)
                .hold_down(self.held)
                .show(ui, body);
        }
        let bg = ui.painter().add(Shape::Noop);
        let result = Frame::NONE.inner_margin(self.padding).show(ui, body);
        ui.painter()
            .set(bg, squircle_shape(result.response.rect, 16.0, background));
        result
    }
}

/// A horizontal 0.75-point divider. Use `ui.add(Divider)` between rows.
#[derive(Clone, Copy, Default)]
pub struct Divider;

impl Widget for Divider {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 0.75), Sense::hover());
        ui.painter().hline(
            rect.x_range(),
            rect.center().y,
            Stroke::new(0.75_f32, Palette::of(ui).divider),
        );
        response
    }
}

/// Section caption for a settings group, with Miuix's standard 28 × 8 inset.
#[must_use = "add the title with ui.add(...)"]
pub struct SmallTitle<'a>(&'a str, f32);

impl<'a> SmallTitle<'a> {
    pub fn new(text: &'a str) -> Self {
        Self(text, 28.)
    }
    pub fn inset(mut self, points: f32) -> Self {
        self.1 = points.max(0.);
        self
    }
}

impl Widget for SmallTitle<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = Palette::of(ui);
        let inset = self.1.min(ui.available_width() * 0.25);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 33.2), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let family = egui::FontFamily::Name("Miuix Subtitle".into());
        let bold = ui.fonts(|f| f.families().contains(&family));
        let font = if bold {
            FontId::new(14., family)
        } else {
            FontId::proportional(14.)
        };
        let mut job =
            LayoutJob::simple_singleline(self.0.to_owned(), font, p.on_background_variant);
        job.wrap = TextWrapping::truncate_at_width((rect.width() - inset * 2.).max(1.));
        job.sections[0].format.extra_letter_spacing = if bold { -0.27 } else { 0. };
        let g = ui.painter().layout_job(job);
        let pos = rect.left_center() + vec2(inset, -g.size().y * 0.5);
        ui.painter().galley(pos, g, p.on_background_variant);
        response
    }
}

/// Notification dot or short text badge. Place it inline with `ui.add()`
/// or overlay a widget without changing its layout using [`Self::paint_on`].
#[derive(Clone, Copy)]
pub struct Badge<'a>(Option<&'a str>);

impl<'a> Badge<'a> {
    pub fn dot() -> Self {
        Self(None)
    }

    pub fn new(text: &'a str) -> Self {
        Self(Some(text))
    }

    pub(crate) fn text(self) -> Option<&'a str> {
        self.0
    }

    pub(crate) fn size(self, ui: &Ui) -> egui::Vec2 {
        match self.0 {
            None => egui::Vec2::splat(6.0),
            Some(text) => {
                let galley = ui.painter().layout_no_wrap(
                    text.to_owned(),
                    FontId::proportional(11.0),
                    Color32::WHITE,
                );
                vec2((galley.size().x + 8.0).max(16.0), 16.0)
            }
        }
    }

    pub(crate) fn paint(self, ui: &Ui, rect: Rect) {
        let color = if ui.visuals().dark_mode {
            Color32::from_rgb(0xf1, 0x25, 0x22)
        } else {
            Color32::from_rgb(0xe9, 0x46, 0x34)
        };
        fill_squircle(ui.painter(), rect, rect.height() * 0.5, color);
        if let Some(text) = self.0 {
            line(
                ui,
                rect,
                text,
                FontId::proportional(11.),
                Color32::WHITE,
                Align2::CENTER_CENTER,
            );
        }
    }

    /// Paint a badge on the upper-right corner of `anchor` without capturing any clicks.
    pub fn paint_on(self, ui: &Ui, anchor: Rect) -> Rect {
        let size = self.size(ui);
        let offset = if self.0.is_some() {
            vec2(12.0, 14.0)
        } else {
            vec2(6.0, 6.0)
        };
        let mut origin = anchor.right_top() - vec2(offset.x, size.y - offset.y);
        origin.x = origin.x.min(ui.clip_rect().right() - size.x);
        origin.y = origin.y.max(ui.clip_rect().top());
        let rect = Rect::from_min_size(origin, size);
        self.paint(ui, rect);
        rect
    }
}

impl Widget for Badge<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(self.size(ui), Sense::hover());
        self.paint(ui, rect);
        response
    }
}

pub(crate) type PreferenceAction<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;

/// A settings row with optional leading, trailing and bottom content.
pub struct Preference<'a> {
    pub(crate) title: &'a str,
    pub(crate) margin: Margin,
    above_track: bool,
    summary: Option<&'a str>,
    clickable: bool,
    held: bool,
    pub(crate) accent: bool,
    pub(crate) start: Option<PreferenceAction<'a>>,
    bottom: Option<PreferenceAction<'a>>,
}

impl<'a> Preference<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            margin: Margin::same(16),
            above_track: false,
            summary: None,
            clickable: false,
            held: false,
            accent: false,
            start: None,
            bottom: None,
        }
    }

    pub fn summary(mut self, summary: &'a str) -> Self {
        self.summary = Some(summary);
        self
    }

    /// Content padding in logical points. Negative insets are treated as zero.
    pub fn inside_margin(mut self, margin: Margin) -> Self {
        self.margin = Margin {
            left: margin.left.max(0),
            right: margin.right.max(0),
            top: margin.top.max(0),
            bottom: margin.bottom.max(0),
        };
        self
    }

    /// A slider is the bottom action of this component. Its own frame
    /// applies the final bottom inset after the track.
    pub(crate) fn above_track(mut self) -> Self {
        self.margin.bottom = 8;
        self.above_track = true;
        self
    }

    /// Enables clicks on the rest of the row without intercepting the trailing control.
    /// Check `result.response.clicked()` for row clicks and `result.inner` for control events.
    pub fn clickable(mut self) -> Self {
        self.clickable = true;
        self
    }

    /// Reserve the leading content's measured width and an eight-point gap.
    /// An empty closure leaves the labels in their original position.
    pub fn start_action(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.start = Some(Box::new(content));
        self
    }

    /// Full-width content below the labels, inside the row's horizontal margins.
    pub fn bottom_action(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.bottom = Some(Box::new(content));
        self
    }

    /// Retain the press indication without generating an activation.
    pub fn hold_down_state(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    pub(crate) fn interactive(mut self, enabled: bool) -> Self {
        self.clickable = enabled;
        self
    }

    /// The content closure lays out trailing widgets from right to left.
    pub fn show<R>(self, ui: &mut Ui, trailing: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let mut row = self;
        let start = row.start.take();
        row.show_slots(ui, start, trailing)
    }

    pub(crate) fn show_slots<R>(
        self,
        ui: &mut Ui,
        start: Option<impl FnOnce(&mut Ui)>,
        trailing: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let sense = if self.clickable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (title_color, summary_color) = match Colors::installed(ui) {
            _ if self.accent && crate::nav::paint_enabled(ui) => {
                let accent = Palette::of(ui).primary;
                (accent, accent)
            }
            Some(c) if crate::nav::paint_enabled(ui) => {
                (c.on_background, c.on_surface_variant_summary)
            }
            Some(c) => (
                c.disabled_on_secondary_variant,
                c.disabled_on_secondary_variant,
            ),
            None => {
                let p = Palette::of(ui);
                if crate::nav::paint_enabled(ui) {
                    (p.on_surface, p.foreground_variant)
                } else {
                    (p.disabled_text, p.disabled_text)
                }
            }
        };
        let bg = ui.painter().add(Shape::Noop);
        let mut truncated = false;
        let rtl = ui.layout().prefer_right_to_left();
        let builder = UiBuilder::new()
            .sense(sense)
            .layout(Layout::top_down(Align::Min));
        let mut result = ui.scope_builder(builder, |ui| {
            let top = self.margin.top as f32;
            let bottom_pad = self.margin.bottom as f32;
            let header = if self.summary.is_some() { 44.0 } else { 24.0 };
            let height = top + header + bottom_pad;
            let minimum = if self.above_track { 0. } else { 56. };
            let width = ui.available_width().max(0.);
            ui.set_min_size(vec2(width, height.max(minimum)));
            let mut full = ui.min_rect();
            full.min.x += (self.margin.left as f32).min(width * 0.45);
            full.max.x -= (self.margin.right as f32).min(width * 0.45);
            // Keep room for controls higher than the nominal text line.
            let mut row = full;
            let center = if self.bottom.is_some() {
                full.top() + top + header * 0.5
            } else {
                full.center().y + (top - bottom_pad) * 0.5
            };
            let half = (center - full.top()).min(full.bottom() - center);
            row.min.y = center - half;
            row.max.y = center + half;
            if let Some(start) = start {
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .id_salt("preference.start")
                        .max_rect(row)
                        .layout(Layout::left_to_right(Align::Center))
                        .ui_stack_info(crate::menus::direction_info(rtl)),
                );
                child.shrink_clip_rect(row);
                start(&mut child);
                let used = child.min_size().x.min(row.width());
                if used > 0. {
                    row.min.x = (row.left() + used + 8.).min(row.right());
                }
            }
            // Leave at least 40% of the inner width to the title, plus an 8-point gap.
            let mut end = row;
            end.min.x = row.right() - (row.width() - 8.0).max(0.0) * 0.6;
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(end)
                    .layout(Layout::right_to_left(Align::Center))
                    // Packing controls from the right does not change the reading direction.
                    .ui_stack_info(crate::menus::direction_info(rtl)),
            );
            child.shrink_clip_rect(end);
            let inner = trailing(&mut child);
            let mut text = row;
            if child.min_rect().width() > 0.0 {
                text.max.x = child.min_rect().left().max(end.left()) - 8.0;
            }
            if let Some(summary) = self.summary {
                let mut subtitle = text;
                subtitle.min.y = row.center().y + 2.0;
                subtitle.max.y = subtitle.min.y + 20.0;
                text.max.y = subtitle.top();
                text.min.y = text.max.y - 24.0;
                truncated |= line(
                    ui,
                    subtitle,
                    summary,
                    TextStyle::new(14.).control_font_id(ui),
                    summary_color,
                    Align2::LEFT_CENTER,
                );
            }
            truncated |= line(
                ui,
                text,
                self.title,
                TextStyle::new(17.).medium().font_id(ui),
                title_color,
                Align2::LEFT_CENTER,
            );
            if let Some(bottom) = self.bottom {
                let mut area = full;
                area.min.y = full.top() + top + header + 8.;
                area.max.y = ui.max_rect().bottom().max(area.min.y);
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .id_salt("preference.bottom")
                        .max_rect(area)
                        .layout(Layout::top_down(Align::Min)),
                );
                bottom(&mut child);
                ui.set_min_height((height + 8. + child.min_size().y).max(minimum));
            }
            inner
        });
        let response = &result.response;
        if self.clickable || self.held {
            let tint = feedback_with_hold(ui, response, self.held);
            if tint.a() > 0 {
                ui.painter()
                    .set(bg, squircle_shape(response.rect, 16.0, tint));
            }
        }
        if self.clickable {
            response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.title)
            });
            focus_ring(ui, response, response.rect.shrink(4.0), 12.0);
            result.response = result.response.on_hover_cursor(CursorIcon::PointingHand);
        }
        if truncated {
            result.response = result.response.on_hover_ui(|ui| {
                ui.label(self.title);
                if let Some(summary) = self.summary {
                    ui.label(summary);
                }
            });
        }
        result
    }
}

/// Equal-width segmented tabs with a moving selection indicator.
#[must_use = "add these tabs with ui.add(...)"]
pub struct TabRow<'a> {
    selected: &'a mut usize,
    labels: &'a [&'a str],
    width: Option<f32>,
    contour: bool,
}

impl<'a> TabRow<'a> {
    pub fn new(selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self {
            selected,
            labels,
            width: None,
            contour: true,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Uses the larger, unframed tab style.
    pub fn plain(mut self) -> Self {
        self.contour = false;
        self
    }
}

fn tab_key(ui: &Ui, tab: &Response, index: usize, count: usize) -> Option<usize> {
    if !tab.enabled() || !tab.has_focus() {
        return None;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            tab.id,
            EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            },
        )
    });
    ui.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
            Some((index + count - 1) % count)
        } else if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
            Some((index + 1) % count)
        } else if i.consume_key(Modifiers::NONE, Key::Home) {
            Some(0)
        } else if i.consume_key(Modifiers::NONE, Key::End) {
            Some(count - 1)
        } else {
            None
        }
    })
}

impl Widget for TabRow<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let count = self.labels.len();
        if count == 0 {
            return ui.allocate_response(egui::Vec2::ZERO, Sense::hover());
        }
        let p = Palette::of(ui);
        let width = width_or(self.width, ui.available_width())
            .min(ui.available_width())
            .max(1.0);
        let (height, inset, gap, radius, font) = if self.contour {
            (45.0, 5.0_f32.min(width * 0.1), 5.0_f32, 8.0, 14.0)
        } else {
            (42.0, 0.0, 9.0_f32, 12.0, 16.0)
        };
        let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let id = response.id;
        let inner = rect.shrink(inset);
        let gap = gap.min(inner.width() / (2.0 * count as f32));
        let stride = (inner.width() + gap) / count as f32;
        let segment = |idx: f32| {
            Rect::from_min_size(
                inner.min + vec2(stride * idx, 0.0),
                vec2(stride - gap, inner.height()),
            )
        };
        let mut tabs = Vec::with_capacity(count);
        let previous = *self.selected;
        for index in 0..count {
            let tab = ui.interact(segment(index as f32), id.with(index), Sense::click());
            if tab.clicked() {
                *self.selected = index;
            } else if let Some(next) = tab_key(ui, &tab, index, count) {
                *self.selected = next;
                ui.memory_mut(|m| m.request_focus(id.with(next)));
            }
            tabs.push(tab);
        }
        if previous != *self.selected {
            response.mark_changed();
        }
        if self.contour {
            fill_squircle(ui.painter(), rect, radius + inset, p.secondary_variant);
        }
        if *self.selected < count {
            let position = spring(ui, id.with("selection"), *self.selected as f32)
                .clamp(0.0, (count - 1) as f32);
            fill_squircle(ui.painter(), segment(position), radius, p.surface);
        }
        for (index, (mut tab, &label)) in tabs.into_iter().zip(self.labels).enumerate() {
            let selected = index == *self.selected;
            tab.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, tab.enabled(), selected, label)
            });
            let color = if !tab.enabled() {
                p.disabled_text
            } else if selected {
                p.on_surface
            } else {
                p.foreground_variant
            };
            if !self.contour && !selected {
                outline(
                    ui,
                    tab.rect.shrink(0.5),
                    radius,
                    Stroke::new(1.0_f32, p.outline),
                );
            }
            paint_feedback(ui, &tab, tab.rect, radius);
            focus_ring(ui, &tab, tab.rect, radius);
            if line(
                ui,
                tab.rect.shrink2(vec2(3.0, 0.0)),
                label,
                FontId::proportional(font),
                color,
                Align2::CENTER_CENTER,
            ) {
                tab = tab.on_hover_text(label);
            }
            response |= tab.on_hover_cursor(CursorIcon::PointingHand);
        }
        response
    }
}

pub use crate::dialog::Dialog;

/// Per-frame result of [`Snackbar::show`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SnackbarResponse {
    /// True on the frame the action was triggered, before the exit fade.
    pub action_clicked: bool,
    /// True only on the frame the separate close icon was pressed.
    pub close_clicked: bool,
    /// Once true, the application can drop the snackbar.
    pub finished: bool,
}

/// A transient message fixed above the bottom of the viewport.
///
/// Store the value in the app and call [`Self::show`] each frame until
/// [`SnackbarResponse::finished`]. The default timeout is four seconds.
pub struct Snackbar {
    message: String,
    action: Option<String>,
    close_button: bool,
    duration: Option<Duration>,
    start: Option<f64>,
    exit: Option<(f64, f32)>,
    id: Id,
}

impl Snackbar {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            action: None,
            close_button: false,
            duration: Some(Duration::from_secs(4)),
            start: None,
            exit: None,
            id: Id::new("miuix_snackbar"),
        }
    }

    pub fn action(mut self, label: impl Into<String>) -> Self {
        let label = label.into();
        self.action = (!label.is_empty()).then_some(label);
        self
    }

    /// Show a trailing dismiss icon, independently of the optional action.
    pub fn close_button(mut self, show: bool) -> Self {
        self.close_button = show;
        self
    }

    /// Keep this message until dismissed. Use with an action or a close button.
    pub fn indefinite(mut self) -> Self {
        self.duration = None;
        self
    }

    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(duration);
        self
    }

    pub fn id(mut self, id: Id) -> Self {
        self.id = id;
        self
    }

    pub fn show(&mut self, ctx: &Context) -> SnackbarResponse {
        let now = ctx.input(|i| i.time);
        let start = *self.start.get_or_insert(now);
        let duration = self.duration.map_or(f64::INFINITY, |d| d.as_secs_f64());
        let fade = if ctx.style().animation_time > 0.0 {
            duration.min(0.15)
        } else {
            0.0
        };
        let (end, exit_alpha) = self.exit.unwrap_or((start + duration, 1.0));
        if now >= end + fade {
            return SnackbarResponse {
                finished: true,
                ..Default::default()
            };
        }
        let opacity = if now >= end {
            exit_alpha * (1.0 - (now - end) / fade) as f32
        } else if now < start + fade {
            ((now - start) / fade) as f32
        } else {
            1.0
        };
        let mut result = egui::Area::new(self.id)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -12.0))
            .order(egui::Order::Foreground)
            .movable(false)
            .fade_in(false)
            .sense(Sense::hover())
            .show(ctx, |ui| {
                ui.multiply_opacity(opacity.clamp(0.0, 1.0));
                self.paint(ui, now < end)
            })
            .inner;
        let clicked = result.action_clicked || result.close_clicked;
        if clicked {
            self.exit = Some((now, opacity));
            result.finished = fade == 0.0;
        }
        // Wake for the fade, but let an idle native app sleep during the hold.
        if clicked || now < start + fade || now >= end {
            ctx.request_repaint();
        } else if end.is_finite() {
            ctx.request_repaint_after_secs((end - now) as f32);
        }
        result
    }

    fn paint(&self, ui: &mut Ui, active: bool) -> SnackbarResponse {
        let p = Palette::of(ui);
        let width = (ui.ctx().screen_rect().width() - 24.0).clamp(1.0, 560.0);
        let inset = 12.0_f32.min(width * 0.08);
        let available = width - 2.0 * inset;
        // Snackbar.kt places an 8-point gap before the 20-point Close1 glyph.
        let close_width = if self.close_button {
            20.0_f32.min(available * 0.25)
        } else {
            0.0
        };
        let close_space = close_width * 1.4;
        let action_width = self.action.as_ref().map_or(0.0, |label| {
            let galley = ui.painter().layout_no_wrap(
                label.clone(),
                FontId::proportional(15.0),
                p.on_primary,
            );
            (galley.size().x + 24.0)
                .max(26.0)
                .min((available - close_space) * 0.45)
        });
        let gap = if self.action.is_some() { inset } else { 0.0 };
        let mut job = LayoutJob::simple(
            self.message.clone(),
            FontId::proportional(14.0),
            p.secondary_variant,
            (available - action_width - gap - close_space).max(1.0),
        );
        job.wrap.max_rows = 2;
        let message = ui.painter().layout_job(job);
        let height = message
            .size()
            .y
            .max(if self.action.is_some() { 26.0 } else { 24.0 })
            + 24.0;
        let total = (message.size().x + action_width + gap + close_space + inset * 2.0)
            .max(48.0)
            .min(width);
        let (rect, _) = ui.allocate_exact_size(vec2(total, height), Sense::hover());
        fill_squircle(ui.painter(), rect, 16.0, p.on_secondary_variant);
        let start = rect.left_center() + vec2(inset, -message.size().y / 2.0);
        ui.painter().galley(start, message, p.secondary_variant);
        let sense = if active {
            Sense::click()
        } else {
            Sense::hover()
        };
        let mut result = SnackbarResponse::default();
        if self.close_button {
            let button = Rect::from_center_size(
                rect.right_center() - vec2(inset + close_width * 0.5, 0.0),
                egui::Vec2::splat(close_width),
            );
            let response = ui
                .interact(button, self.id.with("close"), sense)
                .on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, active, "Dismiss"));
            let tint = Color32::from_gray(if p.dark { 0x73 } else { 0x95 });
            crate::Symbol::Close1.paint(ui.painter(), button, tint);
            focus_ring(ui, &response, button, close_width * 0.5);
            result.close_clicked = active && response.clicked();
        }
        let Some(label) = &self.action else {
            return result;
        };
        let button = Rect::from_center_size(
            rect.right_center() - vec2(inset + close_space + action_width * 0.5, 0.0),
            vec2(action_width, 26.0),
        );
        let response = ui
            .interact(button, self.id.with("action"), sense)
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, active, label));
        fill_squircle(ui.painter(), button, 13.0, p.primary);
        paint_feedback(ui, &response, button, 13.0);
        focus_ring(ui, &response, button, 13.0);
        line(
            ui,
            button,
            label,
            FontId::proportional(15.),
            p.on_primary,
            Align2::CENTER_CENTER,
        );
        result.action_clicked = active && !result.close_clicked && response.clicked();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Event, PointerButton, Pos2, RawInput, pos2};

    fn frame<T>(ctx: &Context, events: Vec<Event>, mut show: impl FnMut(&mut Ui) -> T) -> T {
        let mut result = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            result = Some(CentralPanel::default().show(ctx, &mut show).inner);
        });
        result.unwrap()
    }

    fn click(pos: Pos2) -> Vec<Event> {
        let mut events = vec![Event::PointerMoved(pos)];
        for pressed in [true, false] {
            events.push(Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            });
        }
        events
    }

    fn key(key: Key) -> Vec<Event> {
        vec![Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    }

    #[test]
    fn static_and_clickable_cards_scope_container_colors_to_the_body() {
        let ctx = Context::default();
        let check = |fill: Color32, text: Color32| {
            frame(&ctx, vec![], |ui| {
                for interactive in [false, true] {
                    let previous = ui.visuals().override_text_color;
                    let layer = ui.layer_id();
                    let index = ctx.graphics_mut(|g| g.entry(layer).next_idx());
                    Card::new().show_indication(interactive).show(ui, |ui| {
                        assert_eq!(ui.visuals().override_text_color, Some(text));
                        ui.label("Content");
                    });
                    assert_eq!(ui.visuals().override_text_color, previous);
                    ctx.graphics(|g| {
                        let entry = g.get(layer).unwrap().all_entries().nth(index.0).unwrap();
                        let shape = match &entry.shape {
                            Shape::Vec(shapes) => &shapes[0],
                            shape => shape,
                        };
                        assert!(matches!(shape, Shape::Path(path) if path.fill == fill));
                    });
                }
            });
        };
        let mut colors = Colors::fixed(true);
        colors.surface_container = Color32::BLUE;
        colors.on_surface_container = Color32::GREEN;
        colors.apply(&ctx);
        check(colors.surface_container, colors.on_surface_container);
        let custom = Palette {
            surface: Color32::RED,
            on_surface: Color32::BLACK,
            ..Palette::LIGHT
        };
        custom.apply(&ctx);
        check(custom.surface, custom.on_surface);
    }

    #[test]
    fn component_title_and_summary_follow_enabled_and_disabled_roles() {
        let ctx = Context::default();
        let check = |enabled: bool, title: Color32, summary: Color32| {
            frame(&ctx, vec![], |ui| {
                let layer = ui.layer_id();
                let first = ctx.graphics_mut(|g| g.entry(layer).next_idx());
                ui.add_enabled_ui(enabled, |ui| {
                    Preference::new("Title").summary("Summary").show(ui, |_| ());
                });
                ctx.graphics(|g| {
                    let labels = g
                        .get(layer)
                        .unwrap()
                        .all_entries()
                        .skip(first.0)
                        .filter_map(|entry| match &entry.shape {
                            Shape::Text(s) => {
                                Some((s.galley.text(), s.galley.job.sections[0].format.color))
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    assert!(labels.contains(&("Title", title)));
                    assert!(labels.contains(&("Summary", summary)));
                });
            });
        };
        let mut colors = Colors::fixed(true);
        colors.on_background = Color32::RED;
        colors.on_surface_variant_summary = Color32::from_white_alpha(166);
        colors.disabled_on_secondary_variant = Color32::BLUE;
        colors.apply(&ctx);
        check(
            true,
            colors.on_background,
            colors.on_surface_variant_summary,
        );
        check(
            false,
            colors.disabled_on_secondary_variant,
            colors.disabled_on_secondary_variant,
        );
        let custom = Palette {
            foreground_variant: Color32::GREEN,
            disabled_text: Color32::BLUE,
            ..Palette::LIGHT
        };
        custom.apply(&ctx);
        check(true, custom.on_surface, custom.foreground_variant);
        check(false, custom.disabled_text, custom.disabled_text);
    }

    #[test]
    fn button_honors_click_enter_and_disabled_state() {
        let ctx = Context::default();
        let show = |ui: &mut Ui| ui.add(Button::new("Save").primary().width(160.0));
        let initial = frame(&ctx, vec![], show);
        assert_eq!(initial.rect.width(), 160.0);
        assert_eq!(initial.rect.height(), 46.5);
        let pos = initial.rect.center();
        let clicked = frame(&ctx, click(pos), show);
        assert!(clicked.clicked());
        clicked.request_focus();
        assert!(frame(&ctx, key(Key::Enter), show).clicked());
        let disabled = |ui: &mut Ui| ui.add_enabled(false, Button::new("Save").width(160.0));
        frame(&ctx, vec![], disabled);
        assert!(!frame(&ctx, click(pos), disabled).clicked());
    }

    #[test]
    fn body_and_trailing_control_have_independent_click_targets() {
        let ctx = Context::default();
        let show = |ui: &mut Ui| {
            Card::new().show(ui, |ui| {
                let row = Preference::new("Backup")
                    .summary("Every night")
                    .clickable()
                    .show(ui, |ui| ui.add(Button::new("Run")));
                ui.add(Divider);
                let second = Preference::new("About").show(ui, |_| {});
                (row, second.response)
            })
        };
        let card = frame(&ctx, vec![], show);
        let (row, second) = card.inner;
        assert_eq!(row.response.rect.height(), 76.0);
        assert_eq!(second.rect.height(), 56.0);
        assert!((card.response.rect.height() - 132.75).abs() < 0.1);
        assert_eq!(row.response.rect.right() - row.inner.rect.right(), 16.0);
        let action = frame(&ctx, click(row.inner.rect.center()), show).inner.0;
        assert!(action.inner.clicked());
        assert!(!action.response.clicked());
        let body = frame(&ctx, click(row.response.rect.center()), show).inner.0;
        assert!(body.response.clicked());
        assert!(!body.inner.clicked());
    }

    #[test]
    fn selecting_tabs_reports_only_real_changes_and_arrows_wrap() {
        let ctx = Context::default();
        let mut index = 0;
        let mut render = |events| {
            let response = frame(&ctx, events, |ui| {
                ui.add(TabRow::new(&mut index, &["One", "Two", "Three"]).width(300.0))
            });
            (response, index)
        };
        let first = render(vec![]).0;
        let pos = first.rect.center();
        let (selected, value) = render(click(pos));
        assert!(selected.changed());
        assert_eq!(value, 1);
        assert!(!render(click(pos)).0.changed());
        ctx.memory_mut(|m| m.request_focus(first.id.with(1_usize)));
        render(vec![]);
        assert_eq!(render(key(Key::ArrowRight)).1, 2);
        render(vec![]);
        assert_eq!(render(key(Key::ArrowRight)).1, 0);
    }

    #[test]
    fn tab_row_copes_with_empty_disabled_and_narrow_layouts() {
        let ctx = Context::default();
        let mut index = 3;
        let mut show = |ui: &mut Ui| {
            let empty = ui.add(TabRow::new(&mut index, &[]));
            assert!(!empty.changed());
            let tiny = ui.add(
                TabRow::new(&mut index, &["First", "Last"])
                    .plain()
                    .width(5.0),
            );
            assert!(tiny.rect.is_finite());
            ui.add_enabled(false, TabRow::new(&mut index, &["A", "B"]))
        };
        let row = frame(&ctx, vec![], &mut show);
        let pos = pos2(row.rect.left() + 24.0, row.rect.center().y);
        assert!(!frame(&ctx, click(pos), show).changed());
        assert_eq!(index, 3);
    }

    #[test]
    fn badges_preserve_the_anchor_layout_and_click_target() {
        let ctx = Context::default();
        let show = |ui: &mut Ui| {
            ui.add(SmallTitle::new("Messages"));
            let dot = ui.add(Badge::dot());
            assert_eq!(dot.rect.size(), vec2(6.0, 6.0));
            let count = ui.add(Badge::new("99+"));
            assert_eq!(count.rect.height(), 16.0);
            assert!(count.rect.width() > 16.0);
            let button = ui.add(Button::new("Inbox"));
            let cursor = ui.cursor();
            let badge = Badge::new("7").paint_on(ui, button.rect);
            assert_eq!(cursor, ui.cursor());
            (button.clicked(), badge.center())
        };
        let (_, pos) = frame(&ctx, vec![], show);
        assert!(frame(&ctx, click(pos), show).0);
    }

    #[test]
    fn snackbar_action_fires_once_before_fading_out() {
        let ctx = Context::default();
        let mut bar = Snackbar::new("Saved").action("Undo");
        let id = bar.id;
        let mut draw = |events| frame(&ctx, events, |ui| bar.show(ui.ctx()));
        for _ in 0..12 {
            assert_eq!(draw(vec![]), SnackbarResponse::default());
        }
        let rect = ctx.memory(|m| m.area_rect(id)).unwrap();
        let pos = rect.right_center() - vec2(24.0, 0.0);
        let clicked = draw(click(pos));
        assert!(clicked.action_clicked && !clicked.finished);
        assert!(!draw(click(pos)).action_clicked);
        for _ in 0..12 {
            draw(vec![]);
        }
        assert!(draw(vec![]).finished);
    }

    #[test]
    fn snackbar_action_and_close_are_independent() {
        for close in [true, false] {
            let ctx = Context::default();
            let mut bar = Snackbar::new("Saved").action("Undo").close_button(true);
            let id = bar.id;
            let mut draw = |events| frame(&ctx, events, |ui| bar.show(ui.ctx()));
            for _ in 0..12 {
                draw(vec![]);
            }
            let action = ctx.read_response(id.with("action")).unwrap().rect;
            let dismiss = ctx.read_response(id.with("close")).unwrap().rect;
            assert!((dismiss.left() - action.right() - 8.0).abs() < 0.1);
            let (target, other) = if close {
                (dismiss, action)
            } else {
                (action, dismiss)
            };
            let result = draw(click(target.center()));
            assert_eq!(result.close_clicked, close);
            assert_eq!(result.action_clicked, !close);
            assert!(!result.finished);
            assert_eq!(draw(click(other.center())), SnackbarResponse::default());
            for _ in 0..12 {
                draw(vec![]);
            }
            assert!(draw(vec![]).finished);
        }
    }

    #[test]
    fn indefinite_snackbar_only_finishes_on_close_without_motion() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let mut bar = Snackbar::new("Ready").indefinite().close_button(true);
        bar.start = Some(-1.0e9);
        let id = bar.id;
        let mut draw = |events| frame(&ctx, events, |ui| bar.show(ui.ctx()));
        for _ in 0..3 {
            assert_eq!(draw(vec![]), SnackbarResponse::default());
        }
        let close = ctx.read_response(id.with("close")).unwrap();
        let result = draw(click(close.rect.center()));
        assert!(result.finished && result.close_clicked && !result.action_clicked);
        let next = draw(vec![]);
        assert!(next.finished && !next.close_clicked && !next.action_clicked);
    }

    #[test]
    fn snackbar_timeout_respects_reduced_motion() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let mut bar = Snackbar::new("Ready").duration(Duration::from_millis(40));
        let mut draw = || frame(&ctx, vec![], |ui| bar.show(ui.ctx()));
        assert!(!draw().finished);
        assert!(!draw().finished);
        draw();
        assert!(draw().finished);
    }

    #[test]
    fn modal_sizes_to_desktop_and_closes_on_escape_or_explicit_action() {
        let ctx = Context::default();
        let dialog = |ui: &mut Ui| {
            Dialog::new("Reset").show(ui.ctx(), |ui| {
                let button = ui.add(Button::new("Cancel"));
                if button.clicked() {
                    ui.close();
                }
                button.rect
            })
        };
        frame(&ctx, vec![], dialog);
        let visible = frame(&ctx, vec![], dialog);
        assert!(!visible.should_close());
        assert_eq!(visible.response.rect.width(), 420.0);
        assert!(frame(&ctx, click(visible.inner.center()), dialog).should_close());
        assert!(frame(&ctx, key(Key::Escape), dialog).should_close());
    }
}
