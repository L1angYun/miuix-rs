// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 SwitchPreference, CheckboxPreference,
// RadioButtonPreference, SliderPreference and ArrowPreference Kotlin sources.

//! Settings rows for [`crate::Card`]. Use `ui.add_enabled(false, row)` to disable
//! both the label and the embedded control.
//!
//! ```
//! use miuix::{Card, preferences::*};
//! let mut enabled = true;
//! let mut gain = 0.5;
//! let ctx = egui::Context::default();
//! let _ = ctx.run(Default::default(), |ctx| {
//!     egui::CentralPanel::default().show(ctx, |ui| {
//!         Card::new().show(ui, |ui| {
//!             ui.add(SwitchPreference::new("Audio", &mut enabled));
//!             ui.add_enabled(enabled, SliderPreference::new("Gain", &mut gain, 0.0..=1.0));
//!         });
//!     });
//! });
//! ```

use std::ops::RangeInclusive;

use egui::{
    Align, Align2, Color32, CursorIcon, FontId, Frame, InnerResponse, Layout, Margin, Rect,
    Response, Sense, Shape, Stroke, Ui, UiBuilder, Vec2, Widget, WidgetInfo, WidgetType,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use crate::{
    Checkbox, Palette, Preference, RadioButton, RangeSlider, Slider, Switch, Symbol,
    geometry::{fill_squircle, squircle_points},
    motion::spring,
};

/// A whole-row toggle with a draggable switch at the end.
#[must_use = "add the switch preference with ui.add(...)"]
pub struct SwitchPreference<'a> {
    row: Preference<'a>,
    checked: &'a mut bool,
    reverse: bool,
}

impl<'a> SwitchPreference<'a> {
    pub fn new(title: &'a str, checked: &'a mut bool) -> Self {
        Self {
            row: Preference::new(title).clickable(),
            checked,
            reverse: false,
        }
    }

    pub fn summary(mut self, summary: &'a str) -> Self {
        self.row = self.row.summary(summary);
        self
    }

    /// Put the checked thumb on the left.
    pub fn reverse_direction(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }
}

impl Widget for SwitchPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let row = self.row.show(ui, |ui| {
            ui.add(Switch::new(&mut *self.checked).reverse_direction(self.reverse))
        });
        toggle_response(row, self.checked)
    }
}

// The embedded widget owns its clicks and drags. Activate it on a label click
// only when the child hasn't already written a value during the same frame.
fn toggle_response(row: InnerResponse<Response>, checked: &mut bool) -> Response {
    let mut response = row.response;
    if response.clicked() && !row.inner.changed() {
        *checked = !*checked;
        response.mark_changed();
        response.ctx.request_repaint();
    }
    response | row.inner
}

/// Placement of a checkbox or radio button relative to its labels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChoiceLocation {
    #[default]
    Start,
    End,
}

pub use ChoiceLocation as CheckboxLocation;
pub use ChoiceLocation as RadioButtonLocation;

struct ChoiceRow<'a> {
    title: &'a str,
    summary: Option<&'a str>,
    location: ChoiceLocation,
}

impl<'a> ChoiceRow<'a> {
    fn new(title: &'a str) -> Self {
        Self {
            title,
            summary: None,
            location: ChoiceLocation::Start,
        }
    }

