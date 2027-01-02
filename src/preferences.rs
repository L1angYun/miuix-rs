// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 SwitchPreference, CheckboxPreference,
// RadioButtonPreference, SliderPreference, ArrowPreference and StartActionSlot.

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
    Align, InnerResponse, Layout, Margin, Response, Ui, UiBuilder, Widget, WidgetInfo, WidgetType,
};
#[cfg(test)]
use egui::{Frame, Rect, Sense, Vec2, vec2};

#[cfg(test)]
use crate::Palette;
use crate::{
    Checkbox, CheckboxColors, Preference, RadioButton, RadioButtonColors, RangeSlider, Slider,
    SliderColors, SliderHapticEffect, SliderResponse, Switch, SwitchColors, ToggleableState,
    surfaces::{BasicComponentColors, PreferenceAction},
    typography::platform_dp,
};

mod colors;
pub use colors::{EndActionColors, RadioButtonPreferenceColors};
#[cfg(feature = "accesskit")]
pub(crate) mod accessibility;

// A slot inherits its parent's Arc<Style>. Asking for spacing_mut() clones
// the whole style, even when the requested gap is already in effect.
fn horizontal_gap(ui: &mut Ui, gap: f32) {
    if ui.spacing().item_spacing.x != gap {
        ui.spacing_mut().item_spacing.x = gap;
    }
}

// Each convenience widget forwards the same header options to BasicComponent.
macro_rules! row_options {
    () => {
        pub fn summary(mut self, summary: &'a str) -> Self {
            self.row = self.row.summary(summary);
            self
        }

        /// Replace the visible labels with a column. The title still names the row.
        pub fn content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
            self.row = self.row.content(content);
            self
        }

        /// Override the built-in title ink for this row.
        pub fn title_color(mut self, colors: BasicComponentColors) -> Self {
            self.row = self.row.title_color(colors);
            self
        }

        /// Override the built-in summary ink for this row.
        pub fn summary_color(mut self, colors: BasicComponentColors) -> Self {
            self.row = self.row.summary_color(colors);
            self
        }

        /// Insets shared by the heading, leading/trailing actions and bottom content.
        pub fn inside_margin(mut self, margin: Margin) -> Self {
            self.row = self.row.inside_margin(margin);
            self
        }

        /// Leading content is measured once before allocating space for the text.
        pub fn start_action(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
            self.row = self.row.start_action(content);
            self
        }

        /// Additional controls before the trailing indicator or arrow.
        pub fn end_actions(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
            self.end = Some(Box::new(content));
            self
        }

        /// Full-width content under the labels and above any slider track.
        pub fn bottom_action(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
            self.row = self.row.bottom_action(content);
            self
        }

        /// Keep the press indication visible without generating a click.
        pub fn hold_down_state(mut self, held: bool) -> Self {
            self.row = self.row.hold_down_state(held);
            self
        }
    };
}

/// A whole-row toggle with a draggable switch at the end.
#[must_use = "add the switch preference with ui.add(...)"]
pub struct SwitchPreference<'a> {
    row: Preference<'a>,
    end: Option<PreferenceAction<'a>>,
    checked: &'a mut bool,
    reverse: Option<bool>,
    colors: Option<SwitchColors>,
}

impl<'a> SwitchPreference<'a> {
    pub fn new(title: &'a str, checked: &'a mut bool) -> Self {
        Self {
            row: Preference::new(title).clickable(),
            end: None,
            checked,
            reverse: None,
            colors: None,
        }
    }

    row_options!();

    /// Enable or disable both the row and its switch. This also sets their
    /// colors when the page is first drawn beneath a navigation overlay.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.row.local_enabled = Some(enabled);
        self
    }

    /// Override the reading direction. A reversed switch is checked on the left.
    pub fn reverse_direction(mut self, reverse: bool) -> Self {
        self.reverse = Some(reverse);
        self
    }

    /// Customize only this row's switch track and thumb.
    pub fn switch_colors(mut self, colors: SwitchColors) -> Self {
        self.colors = Some(colors);
        self
    }
}

