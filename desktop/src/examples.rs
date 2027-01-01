// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 example/shared PullToRefreshPage.kt,
// ComponentPage.kt and corresponding component/*Section.kt demos.

mod colors;
pub(crate) mod dialog;
mod refresh;
use crate::routes::sheets::SheetDemo;
use colors::Colors;
use refresh::RefreshDemo;

use egui::{Color32 as C, FontId, Frame, Id, Margin, Ui, vec2};
use miuix::{
    ArrowPreference, Button, Card, CheckboxPreference, ChoiceLocation, Dialog, DropdownEntry,
    DropdownItem, DropdownMenu, NumberPicker, Palette, Preference, PreferenceImeAction,
    PreferenceKeyboardType, RadioButtonPreference, RangeSlider, RangeSliderPreference,
    SecureTextFieldPreference, Slider, SliderHapticEffect, SliderPreference, SmallTitle, Snackbar,
    SpinnerPreference, SwitchPreference, Symbol, TextField, TextFieldPreference,
};
use std::{collections::HashSet, time::Duration};

const OPTIONS: &[&str] = &["Option 1", "Option 2", "Option 3", "Option 4"];

#[derive(Default)]
pub struct Examples {
    refresh: RefreshDemo,
    dialog: dialog::DialogPage,
    sheet: SheetDemo,
    snacks: SnackDemo,
    sliders: Sliders,
    picker: Colors,
    palette: Colors,
    numbers: Numbers,
    preferences: Preferences,
    /// One-shot request to enter Preferences at its menu examples.
    pub preferences_end: bool,
    /// Align the network fields with the first section on the next visit.
    pub preferences_fields: bool,
}

#[derive(Default)]
pub(crate) struct ContentOutput {
    pub message: Option<String>,
    /// Home and End move the entire page, including its adaptive title.
    pub page_edge: Option<egui::Align>,
}

const COMPONENT_END: f32 = 12.;

impl Examples {
    /// Editor ID in the most recently laid out Preferences page.
    pub(crate) fn preference_field_id(&self, title: &str) -> Id {
        self.preferences.field_scope.with(title)
    }

    // Standalone examples in component tests use the same content as the
    // route host, which supplies the scroll viewport and the adaptive bar.
    #[cfg(test)]
    pub fn show(&mut self, ui: &mut Ui, route: &str) -> Option<String> {
        if route == "PullToRefresh" {
            return self.show_content(ui, route).message;
        }
        let feedback = miuix::VerticalScrollBar::new()
            .id_salt(route)
            .show(ui, |ui| self.show_content(ui, route).message)
            .inner;
        self.show_overlay(ui, route);
        feedback
    }

    /// Scaffold places the host over the list and header on this route's layer.
    pub(crate) fn show_overlay(&mut self, ui: &mut Ui, route: &str) {
        if route == "Snackbar" {
            self.snacks.show_host(ui);
        }
    }

    pub(crate) fn show_content(&mut self, ui: &mut Ui, route: &str) -> ContentOutput {
        ui.spacing_mut().item_spacing = vec2(12., 0.);
        ui.style_mut().override_font_id = Some(FontId::proportional(17.));
        if route == "PullToRefresh" {
            self.show_refresh(ui, true);
            return ContentOutput::default();
        }
        ui.set_width(ui.available_width());
        let mut output = ContentOutput::default();
        match route {
            "Dialog" => self.dialog.show(ui),
            "BottomSheet" => self.sheet.show(ui),
            "Snackbar" => self.snacks.show(ui),
            "Slider" => self.sliders.show(ui),
            "ColorPicker" => output.message = self.picker.show(ui, false),
            "ColorPalette" => output.message = self.palette.show(ui, true),
            "NumberPicker" => self.numbers.show(ui),
            "Preferences" => {
                let end = std::mem::take(&mut self.preferences_end);
                let fields = std::mem::take(&mut self.preferences_fields);
                let (offset, edge) = self.preferences.show(ui, end);
                output.page_edge = edge;
                if fields && edge.is_none() {
                    // LazyColumn.scrollToItem keeps the leading content padding.
                    // Align with the first heading even below an adaptive bar.
                    let mut section = ui.min_rect();
                    section.min.y += offset;
                    ui.scroll_to_rect_animation(
                        section,
                        Some(egui::Align::Min),
                        egui::style::ScrollAnimation::none(),
                    );
                }
            }
            _ => {}
        }
        ui.add_space(COMPONENT_END);
        output
    }
}

pub(crate) fn group(ui: &mut Ui, title: &str, padding: i8, content: impl FnOnce(&mut Ui)) {
    if !title.is_empty() {
        ui.add(SmallTitle::new(title));
    }
    Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| {
            Card::new().padding(padding).show(ui, content);
        });
    ui.add_space(12.);
}

fn percent(x: f32) -> String {
    format!("{}%", (100. * x).round() as i32)
}

fn buttons(ui: &mut Ui, valid: bool) -> Option<bool> {
    ui.add_space(16.);
    ui.horizontal(|ui| {
        let w = ((ui.available_width() - ui.spacing().item_spacing.x) / 2.).max(1.);
        let cancel = ui.add(Button::new("Cancel").width(w));
        let accept = ui.add_enabled(valid, Button::new("Confirm").primary().width(w));
        if cancel.clicked() {
            Some(false)
        } else {
            accept.clicked().then_some(true)
        }
    })
    .inner
}

#[cfg(test)]
mod snackbar_tests;

#[derive(Default)]
struct SnackDemo {
    host: miuix::SnackbarHostState,
    actions: HashSet<Id>,
    action: Option<&'static str>,
    new_action: bool,
}

impl SnackDemo {
    fn dismiss(&mut self, oldest: bool) {
        let id = if oldest {
            self.host.oldest()
        } else {
            self.host.newest()
        };
        if let Some(id) = id {
            self.host.dismiss(id);
        }
    }

