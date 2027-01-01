// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 MainPage.kt and component/*Section.kt examples.

use egui::{Align2, Color32, FontId, Frame, Margin, Sense, Ui, vec2};
use miuix::{
    Badge, BreadcrumbBar, BreadcrumbItem, Button, Card, Checkbox, Palette, ProgressIndicator,
    SecureTextField, Switch, Symbol, TabRow, TextField,
};

mod metrics;
pub(crate) use metrics::item_sizes;
mod search;
mod tab_pages;
#[cfg(test)]
mod tests;
mod tooltip;

const GAP: f32 = 12.0;
const CATALOG_INSET: i8 = 12;
const TABS: [&str; 6] = ["Tab 1", "Tab 2", "Tab 3", "Tab 4", "Tab 5", "Tab 6"];
const PATH: [BreadcrumbItem<'static>; 5] = [
    BreadcrumbItem::new("/storage/emulated/0").text("Internal storage"),
    BreadcrumbItem::new("DataBackup"),
    BreadcrumbItem::new("apps"),
    BreadcrumbItem::new("com.tencent.mobileqq"),
    BreadcrumbItem::new("user_0"),
];

pub struct Home {
    search: search::Search,
    highlight: usize,
    switches: [bool; 4],
    checks: [bool; 6],
    mixed: bool,
    clicks: [u32; 2],
    tab: usize,
    page: usize,
    pager: miuix::PagerState,
    paths: [miuix::BreadcrumbBarState; 2],
    horizontal_children: Vec<egui::Rect>,
    item_count: usize,
    captions: metrics::Captions,
    fields: [String; 4],
    password: String,
    toggle_password: crate::examples::Password,
    long_dialog: bool,
}

impl Default for Home {
    fn default() -> Self {
        Self {
            search: Default::default(),
            highlight: PATH.len() - 1,
            switches: [false, true, false, true],
            checks: [false, true, false, false, true, false],
            mixed: true,
            clicks: [0; 2],
            tab: 0,
            page: 0,
            pager: miuix::PagerState::new(0),
            paths: Default::default(),
            horizontal_children: Vec::new(),
            item_count: 0,
            captions: Default::default(),
            fields: Default::default(),
            password: String::new(),
            toggle_password: Default::default(),
            long_dialog: false,
        }
    }
}

impl Home {
    /// AppPager keeps one neighbor beyond the visible pages. Search and
    /// secure fields use remember, so their state leaves with MainPage.
    pub(crate) fn retain_search(&mut self, pager_position: f32) {
        if pager_position >= 2. {
            self.search = Default::default();
            self.password = String::new();
            self.toggle_password = Default::default();
        }
    }

    pub(crate) fn horizontal_children(&self) -> &[egui::Rect] {
        &self.horizontal_children
    }

    pub fn show(&mut self, ui: &mut Ui, routes: &mut crate::routes::Routes) -> Option<String> {
        self.catalog(ui, routes, None)
    }