impl Widget for SwitchPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let enabled = self.row.local_enabled;
        if enabled == Some(false) && ui.is_enabled() {
            return ui.add_enabled(false, self);
        }
        let title = self.row.title;
        #[cfg(feature = "accesskit")]
        let summary = self.row.summary;
        let row = self.row.show_with_custom_role(ui, |ui| {
            let mut switch = Switch::new(&mut *self.checked);
            if let Some(enabled) = enabled {
                switch = switch.enabled(enabled);
            }
            if let Some(colors) = self.colors {
                switch = switch.colors(colors);
            }
            if let Some(reverse) = self.reverse {
                switch = switch.reverse_direction(reverse);
            }
            let control = ui.add(switch);
            if let Some(end) = self.end {
                let gap = platform_dp(ui, 8.);
                indicator_action(ui, true, gap, end);
            }
            control
        });
        #[cfg(feature = "accesskit")]
        let control = row.inner.id;
        let response = toggle_response(row, self.checked);
        response.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::Checkbox,
                response.enabled(),
                *self.checked,
                title,
            )
        });
        #[cfg(feature = "accesskit")]
        accessibility::switch(&response, control, title, summary, *self.checked);
        response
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

// SwitchPreference and both choice rows put custom actions in their own Row.
// Measure once, using the adjacent indicator's height for CenterVertically.
// The gap belongs to the group, not to every widget in the caller's closure.
fn indicator_action(ui: &mut Ui, adjacent: bool, gap: f32, action: PreferenceAction<'_>) {
    let mut bounds = ui.max_rect();
    let mut layout = *ui.layout();
    if layout.prefer_right_to_left() {
        bounds.max.x = (ui.min_rect().left() - gap).max(bounds.left());
    } else {
        bounds.min.x = (ui.min_rect().right() + gap).min(bounds.right());
    }
    if !adjacent {
        // Moving a choice to the opposite side must not transfer keyboard
        // focus between its indicator and an unrelated action.
        ui.skip_ahead_auto_ids(1);
        // An end Row keeps its outer padding even when its body is empty.
        ui.add_space(gap);
    } else if layout.vertical_align() == Align::Min {
        bounds.max.y = bounds.top() + ui.min_size().y;
        layout.cross_align = Align::Center;
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(bounds).layout(layout));
    action(&mut child);
    if child.min_size().x > 0. {
        ui.expand_to_include_rect(child.min_rect());
    }
}

// StartActionSlot.kt reserves five points after a nonempty action only.
// The outer Preference supplies a separate eight-point gap before the label.
fn choice_row(
    mut row: Preference<'_>,
    ui: &mut Ui,
    location: ChoiceLocation,
    end: Option<PreferenceAction<'_>>,
    control: impl FnOnce(&mut Ui) -> Response,
) -> InnerResponse<Response> {
    let start = row.start.take();
    let leading = |ui: &mut Ui| {
        if start.is_none() && location == ChoiceLocation::End {
            return;
        }
        let spacing = platform_dp(ui, 5.);
        let rtl = ui.layout().prefer_right_to_left();
        if let Some(start) = start {
            let adjacent = location == ChoiceLocation::Start;
            indicator_action(ui, adjacent, if adjacent { spacing } else { 0. }, start);
        }
        if ui.min_size().x > 0. {
            let edge = if rtl {
                (ui.min_rect().left() - spacing).max(ui.max_rect().left())
            } else {
                (ui.min_rect().right() + spacing).min(ui.max_rect().right())
            };
            ui.expand_to_include_x(edge);
        }
    };
    let trailing = |ui: &mut Ui| {
        if let Some(end) = end {
            let gap = platform_dp(ui, 8.);
            indicator_action(ui, location == ChoiceLocation::End, gap, end);
        }
    };
    match location {
        ChoiceLocation::Start => {
            let mut indicator = None;
            let before = |ui: &mut Ui| {
                indicator = Some(control(ui));
                leading(ui);
            };
            let result = row.show_slots(ui, Some(before), trailing);
            InnerResponse {
                response: result.response,
                inner: indicator.expect("a leading action is always measured"),
            }
        }
        ChoiceLocation::End => row.show_slots(ui, Some(leading), |ui| {
            let indicator = control(ui);
            trailing(ui);
            indicator
        }),
    }
}