    fn show(&mut self, ui: &mut Ui) {
        group(ui, "Show Snackbar", 0, |ui| {
            let choices = [
                (
                    "Short (4s)",
                    "This message stays for 4 seconds.",
                    Some(4),
                    None,
                    false,
                ),
                (
                    "Long (10s)",
                    "This is a longer message that stays for 10 seconds.",
                    Some(10),
                    None,
                    false,
                ),
                (
                    "Custom (2s)",
                    "This message uses a custom 2-second duration.",
                    Some(2),
                    None,
                    false,
                ),
                (
                    self.action.unwrap_or("Action"),
                    "This message has an action button.",
                    Some(4),
                    Some("Undo"),
                    false,
                ),
                (
                    "Dismissible",
                    "Tap the close button to dismiss this message.",
                    Some(10),
                    None,
                    true,
                ),
                (
                    "Indefinite",
                    "This message stays until you dismiss it manually.",
                    None,
                    None,
                    true,
                ),
                (
                    "Action + Close",
                    "This message has both an action and a close button.",
                    Some(10),
                    Some("Undo"),
                    true,
                ),
            ];
            for (kind, (title, text, seconds, action, close)) in choices.into_iter().enumerate() {
                if ui.add(ArrowPreference::new(title)).clicked() {
                    let mut bar = Snackbar::new(text).close_button(close);
                    bar = match seconds {
                        Some(seconds) => bar.duration(Duration::from_secs(seconds)),
                        None => bar.indefinite(),
                    };
                    if let Some(action) = action {
                        bar = bar.action(action);
                    }
                    let id = self.host.enqueue(bar);
                    if kind == 3 {
                        self.actions.insert(id);
                        self.new_action = true;
                    }
                }
            }
        });
        group(ui, "Queue Actions", 0, |ui| {
            for (first, name) in [(true, "Dismiss Oldest"), (false, "Dismiss Newest")] {
                if ui.add(ArrowPreference::new(name)).clicked() {
                    self.dismiss(first);
                }
            }
        });
    }