    fn catalog(
        &mut self,
        ui: &mut Ui,
        routes: &mut crate::routes::Routes,
        section: Option<&str>,
    ) -> Option<String> {
        let items = Frame::NONE
            .inner_margin(Margin::symmetric(CATALOG_INSET, 0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                let mut items =
                    metrics::Items::new(ui, section.is_none().then_some(self.item_count));
                let mut captions = std::mem::take(&mut self.captions);
                captions.begin(ui);
                captions.show(ui, "SearchBar");
                ui.style_mut().override_font_id = Some(FontId::proportional(17.0));
                self.search.show(ui);
                let mut sections = Sections {
                    ui,
                    section,
                    items: &mut items,
                    captions,
                };
                sections.add("Basic Component", |ui| {
                    Card::new().show(ui, |ui| {
                        basic_row(ui, true);
                        basic_row(ui, false);
                    });
                });
                sections.add("Switch", |ui| {
                    Card::new().padding(16).show(ui, |ui| {
                        spaced_row(ui, self.switches.len(), 49., 6., |ui, i| {
                            let rtl = ui.layout().prefer_right_to_left();
                            let switch = Switch::new(&mut self.switches[i]);
                            ui.add(switch.enabled(i < 2).reverse_direction(rtl));
                        });
                    });
                });
                sections.add("Checkbox", |ui| {
                    Card::new().padding(16).show(ui, |ui| {
                        spaced_row(ui, self.checks.len(), 26., 8., |ui, i| {
                            let mixed = (i == 2 && self.mixed) || i == 5;
                            let value = &mut self.checks[i];
                            let checked = *value;
                            let check = Checkbox::new(value).indeterminate(mixed);
                            if ui.add_enabled(i < 3, check).changed() && i == 2 {
                                // Off -> indeterminate -> on -> off.
                                self.mixed = !checked && !mixed;
                                *value = mixed;
                                ui.ctx().request_repaint();
                            }
                        });
                    });
                });
                sections.add("Button", |ui| {
                    let widths = button_columns(ui);
                    ui.horizontal(|ui| {
                        for (i, name) in ["Cancel", "Submit"].into_iter().enumerate() {
                            let count = &mut self.clicks[i];
                            let clicked = (*count != 0).then(|| format!("Click: {count}"));
                            let button =
                                Button::new(clicked.as_deref().unwrap_or(name)).width(widths[i]);
                            if ui
                                .add(if i == 0 { button } else { button.primary() })
                                .clicked()
                            {
                                *count += 1;
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                    ui.add_space(GAP);
                    ui.horizontal(|ui| {
                        ui.add_enabled(false, Button::new("Disabled").width(widths[0]));
                        ui.add_enabled(false, Button::new("Disabled").width(widths[1]).primary());
                    });
                });
                self.horizontal_children.clear();
                sections.add("TabRow", |ui| self.tabs(ui));
                sections.add("BreadcrumbBar", |ui| {
                    let mut chosen = None;
                    let path = ui.add(
                        BreadcrumbBar::from_items(&PATH, &mut chosen)
                            .highlight_index(self.highlight)
                            .list_state(&mut self.paths[0]),
                    );
                    if self.paths[0].max_offset() > 0. && path.interact_rect.is_positive() {
                        self.horizontal_children.push(path.interact_rect);
                    }
                    if let Some(index) = chosen {
                        self.highlight = index;
                        ui.ctx().request_repaint();
                    }
                    ui.add_space(GAP);
                    let path = ui.add(
                        BreadcrumbBar::from_items(&PATH, &mut None)
                            .enabled(false)
                            .list_state(&mut self.paths[1]),
                    );
                    if self.paths[1].max_offset() > 0. && path.interact_rect.is_positive() {
                        self.horizontal_children.push(path.interact_rect);
                    }
                });
                sections.add("TextField", |ui| {
                    for (i, field) in self.fields.iter_mut().enumerate() {
                        if i != 0 {
                            ui.add_space(GAP);
                        }
                        let input = TextField::new(field).done(true);
                        ui.add(match i {
                            1 => input.label("With title"),
                            2 => input.label("State-based (max 20)").max_length_reject(20),
                            3 => input.hint("Placeholder & SingleLine").single_line(true),
                            _ => input,
                        });
                    }
                });
                sections.add("SecureTextField", |ui| {
                    ui.add(
                        SecureTextField::new(&mut self.password)
                            .label("Password")
                            .done(true),
                    );
                    ui.add_space(miuix::typography::platform_dp(ui, GAP));
                    let (password, mode, toggle) = self.toggle_password.parts();
                    ui.add(
                        SecureTextField::new(password)
                            .label("With visibility toggle")
                            .text_obfuscation_mode(mode)
                            .trailing_content(toggle)
                            .done(true),
                    );
                });
                sections.add("ProgressIndicator", progress);
                sections.add("Card", |ui| cards(ui, &mut self.long_dialog));
                sections.add("Tooltip", tooltip::show);
                sections.add("Badge", |ui| {
                    Card::new().padding(12).show(ui, |ui| {
                        let items = [
                            (Symbol::Messages, Badge::dot()),
                            (Symbol::Email, Badge::new("8")),
                            (Symbol::Settings, Badge::new("99+")),
                            (Symbol::Favorites, Badge::new("5")),
                        ];
                        examples_row(ui, &[28.; 4], 16., |ui, i| {
                            let (symbol, badge) = items[i];
                            let icon = ui.add(
                                miuix::Icon::new(symbol)
                                    .content_description(symbol.name())
                                    .size(28.),
                            );
                            if ui.is_rect_visible(icon.rect) {
                                badge.paint_on(ui, icon.rect);
                            }
                        });
                    });
                });
                self.captions = sections.captions;
                if section.is_none() {
                    routes.links(ui, "", |ui| items.next(ui));
                    // MainPage.kt ends with one independent spacer item.
                    items.next(ui);
                }
                ui.add_space(GAP);
                items.finish(ui)
            })
            .inner;
        if let Some(sizes) = &items {
            self.item_count = sizes.len();
        }
        metrics::record(ui, items);
        miuix::GlassDialog::new("Long Press Action")
            .id(ui.id().with("card-long-press"))
            .summary("Triggered by long pressing the card.")
            .backdrop_texture(crate::gpu::OVERLAY_GLASS)
            .capture_backdrop(crate::gpu::dialog_backdrop)
            .show(ui.ctx(), &mut self.long_dialog, |ui| {
                let [first, second] = button_columns(ui);
                ui.horizontal(|ui| {
                    let cancel = ui.add(miuix::GlassDialogButton::new("Cancel").width(first));
                    let confirm = ui.add(
                        miuix::GlassDialogButton::new("Confirm")
                            .primary()
                            .width(second),
                    );
                    if cancel.clicked() || confirm.clicked() {
                        ui.close();
                    }
                });
            });
        None
    }
}

// Compose measures the spacer first. If rounding both weights up would
// overflow the row, the first logical child gives back the extra pixel.
fn button_columns(ui: &mut Ui) -> [f32; 2] {
    let scale = ui.pixels_per_point();
    let spacer = (GAP * scale).round();
    let pixels = ((ui.available_width() * scale).round() - spacer).max(2.);
    let gap = spacer / scale;
    if ui.spacing().item_spacing.x != gap {
        ui.spacing_mut().item_spacing.x = gap;
    }
    let first = (pixels * 0.5).floor();
    [first / scale, (pixels - first) / scale]
}

struct Sections<'a> {
    ui: &'a mut Ui,
    section: Option<&'a str>,
    items: &'a mut metrics::Items,
    captions: metrics::Captions,
}

impl Sections<'_> {
    fn add(&mut self, name: &'static str, show: impl FnOnce(&mut Ui)) {
        if self.section.is_none_or(|filter| filter == name) {
            crate::demo::bar_snapshots::section::observe(name, self.ui, GAP);
            self.ui.push_id(name, |ui| {
                ui.add_space(GAP);
                self.items.next(ui);
                self.captions.show(ui, name);
                show(ui);
            });
        }
    }
}

// BasicComponent has leading and trailing slots as well as a two-line title.
fn basic_row(ui: &mut Ui, enabled: bool) {
    if miuix::typography::uses_platform_metrics(ui) {
        use miuix::{Colors, Preference, Text};
        let c = Colors::of(ui);
        let lead = if enabled {
            c.on_background
        } else {
            c.disabled_on_secondary_variant
        };
        let end = if enabled {
            c.on_surface_variant_actions
        } else {
            c.disabled_on_secondary_variant
        };
        ui.add_enabled_ui(enabled, |ui| {
            Preference::new("Title")
                .summary("Summary")
                .start_action(|ui| {
                    ui.add(Text::new("Start").color(lead));
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    for label in ["End2", "End1"] {
                        ui.add(Text::new(label).font_size(14.).color(end));
                    }
                });
        });
        return;
    }
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 69.3));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = Palette::of(ui);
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
    let font = |size| miuix::typography::TextStyle::new(size).control_font_id(ui);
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
        miuix::typography::TextStyle::new(17.).medium().font_id(ui),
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

fn spaced_row(
    ui: &mut Ui,
    count: usize,
    side: f32,
    min_gap: f32,
    mut draw: impl FnMut(&mut Ui, usize),
) {
    let width = ui.available_width();
    ui.horizontal(|ui| {
        if !miuix::typography::uses_platform_metrics(ui) {
            let gap = (width - count as f32 * side) / (count - 1) as f32;
            ui.spacing_mut().item_spacing.x = gap.max(min_gap);
            for i in 0..count {
                draw(ui, i);
            }
            return;
        }
        // SpaceBetween rounds each child's accumulated offset in physical
        // pixels. Measure from the row origin to avoid accumulating UI rounding.
        let scale = ui.pixels_per_point();
        let side = (side * scale).round();
        let step = (((width * scale).round() - side) / (count - 1) as f32)
            .max(side + (min_gap * scale).round());
        ui.spacing_mut().item_spacing.x = 0.;
        let origin = ui.next_widget_position().x;
        for i in 0..count {
            if i > 0 {
                let placed = (ui.next_widget_position().x - origin).abs();
                ui.add_space((i as f32 * step).round() / scale - placed);
            }
            draw(ui, i);
        }
    });
}

// FlexBox with Wrap and SpaceEvenly. These cells contain only badges and
// progress indicators. A clipped cell still owns its auto ID and line height.
fn examples_row(ui: &mut Ui, widths: &[f32], row_gap: f32, mut draw: impl FnMut(&mut Ui, usize)) {
    let width = ui.available_width().max(0.);
    let rtl = ui.layout().prefer_right_to_left();
    let mut i = 0;
    while i < widths.len() {
        let mut used = widths[i];
        let mut end = i + 1;
        while end < widths.len() && used + widths[end] <= width {
            used += widths[end];
            end += 1;
        }
        if i > 0 {
            ui.add_space(row_gap);
        }
        let height = widths[i..end].iter().copied().fold(0., f32::max);
        let (row, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        if !ui.is_rect_visible(row) {
            ui.skip_ahead_auto_ids(end - i);
            i = end;
            continue;
        }
        let gap = ((width - used) / (end - i + 1) as f32).max(0.);
        let mut start = gap;
        for (index, &side) in widths.iter().enumerate().take(end).skip(i) {
            let x = if rtl {
                row.right() - start - side
            } else {
                row.left() + start
            };
            let r = egui::Rect::from_center_size(
                egui::pos2(x + side * 0.5, row.center().y),
                egui::Vec2::splat(side),
            );
            start += side + gap;
            if !ui.is_rect_visible(r) {
                ui.skip_ahead_auto_ids(1);
                continue;
            }
            let mut cell = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("example", index))
                    .max_rect(r),
            );
            draw(&mut cell, index);
        }
        i = end;
    }
}

