// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 example/shared PullToRefreshPage.kt,
// ComponentPage.kt and corresponding component/*Section.kt demos.

mod colors;
pub(crate) mod dialog;
mod refresh;
use colors::Colors;
use refresh::RefreshDemo;

use egui::{Color32 as C, FontId, Frame, Id, Margin, RichText, Ui, vec2};
use miuix::{
    ArrowPreference, BottomSheet, Button, Card, CheckboxPreference, ChoiceLocation, Dialog,
    DropdownEntry, DropdownItem, DropdownMenu, GlassCard, IconButton, NumberPicker, Palette,
    Preference, RadioButtonPreference, RangeSlider, RangeSliderPreference, SheetMotion, Slider,
    SliderPreference, SmallTitle, Snackbar, SpinnerPreference, SwitchPreference, Symbol, TextField,
    VerticalScrollBar,
};
use std::{collections::VecDeque, time::Duration};

const OPTIONS: &[&str] = &["Option 1", "Option 2", "Option 3", "Option 4"];
const GLASS: egui::TextureId = egui::TextureId::User(u64::MAX - 1);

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
}

impl Examples {
    pub fn show(&mut self, ui: &mut Ui, route: &str) -> Option<String> {
        ui.spacing_mut().item_spacing = vec2(12., 0.);
        ui.style_mut().override_font_id = Some(FontId::proportional(17.));
        if route == "PullToRefresh" {
            self.show_refresh(ui, true);
            return None;
        }
        VerticalScrollBar::new()
            .id_salt(route)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut feedback = None;
                match route {
                    "Dialog" => self.dialog.show(ui),
                    "BottomSheet" => self.sheet.show(ui),
                    "Snackbar" => self.snacks.show(ui),
                    "Slider" => self.sliders.show(ui),
                    "ColorPicker" => feedback = self.picker.show(ui, false),
                    "ColorPalette" => feedback = self.palette.show(ui, true),
                    "NumberPicker" => self.numbers.show(ui),
                    "Preferences" => self
                        .preferences
                        .show(ui, std::mem::take(&mut self.preferences_end)),
                    _ => {}
                }
                ui.add_space(32.);
                feedback
            })
            .inner
    }
}

fn group(ui: &mut Ui, title: &str, padding: i8, content: impl FnOnce(&mut Ui)) {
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
    format!("{:.0}%", 100. * x)
}

