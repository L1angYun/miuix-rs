// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 MainPage.kt and component/*Section.kt examples.

use egui::{Align2, Color32, FontId, Frame, Margin, Sense, Ui, vec2};
use miuix::{
    Badge, BreadcrumbBar, Button, Card, Checkbox, Palette, ProgressIndicator, SearchBar, Slider,
    Switch, Symbol, TabRow, TextField,
};

const GAP: f32 = 12.0;
const TABS: [&str; 6] = ["Tab 1", "Tab 2", "Tab 3", "Tab 4", "Tab 5", "Tab 6"];
const PATH: [&str; 5] = [
    "Internal storage",
    "DataBackup",
    "apps",
    "com.tencent.mobileqq",
    "user_0",
];

pub struct Home {
    query: String,
    switches: [bool; 4],
    checks: [bool; 6],
    mixed: bool,
    clicks: [u32; 2],
    tab: usize,
    page: usize,
    fields: [String; 4],
    value: f32,
    steps: f32,
}

impl Default for Home {
    fn default() -> Self {
        Self {
            query: String::new(),
            switches: [false, true, false, true],
            checks: [false, true, false, false, true, false],
            mixed: true,
            clicks: [0; 2],
            tab: 0,
            page: 0,
            fields: Default::default(),
            value: 0.3,
            steps: 3.0,
        }
    }
}

impl Home {
    pub fn show(&mut self, ui: &mut Ui) -> Option<String> {
        let mut notice = None;
        Frame::NONE
            .inner_margin(Margin::symmetric(12, 0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                ui.add_space(3.4);
                caption(ui, "SearchBar");
                ui.style_mut().override_font_id = Some(FontId::proportional(17.0));
                let search = ui.add(SearchBar::new(&mut self.query).hint("Search"));
                if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.query.clear();
                }
                let mut sections = Sections {
                    ui,
                    query: self.query.trim().to_lowercase(),
                    empty: true,
                };
                sections.add("Basic Component", |ui| {
                    Card::new().show(ui, |ui| {
                        basic_row(ui, true);
                        basic_row(ui, false);
                    });
                });
                sections.add("Switch", |ui| {
                    Card::new().padding(16).show(ui, |ui| {
                        spaced_row(ui, 4, 49.0, |ui| {
                            for (i, value) in self.switches.iter_mut().enumerate() {
                                ui.add_enabled(i < 2, Switch::new(value));
                            }
                        });
                    });
                });
                sections.add("Checkbox", |ui| {
                    Card::new().padding(16).show(ui, |ui| {
                        spaced_row(ui, 6, 26.0, |ui| {
                            for (i, value) in self.checks.iter_mut().enumerate() {
                                let mixed = (i == 2 && self.mixed) || i == 5;
                                let checked = *value;
                                let check = Checkbox::new(value).indeterminate(mixed);
                                if ui.add_enabled(i < 3, check).changed() && i == 2 {
                                    // Off -> indeterminate -> on -> off.
                                    self.mixed = !checked && !mixed;
                                    *value = mixed;
                                }
                            }
                        });
                    });
                });
                sections.add("Button", |ui| {
                    let width = (ui.available_width() - GAP) / 2.0;
                    ui.horizontal(|ui| {
                        for (i, name) in ["Cancel", "Submit"].into_iter().enumerate() {
                            let count = &mut self.clicks[i];
                            let label = if *count == 0 {
                                name.to_owned()
                            } else {
                                format!("Click: {count}")
                            };
                            let button = Button::new(&label).width(width);
                            if ui
                                .add(if i == 0 { button } else { button.primary() })
                                .clicked()
                            {
                                *count += 1;
                                notice = Some(format!("{name} · {count}"));
                            }
                        }
                    });
                    ui.add_space(GAP);
                    ui.horizontal(|ui| {
                        ui.add_enabled(false, Button::new("Disabled").width(width));
                        ui.add_enabled(false, Button::new("Disabled").width(width).primary());
                    });
                });
                sections.add("TabRow", |ui| {
                    ui.add(TabRow::new(&mut self.tab, &TABS[..3]).plain());
                    ui.add_space(GAP);
                    Card::new().padding(16).show(ui, |ui| {
                        ui.add(TabRow::new(&mut self.page, &TABS));
                        ui.add_space(GAP);
                        ui.label(format!("Content of {}", TABS[self.page]));
                    });
                });
                sections.add("BreadcrumbBar", |ui| {
                    let mut chosen = None;
                    ui.add(BreadcrumbBar::new(&PATH, &mut chosen));
                    if let Some(index) = chosen {
                        notice = Some(PATH[..=index].join(" / "));
                    }
                    ui.add_space(GAP);
                    ui.add_enabled(false, BreadcrumbBar::new(&PATH, &mut None));
                });
                sections.add("TextField", |ui| {
                    let hints = [
                        "",
                        "With title",
                        "State-based (max 20)",
                        "Placeholder & SingleLine",
                    ];
                    for (i, field) in self.fields.iter_mut().enumerate() {
                        if i != 0 {
                            ui.add_space(GAP);
                        }
                        let before = (i == 2).then(|| field.clone());
                        if ui.add(TextField::new(field).hint(hints[i])).changed()
                            && let Some(previous) = before
                            && field.chars().count() > 20
                        {
                            *field = previous;
                        }
                    }
                });
                sections.add("ProgressIndicator", progress);
                sections.add("Badge", |ui| {
                    Card::new().padding(16).show(ui, |ui| {
                        let ink = Palette::of(ui).on_surface;
                        spaced_row(ui, 4, 28.0, |ui| {
                            for (icon, badge) in [
                                (Symbol::Contacts, Badge::dot()),
                                (Symbol::Photos, Badge::new("8")),
                                (Symbol::Settings, Badge::new("99+")),
                                (Symbol::Book, Badge::new("5")),
                            ] {
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                                if ui.is_rect_visible(rect) {
                                    icon.paint(ui.painter(), rect, ink);
                                    badge.paint_on(ui, rect);
                                }
                            }
                        });
                    });
                });
                sections.add("Slider", |ui| {
                    Card::new().padding(16).show(ui, |ui| {
                        slider_label(ui, "Value", &format!("{:.0}%", self.value * 100.0));
                        ui.add(Slider::new(&mut self.value, 0.0..=1.0));
                        ui.add_space(16.0);
                        slider_label(ui, "Steps", &format!("{:.0}/8", self.steps));
                        ui.add(
                            Slider::new(&mut self.steps, 0.0..=8.0)
                                .steps(7)
                                .show_key_points(true),
                        );
                        ui.add_space(16.0);
                        ui.add_enabled_ui(false, |ui| {
                            ui.label("Disabled");
                            ui.add(
                                Slider::new(&mut 0.7, 0.0..=1.0)
                                    .steps(9)
                                    .show_key_points(true),
                            );
                        });
                    });
                });
                if sections.empty {
                    caption(sections.ui, "No matching components");
                }
                ui.add_space(GAP);
            });
        notice
    }
}