enum Checked<'a> {
    Bound(&'a mut bool),
    Controlled(bool),
    ReadOnly(bool),
}

/// A toggle with a circular checkbox. The default location is the start of the row.
#[must_use = "add the checkbox preference with ui.add(...)"]
pub struct CheckboxPreference<'a> {
    row: Preference<'a>,
    end: Option<PreferenceAction<'a>>,
    location: CheckboxLocation,
    checked: Checked<'a>,
    mixed: bool,
    colors: Option<CheckboxColors>,
}

impl<'a> CheckboxPreference<'a> {
    pub fn new(title: &'a str, checked: &'a mut bool) -> Self {
        Self::build(title, Checked::Bound(checked))
    }

    /// Display an enabled checkbox without installing a toggle action.
    pub fn read_only(title: &'a str, checked: bool) -> Self {
        Self::build(title, Checked::ReadOnly(checked))
    }

    /// Report clicks on either the row or the indicator without writing a value.
    /// Rebuild with the caller's chosen state, including an indeterminate state.
    pub fn controlled(title: &'a str, state: ToggleableState) -> Self {
        Self::build(title, Checked::Controlled(state == ToggleableState::On))
            .indeterminate(state == ToggleableState::Indeterminate)
    }

    fn build(title: &'a str, checked: Checked<'a>) -> Self {
        Self {
            row: Preference::new(title).interactive(!matches!(checked, Checked::ReadOnly(_))),
            end: None,
            location: ChoiceLocation::Start,
            checked,
            mixed: false,
            colors: None,
        }
    }

    row_options!();

    pub fn location(mut self, location: CheckboxLocation) -> Self {
        self.location = location;
        self
    }

    /// Style the checkbox independently of the surrounding labels.
    pub fn checkbox_colors(mut self, colors: CheckboxColors) -> Self {
        self.colors = Some(colors);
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
        let indicator = |ui: &mut Ui, mut checkbox: Checkbox<'_>| {
            if let Some(colors) = self.colors {
                checkbox = checkbox.colors(colors);
            }
            ui.add(checkbox.indeterminate(self.mixed))
        };
        let (response, checked) = match self.checked {
            Checked::Bound(checked) => {
                let result = choice_row(self.row, ui, self.location, self.end, |ui| {
                    indicator(ui, Checkbox::new(&mut *checked))
                });
                (toggle_response(result, checked), *checked)
            }
            Checked::Controlled(checked) => {
                let state = if checked {
                    ToggleableState::On
                } else {
                    ToggleableState::Off
                };
                let result = choice_row(self.row, ui, self.location, self.end, |ui| {
                    indicator(ui, Checkbox::controlled(state))
                });
                (result.response | result.inner, checked)
            }
            Checked::ReadOnly(checked) => {
                let result = choice_row(self.row, ui, self.location, self.end, |ui| {
                    indicator(ui, Checkbox::read_only(checked))
                });
                (result.response, checked)
            }
        };
        response.widget_info(|| {
            let mut info =
                WidgetInfo::selected(WidgetType::Checkbox, response.enabled(), checked, title);
            if self.mixed && !response.changed() {
                info.selected = None;
            }
            info
        });
        response
    }
}

/// A choice whose title and summary use the primary color when selected.
/// As with [`crate::RadioButton`], update the caller's selection on `clicked()`.
#[must_use = "add the radio preference with ui.add(...)"]
pub struct RadioButtonPreference<'a> {
    row: Preference<'a>,
    end: Option<PreferenceAction<'a>>,
    location: RadioButtonLocation,
    selected: bool,
    indicator_colors: Option<RadioButtonColors>,
}

impl<'a> RadioButtonPreference<'a> {
    pub fn new(title: &'a str, selected: bool) -> Self {
        let mut row = Preference::new(title).clickable();
        row.accent = selected;
        Self {
            row,
            end: None,
            location: ChoiceLocation::Start,
            selected,
            indicator_colors: None,
        }
    }

    row_options!();

