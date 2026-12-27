// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of IconPage.kt, ColorPage.kt and TextStylePage.kt.
// The original example and theme definitions are licensed under Apache-2.0.

use egui::{
    Align, Align2, Color32 as C, CursorIcon, FontId, Frame, Key, Margin, Rect, Sense, Shape,
    Stroke, Ui, Vec2, WidgetInfo, WidgetType,
    text::{LayoutJob, TextWrapping},
    vec2,
};
use miuix::{
    Button, Card, Dialog, Divider, Palette, SearchBar, Slider, SmallTitle, Symbol,
    geometry::{fill_squircle, squircle_points},
};

pub struct Pages {
    weight: f32,
    preview: Option<IconPreview>,
    icons: Vec<(Symbol, String)>,
    searching: bool,
    focus_search: bool,
    query: String,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            weight: 330.0,
            preview: None,
            icons: {
                let mut sorted: Vec<_> = Symbol::ALL
                    .iter()
                    .map(|&s| (s, s.name().to_ascii_lowercase()))
                    .collect();
                sorted.sort_by_key(|(s, _)| s.name());
                sorted
            },
            searching: false,
            focus_search: false,
            query: String::new(),
        }
    }
}

impl Pages {
    pub fn toggle_search(&mut self) {
        self.searching = !self.searching;
        self.focus_search = self.searching;
        self.query.clear();
    }

    pub fn show(&mut self, ui: &mut Ui, page: usize) -> Option<String> {
        ui.push_id(("catalog", page), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(if page == 1 { 4.0 } else { 3.4 });
            let mut copied = None;
            match page {
                1 => {
                    self.icons(ui, &mut copied);
                    if let Some(preview) = &mut self.preview
                        && preview.show(ui.ctx(), &mut copied)
                    {
                        self.preview = None;
                        ui.ctx().request_repaint();
                    }
                }
                2 => colors(ui, &mut copied),
                3 => typography(ui, &mut copied),
                _ => {}
            }
            copied
        })
        .inner
    }

    fn icons(&mut self, ui: &mut Ui, copied: &mut Option<String>) {
        let p = Palette::of(ui);
        let muted = if p.dark {
            C::from_white_alpha(102)
        } else {
            C::from_black_alpha(102)
        };
        ui.add_space(12.0);
        if self.preview.is_none() && self.searching && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.toggle_search();
        }
        inset(ui, |ui| {
            if self.searching {
                let search = ui.add(SearchBar::new(&mut self.query).hint("Search icons"));
                if std::mem::take(&mut self.focus_search) {
                    search.request_focus();
                    search.scroll_to_me(Some(Align::Min));
                }
                ui.add_space(12.0);
            }
            Card::new().padding(16).show(ui, |ui| {
                let (line, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 17.0), Sense::hover());
                ui.add_space(8.0);
                ui.add(Slider::new(&mut self.weight, 150.0..=700.0));
                ui.painter().text(
                    line.left_center(),
                    Align2::LEFT_CENTER,
                    "Variable Weight (wght)",
                    FontId::proportional(14.0),
                    p.on_surface,
                );
                ui.painter().text(
                    line.right_center(),
                    Align2::RIGHT_CENTER,
                    format!("{:.0}", self.weight),
                    FontId::proportional(14.0),
                    muted,
                );
            });
        });
        let query = self.query.trim().to_ascii_lowercase();
        let matches: Vec<_> = self
            .icons
            .iter()
            .filter(|(_, key)| key.contains(&query))
            .map(|(symbol, _)| *symbol)
            .collect();
        if matches.is_empty() {
            ui.add_space(12.0);
            inset(ui, |ui| {
                Card::new().padding(16).show(ui, |ui| {
                    ui.label("No matching icons");
                });
            });
            return;
        }
        let initial = |icon: &Symbol| {
            icon.name()
                .chars()
                .next()
                .unwrap_or('#')
                .to_ascii_uppercase()
        };
        for section in matches.chunk_by(|a, b| initial(a) == initial(b)) {
            ui.add(SmallTitle::new(&initial(&section[0]).to_string()));
            inset(ui, |ui| {
                Card::new().show(ui, |ui| {
                    let columns = ((ui.available_width() / 80.0) as usize).clamp(1, 8);
                    let height = section.len().div_ceil(columns) as f32 * 71.4 + 12.0;
                    let (grid, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                    if !ui.is_rect_visible(grid) {
                        return;
                    }
                    let width = ((grid.width() - 12.) / columns as f32).max(1.);
                    for (i, icon) in section.iter().enumerate() {
                        let pos = grid.min
                            + vec2(
                                6. + (i % columns) as f32 * width,
                                8. + (i / columns) as f32 * 71.4,
                            );
                        let cell = Rect::from_min_size(pos, vec2(width, 67.4));
                        if !ui.is_rect_visible(cell) {
                            continue;
                        }
                        let center = cell.center_top() + vec2(0., 24.);
                        icon.paint_weighted(
                            ui.painter(),
                            Rect::from_center_size(center, Vec2::splat(28.)),
                            icon.default_color().unwrap_or(p.on_background),
                            self.weight,
                        );
                        let name = icon.name();
                        let mut job = LayoutJob::simple_singleline(
                            name.to_owned(),
                            FontId::proportional(11.),
                            muted,
                        );
                        job.wrap = TextWrapping::truncate_at_width((width - 8.).max(1.));
                        let label = ui.painter().layout_job(job);
                        let pos = cell.center_bottom()
                            - vec2(label.size().x * 0.5, 16.5 + label.size().y * 0.5);
                        ui.painter().galley(pos, label, muted);
                        let response =
                            icon_action(ui, cell, egui::Id::new(("icon.cell", icon)), name);
                        // egui reports a long touch as a secondary click.
                        if response.secondary_clicked() {
                            copy_icon(ui.ctx(), *icon, copied);
                        } else if response.clicked() {
                            self.preview = Some(IconPreview {
                                icon: *icon,
                                weight: self.weight,
                            });
                        }
                        response.on_hover_text(format!("{name} · Right-click to copy"));
                    }
                });
            });
            ui.add_space(12.0);
        }
    }
}