struct Sections<'a> {
    ui: &'a mut Ui,
    query: String,
    empty: bool,
}

impl Sections<'_> {
    fn add(&mut self, name: &str, show: impl FnOnce(&mut Ui)) {
        if self.query.is_empty() || name.to_lowercase().contains(&self.query) {
            self.empty = false;
            self.ui.push_id(name, |ui| {
                ui.add_space(GAP);
                caption(ui, name);
                show(ui);
            });
        }
    }
}

// Keep the subtitle line box independent of the platform font metrics.
fn caption(ui: &mut Ui, name: &str) {
    ui.add(miuix::SmallTitle::new(name).inset(16.));
}

// BasicComponent has leading and trailing slots as well as a two-line title.
fn basic_row(ui: &mut Ui, enabled: bool) {
    let p = Palette::of(ui);
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 69.3));
    let rect = rect.shrink2(vec2(16.0, 0.0));
    let painter = ui.painter().with_clip_rect(rect);
    let color = |value| {
        if enabled {
            value
        } else if p.dark {
            Color32::from_rgb(0x70, 0x71, 0x70)
        } else {
            p.disabled_text
        }
    };
    let action = color(if p.dark {
        Color32::from_white_alpha(102)
    } else {
        Color32::from_black_alpha(102)
    });
    let font = FontId::proportional;
    let start = painter.text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        "Start",
        font(17.0),
        color(p.on_surface),
    );
    let end = painter.text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        "End2",
        font(14.0),
        action,
    );
    let end = painter.text(
        end.left_center() - vec2(8.0, 0.0),
        Align2::RIGHT_CENTER,
        "End1",
        font(14.0),
        action,
    );
    let origin = start.right_center() + vec2(8.0, 0.0);
    let mut text = rect;
    text.max.x = end.left() - 4.0;
    let painter = painter.with_clip_rect(text);
    painter.text(
        origin - vec2(0.0, 8.5),
        Align2::LEFT_CENTER,
        "Title",
        font(17.0),
        color(p.on_surface),
    );
    painter.text(
        origin + vec2(0.0, 10.0),
        Align2::LEFT_CENTER,
        "Summary",
        font(14.0),
        color(p.foreground_variant),
    );
}

fn spaced_row(ui: &mut Ui, count: usize, side: f32, content: impl FnOnce(&mut Ui)) {
    let gap = (ui.available_width() - count as f32 * side) / (count - 1) as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap.max(0.0);
        content(ui);
    });
}

fn progress(ui: &mut Ui) {
    let values = [0.0, 0.25, 0.5, 0.75, 1.0];
    for fraction in values {
        ui.add(ProgressIndicator::new(fraction));
        ui.add_space(GAP);
    }
    ui.add(ProgressIndicator::indeterminate());
    ui.add_space(GAP);
    spaced_row(ui, 6, 30.0, |ui| {
        for fraction in values {
            ui.add(ProgressIndicator::new(fraction).circular());
        }
        ui.add(ProgressIndicator::indeterminate().circular());
    });
}

fn slider_label(ui: &mut Ui, name: &str, value: &str) {
    let p = Palette::of(ui);
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 26.0));
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(17.0),
        p.on_surface,
    );
    ui.painter().text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        value,
        FontId::proportional(14.0),
        p.foreground_variant,
    );
}