    /// An unclickable row keeps the current selection's colors.
    pub fn clickable(mut self, clickable: bool) -> Self {
        self.row = self.row.interactive(clickable);
        self
    }

    /// Choose title and summary colors for the current selection.
    pub fn colors(mut self, colors: RadioButtonPreferenceColors) -> Self {
        let (title, summary) = if self.selected {
            (colors.selected_title_color, colors.selected_summary_color)
        } else {
            (colors.title_color, colors.summary_color)
        };
        self.row = self.row.title_color(title).summary_color(summary);
        self
    }

    /// Customize the selected mark separately from the row's text.
    pub fn radio_button_colors(mut self, colors: RadioButtonColors) -> Self {
        self.indicator_colors = Some(colors);
        self
    }

    pub fn location(mut self, location: RadioButtonLocation) -> Self {
        self.location = location;
        self
    }
}

impl Widget for RadioButtonPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let title = self.row.title;
        let result = choice_row(self.row, ui, self.location, self.end, |ui| {
            let mut indicator = RadioButton::read_only(self.selected);
            if let Some(colors) = self.indicator_colors {
                indicator = indicator.colors(colors);
            }
            ui.add(indicator)
        });
        let response = result.response;
        // The row owns selection. The passive indicator must not emit a second request.
        if response.enabled() && response.sense.senses_click() && response.clicked() {
            let kind = if self.selected {
                crate::HapticFeedbackType::ToggleOff
            } else {
                crate::HapticFeedbackType::ToggleOn
            };
            crate::perform_haptic_feedback(ui.ctx(), response.id, kind);
        }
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

pub(crate) mod end_actions;

/// An action row with the light Miuix Next symbol and an optional trailing value.
#[must_use = "add the arrow preference with ui.add(...)"]
pub struct ArrowPreference<'a> {
    row: Preference<'a>,
    end: Option<PreferenceAction<'a>>,
    value: Option<&'a str>,
    action_colors: Option<EndActionColors>,
}