    // Preference has a trailing slot only. The selectable rows need matching
    // start and end slots and a selected radio row also tints both text lines.
    fn show(self, ui: &mut Ui, accent: bool, control: impl Widget) -> InnerResponse<Response> {
        let p = Palette::of(ui);
        let height = if self.summary.is_some() { 76. } else { 56. };
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let mut bounds = rect.shrink2(vec2(16.0_f32.min(rect.width() * 0.2), 0.));
        let slot_center = match self.location {
            ChoiceLocation::Start => {
                let center = bounds.left_center() + vec2(13., 0.);
                bounds.min.x += 31.;
                center
            }
            ChoiceLocation::End => {
                let center = bounds.right_center() - vec2(13., 0.);
                bounds.max.x -= 34.;
                center
            }
        };
        if ui.is_rect_visible(rect) {
            let target = if !response.enabled() {
                0.
            } else if response.is_pointer_button_down_on() {
                0.14
            } else if response.hovered() || response.has_focus() {
                0.08
            } else {
                0.
            };
            let alpha = (255. * spring(ui, response.id.with("feedback"), target)).round() as u8;
            if alpha > 0 {
                let tint = if p.dark {
                    Color32::from_white_alpha(alpha)
                } else {
                    Color32::from_black_alpha(alpha)
                };
                fill_squircle(ui.painter(), rect, 16., tint);
            }
            if response.has_focus() && response.enabled() {
                ui.painter().add(Shape::closed_line(
                    squircle_points(rect.shrink(4.), 12.),
                    Stroke::new(1.5_f32, p.primary),
                ));
            }
            let color = |normal| {
                if !response.enabled() {
                    p.disabled_text
                } else if accent {
                    p.primary
                } else {
                    normal
                }
            };
            let mut title = bounds;
            let mut elided = false;
            if let Some(summary) = self.summary {
                let mut subtitle = bounds;
                subtitle.min.y = rect.center().y + 2.;
                subtitle.max.y = subtitle.min.y + 20.;
                title.max.y = subtitle.top();
                title.min.y = title.max.y - 24.;
                elided = text_line(ui, subtitle, summary, 14., color(p.foreground_variant));
            }
            if text_line(ui, title, self.title, 17., color(p.on_surface)) || elided {
                response = response.on_hover_ui(|ui| {
                    ui.label(self.title);
                    if let Some(summary) = self.summary {
                        ui.label(summary);
                    }
                });
            }
        }
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_center_size(slot_center, Vec2::splat(26.)))
                .layout(Layout::top_down(Align::Min)),
        );
        child.shrink_clip_rect(rect);
        let inner = child.add(control);
        InnerResponse {
            response: response.on_hover_cursor(CursorIcon::PointingHand),
            inner,
        }
    }
}

fn text_line(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) -> bool {
    if rect.width() <= 0. {
        return true;
    }
    let mut job = LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), color);
    job.wrap = TextWrapping::truncate_at_width(rect.width());
    let line = ui.painter().layout_job(job);
    let elided = line.elided;
    let origin = Align2::LEFT_CENTER
        .align_size_within_rect(line.size(), rect)
        .min;
    ui.painter()
        .with_clip_rect(rect)
        .galley(origin, line, color);
    elided
}

/// A toggle with a circular checkbox. The default location is the start of the row.
#[must_use = "add the checkbox preference with ui.add(...)"]
pub struct CheckboxPreference<'a> {
    row: ChoiceRow<'a>,
    checked: &'a mut bool,
    mixed: bool,
}

impl<'a> CheckboxPreference<'a> {
    pub fn new(title: &'a str, checked: &'a mut bool) -> Self {
        Self {
            row: ChoiceRow::new(title),
            checked,
            mixed: false,
        }
    }

    pub fn summary(mut self, summary: &'a str) -> Self {
        self.row.summary = Some(summary);
        self
    }

    pub fn location(mut self, location: CheckboxLocation) -> Self {
        self.row.location = location;
        self
    }

    /// Clear the mixed state in the caller when the response reports a change.
    pub fn indeterminate(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }
}

impl Widget for CheckboxPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let title = self.row.title;
        let row = self.row.show(
            ui,
            false,
            Checkbox::new(&mut *self.checked).indeterminate(self.mixed),
        );
        let response = toggle_response(row, self.checked);
        response.widget_info(|| {
            let mut info = WidgetInfo::selected(
                WidgetType::Checkbox,
                response.enabled(),
                *self.checked,
                title,
            );
            if self.mixed && !response.changed() {
                info.selected = None;
            }
            info
        });
        response
    }
}

/// A choice whose title and summary use the primary color when selected.
/// As with [`RadioButton`], update the caller's selection on `clicked()`.
#[must_use = "add the radio preference with ui.add(...)"]
pub struct RadioButtonPreference<'a> {
    row: ChoiceRow<'a>,
    selected: bool,
}

impl<'a> RadioButtonPreference<'a> {
    pub fn new(title: &'a str, selected: bool) -> Self {
        Self {
            row: ChoiceRow::new(title),
            selected,
        }
    }

    pub fn summary(mut self, summary: &'a str) -> Self {
        self.row.summary = Some(summary);
        self
    }

    pub fn location(mut self, location: RadioButtonLocation) -> Self {
        self.row.location = location;
        self
    }
}

impl Widget for RadioButtonPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let title = self.row.title;
        let row = self
            .row
            .show(ui, self.selected, RadioButton::new(self.selected));
        let response = row.response | row.inner;
        response.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::RadioButton,
                response.enabled(),
                self.selected,
                title,
            )
        });
        response
    }
}