    fn show_host(&mut self, ui: &mut Ui) {
        // During Back, only the clip shrinks. The full translated page
        // determines text wrapping and the swipe-to-dismiss distance.
        let bounds = ui.max_rect();
        // SnackbarSection.kt writes the shared title on every Action
        // completion, including an earlier request while a newer one lives.
        for event in self.host.show_in_ui(ui, bounds) {
            if self.actions.remove(&event.id) {
                self.action = Some(match event.result {
                    miuix::SnackbarResult::ActionPerformed => "Action: Undo",
                    miuix::SnackbarResult::Dismissed => "Action: Expired",
                });
                ui.ctx().request_repaint();
            }
        }
        // A new request wins over a timeout delivered in the same frame.
        if std::mem::take(&mut self.new_action) {
            self.action = Some("Action: Alive");
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod slider_tests;

struct Sliders {
    value: f32,
    steps: f32,
    range: [f32; 2],
    stops: [f32; 2],
    vertical: [f32; 5],
}

impl Default for Sliders {
    fn default() -> Self {
        Self {
            value: 0.3,
            steps: 3.,
            range: [0.2, 0.8],
            stops: [2., 6.],
            vertical: [0.3, 5., 5., 50., 0.7],
        }
    }
}

const CUSTOM_MARKS: &[f32] = &[0., 25., 50., 75., 100.];
const RANGE_MARKS: &[f32] = &[0., 20., 40., 60., 80., 100.];

// Row.weight rounds the shares independently, then distributes excess or
// missing pixels from the first column. The separators have no weight.
fn demo_widths<const N: usize>(width: f32, weights: [f32; N], scale: f32) -> [f32; N] {
    let pixels = (width.max(0.) * scale).round();
    let unit = pixels / weights.iter().sum::<f32>();
    let mut shares = weights.map(|weight| (weight * unit).round());
    let mut remaining = pixels - shares.iter().sum::<f32>();
    for share in &mut shares {
        let extra = remaining.clamp(-1., 1.);
        remaining -= extra;
        *share = (*share + extra).max(0.) / scale;
    }
    shares
}

fn slider_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    title: &str,
    value: &mut T,
    label: Option<fn(T) -> String>,
    slider: impl FnOnce(&mut Ui, &mut T),
) {
    let before = *value;
    // Preference measures its end slot before laying out the bottom control.
    // Defer the actual caption for input frames so its text and accessibility
    // label observe this edit without rerunning the entire page on every drag.
    let caption = Preference::new(title)
        .inside_margin(Margin {
            bottom: if label.is_some() { 0 } else { 16 },
            ..Margin::same(16)
        })
        .bottom_action(|ui| {
            use egui::emath::GuiRounding;
            // Compose places the track on a physical pixel. Snap the slot
            // before allocation so the thumb and both caps move together.
            let top = ui.cursor().top().round_ui();
            ui.add_space(miuix::typography::platform_dp(ui, top) - top);
            slider(ui, value);
        })
        .show(ui, |ui| {
            let format = label?;
            let style = miuix::typography::TextStyles::of(ui).body2;
            let ink = miuix::Colors::of(ui).on_surface_variant_actions;
            let make = move |s: String| miuix::Text::new(s).style(style).color(ink);
            let text = make(format(before));
            let mut slot = ui.new_child(egui::UiBuilder::new());
            if ui.input(|i| i.events.is_empty()) {
                ui.advance_cursor_after_rect(slot.add(text).rect);
                return None;
            }
            let size = text.layout(ui, ui.available_size()).size;
            ui.allocate_space(size);
            Some((slot, make, format, text, size))
        })
        .inner;
    if let Some((mut slot, make, format, text, size)) = caption {
        let current = if before == *value {
            text
        } else {
            make(format(*value))
        };
        let response = slot.add(current);
        // A wrapped caption can change the height of the entire row.
        if before != *value
            && (response.rect.height() - size.y).abs() * ui.pixels_per_point() >= 0.5
        {
            ui.ctx()
                .request_discard("Remeasure a wrapped slider caption");
        }
    }
}

impl Sliders {
    fn show(&mut self, ui: &mut Ui) {
        group(ui, "Slider", 0, |ui| {
            slider_row(ui, "Value", &mut self.value, Some(percent), |ui, v| {
                ui.add(Slider::new(v, 0.0..=1.0));
            });
            slider_row(
                ui,
                "Steps",
                &mut self.steps,
                Some(|v| format!("{v:.0}/8")),
                |ui, v| {
                    ui.add(Slider::new(v, 0.0..=8.0).steps(7).show_key_points(true));
                },
            );
            ui.add_enabled_ui(false, |ui| {
                slider_row(ui, "Disabled", &mut 0.7, None, |ui, v| {
                    ui.add(Slider::new(v, 0.0..=1.0).steps(9).show_key_points(true));
                });
            });
        });
        group(ui, "Range Slider", 0, |ui| {
            slider_row(
                ui,
                "Range",
                &mut self.range,
                Some(|values| {
                    let [a, b] = values.map(|v| (v * 100.) as i32);
                    format!("{a}% - {b}%")
                }),
                |ui, v| {
                    ui.add(RangeSlider::new(v, 0.0..=1.0));
                },
            );
            slider_row(
                ui,
                "Steps",
                &mut self.stops,
                Some(|[a, b]| format!("{a:.0} - {b:.0}")),
                |ui, v| {
                    ui.add(
                        RangeSlider::new(v, 0.0..=8.0)
                            .steps(7)
                            .show_key_points(true),
                    );
                },
            );
            ui.add_enabled_ui(false, |ui| {
                slider_row(ui, "Disabled", &mut [0.3, 0.7], None, |ui, v| {
                    ui.add(RangeSlider::new(v, 0.0..=1.0));
                });
            });
        });
        group(ui, "Vertical Slider", 12, |ui| self.vertical_row(ui));
    }

    fn vertical_row(&mut self, ui: &mut Ui) {
        use egui::{Align, Layout, Rect, UiBuilder, pos2};
        use miuix::typography::platform_dp;

        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let mut origin = ui.cursor().min;
        // Compose places the row at an integer pixel after measuring the
        // preceding preferences. Keep the tracks and captions on that origin.
        origin.y = platform_dp(ui, origin.y);
        let scale = ui.pixels_per_point();
        let widths = demo_widths(ui.available_width(), [1.; 5], scale);
        let thickness = platform_dp(ui, 25.);
        let length = platform_dp(ui, 160.);
        // SliderSection.kt centers the entire column. Reuse the heights of
        // the captions we actually paint instead of laying each out twice.
        let key = ui.next_auto_id().with("vertical-slider-insets");
        let insets = ui.data(|d| d.get_temp::<[u32; 5]>(key)).unwrap_or_default();
        let mut heights = [0; 5];
        let mut left = origin.x;
        let mut height = 0.0_f32;
        for (i, (width, value)) in widths.into_iter().zip(&mut self.vertical).enumerate() {
            let top = pos2(left, origin.y + insets[i] as f32 / scale);
            let mut column = ui.new_child(
                UiBuilder::new()
                    .layout(Layout::top_down(Align::Min))
                    .max_rect(Rect::from_min_max(top, pos2(left + width, f32::INFINITY))),
            );
            let name = ["Normal", "Steps", "Points", "Custom", "Disabled"][i];
            let max = [1., 6., 6., 100., 1.][i];
            let mut slider = Slider::new(value, 0.0..=max)
                .vertical()
                .width(length)
                .thickness(thickness)
                .steps(if matches!(i, 1 | 2) { 5 } else { 0 })
                .show_key_points(i == 2 || i == 3);
            if matches!(i, 1..=3) {
                slider = slider.haptic_effect(SliderHapticEffect::Step);
            }
            if i == 3 {
                slider = slider.key_points(CUSTOM_MARKS);
            }
            // CenterHorizontally rounds an odd pixel of slack toward the end.
            let space = ((width - thickness).max(0.) * scale).round();
            let at = top + vec2((space * 0.5).round() / scale, 0.);
            let track = Rect::from_min_size(at, vec2(thickness, length));
            column.scope_builder(UiBuilder::new().max_rect(track), |ui| {
                ui.add_enabled(i != 4, slider);
            });
            let label = match i {
                1 | 2 => format!("{value:.0}/6"),
                3 => format!("{}%", value.round() as i32),
                _ => percent(*value),
            };
            let caption = column.add(
                miuix::Text::new(format!("{name}\n{label}"))
                    .font_size(12.)
                    .text_align(Align::Center)
                    .width(width),
            );
            heights[i] = (caption.rect.height() * scale).round() as u32;
            height = height.max(column.min_size().y);
            left += width;
        }
        let tallest = heights.into_iter().max().unwrap();
        let next = heights.map(|h| (tallest - h).div_ceil(2));
        if next != insets {
            ui.data_mut(|d| d.insert_temp(key, next));
            ui.ctx()
                .request_discard("Recenter wrapped vertical slider captions");
            if !ui.ctx().will_discard() {
                ui.ctx().request_repaint();
            }
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(origin, vec2(left - origin.x, height)));
    }
}

fn channel(ui: &mut Ui, title: &str, x: &mut f32, min: u16, max: u16, unit: &str) {
    let text = format!("{x:.0}{unit}");
    ui.add(
        SliderPreference::new(title, x, f32::from(min)..=f32::from(max))
            .steps(max - min - 1)
            .value_text(&text),
    );
}

struct Numbers {
    demo: usize,
    hour: i32,
    minute: i32,
    year: i32,
    month: i32,
    day: i32,
    weekday: i32,
    enabled: bool,
    leading_zero: bool,
    wrap: bool,
    count: f32,
    height: f32,
}

impl Default for Numbers {
    fn default() -> Self {
        Self {
            demo: 0,
            hour: 16,
            minute: 30,
            year: 2026,
            month: 1,
            day: 1,
            weekday: 1,
            enabled: true,
            leading_zero: true,
            wrap: true,
            count: 5.,
            height: 42.,
        }
    }
}

fn last_day(year: i32, month: i32) -> i32 {
    match month {
        2 if year % 400 == 0 || (year % 4 == 0 && year % 100 != 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Numbers {
    fn show(&mut self, ui: &mut Ui) {
        use miuix::typography::{TextStyles, platform_dp};

        const WEEKDAYS: [&str; 7] = [
            "星期一",
            "星期二",
            "星期三",
            "星期四",
            "星期五",
            "星期六",
            "星期日",
        ];
        let mark = if self.demo == 0 { "∶" } else { "/" };
        ui.add_space(12.);
        group(ui, "", 12, |ui| {
            ui.add_enabled_ui(self.enabled, |ui| {
                let pick = |ui: &mut Ui, value: &mut i32, range, width: f32| {
                    let picker = NumberPicker::new(value, range)
                        .click_to_select(false)
                        .width(width)
                        .visible_item_count(self.count as usize)
                        .item_height(self.height)
                        .wrap_around(self.wrap);
                    ui.add(if self.demo == 2 {
                        picker.labels(&WEEKDAYS)
                    } else if self.leading_zero {
                        picker.label(|n| format!("{n:02}"))
                    } else {
                        picker
                    });
                };
                let width = ui.available_width();
                let size = vec2(
                    width,
                    platform_dp(ui, (self.count - 1.) * self.height + 42.),
                );
                ui.allocate_ui_with_layout(
                    size,
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        let scale = ui.pixels_per_point();
                        let separator_style = TextStyles::of(ui).title1;
                        let ink = miuix::Colors::of(ui).on_surface_container;
                        let glyph = separator_style.layout_galley(ui, mark, ink, f32::INFINITY);
                        let gap = separator_style
                            .single_line_width(ui, mark)
                            .unwrap_or_else(|| platform_dp(ui, glyph.size().x))
                            .min(width / 3.);
                        let separator = |ui: &mut Ui| {
                            let (box_rect, _) =
                                ui.allocate_exact_size(vec2(gap, size.y), egui::Sense::hover());
                            let at = box_rect.center() - glyph.rect.center().to_vec2()
                                + separator_style.galley_offset(ui, &glyph);
                            ui.painter_at(box_rect).galley(at, glyph.clone(), ink);
                        };
                        match self.demo {
                            0 => {
                                let [hour, minute] = demo_widths(width - gap, [1., 1.], scale);
                                pick(ui, &mut self.hour, 0..=23, hour);
                                separator(ui);
                                pick(ui, &mut self.minute, 0..=59, minute);
                            }
                            1 => {
                                let [year, month, day] =
                                    demo_widths(width - 2. * gap, [1.4, 1., 1.], scale);
                                let column = |ui: &mut Ui, wheel: NumberPicker<'_>, width| {
                                    ui.add(
                                        wheel
                                            .click_to_select(false)
                                            .width(width)
                                            .visible_item_count(self.count as usize)
                                            .item_height(self.height)
                                            .wrap_around(self.wrap),
                                    );
                                };
                                // A single frame can contain a drag through February
                                // and into March. Clamp at each reported selection.
                                let years = NumberPicker::new(&mut self.year, 1900..=2100)
                                    .on_value_change(|y| {
                                        self.day = self.day.min(last_day(y, self.month));
                                    });
                                column(ui, years, year);
                                separator(ui);
                                let mut months = NumberPicker::new(&mut self.month, 1..=12)
                                    .on_value_change(|m| {
                                        self.day = self.day.min(last_day(self.year, m));
                                    });
                                if self.leading_zero {
                                    months = months.label(|m| format!("{m:02}"));
                                }
                                column(ui, months, month);
                                separator(ui);
                                let last = last_day(self.year, self.month);
                                self.day = self.day.min(last);
                                // Month and year changes can shorten a day drag's
                                // range. All valid days are accepted synchronously.
                                let mut days = NumberPicker::new(&mut self.day, 1..=last)
                                    .preserve_drag_on_range_change(true);
                                if self.leading_zero {
                                    days = days.label(|d| format!("{d:02}"));
                                }
                                column(ui, days, day);
                            }
                            _ => pick(ui, &mut self.weekday, 1..=7, width),
                        }
                    },
                );
            });
        });
        // Read the committed values after all wheels, including any day clamp.
        group(ui, "Value", 0, |ui| {
            Preference::new("Selected").show(ui, |ui| {
                let pad = if self.leading_zero { 2 } else { 1 };
                let value = match self.demo {
                    0 => {
                        miuix::Text::new(format!("{:0pad$}{mark}{:0pad$}", self.hour, self.minute))
                    }
                    1 => miuix::Text::new(format!(
                        "{}{mark}{:0pad$}{mark}{:0pad$}",
                        self.year, self.month, self.day
                    )),
                    _ => miuix::Text::new(WEEKDAYS[(self.weekday - 1) as usize]),
                };
                ui.add(
                    value
                        .style(TextStyles::of(ui).body2)
                        .text_align(egui::Align::Max)
                        .color(miuix::Colors::of(ui).on_surface_variant_actions),
                );
            });
        });
        group(ui, "Settings", 0, |ui| {
            // GroupedCardItems captures visibility before the dropdown can
            // change the demo. Keep the two sliders in stable slots.
            let show_leading_zero = self.demo != 2;
            ui.add(
                miuix::GlassDropdownPreference::new(
                    "Demo",
                    &mut self.demo,
                    &["Time", "Date", "Custom"],
                )
                .backdrop_texture(crate::gpu::OVERLAY_GLASS),
            );
            ui.add(SwitchPreference::new("Enabled", &mut self.enabled));
            ui.add(SwitchPreference::new("Wrap Around", &mut self.wrap));
            crate::settings::navigation_item(ui, "leadingZero", show_leading_zero, |ui| {
                ui.add(SwitchPreference::new(
                    "Leading Zero",
                    &mut self.leading_zero,
                ));
            });
            Frame::NONE
                .inner_margin(Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    ui.add(miuix::Divider);
                });
            let count = format!("{:.0}", self.count);
            ui.add(
                SliderPreference::new("Visible Items", &mut self.count, 3.0..=7.0)
                    .inside_margin(Margin {
                        bottom: 0,
                        ..Margin::same(16)
                    })
                    .steps(1)
                    .value_text(&count),
            );
            channel(ui, "Item Height", &mut self.height, 36, 56, " dp");
        });
    }
}

mod preference_menus;

/// TextFieldSection.kt keeps each password and its visibility in memory only.
/// Reuse the same trailing action on Home, Preferences and both dialog hosts.
#[derive(Default)]
pub(crate) struct Password {
    pub(crate) text: String,
    pub(crate) visible: bool,
}

impl Password {
    pub(crate) fn parts(
        &mut self,
    ) -> (
        &mut String,
        miuix::TextObfuscationMode,
        impl FnOnce(&mut Ui) + '_,
    ) {
        use miuix::TextObfuscationMode::{System, Visible};
        use miuix::typography::platform_dp;
        let Self { text, visible } = self;
        let mode = if *visible { Visible } else { System };
        (text, mode, move |ui: &mut Ui| {
            // The slot lays out from the trailing edge, including in RTL.
            ui.add_space(platform_dp(ui, 8.));
            let (icon, label) = if *visible {
                (Symbol::Hide, "Hide password")
            } else {
                (Symbol::Show, "Show password")
            };
            let ink = miuix::Colors::of(ui).on_surface_variant_actions;
            if ui
                .add(
                    miuix::IconButton::symbol(icon, label)
                        .size(platform_dp(ui, 40.))
                        .content_color(ink),
                )
                .clicked()
            {
                *visible = !*visible;
                // Both the editor mode and the button use the state from
                // before this click. Do not present the old plaintext on Hide.
                ui.ctx()
                    .request_discard("Update password and visibility action together");
                if !ui.ctx().will_discard() {
                    ui.ctx().request_repaint();
                }
            }
        })
    }
}

struct Preferences {
    expanded: bool,
    switch: bool,
    check: [bool; 2],
    radio: usize,
    value: f32,
    steps: f32,
    points: f32,
    range: [f32; 2],
    stops: [f32; 2],
    volume: f32,
    edit_volume: Option<String>,
    custom: f32,
    custom_range: [f32; 2],
    field_scope: Id,
    fields: [String; 4],
    disabled_field: String,
    password: Password,
    pin: String,
    disabled_password: String,
    menus: preference_menus::Menus,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            expanded: false,
            switch: false,
            check: [false; 2],
            radio: 0,
            value: 0.3,
            steps: 100.,
            points: 5.,
            range: [0.2, 0.8],
            stops: [2., 8.],
            volume: 0.5,
            edit_volume: None,
            custom: 25.,
            custom_range: [20., 80.],
            field_scope: Id::NULL,
            fields: Default::default(),
            disabled_field: "Text".into(),
            password: Password::default(),
            pin: String::new(),
            disabled_password: "Password".into(),
            menus: preference_menus::Menus::new(),
        }
    }
}