impl<'a> ArrowPreference<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            row: Preference::new(title).clickable(),
            end: None,
            value: None,
            action_colors: None,
        }
    }

    row_options!();

    /// Keep the chevron and enabled colors but allow a passive row.
    pub fn clickable(mut self, clickable: bool) -> Self {
        self.row = self.row.interactive(clickable);
        self
    }

    pub fn value_text(mut self, value: &'a str) -> Self {
        self.value = Some(value);
        self
    }

    /// Override the value and chevron ink without coloring custom actions.
    pub fn end_action_colors(mut self, colors: EndActionColors) -> Self {
        self.action_colors = Some(colors);
        self
    }

    /// Insert custom end actions before the value and chevron. Their response
    /// is independent of the main navigation click.
    pub fn show<R>(self, ui: &mut Ui, actions: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.row.show(ui, |ui| {
            end_actions::preference(ui, true, self.value, self.action_colors, None, |ui| {
                if let Some(end) = self.end {
                    end_actions::custom(ui, true, end);
                }
                actions(ui)
            })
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
    has_title: bool,
    end: Option<PreferenceAction<'a>>,
    slider: S,
    track_height: f32,
    value: Option<&'a str>,
    action_colors: Option<EndActionColors>,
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
        Self::from_track(Some(title), Slider::new(value, range))
    }

    /// Omit the title line. A summary or actions can still appear above the track.
    pub fn untitled(value: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        Self::from_track(None, Slider::new(value, range))
    }

    /// Set the number of intermediate stops, excluding both endpoints.
    pub fn steps(mut self, steps: u16) -> Self {
        self.slider = self.slider.steps(steps);
        self
    }

    /// Set explicit marker values independently of the number of selectable steps.
    pub fn key_points(mut self, values: &'a [f32]) -> Self {
        self.slider = self.slider.key_points(values);
        self
    }

    /// Snap to key points within this fraction of the selectable range.
    pub fn magnet_threshold(mut self, distance: f32) -> Self {
        self.slider = self.slider.magnet_threshold(distance);
        self
    }

    pub fn show_key_points(mut self, show: bool) -> Self {
        self.slider = self.slider.show_key_points(show);
        self
    }

    /// Configure pointer feedback on the track. Defaults to [`SliderHapticEffect::Edge`].
    pub fn haptic_effect(mut self, effect: SliderHapticEffect) -> Self {
        self.slider = self.slider.haptic_effect(effect);
        self
    }

    /// Set the track thickness in logical points.
    pub fn thickness(self, thickness: f32) -> Self {
        self.with_track_height(thickness, Slider::thickness)
    }

    /// Override colors only for the embedded slider.
    pub fn slider_colors(mut self, colors: SliderColors) -> Self {
        self.slider = self.slider.colors(colors);
        self
    }

    pub fn reverse_direction(mut self, reverse: bool) -> Self {
        self.slider = self.slider.reverse_direction(reverse);
        self
    }

    /// Also report the end of an accepted edit, including taps on the current value.
    pub fn show_with_finished(self, ui: &mut Ui) -> InnerResponse<SliderResponse> {
        self.show_with(ui, Slider::show)
    }
}
impl<'a> SliderSetting<'a, RangeSlider<'a>> {
    pub fn new(title: &'a str, value: &'a mut [f32; 2], range: RangeInclusive<f32>) -> Self {
        Self::from_track(Some(title), RangeSlider::new(value, range))
    }

    /// Omit the title line. A summary or actions can still appear above the track.
    pub fn untitled(value: &'a mut [f32; 2], range: RangeInclusive<f32>) -> Self {
        Self::from_track(None, RangeSlider::new(value, range))
    }

    /// Set the number of intermediate stops, excluding both endpoints.
    pub fn steps(mut self, steps: u16) -> Self {
        self.slider = self.slider.steps(steps);
        self
    }

    /// Set explicit marker values independently of the number of selectable steps.
    pub fn key_points(mut self, values: &'a [f32]) -> Self {
        self.slider = self.slider.key_points(values);
        self
    }

    /// Snap to key points within this fraction of the selectable range.
    pub fn magnet_threshold(mut self, distance: f32) -> Self {
        self.slider = self.slider.magnet_threshold(distance);
        self
    }

    pub fn show_key_points(mut self, show: bool) -> Self {
        self.slider = self.slider.show_key_points(show);
        self
    }

    /// Configure pointer feedback for both thumbs. Defaults to [`SliderHapticEffect::Edge`].
    pub fn haptic_effect(mut self, effect: SliderHapticEffect) -> Self {
        self.slider = self.slider.haptic_effect(effect);
        self
    }

    /// Set the range track thickness in logical points.
    pub fn thickness(self, thickness: f32) -> Self {
        self.with_track_height(thickness, RangeSlider::thickness)
    }

    /// Override colors for the range track, key points and both thumbs.
    pub fn slider_colors(mut self, colors: SliderColors) -> Self {
        self.slider = self.slider.colors(colors);
        self
    }

    /// Report one edit completion even if the active thumb changed during the drag.
    pub fn show_with_finished(self, ui: &mut Ui) -> InnerResponse<SliderResponse> {
        self.show_with(ui, RangeSlider::show)
    }
}
impl<'a, S: Widget> SliderSetting<'a, S> {
    row_options!();

    fn from_track(title: Option<&'a str>, slider: S) -> Self {
        Self {
            row: Preference::new(title.unwrap_or_default()),
            has_title: title.is_some(),
            end: None,
            slider,
            track_height: 28.,
            value: None,
            action_colors: None,
            clickable: false,
        }
    }