const PRESETS: [(&str, f32); 5] = [
    ("Light", 250.0),
    ("Normal", 305.0),
    ("Regular", 330.0),
    ("Medium", 430.0),
    ("Demibold", 500.0),
];

struct IconPreview {
    icon: Symbol,
    weight: f32,
}

impl IconPreview {
    // Copy the grid weight at open time. Editing or closing the dialog never
    // changes the grid, its filter, or its scroll position.
    fn show(&mut self, ctx: &egui::Context, copied: &mut Option<String>) -> bool {
        let name = self.icon.name();
        let id = egui::Id::new(("icon.preview", self.icon));
        let dialog = Dialog::new(name).id(id).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let p = Palette::of(ui);
            let tint = self.icon.default_color().unwrap_or(p.on_background);
            let muted = if p.dark {
                C::from_white_alpha(102)
            } else {
                C::from_black_alpha(102)
            };
            let width = ui.available_width();
            ui.add_space(8.0);
            let (_, preview) = ui.allocate_space(vec2(width, 56.0));
            let copy_rect =
                Rect::from_center_size(preview.right_center() - vec2(20.0, 0.0), Vec2::splat(40.0));
            let copy = icon_action(ui, copy_rect, id.with("copy"), "Copy icon name");
            Symbol::Copy.paint(
                ui.painter(),
                Rect::from_center_size(copy_rect.center(), Vec2::splat(22.0)),
                p.foreground_variant,
            );
            if copy.clicked() || ui.input(|i| i.events.contains(&egui::Event::Copy)) {
                copy_icon(ctx, self.icon, copied);
            }
            copy.on_hover_text(format!("Copy {name}"));
            ui.add_space(6.0);
            let (_, caption) = ui.allocate_space(vec2(width, 14.0));
            ui.add_space(8.0);
            ui.add(Slider::new(&mut self.weight, 150.0..=700.0));
            ui.add_space(12.0);
            let (_, strip) = ui.allocate_space(vec2(width, 54.0));
            let cell_width = width / PRESETS.len() as f32;
            for (i, (label, weight)) in PRESETS.into_iter().enumerate() {
                let cell = Rect::from_min_size(
                    strip.min + vec2(i as f32 * cell_width, 0.0),
                    vec2(cell_width, strip.height()),
                );
                let response = icon_action(ui, cell, id.with(i), label);
                if response.clicked() {
                    self.weight = weight;
                    ctx.request_repaint();
                }
                self.icon.paint_weighted(
                    ui.painter(),
                    Rect::from_center_size(cell.center_top() + vec2(0.0, 18.0), Vec2::splat(28.0)),
                    tint,
                    weight,
                );
                let text = if self.weight.round() == weight {
                    p.primary
                } else {
                    muted
                };
                let font_size = ((cell_width - 2.0) / 5.2).clamp(8.0, 11.0);
                ui.painter_at(cell).text(
                    cell.center_bottom() - vec2(0.0, 11.0),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(font_size),
                    text,
                );
                response.on_hover_text(format!("{label} ({weight:.0})"));
            }
            self.icon.paint_weighted(
                ui.painter(),
                Rect::from_center_size(preview.center(), Vec2::splat(56.0)),
                tint,
                self.weight,
            );
            ui.painter().text(
                caption.center(),
                Align2::CENTER_CENTER,
                format!("wght = {:.0} ({})", self.weight, self.icon.category()),
                FontId::proportional(11.0),
                muted,
            );
            ui.add_space(12.0);
            ui.add(Button::new("Close").width(width)).clicked()
        });
        dialog.inner || dialog.should_close()
    }
}

