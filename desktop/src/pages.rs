// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of IconPage.kt, ColorPage.kt and TextStylePage.kt.
// The original example and theme definitions are licensed under Apache-2.0.

use egui::{
    Align, Align2, Color32 as C, CursorIcon, FontId, Frame, Key, Margin, Rect, Sense, Shape,
    Stroke, Ui, Vec2, WidgetInfo, WidgetType, text::TextWrapping, vec2,
};
use miuix::{
    Button, Card, Dialog, Divider, Palette, SearchBar, Slider, SmallTitle, Symbol,
    geometry::{fill_squircle, squircle_points},
};

pub struct Pages {
    weight: f32,
    retained_colors: Option<miuix::Colors>,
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
            retained_colors: None,
            preview: None,
            icons: {
                let mut sorted: Vec<_> = Symbol::ALL
                    .iter()
                    .map(|&s| (s, s.name().to_ascii_lowercase()))
                    .collect();
                sorted.sort_by_key(|(s, _)| (icon_initial(*s), s.name()));
                sorted
            },
            searching: false,
            focus_search: false,
            query: String::new(),
        }
    }
}

impl Pages {
    // AppPager keeps one neighboring page composed. ColorPage remembers
    // its swatches by the identity of the mutable Colors object. The card
    // fill, however, is read afresh when a system theme change occurs.
    pub fn retain_color_page(&mut self, position: f32, colors: miuix::Colors) {
        if (position - 2.).abs() < 2. {
            self.retained_colors.get_or_insert(colors);
        } else {
            self.retained_colors = None;
        }
    }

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
                2 => colors(
                    ui,
                    self.retained_colors
                        .unwrap_or_else(|| miuix::Colors::of(ui)),
                    &mut copied,
                ),
                3 => typography(ui, &mut copied),
                _ => {}
            }
            copied
        })
        .inner
    }

    fn icons(&mut self, ui: &mut Ui, copied: &mut Option<String>) {
        let p = Palette::of(ui);
        let styles = miuix::typography::TextStyles::default();
        let density = ui.pixels_per_point();
        let snap = |dp: f32| (dp * density).round() / density;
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
                let style = styles.body2;
                let width = ui.available_width();
                // Reserve space for three digits so dragging never reflows
                // the caption or moves the track underneath the pointer.
                let font = style.font_id(ui);
                let value_width = ui.fonts(|fonts| {
                    3. * ('0'..='9')
                        .map(|c| fonts.glyph_width(&font, c))
                        .fold(0., f32::max)
                });
                let caption = style.layout_galley(
                    ui,
                    "Variable Weight (wght)",
                    p.on_surface,
                    (width - value_width - 8.).max(1.),
                );
                let height = snap(style.line_height_points()) * caption.rows.len().max(1) as f32;
                let (line, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                ui.add_space(snap(8.0));
                ui.add(Slider::new(&mut self.weight, 150.0..=700.0));
                let value =
                    style.layout_galley(ui, &format!("{:.0}", self.weight), muted, f32::INFINITY);
                ui.painter_at(line).galley(
                    line.min + style.galley_offset(ui, &caption),
                    caption,
                    p.on_surface,
                );
                ui.painter_at(line).galley(
                    line.right_center()
                        + vec2(
                            -value.size().x,
                            style.galley_offset(ui, &value).y - value.size().y * 0.5,
                        ),
                    value,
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
        let label_style = styles.footnote2;
        for section in matches.chunk_by(|a, b| icon_initial(*a) == icon_initial(*b)) {
            ui.add(SmallTitle::new(&icon_initial(section[0]).to_string()));
            inset(ui, |ui| {
                Card::new().show(ui, |ui| {
                    let layout = IconGrid::new(
                        ui.available_width(),
                        density,
                        label_style.line_height_points(),
                    );
                    let (grid, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), layout.height(section.len())),
                        Sense::hover(),
                    );
                    if !ui.is_rect_visible(grid) {
                        return;
                    }
                    for (i, icon) in section.iter().enumerate() {
                        let cell = layout.cell(grid, i);
                        if !ui.is_rect_visible(cell) {
                            continue;
                        }
                        let width = (cell.width() - 2. * snap(4.)).max(1.);
                        let side = snap(28.).min(width);
                        let center = cell.center_top() + vec2(0., snap(10.) + snap(14.));
                        paint_grid_symbol(
                            ui,
                            *icon,
                            Rect::from_center_size(center, Vec2::splat(side)),
                            icon.default_color().unwrap_or(p.on_background),
                            self.weight,
                        );
                        let name = icon.name();
                        let mut job = label_style.layout_job(ui, name, muted, width);
                        job.wrap = TextWrapping::truncate_at_width(width);
                        job.halign = Align::Center;
                        let label = ui.painter().layout_job(job);
                        let pos = cell.center_top()
                            + vec2(0., snap(10.) + snap(28.) + snap(6.))
                            + label_style.galley_offset(ui, &label);
                        ui.painter_at(cell).galley(pos, label, muted);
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

fn icon_initial(icon: Symbol) -> char {
    icon.name()
        .chars()
        .next()
        .unwrap_or('#')
        .to_ascii_uppercase()
}

/// The card already excludes both 12dp page margins. Match IconPage's
/// equally weighted columns and retain empty slots in the final row.
struct IconGrid {
    columns: usize,
    density: f32,
    inset: Vec2,
    cell_height: f32,
    gap: f32,
}

impl IconGrid {
    fn new(width: f32, density: f32, label_height: f32) -> Self {
        let snap = |dp: f32| (dp * density).round() / density;
        Self {
            columns: ((width / 80.) as usize).clamp(3, 8),
            density,
            inset: vec2(snap(6.), snap(8.)),
            cell_height: snap(2. * 10. + 28. + 6. + label_height),
            gap: 2. * snap(2.),
        }
    }

    fn height(&self, count: usize) -> f32 {
        let rows = count.div_ceil(self.columns);
        2. * self.inset.y
            + rows as f32 * self.cell_height
            + rows.saturating_sub(1) as f32 * self.gap
    }

    fn cell(&self, grid: Rect, index: usize) -> Rect {
        let left = grid.left() + self.inset.x;
        let width = (grid.width() - 2. * self.inset.x).max(0.) / self.columns as f32;
        let edge =
            |column: usize| left + (column as f32 * width * self.density).round() / self.density;
        let column = index % self.columns;
        let y = grid.top()
            + self.inset.y
            + (index / self.columns) as f32 * (self.cell_height + self.gap);
        Rect::from_min_max(
            egui::pos2(edge(column), y),
            egui::pos2(edge(column + 1), y + self.cell_height),
        )
    }
}

fn paint_grid_symbol(ui: &Ui, icon: Symbol, bounds: Rect, tint: C, weight: f32) {
    use egui::emath::{GuiRounding, TSTransform};

    if !ui.is_rect_visible(bounds) {
        return;
    }
    let density = ui.pixels_per_point();
    let center = bounds.center().round_to_pixels(density);
    let side = (bounds.width() * density).round().max(1.);
    if (side as u32).is_multiple_of(2) {
        icon.paint_weighted(
            ui.painter(),
            Rect::from_center_size(center, Vec2::splat(side / density)),
            tint,
            weight,
        );
        return;
    }
    // An odd-pixel mask cannot sit on a whole-pixel center without moving
    // half a pixel. Sample the outline at 2x and let the linear filter average
    // each 2x2 footprint. Only the image geometry changes, never its clip.
    let layer = ui.layer_id();
    let first = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    icon.paint_weighted(
        ui.painter(),
        Rect::from_center_size(center, Vec2::splat(2. * side / density)),
        tint,
        weight,
    );
    let transform = TSTransform::new(center.to_vec2() * 0.5, 0.5);
    ui.ctx().graphics_mut(|g| {
        g.entry(layer)
            .mutate_shape(first, |entry| entry.shape.transform(transform));
    });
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
            ui.place(
                Rect::from_center_size(preview.center(), Vec2::splat(56.0)),
                miuix::Icon::new(self.icon)
                    .size(56.)
                    .weight(self.weight)
                    .tint(tint)
                    .content_description(name),
            );
            ui.place(
                caption,
                miuix::Text::new(format!(
                    "wght = {:.0} ({})",
                    self.weight,
                    self.icon.category()
                ))
                .color(muted)
                .font_size(11.)
                .text_align(Align::Center)
                .max_lines(1),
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

fn color(value: u32) -> C {
    let [a, r, g, b] = value.to_be_bytes();
    C::from_rgba_unmultiplied(r, g, b, a)
}

fn colors(ui: &mut Ui, retained: miuix::Colors, copied: &mut Option<String>) {
    use miuix::Colors;
    let current = Colors::of(ui);
    for (section, (title, scheme)) in [
        ("Current Theme Colors", retained),
        ("Light Theme Colors", Colors::fixed(false)),
        ("Dynamic Light Colors", Colors::platform_dynamic(false)),
        ("Dark Theme Colors", Colors::fixed(true)),
        ("Dynamic Dark Colors", Colors::platform_dynamic(true)),
    ]
    .into_iter()
    .enumerate()
    {
        ui.add(SmallTitle::new(title));
        let roles = &scheme.swatches()[..52];
        let columns = 2;
        // Reserve the centered outline around the 100dp swatch. Compose
        // measures the repeated row in whole physical pixels.
        let density = ui.pixels_per_point();
        let row_stride = (117.0 * density).round() / density;
        let height = 16.0 + roles.len().div_ceil(columns) as f32 * row_stride;
        let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let card = card.shrink2(vec2(12.0, 0.0));
        let fill = if section == 0 {
            current.surface_container
        } else {
            scheme.surface_container
        };
        fill_squircle(ui.painter(), card, 16.0, fill);
        let step = ((card.width() - 32.0) / columns as f32).max(1.0);
        for (index, &(label, value, partner)) in roles.iter().enumerate() {
            let col = index % columns;
            let row = index / columns;
            let origin = card.min + vec2(16.0 + col as f32 * step, 16.0 + row as f32 * row_stride);
            let width = if col + 1 == columns {
                step
            } else {
                step - 16.0
            };
            let rect = Rect::from_min_size(origin, vec2(width.max(1.), row_stride - 16.0));
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let bg = color(value);
            let fg = match partner {
                Some(idx) => color(roles[idx].1),
                None => {
                    let [_, r, g, b] = value.to_be_bytes();
                    let [r, g, b, _] = egui::Rgba::from(C::from_rgb(r, g, b)).to_array();
                    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                    if lum > 0.5 { C::BLACK } else { C::WHITE }
                }
            };
            ui.painter().add(Shape::convex_polygon(
                squircle_points(rect.shrink(0.5), 12.0),
                bg,
                Stroke::new(1.0_f32, fg),
            ));
            let style = miuix::typography::TextStyles::default().main;
            let mut job = style.layout_job(ui, label, fg, (width - 24.).max(1.));
            job.halign = Align::Center;
            let text = ui.painter().layout_job(job);
            let pos = rect.center() - text.rect.center().to_vec2() + style.galley_offset(ui, &text);
            ui.painter_at(rect).galley(pos, text, fg);
            copy_cell(
                ui,
                rect,
                section * roles.len() + index,
                &format!("#{value:08X}"),
                copied,
            );
        }
        ui.add_space(12.0);
    }
}

fn typography(ui: &mut Ui, copied: &mut Option<String>) {
    use miuix::typography::{FontWeight, TextStyle, TextStyles};

    let scale = TextStyles::default();
    let entries = scale.entries();
    let p = Palette::of(ui);
    let summary = if p.dark {
        C::from_white_alpha(128)
    } else {
        C::from_black_alpha(153)
    };
    let density = ui.pixels_per_point();
    let physical = |dp: f32| (dp * density).round() / density;
    let gap = physical(2.);
    let line_box = |style: TextStyle, galley: &egui::Galley| {
        style.line_height_points() * galley.rows.len() as f32
    };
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
                                // Compose rounds each divider independently.
                                ui.add_space(gap + physical(0.75) - 0.75);
                            }
                            let width = ui.available_width().max(1.0);
                            let mut detail = format!("{}sp", style.font_size);
                            if style.font_weight == FontWeight::Bold {
                                detail.push_str(" / Bold");
                            }
                            if let Some(em) = style.line_height_em {
                                detail.push_str(&format!(" / lineHeight {em}em"));
                            }
                            let layout = |s: TextStyle, text: &str, fg, max_width| {
                                ui.painter()
                                    .layout_job(s.layout_job(ui, text, fg, max_width))
                            };
                            let info = layout(scale.footnote2, &detail, summary, width * 0.65);
                            let label = layout(
                                scale.footnote1,
                                name,
                                p.on_surface,
                                (width - info.size().x).max(1.),
                            );
                            let heading = line_box(scale.footnote1, &label)
                                .max(line_box(scale.footnote2, &info));
                            let before_samples = 10. + heading + 8.;
                            let samples = [
                                ("天地玄黄 宇宙洪荒", p.on_surface),
                                ("The Quick Brown Fox Jumps", p.on_surface),
                                ("0123456789 !@#$%&", summary),
                            ]
                            .map(|(text, fg)| style.layout_galley(ui, text, fg, width));
                            // Accumulate nominal line boxes, including wrapped
                            // lines, before snapping individual glyph baselines.
                            let height = before_samples
                                + (samples.len() - 1) as f32 * gap
                                + 10.0
                                + samples.iter().map(|g| line_box(style, g)).sum::<f32>();
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(width, height), Sense::hover());
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let painter = ui.painter().with_clip_rect(rect);
                            let heading_offset = |s: TextStyle, g: &egui::Galley| {
                                10. + (heading - line_box(s, g)) * 0.5 + s.galley_offset(ui, g).y
                            };
                            painter.galley(
                                rect.left_top() + vec2(0., heading_offset(scale.footnote1, &label)),
                                label,
                                p.on_surface,
                            );
                            painter.galley(
                                rect.right_top()
                                    + vec2(-info.size().x, heading_offset(scale.footnote2, &info)),
                                info,
                                summary,
                            );
                            let mut pos = rect.min + vec2(0., before_samples);
                            for sample in samples {
                                let advance = line_box(style, &sample) + gap;
                                painter.galley(
                                    pos + style.galley_offset(ui, &sample),
                                    sample,
                                    p.on_surface,
                                );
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

    #[test]
    fn catalog_keeps_every_symbol_in_source_section_order() {
        let pages = Pages::default();
        let mut expected = Symbol::ALL.to_vec();
        expected.sort_by_key(|&icon| (icon_initial(icon), icon.name()));
        assert!(pages.icons.iter().map(|(icon, _)| *icon).eq(expected));
        for (symbol, key) in pages.icons {
            assert_eq!(key, symbol.name().to_ascii_lowercase());
        }
    }

    #[test]
    fn grid_rounds_shared_edges_and_keeps_partial_rows_left_aligned() {
        let line = miuix::typography::TextStyles::default()
            .footnote2
            .line_height_points();
        for density in [1., 1.25, 1.75, 2.] {
            for (width, columns) in [(210., 3), (321., 4), (440., 5), (1100., 8)] {
                let layout = IconGrid::new(width, density, line);
                assert_eq!(layout.columns, columns);
                let grid = Rect::from_min_size(Pos2::ZERO, vec2(width, layout.height(columns + 1)));
                let first = layout.cell(grid, 0);
                let last = layout.cell(grid, columns);
                assert_eq!(first.left(), last.left());
                assert_eq!(first.right(), last.right());
                assert!((last.bottom() + layout.inset.y - grid.bottom()).abs() < 0.001);
                for i in 1..columns {
                    assert_eq!(
                        layout.cell(grid, i - 1).right(),
                        layout.cell(grid, i).left()
                    );
                }
            }
        }
    }

    #[test]
    fn odd_and_even_masks_keep_the_requested_size_and_clip() {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let layer = ui.layer_id();
                let clip = ui.clip_rect();
                let center = Pos2::new(80., 90.);
                for size in [27., 28.] {
                    let bounds = Rect::from_center_size(center, Vec2::splat(size));
                    let index = ctx.graphics_mut(|g| g.entry(layer).next_idx());
                    paint_grid_symbol(ui, Symbol::Search, bounds, C::BLACK, 330.);
                    ctx.graphics(|g| {
                        let item = g.get(layer).unwrap().all_entries().nth(index.0).unwrap();
                        assert_eq!(item.clip_rect, clip);
                        assert_eq!(item.shape.visual_bounding_rect(), bounds);
                    });
                }
            });
        });
    }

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

#[cfg(test)]
mod color_page_tests {
    use super::Pages;
    use miuix::Colors;

    #[test]
    fn swatches_are_remembered_for_the_lifetime_of_the_composed_page() {
        let mut pages = Pages::default();
        for (home, neighbor, other) in [(0., 1., 4.), (4., 3., 0.)] {
            let first = Colors::fixed(home > 2.);
            let next = Colors::fixed(!first.dark);
            pages.retain_color_page(home, first);
            assert_eq!(pages.retained_colors, None);
            pages.retain_color_page(neighbor, first);
            pages.retain_color_page(2., next);
            pages.retain_color_page(4. - neighbor, next);
            assert_eq!(pages.retained_colors, Some(first));
            pages.retain_color_page(other, next);
            assert_eq!(pages.retained_colors, None);
            pages.retain_color_page(2., next);
            assert_eq!(pages.retained_colors, Some(next));
        }
    }
}
