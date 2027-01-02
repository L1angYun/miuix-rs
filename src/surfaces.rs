// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the UI metrics and interactions from compose-miuix-ui/miuix.

//! Miuix buttons, grouped settings, segmented tabs, and modal dialogs.

use egui::{
    Align, Align2, Color32, CursorIcon, EventFilter, FontId, InnerResponse, Key, Layout, Margin,
    Modifiers, Rect, Response, Sense, Shape, Stroke, Ui, UiBuilder, Widget, WidgetInfo, WidgetType,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use crate::{
    Squircle,
    geometry::squircle_shape,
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
    if !crate::typography::uses_platform_metrics(ui) {
        job.sections[0].format.extra_letter_spacing = -0.16;
    }
    job.wrap = TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    let elided = galley.elided;
    let pos = anchor.align_size_within_rect(galley.size(), rect).min;
    ui.painter().with_clip_rect(rect).galley(pos, galley, color);
    elided
}

// The Compose Box centers the measured IntSize of the text. Round each
// axis independently before applying the font baseline.
fn measured_label(
    ui: &Ui,
    rect: Rect,
    label: &str,
    style: TextStyle,
    color: Color32,
    advance: Option<f32>,
) -> bool {
    let mut job = style.layout_job(ui, label, color, rect.width().max(0.));
    job.wrap = TextWrapping::truncate_at_width(rect.width().max(0.));
    let g = ui.painter().layout_job(job);
    let elided = g.elided;
    let d = ui.pixels_per_point();
    let width = if g.elided {
        None
    } else {
        // Buttons may have already measured this run to decide wrapping.
        advance.or_else(|| style.single_line_width(ui, label))
    }
    .unwrap_or_else(|| (g.size().x * d - 0.001).ceil() / d);
    let center = |outer: f32, inner: f32| {
        let spare = (outer * d).round() - (inner * d).round();
        (spare * 0.5 + 0.5).floor() / d
    };
    let offset = vec2(
        center(rect.width(), width),
        center(rect.height(), g.size().y),
    );
    let pos = rect.min + offset + style.galley_offset(ui, &g);
    crate::typography::paint_galley(&ui.painter_at(rect), pos, g, color);
    elided
}

// Press, hover and focus are cumulative, as in MiuixIndication.
fn feedback(ui: &Ui, response: &Response) -> Color32 {
    let dark = ui.visuals().dark_mode;
    let mut target = 0.0;
    if response.enabled() {
        if response.hovered() {
            target += if dark { 0.06 } else { 0.08 };
        }
        if response.has_focus() {
            target += if dark { 0.12 } else { 0.08 };
        }
        if response.is_pointer_button_down_on()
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
        Squircle::of(ui).fill(ui.painter(), rect, radius, tint);
    }
}

fn outline(ui: &Ui, rect: Rect, radius: f32, stroke: Stroke) {
    let points = Squircle::of(ui).points(rect, radius);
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

mod button;
pub use button::{Button, ButtonColors};

mod card;
pub use card::Card;
pub(crate) use card::recognize_hold;

mod divider;
pub use divider::{Divider, HorizontalDivider, VerticalDivider};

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
        use crate::typography::TextStyles;
        let p = Palette::of(ui);
        let inset = self.1.min(ui.available_width() * 0.25);
        let style = TextStyles::of(ui).subtitle;
        if crate::typography::uses_platform_metrics(ui) || style != TextStyles::default().subtitle {
            let inset = crate::typography::platform_dp(ui, inset);
            let top = crate::typography::platform_dp(ui, 8.);
            let available = ui.available_width();
            let max_width = (available - 2. * inset).max(1.);
            let g = style.layout_galley(ui, self.0, p.on_background_variant, max_width);
            // Every section of this single-style title has the resolved line height.
            let line = g
                .job
                .sections
                .first()
                .and_then(|s| s.format.line_height)
                .unwrap_or_else(|| style.line_height_for(ui));
            let height = g.size().y.max(line) + 2. * top;
            let (rect, response) = ui.allocate_exact_size(vec2(available, height), Sense::hover());
            if ui.is_rect_visible(rect) {
                let left = if ui.layout().prefer_right_to_left() {
                    rect.right() - inset - g.size().x
                } else {
                    rect.left() + inset
                };
                let pos = egui::pos2(left, rect.top() + top) + style.galley_offset(ui, &g);
                crate::typography::paint_galley(
                    &ui.painter_at(rect),
                    pos,
                    g,
                    p.on_background_variant,
                );
            }
            return response;
        }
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

mod badge;
#[cfg(test)]
mod component_tests;
mod measured;
pub use badge::Badge;
pub(crate) use badge::BadgeStyle;

pub(crate) type PreferenceAction<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;

/// Enabled and disabled ink for one BasicComponent label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BasicComponentColors {
    pub color: Color32,
    pub disabled_color: Color32,
}

impl BasicComponentColors {
    pub const fn new(color: Color32, disabled_color: Color32) -> Self {
        Self {
            color,
            disabled_color,
        }
    }

    /// Resolve the title roles in the current theme.
    pub fn title(ui: &Ui) -> Self {
        Self::defaults(ui).0
    }

    /// Resolve the summary roles in the current theme.
    pub fn summary(ui: &Ui) -> Self {
        Self::defaults(ui).1
    }

    pub(crate) fn defaults(ui: &Ui) -> (Self, Self) {
        let (title, summary, disabled) = if let Some(c) = Colors::installed(ui) {
            (
                c.on_background,
                c.on_surface_variant_summary,
                c.disabled_on_secondary_variant,
            )
        } else {
            let p = Palette::of(ui);
            (p.on_surface, p.foreground_variant, p.disabled_text)
        };
        (Self::new(title, disabled), Self::new(summary, disabled))
    }

    pub const fn resolve(self, enabled: bool) -> Color32 {
        if enabled {
            self.color
        } else {
            self.disabled_color
        }
    }
}

/// A settings row with optional leading, trailing and bottom content.
pub struct Preference<'a> {
    pub(crate) title: &'a str,
    pub(crate) margin: Margin,
    above_track: Option<measured::TrackLayout>,
    pub(crate) summary: Option<&'a str>,
    title_color: Option<BasicComponentColors>,
    summary_color: Option<BasicComponentColors>,
    content: Option<PreferenceAction<'a>>,
    clickable: bool,
    held: bool,
    pub(crate) local_enabled: Option<bool>,
    pub(crate) accent: bool,
    pub(crate) start: Option<PreferenceAction<'a>>,
    bottom: Option<PreferenceAction<'a>>,
}

