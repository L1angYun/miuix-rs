// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 example/shared PullToRefreshPage.kt,
// ComponentPage.kt and corresponding component/*Section.kt demos.

mod colors;
use colors::Colors;

use egui::{Color32 as C, FontId, Frame, Id, Margin, RichText, Ui, vec2};
use miuix::{
    ArrowPreference, BottomSheet, Button, Card, CheckboxPreference, ChoiceLocation, Dialog,
    DropdownEntry, DropdownItem, DropdownMenu, GlassCard, IconButton, NumberPicker, Palette,
    Preference, PullToRefresh, RadioButtonPreference, RangeSliderPreference, SheetMotion, Slider,
    SliderPreference, SmallTitle, Snackbar, SpinnerPreference, SwitchPreference, Symbol, TextField,
    VerticalScrollBar,
};
use std::{collections::VecDeque, time::Duration};

const OPTIONS: &[&str] = &["Option 1", "Option 2", "Option 3", "Option 4"];
const GLASS: egui::TextureId = egui::TextureId::User(u64::MAX - 1);

#[derive(Default)]
pub struct Examples {
    refresh: RefreshDemo,
    dialog: Option<(usize, bool)>,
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
            self.refresh.show(ui);
            return None;
        }
        VerticalScrollBar::new()
            .id_salt(route)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut feedback = None;
                match route {
                    "Dialog" => feedback = dialogs(ui, &mut self.dialog),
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

struct RefreshDemo {
    refreshing: bool,
    threshold: f32,
    finish: f64,
    progress: f32,
    count: usize,
    selected: usize,
}

impl Default for RefreshDemo {
    fn default() -> Self {
        Self {
            refreshing: false,
            threshold: 0.25,
            finish: 0.,
            progress: 0.,
            count: 6,
            selected: 0,
        }
    }
}

impl RefreshDemo {
    fn show(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        if self.refreshing && now >= self.finish {
            self.refreshing = false;
            self.count += 6;
        }
        let mut manual = false;
        let output = PullToRefresh::new(&mut self.refreshing)
            .id_salt("refresh_demo")
            .refresh_threshold(self.threshold)
            .show(ui, |ui| {
                ui.add_space(12.);
                group(ui, "", 0, |ui| {
                    let row = Preference::new("Pull Progress").clickable().show(ui, |ui| {
                        let refresh = ui.add(IconButton::new("↻", "Refresh"));
                        ui.colored_label(Palette::of(ui).primary, percent(self.progress));
                        refresh.clicked()
                    });
                    manual = row.response.clicked() || row.inner;
                });
                group(ui, "Settings", 0, |ui| {
                    let value = percent(self.threshold);
                    ui.add(
                        SliderPreference::new("Refresh Threshold", &mut self.threshold, 0.0..=1.0)
                            .steps(99)
                            .value_text(&value),
                    );
                });
                group(ui, "Dropdown Demos", 0, |ui| {
                    for n in 1..=self.count {
                        if n % 2 == 1 {
                            ui.add(DropdownMenu::new(
                                &format!("DropdownPref {n}"),
                                &mut self.selected,
                                OPTIONS,
                            ));
                        } else {
                            ui.add(SpinnerPreference::new(
                                &format!("SpinnerPref {n}"),
                                &mut self.selected,
                                OPTIONS,
                            ));
                        }
                    }
                });
            });
        self.progress = output.state.full_drag_progress;
        if output.refresh_requested || (manual && !self.refreshing) {
            self.refreshing = true;
            self.finish = now + 0.1;
            ui.ctx().request_repaint();
        }
        if self.refreshing {
            ui.ctx()
                .request_repaint_after_secs((self.finish - now).max(0.) as f32);
        }
    }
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

fn dialogs(ui: &mut Ui, active: &mut Option<(usize, bool)>) -> Option<String> {
    let titles = ["Dialog", "Wide Dialog", "Centered Dialog"];
    for window in [false, true] {
        group(ui, if window { "Window" } else { "Overlay" }, 0, |ui| {
            let descriptions = [
                if window {
                    "Movable window"
                } else {
                    "Standard overlay dialog"
                },
                "Two-column layout in landscape",
                "Centered layout on any screen size",
            ];
            for (i, title) in titles.iter().enumerate() {
                if ui
                    .add(ArrowPreference::new(title).summary(descriptions[i]))
                    .clicked()
                {
                    *active = Some((i, window));
                }
                if !window
                    && i == 0
                    && ui
                        .add(
                            ArrowPreference::new("GlassDialog")
                                .summary("Dialog with a glass backdrop"),
                        )
                        .clicked()
                {
                    *active = Some((3, false));
                }
            }
        });
    }
    let (which, window) = (*active)?;
    let screen = ui.ctx().screen_rect();
    let mut chosen = None;
    let mut content = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing = vec2(12., 8.);
        if which == 1 {
            let message = "Rotate to landscape to see the effect.";
            let mut actions = |ui: &mut Ui| {
                for (i, title) in ["Allow Once", "Always Allow", "Deny"]
                    .into_iter()
                    .enumerate()
                {
                    let b = Button::new(title).width(ui.available_width());
                    if ui.add(if i == 0 { b.primary() } else { b }).clicked() {
                        chosen = Some(title);
                    }
                }
            };
            if screen.width() > screen.height() {
                ui.columns(2, |cols| {
                    cols[0].label(message);
                    actions(&mut cols[1]);
                });
            } else {
                ui.label(message);
                ui.add_space(12.);
                actions(ui);
            }
        } else {
            let text = match (which, window) {
                (2, _) => "Centered presentation on any window size.",
                (_, true) => "A dialog component inside a movable window.",
                _ => "A dialog component inside the application.",
            };
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(text).size(16.));
            });
            if let Some(ok) = buttons(ui, true) {
                chosen = Some(if ok { "Confirm" } else { "Cancel" });
            }
        }
    };
    let close = if window {
        let mut open = true;
        egui::Window::new(titles[which])
            .id(Id::new(("demo_dialog", which)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(screen.center() - vec2(165., 95.))
            .show(ui.ctx(), |ui| {
                ui.set_width((screen.width() - 64.).clamp(1., 330.));
                content(ui);
            });
        !open
    } else if which == 3 {
        egui::Modal::new(Id::new("glass_dialog"))
            .backdrop_color(C::from_black_alpha(77))
            .frame(Frame::NONE)
            .show(ui.ctx(), |ui| {
                ui.set_width((screen.width() - 24.).clamp(1., 420.));
                GlassCard::new()
                    .backdrop_texture(GLASS)
                    .corner_radius(32.)
                    .padding(24)
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("GlassDialog").size(18.).strong());
                        });
                        ui.add_space(12.);
                        content(ui);
                    });
            })
            .should_close()
    } else {
        Dialog::new(titles[which])
            .show(ui.ctx(), content)
            .should_close()
    };
    if close || chosen.is_some() {
        *active = None;
        ui.ctx().request_repaint();
    }
    chosen.filter(|&v| v != "Cancel").map(str::to_owned)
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