fn copy_icon(ctx: &egui::Context, icon: Symbol, copied: &mut Option<String>) {
    ctx.copy_text(icon.name().to_owned());
    *copied = Some(format!("Copied \"{}\"", icon.name()));
}

fn icon_action(ui: &Ui, rect: Rect, id: egui::Id, name: &str) -> egui::Response {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, response.enabled(), name));
    if response.hovered() || response.has_focus() {
        let alpha = if response.is_pointer_button_down_on() {
            40
        } else {
            18
        };
        let tint = if ui.visuals().dark_mode {
            C::from_white_alpha(alpha)
        } else {
            C::from_black_alpha(alpha)
        };
        fill_squircle(ui.painter(), rect, 12.0, tint);
    }
    response
}

fn inset(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, content);
}

fn copy_cell(ui: &mut Ui, rect: Rect, index: usize, value: &str, copied: &mut Option<String>) {
    let response = ui
        .interact(rect, ui.auto_id_with(index), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, response.enabled(), value));
    if response.hovered() || response.has_focus() {
        let alpha = if response.is_pointer_button_down_on() {
            40
        } else {
            18
        };
        let tint = if ui.visuals().dark_mode {
            C::from_white_alpha(alpha)
        } else {
            C::from_black_alpha(alpha)
        };
        fill_squircle(ui.painter(), rect, 12.0, tint);
    }
    if response.clicked() {
        ui.ctx().copy_text(value.to_owned());
        *copied = Some(format!("Copied \"{value}\""));
    }
    response.on_hover_text(format!("Copy {value}"));
}

// Keep unpremultiplied ARGB for exact copying, including translucent roles.
fn argb(c: C) -> u32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    u32::from_be_bytes([a, r, g, b])
}

fn color(value: u32) -> C {
    let [a, r, g, b] = value.to_be_bytes();
    C::from_rgba_unmultiplied(r, g, b, a)
}