// Preference lays out the end slot from right to left. Allocate the chevron
// first to preserve its size even when a value string is very long.
fn end_actions(ui: &mut Ui, value: Option<&str>, arrow: bool) {
    let p = Palette::of(ui);
    let tint = if !crate::nav::paint_enabled(ui) {
        p.disabled_on_secondary_variant
    } else if p.dark {
        Color32::from_white_alpha(102)
    } else {
        Color32::from_black_alpha(102)
    };
    ui.spacing_mut().item_spacing.x = 8.;
    if arrow {
        let (rect, _) = ui.allocate_exact_size(vec2(10., 16.), Sense::hover());
        Symbol::Next.paint_weighted(
            ui.painter(),
            Rect::from_center_size(rect.center(), vec2(12., 32.)),
            tint,
            250.,
        );
    }
    if let Some(value) = value {
        let width = ui.available_width().max(0.);
        if width > 0. {
            let mut job =
                LayoutJob::simple_singleline(value.to_owned(), FontId::proportional(14.), tint);
            job.wrap = TextWrapping::truncate_at_width(width);
            let line = ui.painter().layout_job(job);
            let (rect, response) = ui.allocate_exact_size(line.size(), Sense::hover());
            if line.elided {
                response.on_hover_text(value);
            }
            ui.painter().galley(rect.min, line, tint);
        }
    }
}

/// An action row with the light Miuix Next symbol and an optional trailing value.
#[must_use = "add the arrow preference with ui.add(...)"]
pub struct ArrowPreference<'a> {
    row: Preference<'a>,
    value: Option<&'a str>,
}

impl<'a> ArrowPreference<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            row: Preference::new(title).clickable(),
            value: None,
        }
    }

    pub fn summary(mut self, summary: &'a str) -> Self {
        self.row = self.row.summary(summary);
        self
    }

    pub fn value_text(mut self, value: &'a str) -> Self {
        self.value = Some(value);
        self
    }

    /// Insert custom end actions before the value and chevron. Their response
    /// is independent of the main navigation click.
    pub fn show<R>(self, ui: &mut Ui, actions: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.row.show(ui, |ui| {
            end_actions(ui, self.value, true);
            actions(ui)
        })
    }
}

impl Widget for ArrowPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui, |_| ()).response
    }
}

/// A settings row with a caption and a full-width track.
#[must_use = "add the slider preference with ui.add(...)"]
pub struct SliderSetting<'a, S> {
    row: Preference<'a>,
    slider: S,
    value: Option<&'a str>,
    clickable: bool,
}

/// Single-value slider preference.
pub type SliderPreference<'a> = SliderSetting<'a, Slider<'a>>;
/// A caption followed by a full-width, two-thumb [`RangeSlider`].
///
/// The selection contains the lower and upper endpoints, respectively.
/// Use `ui.add_enabled(false, row)` to disable the entire preference.
///
/// ```rust
/// # use miuix::RangeSliderPreference;
/// # fn example(ui: &mut egui::Ui) {
/// let mut selection = [20.0, 80.0];
/// let text = format!("{} – {}", selection[0], selection[1]);
/// let response = ui.add(
///     RangeSliderPreference::new("Price", &mut selection, 0.0..=100.0)
///         .summary("Select a price range")
///         .value_text(&text)
///         .steps(9)
///         .show_key_points(true),
/// );
/// if response.changed() {
///     // Read the updated endpoints from selection.
/// }
/// # }
/// ```
pub type RangeSliderPreference<'a> = SliderSetting<'a, RangeSlider<'a>>;
impl<'a> SliderSetting<'a, Slider<'a>> {
    pub fn new(title: &'a str, value: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        Self {
            row: Preference::new(title),
            slider: Slider::new(value, range),
            value: None,
            clickable: false,
        }
    }

    /// Set the number of intermediate stops, excluding both endpoints.
    pub fn steps(mut self, steps: u16) -> Self {
        self.slider = self.slider.steps(steps);
        self
    }

    pub fn show_key_points(mut self, show: bool) -> Self {
        self.slider = self.slider.show_key_points(show);
        self
    }

    pub fn reverse_direction(mut self, reverse: bool) -> Self {
        self.slider = self.slider.reverse_direction(reverse);
        self
    }
}
impl<'a> SliderSetting<'a, RangeSlider<'a>> {
    pub fn new(title: &'a str, value: &'a mut [f32; 2], range: RangeInclusive<f32>) -> Self {
        Self {
            row: Preference::new(title),
            slider: RangeSlider::new(value, range),
            value: None,
            clickable: false,
        }
    }

    /// Set the number of intermediate stops, excluding both endpoints.
    pub fn steps(mut self, steps: u16) -> Self {
        self.slider = self.slider.steps(steps);
        self
    }

    pub fn show_key_points(mut self, show: bool) -> Self {
        self.slider = self.slider.show_key_points(show);
        self
    }
}
impl<'a, S: Widget> SliderSetting<'a, S> {
    pub fn summary(mut self, summary: &'a str) -> Self {
        self.row = self.row.summary(summary);
        self
    }