#[derive(Default)]
struct SnackDemo {
    queue: VecDeque<(usize, Snackbar)>,
    counter: u64,
    action: Option<&'static str>,
}

impl SnackDemo {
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
                    if kind == 3 {
                        self.action = Some("Action: Alive");
                    }
                    self.queue.push_back((kind, bar));
                }
            }
        });
        group(ui, "Queue Actions", 0, |ui| {
            for (first, name) in [(true, "Dismiss Oldest"), (false, "Dismiss Newest")] {
                if ui
                    .add_enabled(!self.queue.is_empty(), ArrowPreference::new(name))
                    .clicked()
                {
                    let removed = if first {
                        self.queue.pop_front()
                    } else {
                        self.queue.pop_back()
                    };
                    if matches!(removed, Some((3, _))) {
                        self.action = Some("Action: Expired");
                    }
                }
            }
        });
        if let Some((kind, bar)) = self.queue.front_mut() {
            let result = bar.show(ui.ctx());
            if *kind == 3 {
                if result.action_clicked {
                    self.action = Some("Action: Undo");
                } else if result.finished && self.action == Some("Action: Alive") {
                    self.action = Some("Action: Expired");
                }
            }
            if result.finished {
                self.queue.pop_front();
                ui.ctx().request_repaint();
            }
        }
    }
}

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
            vertical: [0.3, 5., 5., 50., 0.5],
        }
    }
}

fn slider_row(ui: &mut Ui, title: &str, value: &str, slider: impl egui::Widget) {
    Preference::new(title).show(ui, |ui| {
        ui.label(
            RichText::new(value)
                .color(Palette::of(ui).foreground_variant)
                .size(15.),
        );
    });
    Frame::NONE
        .inner_margin(Margin::symmetric(16, 0))
        .show(ui, |ui| {
            ui.add(slider);
        });
    ui.add_space(16.);
}

fn ranges(ui: &mut Ui, range: &mut [f32; 2], stops: &mut [f32; 2], prefs: bool) {
    let [a, b] = *range;
    let label = format!("{} - {}", percent(a), percent(b));
    ui.add(RangeSliderPreference::new("Range", range, 0.0..=1.0).value_text(&label));
    let [a, b] = *stops;
    let label = format!("{a:.0} - {b:.0}");
    ui.add(
        RangeSliderPreference::new(
            if prefs {
                "Range with Key Points"
            } else {
                "Steps"
            },
            stops,
            0.0..=8.0,
        )
        .value_text(&label)
        .steps(7)
        .show_key_points(true),
    );
    ui.add_enabled(
        false,
        RangeSliderPreference::new("Disabled", &mut [0.3, 0.7], 0.0..=1.0).value_text("30% - 70%"),
    );
}