// Order and partner indices follow ColorPage.kt. Supplement the Rust Palette's
// public roles with the original light/dark defaults from theme/Colors.kt.
fn roles(p: Palette) -> [(&'static str, u32, Option<usize>); 52] {
    let pick = |light, dark| if p.dark { dark } else { light };
    [
        ("Primary", argb(p.primary), Some(1)),
        ("On Primary", argb(p.on_primary), Some(0)),
        ("Primary Variant", pick(0xff3482ff, 0xff0073dd), Some(3)),
        ("On Primary Variant", pick(0xffaecdff, 0xff99c7f1), Some(2)),
        ("Error", pick(0xffe94634, 0xfff12522), Some(5)),
        ("On Error", 0xffffffff, Some(4)),
        ("Error Container", pick(0xfffdf6f4, 0xff2e0603), Some(7)),
        ("On Error Container", pick(0xff410002, 0xffffdad6), Some(6)),
        ("Disabled Primary", pick(0xffc2d9ff, 0xff253e64), None),
        ("Disabled On Primary", pick(0xfff3f8ff, 0xff677993), None),
        (
            "Disabled Primary Button",
            pick(0xffc2d9ff, 0xff253e64),
            None,
        ),
        (
            "Disabled On Primary Button",
            pick(0xffffffff, 0xff677893),
            None,
        ),
        (
            "Disabled Primary Slider",
            pick(0xffb8cff5, 0xff44587c),
            None,
        ),
        ("Primary Container", pick(0xff5d9bff, 0xff338fe4), Some(14)),
        ("On Primary Container", 0xffffffff, Some(13)),
        ("Secondary", argb(p.secondary), Some(16)),
        ("On Secondary", argb(p.on_secondary), Some(15)),
        ("Secondary Variant", argb(p.secondary_variant), Some(18)),
        (
            "On Secondary Variant",
            pick(0xff303030, 0xffd9d9d9),
            Some(17),
        ),
        ("Disabled Secondary", pick(0xfff0f0f0, 0xff3f3f3f), None),
        ("Disabled On Secondary", pick(0xfffcfcfc, 0xff797979), None),
        (
            "Disabled Secondary Variant",
            pick(0xfff2f2f2, 0xff404040),
            None,
        ),
        (
            "Disabled On Secondary Variant",
            pick(0xffb2b2b2, 0xff707170),
            None,
        ),
        (
            "Secondary Container",
            pick(0xfff0f0f0, 0xff434343),
            Some(24),
        ),
        (
            "On Secondary Container",
            pick(0xffa9a9a9, 0xff7c7c7c),
            Some(23),
        ),
        (
            "Secondary Container Variant",
            pick(0xfff0f0f0, 0xff4f4f4f),
            Some(26),
        ),
        (
            "On Secondary Container Variant",
            pick(0xffa8a8a8, 0xff959595),
            Some(25),
        ),
        ("Tertiary Container", pick(0xffeaf2ff, 0xff2b3b54), Some(28)),
        (
            "On Tertiary Container",
            pick(0xff3482ff, 0xff4788ff),
            Some(27),
        ),
        (
            "Tertiary Container Variant",
            pick(0xffeaf2ff, 0xff505050),
            None,
        ),
        ("Background", pick(0xffffffff, 0xff242424), Some(31)),
        ("On Background", argb(p.on_background), Some(30)),
        ("On Background Variant", pick(0xff8c93b0, 0xff787e96), None),
        ("Surface", argb(p.page_surface), Some(34)),
        ("On Surface", argb(p.on_surface), Some(33)),
        ("Surface Variant", argb(p.surface), None),
        ("On Surface Secondary", pick(0xcc000000, 0xccffffff), None),
        (
            "On Surface Variant Summary",
            pick(0x99000000, 0x80ffffff),
            None,
        ),
        (
            "On Surface Variant Actions",
            pick(0x66000000, 0x66ffffff),
            None,
        ),
        ("Disabled On Surface", pick(0xffb2b2b2, 0xff666666), None),
        ("Surface Container", argb(p.surface_container), Some(41)),
        (
            "On Surface Container",
            argb(p.on_surface_container),
            Some(40),
        ),
        (
            "On Surface Container Variant",
            pick(0xff959595, 0xff737373),
            None,
        ),
        (
            "Surface Container High",
            argb(p.surface_container_high),
            Some(44),
        ),
        (
            "On Surface Container High",
            pick(0xffa2a2a2, 0xff666666),
            Some(43),
        ),
        (
            "Surface Container Highest",
            pick(0xffe8e8e8, 0xff2d2d2d),
            Some(46),
        ),
        (
            "On Surface Container Highest",
            pick(0xff000000, 0xffe9e9e9),
            Some(45),
        ),
        ("Outline", argb(p.outline), None),
        ("Divider Line", argb(p.divider), None),
        ("Window Dimming", pick(0x4d000000, 0x99000000), None),
        ("Slider Key Point", pick(0x4da3b3cd, 0x4d7a8aa6), None),
        (
            "Slider Key Point Foreground",
            pick(0xff6eb5ff, 0xff5daaff),
            None,
        ),
    ]
}

fn colors(ui: &mut Ui, copied: &mut Option<String>) {
    for (title, p) in [
        ("Current Theme Colors", Palette::of(ui)),
        ("Light Theme Colors", Palette::LIGHT),
        ("Dark Theme Colors", Palette::DARK),
    ] {
        ui.add(SmallTitle::new(title));
        let roles = roles(p);
        let columns = if ui.available_width() < 320.0 { 1 } else { 2 };
        let height = 16.0 + roles.len().div_ceil(columns) as f32 * 116.0;
        let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let card = card.shrink2(vec2(12.0, 0.0));
        fill_squircle(ui.painter(), card, 16.0, p.surface_container);
        let step = ((card.width() - 32.0) / columns as f32).max(1.0);
        for (index, &(label, value, partner)) in roles.iter().enumerate() {
            let col = index % columns;
            let row = index / columns;
            let origin = card.min + vec2(16.0 + col as f32 * step, 16.0 + row as f32 * 116.0);
            let width = if col + 1 == columns {
                step
            } else {
                step - 16.0
            };
            let rect = Rect::from_min_size(origin, vec2(width, 100.0));
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let bg = color(value);
            let fg = match partner {
                Some(idx) => color(roles[idx].1),
                None => {
                    let [_, r, g, b] = value.to_be_bytes();
                    let lum = egui::Rgba::from(C::from_rgb(r, g, b)).intensity();
                    if lum > 0.5 { C::BLACK } else { C::WHITE }
                }
            };
            ui.painter().add(Shape::convex_polygon(
                squircle_points(rect.shrink(0.5), 12.0),
                bg,
                Stroke::new(1.0_f32, fg),
            ));
            let mut job = LayoutJob::simple(
                label.to_owned(),
                FontId::proportional(17.0),
                fg,
                (width - 24.0).max(1.0),
            );
            job.halign = Align::Center;
            job.sections[0].format.line_height = Some(20.0);
            let text = ui.painter().layout_job(job);
            let pos = rect.center() - text.rect.center().to_vec2();
            ui.painter().with_clip_rect(rect).galley(pos, text, fg);
            copy_cell(ui, rect, index, &format!("#{value:08X}"), copied);
        }
        ui.add_space(12.0);
    }
}

fn typography(ui: &mut Ui, copied: &mut Option<String>) {
    use miuix::typography::{FontWeight, TextStyles};

    let scale = TextStyles::default();
    let entries = scale.entries();
    let p = Palette::of(ui);
    let summary = if p.dark {
        C::from_white_alpha(128)
    } else {
        C::from_black_alpha(153)
    };
    const SAMPLE_GAP: f32 = 2.0;
    let density = ui.pixels_per_point();
    let gap = (SAMPLE_GAP * density).round() / density;
    let heading = scale.footnote1.line_height_points();
    let before_samples = 10.0 + heading + 8.0;
    let heading_center = 10.0 + heading * 0.5;
    for (title, styles) in [
        ("Title Styles", &entries[..4]),
        ("Headline Styles", &entries[4..6]),
        ("Body Styles", &entries[6..12]),
        ("Footnote Styles", &entries[12..]),
        ("All Styles Overview", &entries[..]),
    ] {
        ui.add(SmallTitle::new(title));
        inset(ui, |ui| {
            Card::new().show(ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin::symmetric(16, 0))
                    .show(ui, |ui| {
                        for (index, &(name, style)) in styles.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(gap);
                                ui.add(Divider);
                                ui.add_space(gap);
                            }
                            let width = ui.available_width().max(1.0);
                            let samples = [
                                ("天地玄黄 宇宙洪荒", p.on_surface),
                                ("The Quick Brown Fox Jumps", p.on_surface),
                                ("0123456789 !@#$%&", summary),
                            ]
                            .map(|(text, fg)| {
                                ui.painter()
                                    .layout_job(style.layout_job(ui, text, fg, width))
                            });
                            // Keep the card extent in dp. The text and thin dividers
                            // inside the card use physical-pixel-aligned spacing.
                            let height = before_samples
                                + (samples.len() - 1) as f32 * SAMPLE_GAP
                                + 10.0
                                + samples.iter().map(|g| g.size().y).sum::<f32>();
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(width, height), Sense::hover());
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let painter = ui.painter().with_clip_rect(rect);
                            let mut detail = format!("{}sp", style.font_size);
                            if style.font_weight == FontWeight::Bold {
                                detail.push_str(" / Bold");
                            }
                            if let Some(em) = style.line_height_em {
                                detail.push_str(&format!(" / lineHeight {em}em"));
                            }
                            let label = painter.layout_job(scale.footnote1.layout_job(
                                ui,
                                name,
                                p.on_surface,
                                f32::INFINITY,
                            ));
                            let info = painter.layout_job(scale.footnote2.layout_job(
                                ui,
                                &detail,
                                summary,
                                f32::INFINITY,
                            ));
                            let text_y = |s: miuix::typography::TextStyle| {
                                heading_center - 0.5 * s.line_height_points() + s.top_offset(ui)
                            };
                            painter.galley(
                                rect.left_top() + vec2(0., text_y(scale.footnote1)),
                                label,
                                p.on_surface,
                            );
                            painter.galley(
                                rect.right_top() + vec2(-info.size().x, text_y(scale.footnote2)),
                                info,
                                summary,
                            );
                            let mut pos =
                                rect.min + vec2(0., before_samples + style.top_offset(ui));
                            for sample in samples {
                                let advance = sample.size().y + gap;
                                painter.galley(pos, sample, p.on_surface);
                                pos.y += advance;
                            }
                            copy_cell(ui, rect, index, name, copied);
                        }
                    });
            });
        });
        ui.add_space(12.0);
    }
}