fn buttons(ui: &mut Ui, valid: bool) -> Option<bool> {
    ui.add_space(20.);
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

struct SheetDemo {
    open: bool,
    variant: usize,
    dismiss: bool,
    nested: bool,
    text: String,
    choice: usize,
    enabled: bool,
}

impl Default for SheetDemo {
    fn default() -> Self {
        Self {
            open: false,
            variant: 0,
            dismiss: true,
            nested: true,
            text: String::new(),
            choice: 0,
            enabled: true,
        }
    }
}

impl SheetDemo {
    fn show(&mut self, ui: &mut Ui) {
        group(ui, "Overlay", 0, |ui| {
            for (i, (name, desc)) in [
                ("BottomSheet", "Standard overlay sheet"),
                ("GlassBottomSheet", "Sheet with a glass backdrop"),
                (
                    "Half GlassBottomSheet",
                    "Half-height sheet with a glass backdrop",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                if ui.add(ArrowPreference::new(name).summary(desc)).clicked() {
                    self.variant = i;
                    self.open = true;
                }
            }
        });
        let top = if self.variant == 2 {
            ui.ctx().screen_rect().height() * 0.5
        } else {
            0.
        };
        let inset = self.variant != 0;
        let sheet = BottomSheet::new(("demo_sheet", self.variant))
            .title("BottomSheet")
            .start_action(|ui| {
                if ui.add(IconButton::new("×", "Cancel")).clicked() {
                    ui.close();
                }
            })
            .end_action(|ui| {
                if ui.add(IconButton::new("✓", "Confirm")).clicked() {
                    ui.close();
                }
            })
            .allow_dismiss(self.dismiss)
            .enable_nested_scroll(self.nested)
            .motion(if inset {
                SheetMotion::Glass
            } else {
                SheetMotion::Default
            })
            .outside_margin(vec2(if inset { 12. } else { 0. }, top))
            .inside_margin(vec2(12., 16.));
        let sheet = if inset {
            sheet.background_color(Palette::of(ui).surface.gamma_multiply(0.65))
        } else {
            sheet
        };
        sheet.show(ui.ctx(), &mut self.open, |ui| {
            let mut content = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.add(SmallTitle::new("Settings").inset(16.));
                ui.add(
                    SwitchPreference::new("Allow Dismiss", &mut self.dismiss)
                        .summary("Drag or Back to dismiss"),
                );
                ui.add(
                    SwitchPreference::new("Enable Nested Scroll", &mut self.nested)
                        .summary("Scroll content vs Drag sheet"),
                );
                ui.add(SmallTitle::new("Content").inset(16.));
                ui.add(TextField::new(&mut self.text).hint("TextField"));
                ui.add(DropdownMenu::new(
                    "DropdownPref",
                    &mut self.choice,
                    &OPTIONS[..2],
                ));
                ui.add(SwitchPreference::new("SwitchPref", &mut self.enabled));
            };
            if inset {
                GlassCard::new()
                    .backdrop_texture(GLASS)
                    .padding(4)
                    .show(ui, content);
            } else {
                content(ui);
            }
        });
    }
}

struct SnackRequest {
    bar: Snackbar,
    updates_title: bool,
    performed: bool,
}

#[derive(Default)]
struct SnackDemo {
    queue: VecDeque<SnackRequest>,
    counter: u64,
    action: Option<&'static str>,
}

impl SnackDemo {
    fn enqueue(&mut self, bar: Snackbar, updates_title: bool) {
        if updates_title {
            self.action = Some("Action: Alive");
        }
        self.queue.push_back(SnackRequest {
            bar,
            updates_title,
            performed: false,
        });
    }

    fn dismiss(&mut self, oldest: bool) {
        let entry = if oldest {
            self.queue.pop_front()
        } else {
            self.queue.pop_back()
        };
        if let Some(request) = entry
            && request.updates_title
            && !request.performed
        {
            self.action = Some("Action: Expired");
        }
    }

    fn resolve_front(&mut self, result: miuix::SnackbarResponse) {
        // Undo fires on press. The same request can finish several frames
        // later, after a second action has already joined the queue.
        if let Some(current) = self.queue.front_mut()
            && current.updates_title
            && result.action_clicked
        {
            current.performed = true;
            self.action = Some("Action: Undo");
        }
        if result.finished {
            self.dismiss(true);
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
                    self.counter += 1;
                    let mut bar = Snackbar::new(text)
                        .close_button(close)
                        .id(Id::new(("example_snackbar", self.counter)));
                    bar = match seconds {
                        Some(seconds) => bar.duration(Duration::from_secs(seconds)),
                        None => bar.indefinite(),
                    };
                    if let Some(action) = action {
                        bar = bar.action(action);
                    }
                    self.enqueue(bar, kind == 3);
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
        if let Some(current) = self.queue.front_mut() {
            let result = current.bar.show(ui.ctx());
            self.resolve_front(result);
            if result.finished {
                ui.ctx().request_repaint();
            }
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

fn slider_row<'a>(
    ui: &mut Ui,
    title: &'a str,
    value: Option<&str>,
    slider: impl egui::Widget + 'a,
) {
    Preference::new(title)
        .inside_margin(Margin {
            bottom: if value.is_some() { 0 } else { 16 },
            ..Margin::same(16)
        })
        .bottom_action(move |ui| {
            ui.add(slider);
        })
        .show(ui, |ui| {
            if let Some(value) = value {
                ui.label(
                    RichText::new(value)
                        .color(miuix::Colors::of(ui).on_surface_variant_actions)
                        .size(14.),
                );
            }
        });
}

impl Sliders {
    fn show(&mut self, ui: &mut Ui) {
        group(ui, "Slider", 0, |ui| {
            slider_row(
                ui,
                "Value",
                Some(&percent(self.value)),
                Slider::new(&mut self.value, 0.0..=1.0),
            );
            slider_row(
                ui,
                "Steps",
                Some(&format!("{:.0}/8", self.steps)),
                Slider::new(&mut self.steps, 0.0..=8.0)
                    .steps(7)
                    .show_key_points(true),
            );
            ui.add_enabled_ui(false, |ui| {
                slider_row(
                    ui,
                    "Disabled",
                    None,
                    Slider::new(&mut 0.7, 0.0..=1.0)
                        .steps(9)
                        .show_key_points(true),
                );
            });
        });
        group(ui, "Range Slider", 0, |ui| {
            let [a, b] = self.range.map(|v| (v * 100.) as i32);
            slider_row(
                ui,
                "Range",
                Some(&format!("{a}% - {b}%")),
                RangeSlider::new(&mut self.range, 0.0..=1.0),
            );
            let [a, b] = self.stops;
            slider_row(
                ui,
                "Steps",
                Some(&format!("{a:.0} - {b:.0}")),
                RangeSlider::new(&mut self.stops, 0.0..=8.0)
                    .steps(7)
                    .show_key_points(true),
            );
            ui.add_enabled_ui(false, |ui| {
                slider_row(
                    ui,
                    "Disabled",
                    None,
                    RangeSlider::new(&mut [0.3, 0.7], 0.0..=1.0),
                );
            });
        });
        group(ui, "Vertical Slider", 12, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            ui.columns(5, |cols| {
                for (i, (col, value)) in cols.iter_mut().zip(&mut self.vertical).enumerate() {
                    col.vertical_centered(|ui| {
                        let name = ["Normal", "Steps", "Points", "Custom", "Disabled"][i];
                        let max = [1., 6., 6., 100., 1.][i];
                        let mut slider = Slider::new(value, 0.0..=max)
                            .vertical()
                            .width(160.)
                            .thickness(25.)
                            .steps(if matches!(i, 1 | 2) { 5 } else { 0 })
                            .show_key_points(i == 2 || i == 3);
                        if i == 3 {
                            slider = slider.key_points(CUSTOM_MARKS);
                        }
                        ui.add_enabled(i != 4, slider);
                        let label = if max == 6. {
                            format!("{value:.0}/6")
                        } else {
                            percent(*value / max)
                        };
                        ui.label(RichText::new(format!("{name}\n{label}")).size(12.));
                    });
                }
            });
        });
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
        ui.add_space(12.);
        group(ui, "", 12, |ui| {
            ui.add_enabled_ui(self.enabled, |ui| {
                let pick = |ui: &mut Ui, value: &mut i32, range, width: f32| {
                    ui.add(
                        NumberPicker::new(value, range)
                            .width(width)
                            .visible_item_count(self.count as usize)
                            .item_height(self.height)
                            .wrap_around(self.wrap)
                            .label(|n| {
                                if self.demo == 2 {
                                    [
                                        "星期一",
                                        "星期二",
                                        "星期三",
                                        "星期四",
                                        "星期五",
                                        "星期六",
                                        "星期日",
                                    ][(n - 1) as usize]
                                        .to_owned()
                                } else if self.leading_zero {
                                    format!("{n:02}")
                                } else {
                                    n.to_string()
                                }
                            }),
                    );
                };
                let width = ui.available_width();
                let size = vec2(width, (self.count - 1.) * self.height + 42.);
                ui.allocate_ui_with_layout(
                    size,
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        let separator_style = miuix::typography::TextStyles::default().title1;
                        let mark = if self.demo == 0 { "∶" } else { "/" };
                        let ink = miuix::Colors::of(ui).on_surface_container;
                        let glyph = separator_style.layout_galley(ui, mark, ink, f32::INFINITY);
                        let gap = glyph.size().x.min(width / 3.);
                        let separator = |ui: &mut Ui| {
                            let (box_rect, _) =
                                ui.allocate_exact_size(vec2(gap, size.y), egui::Sense::hover());
                            let at = box_rect.center() - glyph.rect.center().to_vec2();
                            ui.painter_at(box_rect).galley(at, glyph.clone(), ink);
                        };
                        match self.demo {
                            0 => {
                                let w = (width - gap) * 0.5;
                                pick(ui, &mut self.hour, 0..=23, w);
                                separator(ui);
                                pick(ui, &mut self.minute, 0..=59, w);
                            }
                            1 => {
                                let w = (width - 2. * gap) / 3.4;
                                pick(ui, &mut self.year, 1900..=2100, 1.4 * w);
                                separator(ui);
                                pick(ui, &mut self.month, 1..=12, w);
                                separator(ui);
                                let last = last_day(self.year, self.month);
                                self.day = self.day.min(last);
                                pick(ui, &mut self.day, 1..=last, w);
                            }
                            _ => pick(ui, &mut self.weekday, 1..=7, width),
                        }
                    },
                );
            });
        });
        group(ui, "Settings", 0, |ui| {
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
            if self.demo < 2 {
                ui.add(SwitchPreference::new(
                    "Leading Zero",
                    &mut self.leading_zero,
                ));
            }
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
            menus: preference_menus::Menus::new(),
        }
    }
}

impl Preferences {
    fn show(&mut self, ui: &mut Ui, jump_to_menus: bool) {
        let jump = self.scroll_shortcut(ui, jump_to_menus);
        group(ui, "SwitchPreference", 0, |ui| {
            ui.add(
                SwitchPreference::new("Switch", &mut self.expanded)
                    .summary("Click to expand a Switch"),
            );
            if self.expanded {
                let row = ui.add(SwitchPreference::new("Switch", &mut self.switch));
                preference_value(ui, &row, self.switch, 49., 17.);
            }
            ui.add_enabled(false, SwitchPreference::new("Disabled Switch", &mut true));
        });
        group(ui, "CheckboxPreference", 0, |ui| {
            let row = ui.add(
                CheckboxPreference::new("Checkbox", &mut self.check[0])
                    .location(ChoiceLocation::End),
            );
            preference_value(ui, &row, self.check[0], 26., 14.);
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
        group(ui, "SliderPreference", 0, |ui| {
            let value = percent(self.value);
            ui.add(SliderPreference::new("Normal", &mut self.value, 0.0..=1.0).value_text(&value));
            let steps = format!("{:.0}/200", self.steps);
            ui.add(
                SliderPreference::new("Steps", &mut self.steps, 0.0..=200.0)
                    .steps(199)
                    .value_text(&steps),
            );
            let points = format!("{:.0}/8", self.points);
            ui.add(
                SliderPreference::new("Steps with Key Points", &mut self.points, 0.0..=8.0)
                    .steps(7)
                    .show_key_points(true)
                    .value_text(&points),
            );
            slider_row(
                ui,
                "Custom Key Points",
                Some(&format!("{}%", self.custom.round())),
                Slider::new(&mut self.custom, 0.0..=100.0)
                    .key_points(CUSTOM_MARKS)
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
                RangeSliderPreference::new("Range", &mut self.range, 0.0..=1.0).value_text(&label),
            );
            let [a, b] = self.stops;
            ui.add(
                RangeSliderPreference::new("Range with Key Points", &mut self.stops, 0.0..=8.0)
                    .steps(7)
                    .show_key_points(true)
                    .value_text(&format!("{a:.0} - {b:.0}")),
            );
            let [a, b] = self.custom_range;
            slider_row(
                ui,
                "Custom Range Points",
                Some(&format!("{}% - {}%", a.round(), b.round())),
                RangeSlider::new(&mut self.custom_range, 0.0..=100.0)
                    .key_points(RANGE_MARKS)
                    .show_key_points(true),
            );
            ui.add_enabled(
                false,
                RangeSliderPreference::new("Disabled", &mut [0.3, 0.7], 0.0..=1.0)
                    .value_text("30% - 70%"),
            );
        });
        group(ui, "Arrow", 0, |ui| {
            let row = Frame::NONE
                .inner_margin(Margin {
                    left: 32,
                    ..Margin::ZERO
                })
                .show(ui, |ui| {
                    ui.add(ArrowPreference::new("Arrow").value_text("End"))
                });
            let icon = egui::Rect::from_center_size(
                row.response.rect.left_center() + vec2(28., 0.),
                vec2(24., 24.),
            );
            ui.place(
                icon,
                miuix::Icon::new(Symbol::Contacts)
                    .content_description("Personal")
                    .tint(Palette::of(ui).on_background),
            );
            let value = format!("{}%", (self.volume * 100.) as u8);
            if SliderPreference::new("Volume", &mut self.volume, 0.0..=1.0)
                .clickable()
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
        if let Some(value) = &mut self.edit_volume {
            let mut done = false;
            let modal = Dialog::new("Adjust Volume").show(ui.ctx(), |ui| {
                ui.label("Enter 0-100");
                ui.add_space(16.);
                if ui.add(TextField::new(value)).changed() {
                    let digits: String =
                        value.chars().filter(char::is_ascii_digit).take(3).collect();
                    *value = digits
                        .parse::<u16>()
                        .map(|n| n.min(100).to_string())
                        .unwrap_or_default();
                }
                ui.spacing_mut().item_spacing.x = 20.;
                if let Some(ok) = buttons(ui, true) {
                    if ok && let Ok(n) = value.parse::<u8>() {
                        self.volume = f32::from(n) / 100.;
                    }
                    done = true;
                }
            });
            if done || modal.should_close() {
                self.edit_volume = None;
                ui.ctx().request_repaint();
            }
        }
        self.menus.show(ui);
        if let Some(edge) = jump {
            // Include the page's final 32 points so End reaches the same
            // position as scrolling all the way down with the wheel.
            let mut contents = ui.min_rect();
            contents.max.y += 32.;
            ui.scroll_to_rect_animation(contents, Some(edge), egui::style::ScrollAnimation::none());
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
        // Focused sliders use plain Home and End to reach their endpoints.
        let editing = ui
            .memory(|m| m.focused())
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

fn preference_value(ui: &Ui, row: &egui::Response, value: bool, control: f32, size: f32) {
    if ui.is_rect_visible(row.rect) && row.rect.width() > 202. {
        ui.painter().text(
            row.rect.right_center() - vec2(24. + control, 0.),
            egui::Align2::RIGHT_CENTER,
            value.to_string(),
            FontId::proportional(size),
            miuix::Colors::of(ui).on_surface_variant_actions,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Rect;

    #[test]
    fn queued_snackbar_timeout_cannot_inherit_an_earlier_undo() {
        let mut demo = SnackDemo::default();
        demo.enqueue(Snackbar::new("one"), true);
        demo.enqueue(Snackbar::new("two"), true);
        let mut event = miuix::SnackbarResponse {
            action_clicked: true,
            ..Default::default()
        };
        demo.resolve_front(event);
        event.action_clicked = false;
        event.finished = true;
        demo.resolve_front(event);
        assert_eq!(demo.action, Some("Action: Undo"));
        demo.resolve_front(event);
        assert_eq!(demo.action, Some("Action: Expired"));
        assert!(demo.queue.is_empty());
    }

    #[test]
    fn snackbar_manual_dismissal_and_action_plus_close_keep_independent_results() {
        let mut demo = SnackDemo::default();
        demo.dismiss(false);
        demo.enqueue(Snackbar::new("one"), true);
        demo.enqueue(Snackbar::new("two"), true);
        demo.dismiss(false);
        assert_eq!(demo.action, Some("Action: Expired"));
        let performed = miuix::SnackbarResponse {
            action_clicked: true,
            finished: true,
            ..Default::default()
        };
        demo.resolve_front(performed);
        assert_eq!(demo.action, Some("Action: Undo"));
        demo.enqueue(Snackbar::new("three"), false);
        demo.resolve_front(performed);
        demo.dismiss(true);
        assert_eq!(demo.action, Some("Action: Undo"));
        assert!(demo.queue.is_empty());
    }

    #[test]
    fn picker_demos_keep_native_labels_and_clamp_the_day_after_a_month_change() {
        let ctx = egui::Context::default();
        let mut picker = Numbers {
            month: 2,
            day: 31,
            ..Default::default()
        };
        for (demo, expected) in [(0, "∶"), (1, "/"), (2, "星期一")] {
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
            assert!(labels.contains(&expected), "{labels:?}");
            assert_eq!(labels.contains(&"Leading Zero"), demo != 2);
        }
        assert_eq!(picker.day, 28);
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