    pub fn value_text(mut self, value: &'a str) -> Self {
        self.value = Some(value);
        self
    }

    /// Display a chevron and enable a separate action on the heading.
    pub fn clickable(mut self) -> Self {
        self.clickable = true;
        self.row = self.row.clickable();
        self
    }

    /// The outer response belongs to the heading and `inner` belongs to the
    /// slider. Inspect `inner.changed()` and `inner.drag_stopped()` separately.
    pub fn show(self, ui: &mut Ui) -> InnerResponse<Response> {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let header = self
                .row
                .show(ui, |ui| end_actions(ui, self.value, self.clickable));
            let side = ((ui.available_width() - 29.) * 0.5).clamp(0., 16.) as i8;
            let slider = Frame::NONE
                .inner_margin(Margin {
                    left: side,
                    right: side,
                    top: 0,
                    bottom: 16,
                })
                .show(ui, |ui| ui.add(self.slider))
                .inner;
            InnerResponse {
                response: header.response,
                inner: slider,
            }
        })
        .inner
    }
}

impl<S: Widget> Widget for SliderSetting<'_, S> {
    fn ui(self, ui: &mut Ui) -> Response {
        let row = self.show(ui);
        // Retain the slider's id so requesting focus targets its keyboard input.
        row.inner | row.response
    }
}

#[cfg(test)]
mod range_tests {
    use super::*;
    use egui::{
        CentralPanel, Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2,
    };