impl Preferences {
    const PASSWORD: &str = "Password";
    const PIN: &str = "PIN (max 6)";

    // TextFieldSection.kt, textFieldPreferenceSection. The numeric keyboard
    // is a hint for the prefix length. The demo applies no input filter.
    const FIELDS: [(&str, &str, PreferenceKeyboardType, PreferenceImeAction); 4] = {
        use PreferenceImeAction::{Done, Next};
        use PreferenceKeyboardType::{Number, Text};
        [
            ("IP address", "192.168.1.128", Text, Next),
            ("Router", "192.168.1.1", Text, Next),
            ("Prefix length", "24", Number, Next),
            (
                "DNS 1 (unless overridden by Private DNS)",
                "8.8.8.8",
                Text,
                Done,
            ),
        ]
    };

    /// Return the measured distance to TextFieldPreference and any page shortcut.
    fn show(&mut self, ui: &mut Ui, jump_to_menus: bool) -> (f32, Option<egui::Align>) {
        let first = ui.cursor().top();
        self.field_scope = ui.make_persistent_id("network-fields");
        let jump = self.scroll_shortcut(ui, jump_to_menus);
        let styles = miuix::typography::TextStyles::of(ui);
        group(ui, "SwitchPreference", 0, |ui| {
            ui.add(
                SwitchPreference::new("Switch", &mut self.expanded)
                    .summary("Click to expand a Switch"),
            );
            if self.expanded {
                let checked = self.switch;
                ui.add(
                    SwitchPreference::new("Switch", &mut self.switch)
                        .end_actions(|ui| preference_value(ui, checked, styles.main)),
                );
            }
            ui.add(SwitchPreference::new("Disabled Switch", &mut true).enabled(false));
        });
        group(ui, "CheckboxPreference", 0, |ui| {
            let checked = self.check[0];
            ui.add(
                CheckboxPreference::new("Checkbox", &mut self.check[0])
                    .location(ChoiceLocation::End)
                    .end_actions(|ui| preference_value(ui, checked, styles.body2)),
            );
            let summary = format!("State: {}", self.check[1]);
            ui.add(
                CheckboxPreference::new("Checkbox", &mut self.check[1])
                    .location(ChoiceLocation::Start)
                    .summary(&summary),
            );
            ui.add_enabled(
                false,
                CheckboxPreference::new("Disabled Checkbox", &mut true),
            );
        });
        group(ui, "RadioButtonPreference", 0, |ui| {
            for (i, name) in ["Option A", "Option B", "Option C"].into_iter().enumerate() {
                let selected = i == self.radio;
                if ui
                    .add(
                        RadioButtonPreference::new(name, selected)
                            .summary(&format!("Selected: {selected}")),
                    )
                    .clicked()
                {
                    self.radio = i;
                }
            }
            ui.add_enabled(
                false,
                RadioButtonPreference::new("Disabled RadioButton", true)
                    .summary("This option is unavailable"),
            );
        });
        let slider_margin = Margin {
            bottom: 0,
            ..Margin::same(16)
        };
        group(ui, "SliderPreference", 0, |ui| {
            let value = percent(self.value);
            ui.add(
                SliderPreference::new("Normal", &mut self.value, 0.0..=1.0)
                    .inside_margin(slider_margin)
                    .value_text(&value),
            );
            let steps = format!("{:.0}/200", self.steps);
            ui.add(
                SliderPreference::new("Steps", &mut self.steps, 0.0..=200.0)
                    .inside_margin(slider_margin)
                    .steps(199)
                    .haptic_effect(SliderHapticEffect::Step)
                    .value_text(&steps),
            );
            let points = format!("{:.0}/8", self.points);
            ui.add(
                SliderPreference::new("Steps with Key Points", &mut self.points, 0.0..=8.0)
                    .inside_margin(slider_margin)
                    .steps(7)
                    .haptic_effect(SliderHapticEffect::Step)
                    .show_key_points(true)
                    .value_text(&points),
            );
            let custom = format!("{}%", self.custom.round());
            ui.add(
                SliderPreference::new("Custom Key Points", &mut self.custom, 0.0..=100.0)
                    .inside_margin(slider_margin)
                    .value_text(&custom)
                    .key_points(CUSTOM_MARKS)
                    .haptic_effect(SliderHapticEffect::Step)
                    .show_key_points(true),
            );
            ui.add_enabled(
                false,
                SliderPreference::new("Disabled", &mut 0.7, 0.0..=1.0).value_text("70%"),
            );
        });
        group(ui, "RangeSliderPreference", 0, |ui| {
            let [a, b] = self.range;
            let label = format!("{} - {}", percent(a), percent(b));
            ui.add(
                RangeSliderPreference::new("Range", &mut self.range, 0.0..=1.0)
                    .inside_margin(slider_margin)
                    .value_text(&label),
            );
            let [a, b] = self.stops;
            ui.add(
                RangeSliderPreference::new("Range with Key Points", &mut self.stops, 0.0..=8.0)
                    .inside_margin(slider_margin)
                    .steps(7)
                    .haptic_effect(SliderHapticEffect::Step)
                    .show_key_points(true)
                    .value_text(&format!("{a:.0} - {b:.0}")),
            );
            let [a, b] = self.custom_range;
            ui.add(
                RangeSliderPreference::new(
                    "Custom Range Points",
                    &mut self.custom_range,
                    0.0..=100.0,
                )
                .inside_margin(slider_margin)
                .value_text(&format!("{}% - {}%", a.round(), b.round()))
                .key_points(RANGE_MARKS)
                .haptic_effect(SliderHapticEffect::Step)
                .show_key_points(true),
            );
            ui.add_enabled(
                false,
                RangeSliderPreference::new("Disabled", &mut [0.3, 0.7], 0.0..=1.0)
                    .value_text("30% - 70%"),
            );
        });
        group(ui, "Arrow", 0, |ui| {
            ui.add(
                ArrowPreference::new("Arrow")
                    .start_action(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.add(
                            miuix::Icon::new(Symbol::Contacts)
                                .content_description("Personal")
                                .tint(Palette::of(ui).on_background),
                        );
                        ui.add_space(miuix::typography::platform_dp(ui, 8.));
                    })
                    .value_text("End"),
            );
            let value = format!("{}%", (self.volume * 100.) as u8);
            if SliderPreference::new("Volume", &mut self.volume, 0.0..=1.0)
                .clickable()
                .hold_down_state(self.edit_volume.is_some())
                .value_text(&value)
                .show(ui)
                .response
                .clicked()
            {
                self.edit_volume = Some(((100. * self.volume) as u8).to_string());
            }
            ui.add_enabled(
                false,
                ArrowPreference::new("Disabled Arrow").value_text("End"),
            );
        });
        self.volume_dialog(ui.ctx());
        let fields_offset = ui.cursor().top() - first;
        group(ui, "TextFieldPreference", 0, |ui| {
            for ((title, hint, keyboard, action), value) in
                Self::FIELDS.into_iter().zip(&mut self.fields)
            {
                ui.add(
                    TextFieldPreference::new(title, value)
                        .id(self.field_scope.with(title))
                        .placeholder(hint)
                        .keyboard_type(keyboard)
                        .ime_action(action),
                );
            }
            ui.add(
                TextFieldPreference::new("Disabled", &mut self.disabled_field)
                    .id(self.field_scope.with("Disabled"))
                    .enabled(false),
            );
        });
        group(ui, "SecureTextFieldPreference", 0, |ui| {
            let (password, mode, toggle) = self.password.parts();
            ui.add(
                SecureTextFieldPreference::new(Self::PASSWORD, password)
                    .id(self.field_scope.with(Self::PASSWORD))
                    .placeholder("Required")
                    .ime_action(PreferenceImeAction::Next)
                    .text_obfuscation_mode(mode)
                    .trailing_content(toggle),
            );
            ui.add(
                SecureTextFieldPreference::new(Self::PIN, &mut self.pin)
                    .id(self.field_scope.with(Self::PIN))
                    .placeholder("Optional")
                    .max_length_reject(6)
                    .keyboard_type(PreferenceKeyboardType::NumberPassword)
                    .ime_action(PreferenceImeAction::Done),
            );
            ui.add(
                SecureTextFieldPreference::new("Disabled", &mut self.disabled_password)
                    .id(self.field_scope.with("Disabled password"))
                    .enabled(false),
            );
        });
        self.menus.show(ui);
        if let Some(edge) = jump {
            // Include the page's final spacer so End reaches the same
            // position as scrolling all the way down with the wheel.
            let mut contents = ui.min_rect();
            contents.max.y += COMPONENT_END;
            ui.scroll_to_rect_animation(contents, Some(edge), egui::style::ScrollAnimation::none());
        }
        (fields_offset, jump)
    }

    fn volume_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.edit_volume.is_some();
        Dialog::new("Adjust Volume")
            .summary("Enter 0-100")
            .show_open(ctx, &mut open, |ui| {
                let Some(value) = self.edit_volume.as_mut() else {
                    return;
                };
                ui.spacing_mut().item_spacing = vec2(20., 0.);
                // Normalize the entire edit, including any digits already
                // in the field. TextField's insertion filter only sees the paste.
                if ui
                    .add(TextField::new(value).single_line(true).done(true))
                    .changed()
                {
                    let normalized = volume_input(value);
                    if *value != normalized {
                        *value = normalized;
                        ctx.request_discard("Show the normalized volume");
                    }
                }
                if let Some(confirm) = buttons(ui, true) {
                    if confirm {
                        let current = (self.volume * 100.) as u8;
                        let percent = value.parse::<u8>().unwrap_or(current).min(100);
                        self.volume = f32::from(percent) / 100.;
                    }
                    ui.close();
                }
            });
        if !open {
            self.edit_volume = None;
        }
    }

    fn scroll_shortcut(&self, ui: &Ui, end: bool) -> Option<egui::Align> {
        use egui::{Align, Key, Modifiers};
        if end {
            return Some(Align::Max);
        }
        if !ui.is_enabled()
            || self.edit_volume.is_some()
            || egui::Popup::is_any_open(ui.ctx())
            || ui.memory(|m| m.top_modal_layer().is_some())
        {
            return None;
        }
        let focused = ui.memory(|m| m.focused());
        // Keep both plain and modified Home/End in the focused text editor.
        if focused.is_some_and(|id| {
            Self::FIELDS
                .iter()
                .map(|&(title, ..)| title)
                .chain([Self::PASSWORD, Self::PIN])
                .any(|title| id == self.field_scope.with(title))
        }) {
            return None;
        }
        // Focused sliders use plain Home and End to reach their endpoints.
        let editing = focused
            .and_then(|id| ui.ctx().read_response(id))
            .is_some_and(|r| r.sense.senses_drag());
        ui.input_mut(|input| {
            for (key, edge) in [(Key::Home, Align::Min), (Key::End, Align::Max)] {
                if input.consume_key(Modifiers::CTRL, key)
                    || (!editing && input.consume_key(Modifiers::NONE, key))
                {
                    return Some(edge);
                }
            }
            None
        })
    }
}