impl<'a> Preference<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            margin: Margin::same(16),
            above_track: None,
            summary: None,
            title_color: None,
            summary_color: None,
            content: None,
            clickable: false,
            held: false,
            local_enabled: None,
            accent: false,
            start: None,
            bottom: None,
        }
    }

    pub fn summary(mut self, summary: &'a str) -> Self {
        self.summary = Some(summary);
        self
    }

    /// Replace the title and summary with a column between the action slots.
    /// The title passed to [`Self::new`] still names the row for accessibility.
    pub fn content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.content = Some(Box::new(content));
        self
    }

    /// Override only the built-in title's enabled and disabled colors.
    pub fn title_color(mut self, colors: BasicComponentColors) -> Self {
        self.title_color = Some(colors);
        self
    }

    /// Override only the built-in summary's enabled and disabled colors.
    pub fn summary_color(mut self, colors: BasicComponentColors) -> Self {
        self.summary_color = Some(colors);
        self
    }

    fn label_colors(&self, ui: &Ui) -> (Color32, Color32) {
        let enabled = self.local_enabled != Some(false) && crate::nav::paint_enabled(ui);
        if let (Some(title), Some(summary)) = (self.title_color, self.summary_color) {
            return (title.resolve(enabled), summary.resolve(enabled));
        }
        if self.accent && enabled {
            let accent = Palette::of(ui).primary;
            return (
                self.title_color.map_or(accent, |c| c.color),
                self.summary_color.map_or(accent, |c| c.color),
            );
        }
        let (title, summary) = BasicComponentColors::defaults(ui);
        (
            self.title_color.unwrap_or(title).resolve(enabled),
            self.summary_color.unwrap_or(summary).resolve(enabled),
        )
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
    pub(crate) fn above_track(mut self, height: f32, has_title: bool) -> Self {
        self.above_track = Some(measured::TrackLayout {
            remaining_height: height + f32::from(self.margin.bottom),
            has_title,
        });
        self.margin.bottom = if self.bottom.is_some() { 0 } else { 8 };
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

    /// Trailing widgets are packed inward from the logical end of the row.
    pub fn show<R>(self, ui: &mut Ui, trailing: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let (title, clickable) = (self.title, self.clickable);
        let row = self.show_with_custom_role(ui, trailing);
        if clickable {
            row.response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, row.response.enabled(), title)
            });
        }
        row
    }

    // Specialized preferences publish their own WidgetInfo after resolving the
    // final state. A second widget_info call would emit a second focus or click.
    pub(crate) fn show_with_custom_role<R>(
        mut self,
        ui: &mut Ui,
        trailing: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let start = self.start.take();
        self.show_slots(ui, start, trailing)
    }

    pub(crate) fn show_slots<R>(
        mut self,
        ui: &mut Ui,
        start: Option<impl FnOnce(&mut Ui)>,
        trailing: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let sense = if self.clickable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let bg = (self.clickable || self.held).then(|| ui.painter().add(Shape::Noop));
        let rtl = crate::controls::reading_rtl(ui);
        let builder = UiBuilder::new()
            .sense(sense)
            .layout(Layout::top_down(Align::Min));
        let mut result =
            ui.scope_builder(builder, |ui| self.measured_slots(ui, start, trailing, rtl));
        crate::controls::cancel_press(ui, &mut result.response);
        let response = &result.response;
        if let Some(bg) = bg {
            let tint = crate::actions::Indication::overlay_with_hover(
                ui,
                response,
                self.held || crate::list_popup::present(response),
                Palette::of(ui),
                self.clickable && preference_hover(response),
            );
            // MiuixIndication draws a rectangle. The containing card owns
            // the outside corners, including the first and last rows.
            if tint.a() > 0 {
                ui.painter()
                    .set(bg, squircle_shape(response.rect, 0., tint));
            }
        }
        if self.clickable {
            focus_ring(ui, response, response.rect.shrink(4.0), 12.0);
            result.response = result.response.on_hover_cursor(CursorIcon::PointingHand);
        }
        result
    }
}