#[cfg(test)]
mod icon_tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, Id, Modifiers, PointerButton, Pos2, RawInput};

    fn frame(ctx: &Context, pages: &mut Pages, events: Vec<Event>) -> Option<String> {
        let mut notice = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 640.0))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| notice = pages.show(ui, 1));
        });
        notice
    }

    fn click(ctx: &Context, pages: &mut Pages, id: Id, button: PointerButton) -> Option<String> {
        let pos = ctx.read_response(id).unwrap().rect.center();
        let event = |pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(ctx, pages, vec![Event::PointerMoved(pos), event(true)]);
        frame(ctx, pages, vec![event(false)])
    }

    #[test]
    fn preview_copies_names_and_keeps_grid_weight_and_search() {
        let ctx = Context::default();
        let mut pages = Pages {
            searching: true,
            query: "VerticalSplit".into(),
            weight: 412.0,
            ..Default::default()
        };
        let icon = Symbol::VerticalSplit;
        let cell = Id::new(("icon.cell", icon));
        let dialog = Id::new(("icon.preview", icon));
        frame(&ctx, &mut pages, vec![]);
        let notice = click(&ctx, &mut pages, cell, PointerButton::Secondary);
        assert_eq!(notice.as_deref(), Some("Copied \"VerticalSplit\""));
        assert!(pages.preview.is_none());
        click(&ctx, &mut pages, cell, PointerButton::Primary);
        assert_eq!(pages.preview.as_ref().unwrap().weight, 412.0);
        frame(&ctx, &mut pages, vec![]);
        frame(&ctx, &mut pages, vec![]);
        for (i, (_, expected)) in PRESETS.into_iter().enumerate() {
            click(&ctx, &mut pages, dialog.with(i), PointerButton::Primary);
            assert_eq!(pages.preview.as_ref().unwrap().weight, expected);
        }
        let notice = click(
            &ctx,
            &mut pages,
            dialog.with("copy"),
            PointerButton::Primary,
        );
        assert_eq!(notice.as_deref(), Some("Copied \"VerticalSplit\""));
        frame(
            &ctx,
            &mut pages,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(pages.preview.is_none());
        assert_eq!(pages.weight, 412.0);
        assert!(pages.searching);
        assert_eq!(pages.query, icon.name());
    }
}