    fn frame(
        ctx: &Context,
        selection: &mut [f32; 2],
        enabled: bool,
        events: Vec<Event>,
    ) -> InnerResponse<Response> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 240.))),
            events,
            ..Default::default()
        };
        let mut result = None;
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                if !enabled {
                    ui.disable();
                }
                result = Some(
                    RangeSliderPreference::new("Price", selection, 0.0..=100.0)
                        .summary("Choose an interval")
                        .value_text("Selected range")
                        .clickable()
                        .steps(3)
                        .show_key_points(true)
                        .show(ui),
                );
            });
        });
        result.unwrap()
    }

    fn click(
        ctx: &Context,
        selection: &mut [f32; 2],
        enabled: bool,
        pos: Pos2,
    ) -> InnerResponse<Response> {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(
            ctx,
            selection,
            enabled,
            vec![Event::PointerMoved(pos), button(true)],
        );
        frame(ctx, selection, enabled, vec![button(false)])
    }

    #[test]
    fn track_clicks_update_the_nearest_endpoint() {
        let ctx = Context::default();
        let mut selection = [0., 100.];
        let row = frame(&ctx, &mut selection, true, vec![]);
        let track = row.inner.rect;
        let at = |t: f32| pos2(track.left() + t * track.width(), track.center().y);

        assert!(track.top() >= row.response.rect.bottom());

        let lower = click(&ctx, &mut selection, true, at(0.25));
        assert!(lower.inner.changed());
        assert!(!lower.response.clicked());
        assert_eq!(selection, [25., 100.]);

        let upper = click(&ctx, &mut selection, true, at(0.75));
        assert!(upper.inner.changed());
        assert!(!upper.response.clicked());
        assert_eq!(selection, [25., 75.]);
    }

    #[test]
    fn heading_click_is_independent_of_selection() {
        let ctx = Context::default();
        let mut selection = [25., 75.];
        let row = frame(&ctx, &mut selection, true, vec![]);
        let result = click(&ctx, &mut selection, true, row.response.rect.center());

        assert!(result.response.clicked());
        assert!(!result.inner.changed());
        assert_eq!(selection, [25., 75.]);
    }

    #[test]
    fn disabled_preference_ignores_heading_and_track_clicks() {
        let ctx = Context::default();
        let mut selection = [0., 100.];
        let row = frame(&ctx, &mut selection, false, vec![]);

        assert!(!row.response.enabled());
        assert!(!row.inner.enabled());

        let heading = click(&ctx, &mut selection, false, row.response.rect.center());
        assert!(!heading.response.clicked());

        let track = click(&ctx, &mut selection, false, row.inner.rect.center());
        assert!(!track.inner.changed());
        assert_eq!(selection, [0., 100.]);
    }

    #[test]
    fn display_does_not_rewrite_external_selection() {
        let ctx = Context::default();
        let mut selection = [120., -10.];
        let row = frame(&ctx, &mut selection, true, vec![]);

        assert!(!row.inner.changed());
        assert_eq!(selection, [120., -10.]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Card;
    use egui::{CentralPanel, Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput};

    fn frame<T>(ctx: &Context, events: Vec<Event>, mut rows: impl FnMut(&mut Ui) -> T) -> T {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 520.))),
            events,
            ..Default::default()
        };
        let mut output = None;
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                output = Some(Card::new().show(ui, &mut rows).inner);
            });
        });
        output.unwrap()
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

    #[test]
    fn switch_body_and_control_each_toggle_once() {
        let ctx = Context::default();
        let mut checked = false;
        let mut draw = |events, enabled| {
            let response = frame(&ctx, events, |ui| {
                ui.add_enabled(
                    enabled,
                    SwitchPreference::new("Backups", &mut checked).summary("Every night"),
                )
            });
            (response, checked)
        };
        let rect = draw(vec![], true).0.rect;
        assert_eq!(rect.height(), 76.);
        let track = rect.right_center() - vec2(40., 0.);
        let (row, state) = draw(click(rect.center()), true);
        assert!(row.changed() && state);
        let (control, state) = draw(click(track), true);
        assert!(control.changed() && !state);
        draw(vec![], false);
        for point in [track, rect.center()] {
            let (disabled, state) = draw(click(point), false);
            assert!(!disabled.changed() && !state);
        }
    }

    #[test]
    fn leading_and_trailing_indicators_report_activation() {
        for location in [ChoiceLocation::Start, ChoiceLocation::End] {
            let ctx = Context::default();
            let mut checked = false;
            let mut draw = |events| {
                let (check, radio) = frame(&ctx, events, |ui| {
                    let check =
                        ui.add(CheckboxPreference::new("Wi-Fi", &mut checked).location(location));
                    let radio = ui.add(
                        RadioButtonPreference::new("Automatic", true)
                            .location(location)
                            .summary("Recommended"),
                    );
                    (check, radio)
                });
                (check, radio, checked)
            };
            let (check, radio, _) = draw(vec![]);
            let slot = |rect: Rect| match location {
                ChoiceLocation::Start => rect.left_center() + vec2(29., 0.),
                ChoiceLocation::End => rect.right_center() - vec2(29., 0.),
            };
            let (changed, _, state) = draw(click(slot(check.rect)));
            assert!(changed.clicked() && changed.changed() && state);
            let (changed, _, state) = draw(click(check.rect.center()));
            assert!(changed.changed() && !state);
            assert!(draw(click(slot(radio.rect))).1.clicked());
            assert!(draw(click(radio.rect.center())).1.clicked());
        }
    }

    #[test]
    fn slider_heading_and_track_are_independent() {
        let ctx = Context::default();
        let mut volume = 0.;
        let mut draw = |events| {
            let row = frame(&ctx, events, |ui| {
                SliderPreference::new("Volume", &mut volume, 0.0..=100.0)
                    .clickable()
                    .steps(3)
                    .show_key_points(true)
                    .value_text("Media")
                    .show(ui)
            });
            (row, volume)
        };
        let (row, _) = draw(vec![]);
        let track = row.inner.rect;
        assert!(track.top() >= row.response.rect.bottom());
        let (heading, value) = draw(click(row.response.rect.center()));
        assert!(heading.response.clicked() && !heading.inner.changed());
        assert_eq!(value, 0.);
        let (slider, value) = draw(click(track.center()));
        assert!(slider.inner.changed() && !slider.response.clicked());
        assert_eq!(value, 50.);
        slider.inner.request_focus();
        let (slider, value) = draw(vec![Event::Key {
            key: Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(slider.inner.changed());
        assert_eq!(value, 75.);
    }

    #[test]
    fn arrow_value_is_clickable_even_with_long_text() {
        let ctx = Context::default();
        let show = |ui: &mut Ui| {
            ui.add_sized(
                vec2(180., 76.),
                ArrowPreference::new("Language")
                    .summary("Interface")
                    .value_text("Use the device language"),
            )
        };
        let row = frame(&ctx, vec![], show);
        assert!(row.rect.width() <= 180.);
        assert!(frame(&ctx, click(row.rect.right_center() - vec2(21., 0.)), show).clicked());
    }
}