    fn with_track_height(mut self, height: f32, apply: impl FnOnce(S, f32) -> S) -> Self {
        if height.is_finite() && height > 0. {
            self.track_height = height;
            self.slider = apply(self.slider, height);
        }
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

    /// Override the value and optional chevron separately from the slider.
    pub fn end_action_colors(mut self, colors: EndActionColors) -> Self {
        self.action_colors = Some(colors);
        self
    }

    /// The outer response belongs to the heading and `inner` belongs to the
    /// slider. Inspect `inner.changed()` and `inner.drag_stopped()` separately.
    pub fn show(self, ui: &mut Ui) -> InnerResponse<Response> {
        self.show_with(ui, |slider, ui| ui.add(slider))
    }

    fn show_with<R>(self, ui: &mut Ui, track: impl FnOnce(S, &mut Ui) -> R) -> InnerResponse<R> {
        let rtl = crate::controls::reading_rtl(ui);
        ui.with_layout(
            Layout::top_down(if rtl { Align::Max } else { Align::Min }),
            |ui| {
                if ui.spacing().item_spacing.y != 0. {
                    ui.spacing_mut().item_spacing.y = 0.;
                }
                let margin = self.row.margin;
                let density = if crate::typography::uses_platform_metrics(ui) {
                    ui.pixels_per_point()
                } else {
                    1.
                };
                let dp = |points: f32| (points * density).round() / density;
                let bottom = dp(f32::from(margin.bottom));
                // above_track adds the unrounded bottom margin to its reservation.
                let reserved = self.track_height + (bottom - f32::from(margin.bottom));
                #[cfg(feature = "accesskit")]
                let caption = (self.row.title, self.row.summary);
                let header = self
                    .row
                    .above_track(reserved, self.has_title)
                    .show(ui, |ui| {
                        if self.clickable || self.value.is_some() || self.end.is_some() {
                            end_actions::preference(
                                ui,
                                self.clickable,
                                self.value,
                                self.action_colors,
                                self.end,
                                |_| (),
                            );
                        }
                    });
                // Leave room for both round caps and some thumb travel.
                // Preserve asymmetric insets when they fit, shrinking the
                // larger one first on narrow rows.
                let budget = (ui.available_width() - self.track_height - 1.).max(0.);
                let left = dp(f32::from(margin.left));
                let right = dp(f32::from(margin.right));
                let side =
                    ((budget - left.min(right).min(budget * 0.5)) * density).floor() / density;
                // Apply the same independently rounded insets as the header.
                // A transparent Frame would round these back to whole points
                // and register an extra shape and hover target on every row.
                let padding = egui::epaint::MarginF32 {
                    left: left.min(side),
                    right: right.min(side),
                    top: 0.,
                    bottom,
                };
                let mut bounds = ui.available_rect_before_wrap() - padding;
                bounds.max = bounds.max.max(bounds.min);
                let mut slot = ui.new_child(UiBuilder::new().max_rect(bounds));
                #[cfg(feature = "accesskit")]
                let track_id = slot.next_auto_id();
                let slider = track(self.slider, &mut slot);
                #[cfg(feature = "accesskit")]
                accessibility::track_label(ui.ctx(), track_id, caption);
                ui.advance_cursor_after_rect(slot.min_rect() + padding);
                // BasicComponent's minimum starts at the header. The cursor
                // is already below the track and its final bottom padding.
                ui.expand_to_include_y(header.response.rect.top() + dp(56.));
                InnerResponse {
                    response: header.response,
                    inner: slider,
                }
            },
        )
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
mod interaction_tests;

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
            for target in [slot(radio.rect), radio.rect.center()] {
                let repeat = draw(click(target)).1;
                assert!(repeat.clicked() && !repeat.changed());
            }
        }
    }

    #[test]
    fn slider_insets_keep_the_gap_separate_from_the_final_bottom_padding() {
        let ctx = Context::default();
        let mut value = 0.;
        let draw = |ui: &mut Ui| {
            let margin = Margin {
                left: 12,
                right: 24,
                top: 18,
                bottom: 0,
            };
            let first = SliderPreference::new("Rows", &mut value, 0.0..=1.)
                .inside_margin(margin)
                .show(ui);
            let second = SliderPreference::new("Height", &mut value, 0.0..=1.)
                .inside_margin(Margin::same(16))
                .show(ui);
            (first, second, ui.min_rect())
        };
        let (first, second, bounds) = frame(&ctx, vec![], draw);
        let track = first.inner.rect;
        assert_eq!(track.left() - bounds.left(), 12.);
        assert_eq!(bounds.right() - track.right(), 24.);
        assert_eq!(track.top() - first.response.rect.top(), 18. + 24. + 8.);
        assert_eq!(track.bottom(), second.response.rect.top());
        assert_eq!(bounds.bottom() - second.inner.rect.bottom(), 16.);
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