fn volume_input(value: &str) -> String {
    value
        .chars()
        .filter_map(crate::settings::digit)
        .take(3)
        .reduce(|n, digit| n * 10 + digit)
        .map(|n| n.min(100).to_string())
        .unwrap_or_default()
}

fn preference_value(ui: &mut Ui, checked: bool, style: miuix::typography::TextStyle) {
    // The end slot already contains the indicator and its eight-dp gap.
    let mut bounds = ui.available_rect_before_wrap();
    let mut layout = *ui.layout();
    if layout.vertical_align() == egui::Align::Min {
        bounds.max.y = bounds.top() + ui.min_size().y;
        layout.cross_align = egui::Align::Center;
    }
    let mut value = ui.new_child(egui::UiBuilder::new().max_rect(bounds).layout(layout));
    value.add(
        miuix::Text::new(checked.to_string())
            .style(style)
            .color(miuix::Colors::of(ui).on_surface_variant_actions),
    );
    ui.expand_to_include_rect(value.min_rect());
}

#[cfg(test)]
mod preference_controls_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Rect;

    #[test]
    fn password_action_rounds_the_button_and_end_padding_separately() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts
            .families
            .insert(miuix::typography::FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        miuix::typography::set_platform_metrics(&ctx, true);
        for scale in [1.11_f32, 1.17, 1.21] {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for layout in [
                        egui::Layout::right_to_left(egui::Align::Center),
                        egui::Layout::left_to_right(egui::Align::Center),
                    ] {
                        let mut slot = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(Rect::from_min_size(egui::Pos2::ZERO, vec2(200., 60.)))
                                .layout(layout),
                        );
                        let mut password = Password::default();
                        let (_, _, action) = password.parts();
                        let id = slot.next_auto_id();
                        action(&mut slot);
                        let face = ctx.read_response(id).unwrap().rect;
                        let end = if layout.main_dir() == egui::Direction::RightToLeft {
                            200. - face.right()
                        } else {
                            face.left()
                        };
                        let side = (40. * scale).round();
                        // egui rounds placement to 1/32 point.
                        assert!(
                            (face.width() * scale - side).abs() < 0.08,
                            "{scale}: {face:?}"
                        );
                        assert!(
                            (face.height() * scale - side).abs() < 0.08,
                            "{scale}: {face:?}"
                        );
                        assert!(
                            (end * scale - (8. * scale).round()).abs() < 0.08,
                            "{scale}: {face:?}"
                        );
                    }
                });
            });
        }
    }

    #[test]
    fn picker_demos_keep_native_labels_and_clamp_the_day_after_a_month_change() {
        let ctx = egui::Context::default();
        // Check the final labels on the first pass with motion disabled.
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut picker = Numbers {
            month: 2,
            day: 31,
            ..Default::default()
        };
        let check = |picker: &mut Numbers, demo, expected: &str, selected: &str| {
            picker.demo = demo;
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360., 840.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| picker.show(ui));
                },
            );
            let labels = out
                .shapes
                .iter()
                .filter_map(|entry| {
                    if let egui::Shape::Text(t) = &entry.shape {
                        Some(t.galley.text())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            let value = labels.iter().position(|&s| s == "Value").unwrap();
            let settings = labels.iter().position(|&s| s == "Settings").unwrap();
            assert!(labels[..value].contains(&expected), "{labels:?}");
            let readout = &labels[value + 1..settings];
            assert!(
                readout.contains(&"Selected") && readout.contains(&selected),
                "{labels:?}"
            );
            assert_eq!(labels.contains(&"Leading Zero"), demo != 2);
        };
        check(&mut picker, 0, "∶", "16∶30");
        check(&mut picker, 1, "/", "2026/02/28");
        check(&mut picker, 2, "星期一", "星期一");
        assert_eq!(picker.day, 28);

        picker.hour = 7;
        picker.minute = 5;
        picker.weekday = 7;
        check(&mut picker, 0, "∶", "07∶05");
        picker.leading_zero = false;
        check(&mut picker, 0, "∶", "7∶5");
        check(&mut picker, 1, "/", "2026/2/28");
        check(&mut picker, 2, "星期日", "星期日");
    }

    #[test]
    fn picker_custom_demo_animates_the_leading_zero_row_and_keeps_its_setting() {
        let ctx = egui::Context::default();
        let mut examples = Examples::default();
        examples.numbers.leading_zero = false;
        examples.numbers.month = 2;
        let mut frame = |demo, time| {
            examples.numbers.demo = demo;
            let out = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(300., 1100.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let _ = examples.show_content(ui, "NumberPicker");
                    });
                },
            );
            let top = |label: &str| {
                out.shapes.iter().find_map(|item| match &item.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos.y),
                    _ => None,
                })
            };
            let wrap = top("Wrap Around").unwrap();
            let rows = top("Visible Items").unwrap() - wrap;
            let height = top("Item Height").unwrap() - wrap;
            if demo == 1 {
                assert!(top("2026/2/1").is_some());
            }
            (rows, height, top("Leading Zero").is_some())
        };

        let shown = frame(0, 0.);
        assert!(shown.2);
        assert_eq!(frame(2, 0.05), shown);
        let exiting = frame(2, 0.10);
        let hidden = frame(2, 1.);
        assert!(!hidden.2);
        assert!(hidden.0 < exiting.0 && exiting.0 < shown.0);
        assert!(hidden.1 < exiting.1 && exiting.1 < shown.1);
        assert_eq!(frame(1, 1.05), hidden);
        let entering = frame(1, 1.10);
        assert!(hidden.0 < entering.0 && entering.0 < shown.0);
        assert!(hidden.1 < entering.1 && entering.1 < shown.1);
        assert_eq!(frame(1, 2.), shown);
    }

    #[test]
    fn picker_bounds_follow_gregorian_leap_years() {
        assert_eq!(last_day(1900, 2), 28);
        assert_eq!(last_day(2000, 2), 29);
        assert_eq!(last_day(2024, 2), 29);
        assert_eq!(last_day(2026, 4), 30);
        assert_eq!(last_day(2026, 12), 31);
    }

    #[test]
    fn date_demo_clamps_at_each_reported_selection_in_one_frame() {
        use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};

        for ((year, month, day), label, rows, expected) in [
            ((1900, 1, 31), "01", [1., 2.].as_slice(), (1900, 3, 28)),
            ((2000, 1, 31), "01", [1., 2.].as_slice(), (2000, 3, 29)),
            // A single jump straight to March never selects February.
            ((2024, 1, 31), "01", [2.].as_slice(), (2024, 3, 31)),
            // Leave the leap year and return to it in the same frame.
            ((2024, 2, 29), "2024", [1., 0.].as_slice(), (2024, 2, 28)),
        ] {
            let ctx = egui::Context::default();
            let mut picker = Numbers {
                demo: 1,
                year,
                month,
                day,
                wrap: false,
                ..Default::default()
            };
            let frame = |picker: &mut Numbers, events| {
                ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 840.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| picker.show(ui));
                    },
                )
            };
            let center = frame(&mut picker, vec![])
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.rect.center().to_vec2())
                    }
                    _ => None,
                })
                .expect("selected date column");
            frame(
                &mut picker,
                vec![
                    Event::PointerMoved(center),
                    Event::PointerButton {
                        pos: center,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            let pitch = picker.height;
            let moves = rows
                .iter()
                .map(|&n| Event::PointerMoved(center - vec2(0., n * pitch)))
                .collect();
            frame(&mut picker, moves);
            assert_eq!((picker.year, picker.month, picker.day), expected);
        }
    }

    #[test]
    fn a_month_scroll_finishing_under_a_day_drag_keeps_the_wrapped_index() {
        use egui::{Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput};

        for (year, expected_day) in [(1900, 5), (2000, 4)] {
            let ctx = egui::Context::default();
            let mut picker = Numbers {
                demo: 1,
                year,
                month: 1,
                day: 31,
                ..Default::default()
            };
            let frame = |picker: &mut Numbers, events| {
                ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 840.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| picker.show(ui));
                    },
                )
            };
            let idle = frame(&mut picker, vec![]);
            let center = |label: &str| {
                idle.shapes
                    .iter()
                    .find_map(|item| match &item.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            Some(t.pos + t.galley.rect.center().to_vec2())
                        }
                        _ => None,
                    })
                    .expect("selected date column")
            };
            let month = center("01");
            let day = center("31");
            let step = vec2(0., picker.height);
            // One smoothed wheel packet crosses half a row after the day
            // drag starts. No synthetic writes to the month or day model.
            frame(
                &mut picker,
                vec![
                    Event::PointerMoved(month),
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0., -26.),
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            frame(
                &mut picker,
                vec![
                    Event::PointerMoved(day),
                    Event::PointerButton {
                        pos: day,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            frame(&mut picker, vec![Event::PointerMoved(day - step)]);
            assert_eq!((picker.month, picker.day), (1, 1));
            for _ in 0..10 {
                frame(&mut picker, vec![]);
                if picker.month == 2 {
                    break;
                }
            }
            assert_eq!((picker.month, picker.day), (2, 1));
            // The second movement reaches raw index 32. In February its
            // label is 1 + (32 % 28) or 1 + (32 % 29), without another DOWN.
            frame(&mut picker, vec![Event::PointerMoved(day - step * 2.)]);
            assert_eq!((picker.month, picker.day), (2, expected_day));
        }
    }

    #[test]
    fn date_columns_and_readout_agree_on_the_frame_that_accepts_a_step() {
        use egui::{Event, FullOutput, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput};

        fn labels(out: &FullOutput) -> impl Iterator<Item = (Pos2, &str)> {
            out.shapes.iter().filter_map(|item| {
                let egui::Shape::Text(t) = &item.shape else {
                    return None;
                };
                Some((t.pos + t.galley.rect.center().to_vec2(), t.galley.text()))
            })
        }

        for passes in [1, 2] {
            let ctx = egui::Context::default();
            ctx.options_mut(|o| o.max_passes = passes.try_into().unwrap());
            ctx.style_mut(|style| style.animation_time = 0.);
            let mut picker = Numbers {
                demo: 1,
                year: 1999,
                month: 12,
                day: 31,
                ..Default::default()
            };
            let frame = |picker: &mut Numbers, events| {
                ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 840.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| picker.show(ui));
                    },
                )
            };
            let idle = frame(&mut picker, vec![]);
            let [year, month, day] = ["1999", "12", "31"]
                .map(|name| labels(&idle).find(|&(_, text)| text == name).unwrap().0);
            let mut check = |events, expected: (i32, i32, i32)| {
                let out = frame(&mut picker, events);
                assert_eq!((picker.year, picker.month, picker.day), expected);
                let (y, m, d) = expected;
                let date = format!("{y}/{m:02}/{d:02}");
                assert!(labels(&out).any(|(_, text)| text == date));
                for (center, label) in [
                    (year, y.to_string()),
                    (month, format!("{m:02}")),
                    (day, format!("{d:02}")),
                ] {
                    assert!(
                        labels(&out).any(|(pos, text)| pos.distance(center) < 1. && text == label),
                        "missing {label} at {center:?} for {date} with {passes} passes"
                    );
                }
            };
            // Six unsmoothed trackpad samples form one 42-point row.
            for (pos, sign, expected) in [
                (year, 1., (2000, 12, 31)),
                (month, 1., (2000, 1, 31)),
                (month, 1., (2000, 2, 29)),
                (day, 1., (2000, 2, 1)),
                (day, 1., (2000, 2, 2)),
                (day, -1., (2000, 2, 1)),
                (day, -1., (2000, 2, 29)),
                (year, 1., (2001, 2, 28)),
                (year, -1., (2000, 2, 28)),
            ] {
                let mut events = vec![Event::PointerMoved(pos)];
                events.extend((0..6).map(|_| Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., -7. * sign),
                    modifiers: Modifiers::NONE,
                }));
                check(events, expected);
            }
            // Like the upstream draggable, the demo ignores stationary
            // mouse clicks, including rapid clicks on neighboring rows.
            for center in [day, day, month, year, day] {
                let pos = center + vec2(0., 42.);
                let button = |pressed| Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                };
                check(
                    vec![Event::PointerMoved(pos), button(true), button(false)],
                    (2000, 2, 28),
                );
            }
        }
    }

    #[test]
    fn all_example_routes_render_at_phone_width() {
        let ctx = egui::Context::default();
        let mut demos = Examples::default();
        for page in [
            "PullToRefresh",
            "Dialog",
            "BottomSheet",
            "Snackbar",
            "Slider",
            "ColorPicker",
            "ColorPalette",
            "NumberPicker",
            "Preferences",
        ] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(411., 780.))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(demos.show(ui, page).is_none());
                });
            });
            assert!(!output.shapes.is_empty(), "{page}");
        }
    }
}