fn progress(ui: &mut Ui) {
    const BAR_HEIGHT: f32 = 6.;
    const FIXED: [f32; 5] = [0., 0.25, 0.5, 0.75, 1.];
    const INDETERMINATE: usize = FIXED.len() + 1;
    // Only the two visible animated examples need this shared sample.
    // The indeterminate indicators manage their own clocks.
    let key = ui.id().with("cycle");
    let mut sample = None;
    let mut indicator = |ui: &Ui, i: usize| match i {
        0 => ProgressIndicator::new(*sample.get_or_insert_with(|| {
            if ui.style().animation_time <= 0. {
                return 0.;
            }
            ui.ctx().request_repaint();
            let now = ui.input(|i| i.time);
            let start = ui.data_mut(|d| *d.get_temp_mut_or(key, now));
            let phase = (now - start).rem_euclid(2.);
            let forward = if phase > 1. { 2. - phase } else { phase };
            miuix::fast_out_slow_in(forward as f32)
        })),
        INDETERMINATE => ProgressIndicator::indeterminate(),
        _ => ProgressIndicator::new(FIXED[i - 1]),
    };
    Frame::NONE
        .inner_margin(Margin::symmetric(3, 0))
        .show(ui, |ui| {
            let size = vec2(ui.available_width(), BAR_HEIGHT);
            for i in 0..=INDETERMINATE {
                let rect = egui::Rect::from_min_size(ui.available_rect_before_wrap().min, size);
                if ui.is_rect_visible(rect) {
                    ui.add(indicator(ui, i).height(BAR_HEIGHT));
                } else {
                    ui.allocate_space(size);
                }
                ui.add_space(GAP);
            }
        });
    examples_row(
        ui,
        &[30., 30., 30., 30., 30., 30., 30., 20.],
        0.,
        |ui, i| {
            if i <= INDETERMINATE {
                ui.add(indicator(ui, i).circular());
            } else {
                ui.add(miuix::InfiniteProgressIndicator::new());
            }
        },
    );
}