impl Sliders {
    fn show(&mut self, ui: &mut Ui) {
        group(ui, "Slider", 0, |ui| {
            slider_row(
                ui,
                "Value",
                &percent(self.value),
                Slider::new(&mut self.value, 0.0..=1.0),
            );
            slider_row(
                ui,
                "Steps",
                &format!("{:.0}/8", self.steps),
                Slider::new(&mut self.steps, 0.0..=8.0)
                    .steps(7)
                    .show_key_points(true),
            );
            ui.add_enabled_ui(false, |ui| {
                slider_row(ui, "Disabled", "50%", Slider::new(&mut 0.5, 0.0..=1.0));
            });
        });
        group(ui, "Range Slider", 0, |ui| {
            ranges(ui, &mut self.range, &mut self.stops, false)
        });
        group(ui, "Vertical Slider", 16, |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.columns(5, |cols| {
                for (i, (col, value)) in cols.iter_mut().zip(&mut self.vertical).enumerate() {
                    col.vertical_centered(|ui| {
                        let name = ["Normal", "Steps", "Points", "Custom", "Disabled"][i];
                        let max = [1., 6., 6., 100., 1.][i];
                        let stops = [0, 5, 5, 3, 0][i];
                        ui.add_enabled(
                            i != 4,
                            Slider::new(value, 0.0..=max)
                                .vertical()
                                .width(160.)
                                .steps(stops)
                                .show_key_points(i == 2 || i == 3),
                        );
                        let label = if max == 6. {
                            format!("{value:.0}/6")
                        } else {
                            percent(*value / max)
                        };
                        ui.add_space(8.);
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
                                        "Monday",
                                        "Tuesday",
                                        "Wednesday",
                                        "Thursday",
                                        "Friday",
                                        "Saturday",
                                        "Sunday",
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
                        let separator = |ui: &mut Ui, mark| {
                            ui.add_sized(
                                [20., size.y],
                                egui::Label::new(RichText::new(mark).size(22.)),
                            );
                        };
                        match self.demo {
                            0 => {
                                let w = (width - 20.) * 0.5;
                                pick(ui, &mut self.hour, 0..=23, w);
                                separator(ui, ":");
                                pick(ui, &mut self.minute, 0..=59, w);
                            }
                            1 => {
                                let w = (width - 40.) / 3.4;
                                pick(ui, &mut self.year, 1900..=2100, 1.4 * w);
                                separator(ui, "/");
                                pick(ui, &mut self.month, 1..=12, w);
                                separator(ui, "/");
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
            ui.add(SpinnerPreference::new(
                "Demo",
                &mut self.demo,
                &["Time", "Date", "Custom"],
            ));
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
            let label = format!("{:.0}%", self.custom);
            let track = SliderPreference::new("Custom Key Points", &mut self.custom, 0.0..=100.0)
                .value_text(&label)
                .show(ui)
                .inner;
            preference_points(ui, &track, std::slice::from_mut(&mut self.custom), 4);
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
            let track = RangeSliderPreference::new(
                "Custom Range Points",
                &mut self.custom_range,
                0.0..=100.0,
            )
            .value_text(&format!("{a:.0}% - {b:.0}%"))
            .show(ui)
            .inner;
            preference_points(ui, &track, &mut self.custom_range, 5);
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

// The two custom examples remain continuous between the 2% magnetic zones.
// Leave keyboard edits alone so a one-percent step can escape a marked point.
fn preference_points(ui: &Ui, track: &egui::Response, values: &mut [f32], intervals: u8) {
    let step = 100. / f32::from(intervals);
    if track.changed() && track.interact_pointer_pos().is_some() {
        for value in values.iter_mut() {
            let mark = (*value / step).round() * step;
            if (*value - mark).abs() <= 2. {
                *value = mark;
                ui.ctx().request_repaint();
            }
        }
    }
    let rect = track.rect.shrink2(vec2(14., 0.));
    if !ui.is_rect_visible(rect) || rect.width() <= 8. * f32::from(intervals) {
        return;
    }
    let colors = miuix::Colors::of(ui);
    let to_x = |v: f32| rect.left() + rect.width() * v / 100.;
    let (low, high) = match *values {
        [a, b] => (a, b),
        [v] => (0., v),
        _ => return,
    };
    for i in 0..=intervals {
        let value = f32::from(i) * step;
        let x = to_x(value);
        if values.iter().any(|&v| (x - to_x(v)).abs() < 12.) {
            continue;
        }
        let color = if (low..=high).contains(&value) {
            colors.slider_key_point_foreground
        } else {
            colors.slider_key_point
        };
        ui.painter()
            .circle_filled(egui::pos2(x, rect.center().y), 28. / 7.5, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Rect;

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