// BasicComponent shares hover with its slots. egui's contains_pointer also
// includes rows behind unrelated controls on the same layer, e.g. a glass bar.
fn preference_hover(row: &Response) -> bool {
    if !row.enabled() || !row.contains_pointer() {
        return false;
    }
    let mut check_capture = None;
    let hovered = row.ctx.viewport(|vp| {
        if !vp.input.focused || vp.input.any_touches() || !vp.input.pointer.has_pointer() {
            return false;
        }
        if crate::controls::hovered_or_captured(row) {
            return true;
        }
        // The child Ui registers the row before laying out its slots. At
        // this point only its descendants can follow it on this layer.
        // Consult the current pass so a later overlapping sibling is absent.
        let owner = vp
            .interact_widgets
            .dragged
            // ScrollArea's drag-only background claims a press immediately,
            // even while the click-only switch track can still be activated.
            // A confirmed scroll must continue to suppress underlying rows.
            .filter(|_| !vp.input.pointer.could_any_button_be_click())
            .or(vp.interact_widgets.clicked)
            .or_else(|| vp.hits.click.or(vp.hits.drag).map(|hit| hit.id));
        // A small mouse move can change the hit before exceeding the click
        // threshold. Only the child that actually owns the press may lend
        // its hover to the row. Read its response outside the viewport lock.
        if vp
            .interact_widgets
            .dragged
            .is_some_and(|id| Some(id) != owner)
            && !vp.input.pointer.any_pressed()
        {
            check_capture = owner;
        }
        let widgets = &vp.this_pass.widgets;
        matches!((widgets.order(row.id), owner.and_then(|id| widgets.order(id))),
            (Some((layer, first)), Some((target, index))) if layer == target && index > first)
    });
    hovered
        && check_capture.is_none_or(|id| {
            row.ctx
                .read_response(id)
                .is_some_and(|hit| hit.is_pointer_button_down_on())
        })
}