fn cards(ui: &mut Ui, long_dialog: &mut bool) {
    use miuix::{PressFeedbackType, typography::TextStyle};
    let p = miuix::Colors::of(ui);
    let paragraph = miuix::typography::TextStyles::default().paragraph;
    miuix::Surface::new()
        .color(p.primary_variant)
        .content_color(p.on_primary_variant)
        .corner_radius(16.)
        .padding(vec2(16., 16.))
        .clickable(true)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.style_mut().interaction.selectable_labels = false;
            ui.label(TextStyle::new(19.).semibold().layout_job(
                ui,
                "Card",
                p.on_primary_variant,
                ui.available_width(),
            ));
            ui.label(TextStyle::new(17.).layout_job(
                ui,
                "ShowIndication: true",
                p.on_primary_variant,
                ui.available_width(),
            ));
        });
    let body = |ui: &mut Ui, summary: &str| {
        ui.label(TextStyle::new(18.).medium().layout_job(
            ui,
            "Card",
            p.on_surface,
            ui.available_width(),
        ));
        ui.label(paragraph.layout_job(
            ui,
            summary,
            p.on_surface_variant_summary,
            ui.available_width(),
        ));
    };
    ui.add_space(GAP);
    ui.columns_const::<2, _>(|cols| {
        let effects = [
            (PressFeedbackType::Sink, "PressFeedback\nType: Sink"),
            (PressFeedbackType::Tilt, "PressFeedback\nType: Tilt"),
        ];
        for ((kind, label), col) in effects.into_iter().zip(cols) {
            let r = Card::new()
                .padding(16)
                .press_feedback(kind)
                .show(col, |ui| body(ui, label));
            match kind {
                PressFeedbackType::Sink if r.response.clicked() => println!("Card click"),
                PressFeedbackType::Tilt if long_pressed(&r.response) => println!("Card long press"),
                _ => {}
            }
        }
    });
    ui.add_space(GAP);
    let hit = Card::new()
        .padding(16)
        .press_feedback(PressFeedbackType::Sink)
        .show_indication(true)
        .hold_down(*long_dialog)
        .show(ui, |ui| body(ui, "Long press to show dialog"))
        .response;
    if long_pressed(&hit) {
        *long_dialog = true;
    }
}

// egui recognizes long touches. Also support a stationary mouse hold and
// right-click, without firing repeatedly or after dragging off the card.
fn long_pressed(hit: &egui::Response) -> bool {
    // secondary_clicked also reports a native long touch.
    if hit.secondary_clicked() {
        return true;
    }
    if !hit.is_pointer_button_down_on() {
        return false;
    }
    let ctx = &hit.ctx;
    let Some((start, elapsed, can_click)) = ctx.input(|i| {
        if i.any_touches() || !i.pointer.primary_down() {
            return None;
        }
        let start = i.pointer.press_start_time()?;
        Some((start, i.time - start, i.pointer.could_any_button_be_click()))
    }) else {
        return false;
    };
    let key = hit.id.with("consumed-hold");
    if ctx.data(|d| d.get_temp::<f64>(key)) == Some(start) {
        return false;
    }
    let remaining = 0.55 - elapsed;
    if hit.contains_pointer() && can_click && remaining > 0. {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        return false;
    }
    ctx.data_mut(|d| d.insert_temp(key, start));
    hit.contains_pointer() && can_click && remaining <= 0.
}