mod tabs;
pub use tabs::{TabRow, TabRowColors, TabRowState};

pub use crate::dialog::{Dialog, DialogSurfaceScope};

mod snackbar;
pub use snackbar::*;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, PointerButton, Pos2, RawInput, pos2};
    use std::time::Duration;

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
    fn directional_focus_skips_sliders_and_tab_strips_disabled_after_layout() {
        use crate::{GlassTabRow, MiuixIndication, RangeSlider, Slider};

        fn check(draw: impl Fn(&mut Ui) -> Response) {
            let ctx = Context::default();
            let run = |enabled, events| {
                frame(&ctx, events, |ui| {
                    let before = ui.allocate_response(vec2(240., 24.), Sense::click());
                    let middle = ui.add_enabled(enabled, &draw);
                    let after = ui.allocate_response(vec2(240., 24.), Sense::click());
                    [before, middle, after]
                })
            };
            // Populate egui's directional cache, including any scroll area
            // and thumb IDs. Disable only while the focus moves past them.
            let [before, middle, _] = run(true, vec![]);
            assert!(middle.sense.is_focusable());
            before.request_focus();
            let [_, disabled, after] = run(false, key(Key::ArrowDown));
            assert!(after.has_focus());
            assert!(!disabled.enabled() && disabled.sense == Sense::hover());
            let restored = run(true, key(Key::Enter));
            assert_eq!(restored.map(|r| r.clicked()), [false, false, true]);
        }

        check(|ui| ui.add(Slider::new(&mut 0.5, 0.0..=1.).width(140.)));
        check(|ui| ui.add(Slider::new(&mut 0.5, 0.0..=1.).width(140.).vertical()));
        check(|ui| ui.add(RangeSlider::new(&mut [0.25, 0.75], 0.0..=1.).width(140.)));
        let labels = ["One", "Two", "Three"];
        check(|ui| {
            ui.add(
                TabRow::new(&mut 0, &labels)
                    .width(140.)
                    .indication(true)
                    .indication_style(MiuixIndication::default()),
            )
        });
        check(|ui| ui.add(GlassTabRow::new(&mut 0, &labels).width(240.)));
        check(|ui| {
            ui.add(
                GlassTabRow::new(&mut 0, &labels)
                    .width(240.)
                    .segmented(true),
            )
        });
        check(|ui| {
            ui.add(
                GlassTabRow::new(&mut 0, &labels)
                    .width(140.)
                    .scrollable(true),
            )
        });
        check(|ui| ui.add(crate::Button::new("Continue")));
        check(|ui| ui.add(crate::Checkbox::new(&mut false)));
        check(|ui| ui.add(crate::RadioButton::new(false)));
        check(|ui| ui.add(crate::Switch::new(&mut false)));
        check(|ui| ui.add(crate::NavigationBar::new(&mut 0, &labels)));
        check(|ui| ui.add(crate::FloatingNavigationBar::new(&mut 0, &labels).icons(&labels)));
        check(|ui| {
            ui.allocate_ui(vec2(120., 280.), |ui| {
                ui.add(crate::NavigationRail::new(&mut 0, &labels).expanded_state(&mut false))
            })
            .inner
        });
        check(|ui| ui.add(crate::GlassNavigationBar::new(&mut 0, &labels)));
        check(|ui| {
            ui.add(
                crate::GlassNavigationRail::new(&mut 0, &labels, &[crate::Symbol::HomeFill; 3])
                    .expanded(&mut false),
            )
        });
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
    fn snackbar_action_fires_once_before_sliding_out() {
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
        // Allow the height spring to settle after the click.
        for _ in 0..24 {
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
            for _ in 0..24 {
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
