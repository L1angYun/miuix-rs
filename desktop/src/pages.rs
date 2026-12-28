// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of IconPage.kt, ColorPage.kt and TextStylePage.kt.
// The original example and theme definitions are licensed under Apache-2.0.

use egui::{
    Align, Color32 as C, CursorIcon, Frame, Key, Margin, Rect, Sense, Shape, Stroke, Ui, Vec2,
    WidgetInfo, WidgetType, emath::GuiRounding, vec2,
};
use miuix::{
    Card, Divider, GlassDialog, GlassDialogButton, Palette, Slider, SmallTitle, Symbol,
    geometry::{fill_squircle, squircle_points},
    symbols::SymbolWeights,
};

mod icon_catalog;
#[cfg(test)]
mod icon_interaction;
mod icon_labels;
mod icon_search;
mod icon_search_pager;
pub(crate) use icon_search::header_capture as search_header_capture;

pub struct Pages {
    weight: f32,
    retained_colors: Option<miuix::Colors>,
    preview: Option<IconPreview>,
    icons: Vec<Symbol>,
    icon_labels: icon_labels::Labels,
    icon_sections: Vec<icon_catalog::Section>,
    glass_top: bool,
    blur_icons: bool,
    searching: bool,
    query: String,
    last_query: String,
    matches: Vec<Symbol>,
    search_rows: icon_search::ResultRows,
    search_offset: f32,
    search_pager: icon_search_pager::SearchPager,
    pending_icon: Option<Symbol>,
    jump_after: f64,
    icon_jump: Option<icon_search::HeaderJump>,
}

impl Default for Pages {
    fn default() -> Self {
        let (icons, icon_sections) = icon_catalog::grid();
        Self {
            weight: 330.0,
            retained_colors: None,
            preview: None,
            icons,
            icon_sections,
            icon_labels: Default::default(),
            glass_top: true,
            blur_icons: true,
            searching: false,
            query: String::new(),
            last_query: String::new(),
            matches: Vec::new(),
            search_rows: Default::default(),
            search_offset: 0.,
            search_pager: Default::default(),
            pending_icon: None,
            jump_after: 0.,
            icon_jump: None,
        }
    }
}

impl Pages {
    pub fn icon_options(&mut self, glass_top: bool, blur: bool) {
        if glass_top != self.glass_top {
            self.searching = false;
            self.reset_query();
            self.search_pager = Default::default();
            self.pending_icon = None;
        }
        self.glass_top = glass_top;
        self.blur_icons = blur;
    }

    // AppPager keeps one neighboring page composed. ColorPage remembers
    // its swatches by the identity of the mutable Colors object. The card
    // fill, however, is read afresh when a system theme change occurs.
    pub fn retain_pager_resources(&mut self, position: f32, colors: miuix::Colors) {
        if (position - 1.).abs() >= 2. {
            self.icon_labels.clear();
            self.dispose_icon_search();
        }
        if (position - 2.).abs() < 2. {
            self.retained_colors.get_or_insert(colors);
        } else {
            self.retained_colors = None;
        }
    }

    pub(crate) fn icon_overlay_active(&self) -> bool {
        self.searching || self.preview.is_some()
    }

    pub fn toggle_search(&mut self) {
        if self.preview.is_some() {
            return;
        }
        self.searching = !self.searching;
        if self.searching {
            self.reset_query();
        }
        self.pending_icon = None;
    }

    pub fn show(&mut self, ui: &mut Ui, page: usize) -> Option<String> {
        ui.push_id(("catalog", page), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut copied = None;
            match page {
                1 => {
                    self.icons(ui, &mut copied);
                    if let Some(preview) = &mut self.preview
                        && preview.show(ui.ctx(), &mut copied, self.blur_icons)
                    {
                        self.preview = None;
                        ui.ctx().request_repaint();
                    }
                }
                2 => {
                    let scheme = self
                        .retained_colors
                        .get_or_insert_with(|| miuix::Colors::of(ui));
                    colors(ui, *scheme);
                }
                3 => typography(ui),
                _ => {}
            }
            copied
        })
        .inner
    }

    fn icons(&mut self, ui: &mut Ui, copied: &mut Option<String>) {
        let p = Palette::of(ui);
        let styles = miuix::typography::TextStyles::of(ui);
        let density = ui.pixels_per_point();
        let native = miuix::typography::uses_platform_metrics(ui);
        let snap = |dp: f32| (dp * density).round() / density;
        let muted = miuix::Colors::of(ui).on_surface_variant_actions;
        ui.add_space(12.0);
        let overlay = self.show_icon_search(ui.ctx());
        if overlay {
            // Keep the grid composed for its scroll state, but do not let
            // it accept input or keyboard focus behind either search layer.
            let opacity = ui.opacity();
            ui.disable();
            ui.set_opacity(opacity * self.search_page_alpha(ui.ctx()));
        }
        if !self.glass_top {
            self.reserve_icon_search_bar(ui);
        }
        inset(ui, |ui| {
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
                let height = snap(style.line_height_for(ui)) * caption.rows.len().max(1) as f32;
                let (line, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                ui.add_space(snap(8.0));
                ui.add(Slider::new(&mut self.weight, 150.0..=700.0));
                let value =
                    style.layout_galley(ui, &self.weight.round().to_string(), muted, f32::INFINITY);
                let label_width = style
                    .single_line_width(ui, value.text())
                    .unwrap_or(value.size().x);
                let painter = ui.painter_at(line);
                miuix::typography::paint_galley(
                    &painter,
                    line.min + style.galley_offset(ui, &caption),
                    caption,
                    p.on_surface,
                );
                miuix::typography::paint_galley(
                    &painter,
                    line.right_center()
                        + vec2(
                            -label_width,
                            style.galley_offset(ui, &value).y - value.size().y * 0.5,
                        ),
                    value,
                    muted,
                );
            });
        });
        // Keep the complete scroll extent under search, including when a
        // fully opaque search layer covers the viewport. The pending jump
        // still needs the destination's exact size at this frame's width.
        let target = self.take_search_target(ui.ctx(), overlay);
        let label_style = styles.footnote2;
        let mut captions = self.icon_labels.begin(ui, label_style, muted, native);
        let covered = self.search_pager.opaque;
        let visible = |ui: &Ui, size: Vec2| {
            let rect = Rect::from_min_size(ui.next_widget_position(), size);
            ui.opacity() > 0.
                && ui.is_rect_visible(rect)
                && !covered.is_some_and(|r| r.contains_rect(rect.intersect(ui.clip_rect())))
        };
        let mut grid_layout = None;
        let mut heading = None;
        for group in &self.icon_sections {
            let section = &self.icons[group.range.clone()];
            // Every heading is a single initial in the same typeface.
            if let Some(size) = heading
                && !visible(ui, size)
            {
                ui.allocate_space(size);
            } else {
                heading = Some(ui.add(SmallTitle::new(&group.label)).rect.size());
            }
            inset(ui, |ui| {
                let layout = grid_layout.get_or_insert_with(|| IconGrid::measure(ui, label_style));
                let size = vec2(ui.available_width(), layout.height(section.len()));
                let destination = target.and_then(|s| section.iter().position(|&icon| icon == s));
                if destination.is_none() && !visible(ui, size) {
                    ui.allocate_space(size);
                    return;
                }
                Card::new().show(ui, |ui| {
                    let (grid, _) = ui.allocate_exact_size(size, Sense::hover());
                    if let Some(i) = destination {
                        let mut destination = layout.cell(grid, i);
                        destination.min.y -= self.search_pager.grid_clearance(self.glass_top);
                        ui.scroll_to_rect(destination, Some(Align::Min));
                    }
                    if !ui.is_rect_visible(grid) {
                        return;
                    }
                    for i in layout.visible_cells(grid, ui.clip_rect(), section.len()) {
                        let icon = &section[i];
                        let cell = layout.cell(grid, i);
                        if !ui.is_rect_visible(cell) {
                            continue;
                        }
                        let width = (cell.width() - 2. * snap(4.)).max(1.);
                        let side = snap(28.).min(width);
                        let bounds = if native {
                            // Compose centers a measured square using an integer offset,
                            // leaving an odd-pixel glyph on a half-pixel center.
                            let remaining =
                                (cell.width() * density).round() - (side * density).round();
                            let left = (remaining * 0.5).round() / density;
                            Rect::from_min_size(cell.min + vec2(left, snap(10.)), Vec2::splat(side))
                        } else {
                            let center = cell.center_top() + vec2(0., snap(10.) + snap(14.));
                            Rect::from_center_size(center, Vec2::splat(side))
                        };
                        paint_grid_symbol(
                            ui,
                            *icon,
                            bounds,
                            icon.default_color().unwrap_or(p.on_background),
                            self.weight,
                        );
                        let name = icon.name();
                        let (label, offset) = captions.get(ui, *icon, width);
                        let pos =
                            cell.center_top() + vec2(0., snap(10.) + snap(28.) + snap(6.)) + offset;
                        miuix::typography::paint_galley(&ui.painter_at(cell), pos, label, muted);
                        if overlay || self.preview.is_some() {
                            continue;
                        }
                        let response =
                            icon_action(ui, cell, egui::Id::new(("icon.cell", icon)), name);
                        let held = mouse_hold(&response);
                        if response.secondary_clicked() || held == Hold::Triggered {
                            copy_icon(ui.ctx(), *icon, copied);
                        } else if response.clicked() && held != Hold::Consumed {
                            self.preview = Some(IconPreview {
                                icon: *icon,
                                weight: self.weight,
                                open: true,
                            });
                        }
                        if !response.is_pointer_button_down_on() {
                            response.on_hover_ui(|ui| {
                                ui.label(format!("{name} · Right-click to copy"));
                            });
                        }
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
    native: bool,
}

impl IconGrid {
    fn measure(ui: &Ui, label: miuix::typography::TextStyle) -> Self {
        let density = ui.pixels_per_point();
        let height = label.line_height_for(ui);
        let mut grid = Self::new(ui.available_width(), density, height);
        if miuix::typography::uses_platform_metrics(ui) {
            grid.native = true;
            // IconPage's Column measures the two padding edges, symbol and
            // spacer independently. The caption uses the native face metrics.
            let snap = |dp: f32| (dp * density).round() / density;
            grid.cell_height = 2. * snap(10.) + snap(28.) + snap(6.) + snap(height);
        }
        grid
    }

    fn new(width: f32, density: f32, label_height: f32) -> Self {
        let snap = |dp: f32| (dp * density).round() / density;
        Self {
            columns: ((width / 80.) as usize).clamp(3, 8),
            density,
            inset: vec2(snap(6.), snap(8.)),
            // The mobile caption uses the em box, including fractional
            // leading. Round the entire column once. Summing five rounded
            // terms drifts by two physical pixels per row at 175%.
            cell_height: snap(2. * 10. + 28. + 6. + label_height),
            gap: 2. * snap(2.),
            native: false,
        }
    }

    fn height(&self, count: usize) -> f32 {
        let rows = count.div_ceil(self.columns);
        2. * self.inset.y
            + rows as f32 * self.cell_height
            + rows.saturating_sub(1) as f32 * self.gap
    }

    fn visible_cells(&self, grid: Rect, clip: Rect, count: usize) -> std::ops::Range<usize> {
        let top = grid.top() + self.inset.y;
        let row = |y: f32| ((y - top) / (self.cell_height + self.gap)) as usize;
        let first = row(clip.top()).saturating_mul(self.columns).min(count);
        let end = row(clip.bottom())
            .saturating_add(1)
            .saturating_mul(self.columns)
            .min(count);
        first..end
    }

    fn cell(&self, grid: Rect, index: usize) -> Rect {
        let left = grid.left() + self.inset.x;
        let width = (grid.width() - 2. * self.inset.x).max(0.) / self.columns as f32;
        let edge = |column: usize| {
            if !self.native {
                return left + (column as f32 * width * self.density).round() / self.density;
            }
            // Row.weight rounds each share, then distributes spare or
            // missing pixels to the first columns, including empty slots.
            let pixels = (width * self.columns as f32 * self.density).round();
            let unit = (pixels / self.columns as f32).round();
            let remainder = pixels - unit * self.columns as f32;
            let edge =
                unit * column as f32 + remainder.signum() * remainder.abs().min(column as f32);
            left + edge / self.density
        };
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
    if miuix::typography::uses_platform_metrics(ui) {
        icon.paint_weighted(ui.painter(), bounds, tint, weight);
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
    ("Light", SymbolWeights::LIGHT),
    ("Normal", SymbolWeights::NORMAL),
    ("Regular", SymbolWeights::REGULAR),
    ("Medium", SymbolWeights::MEDIUM),
    ("Demibold", SymbolWeights::DEMIBOLD),
];

struct IconPreview {
    icon: Symbol,
    weight: f32,
    open: bool,
}

fn keyboard_back(ui: &Ui) -> bool {
    ui.is_enabled()
        && ui.memory(|m| {
            m.top_modal_layer()
                .is_none_or(|layer| layer == ui.layer_id())
        })
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::BrowserBack))
}

impl IconPreview {
    // Copy the grid weight at open time. Editing or closing the dialog never
    // changes the grid, its filter, or its scroll position.
    fn show(&mut self, ctx: &egui::Context, copied: &mut Option<String>, blur: bool) -> bool {
        let name = self.icon.name();
        let id = egui::Id::new(("icon.preview", self.icon));
        let mut dialog = GlassDialog::new(name).id(id);
        if blur {
            dialog = dialog
                .backdrop_texture(crate::gpu::OVERLAY_GLASS)
                .before_scrim(crate::gpu::dialog_capture);
        }
        let response = dialog.show(ctx, &mut self.open, |ui| {
            if keyboard_back(ui) {
                ui.close();
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let p = Palette::of(ui);
            let tint = self.icon.default_color().unwrap_or(p.on_background);
            let muted = miuix::Colors::of(ui).on_surface_variant_actions;
            let footnote = miuix::typography::TextStyles::of(ui).footnote2;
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
            if copy.clicked()
                || (ui.is_enabled() && ui.input(|i| i.events.contains(&egui::Event::Copy)))
            {
                copy_icon(ctx, self.icon, copied);
            }
            copy.on_hover_text(format!("Copy {name}"));
            ui.add_space(6.0);
            let caption_height = footnote.line_height_for(ui);
            let (_, caption) = ui.allocate_space(vec2(width, caption_height));
            ui.add_space(8.0);
            ui.add(Slider::new(&mut self.weight, 150.0..=700.0));
            ui.add_space(12.0);
            let (_, strip) = ui.allocate_space(vec2(width, 40. + caption_height));
            let cell_width = width / PRESETS.len() as f32;
            for (i, (label, weight)) in PRESETS.into_iter().enumerate() {
                let cell = Rect::from_min_size(
                    strip.min + vec2(i as f32 * cell_width, 0.0),
                    vec2(cell_width, strip.height()),
                );
                let response = icon_action(ui, cell, id.with(i), &format!("{name} ({label})"));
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
                let text = Rect::from_min_max(
                    cell.left_top() + vec2(0., 36.),
                    cell.right_bottom() - vec2(0., 4.),
                );
                ui.place(
                    text,
                    miuix::Text::new(label)
                        .color(muted)
                        .style(footnote)
                        .text_align(Align::Center)
                        .max_lines(1),
                );
                response.on_hover_text(format!("{label} ({weight:.0})"));
            }
            ui.place(
                Rect::from_center_size(preview.center(), Vec2::splat(56.0)),
                self.icon
                    .widget()
                    .size(56.)
                    .weight(self.weight)
                    .tint(tint)
                    .content_description(name),
            );
            ui.place(
                caption,
                miuix::Text::new(format!(
                    "wght = {} ({})",
                    self.weight.round(),
                    self.icon.category()
                ))
                .color(muted)
                .style(footnote)
                .text_align(Align::Center)
                .max_lines(1),
            );
            ui.add_space(12.0);
            if ui
                .add(GlassDialogButton::new("Close").width(width))
                .clicked()
            {
                ui.close();
            }
        });
        response.finished
    }
}

#[derive(PartialEq, Eq)]
enum Hold {
    Idle,
    Triggered,
    Consumed,
}

// egui reports long touches as secondary clicks. Mouse holds need their
// own timer, and their primary release can still land in egui's click window.
fn mouse_hold(hit: &egui::Response) -> Hold {
    use egui::PointerButton::Primary;
    let pressed = hit.is_pointer_button_down_on();
    if !pressed && !hit.clicked_by(Primary) {
        return Hold::Idle;
    }
    let ctx = &hit.ctx;
    let key = hit.id.with("held");
    if ctx.input(|i| {
        !i.focused
            || i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::WindowFocused(false)
                        | egui::Event::Touch {
                            phase: egui::TouchPhase::Cancel,
                            ..
                        }
                )
            })
    }) {
        ctx.data_mut(|d| d.insert_temp(key, true));
        return Hold::Consumed;
    }
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.data_mut(|d| d.remove::<bool>(key));
    } else if ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) {
        return Hold::Consumed;
    }
    let Some(elapsed) = ctx.input(|i| {
        if !pressed
            || !i.focused
            || i.any_touches()
            || !i.pointer.primary_down()
            || !i.pointer.could_any_button_be_click()
        {
            return None;
        }
        Some(i.time - i.pointer.press_start_time()?)
    }) else {
        return Hold::Idle;
    };
    if !hit.contains_pointer() {
        return Hold::Idle;
    }
    const HOLD_SECONDS: f64 = 0.5;
    let remaining = HOLD_SECONDS - elapsed;
    if remaining > 0. {
        ctx.request_repaint_after_secs(remaining as f32);
        return Hold::Idle;
    }
    ctx.data_mut(|d| d.insert_temp(key, true));
    Hold::Triggered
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
    // Hover and press must not change either the swatch or its label.
    if response.has_focus() && !response.hovered() {
        ui.painter().rect_stroke(
            rect.expand(2.),
            14.,
            Stroke::new(1_f32, Palette::of(ui).primary),
            egui::StrokeKind::Outside,
        );
    }
    response
}

fn inset(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, content);
}

// The two reference pages use plain Text, including the sample strings.
// Give custom-painted text the same semantics as miuix::Text without
// intercepting a drag that should reach the page's scroll container.
fn catalog_label(ui: &Ui, id: egui::Id, rect: Rect, label: &str) {
    if !rect.is_positive() || !ui.is_rect_visible(rect) {
        return;
    }
    let sense = if ui.memory(|m| m.options.screen_reader) {
        Sense::focusable_noninteractive()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, response.enabled(), label));
}

fn catalog_title(ui: &mut Ui, title: &str) {
    let header = ui.add(SmallTitle::new(title));
    catalog_label(ui, ui.id().with(title), header.rect, title);
}

fn color(value: u32) -> C {
    let [a, r, g, b] = value.to_be_bytes();
    C::from_rgba_unmultiplied(r, g, b, a)
}

// The README phone capture has a centered stroke around a 100dp interior.
// On desktop ColorBlock measures a 100dp box, including its border.
#[derive(Clone, Copy)]
struct SwatchGrid {
    padding: f32,
    block: f32,
    density: f32,
}

impl SwatchGrid {
    fn measure(ui: &Ui) -> Self {
        let density = ui.pixels_per_point();
        let mut grid = Self::new(density);
        if miuix::typography::uses_platform_metrics(ui) {
            grid.block = (100. * density).round() / density;
        }
        grid
    }

    fn new(density: f32) -> Self {
        let px = |dp: f32| (dp * density).round() / density;
        Self {
            padding: px(16.),
            block: px(101.),
            density,
        }
    }

    fn height(self, count: usize) -> f32 {
        self.padding + self.row_offset(count.div_ceil(2))
    }

    fn row_offset(self, row: usize) -> f32 {
        row as f32 * (self.block + self.padding)
    }

    fn cell(self, card: Rect, index: usize) -> Rect {
        // Apply the fixed Row padding before distributing the remaining width.
        let pad = self.padding.min(card.width().max(0.) * 0.5);
        let total = (card.width() - 2. * pad).max(0.);
        // Row.weight distributes rounding remainder to the first item.
        let right = ((total * self.density * 0.5).round() / self.density).min(total);
        let first = total - right;
        let (x, w) = if index.is_multiple_of(2) {
            (0., first - pad)
        } else {
            (first, right)
        };
        let row = index / 2;
        let offset = self.row_offset(row);
        let origin = card.min + vec2(pad + x, self.padding + offset);
        Rect::from_min_size(origin, vec2(w.max(0.), self.block))
    }
}

fn swatch_text(
    ui: &Ui,
    style: miuix::typography::TextStyle,
    label: &str,
    fg: C,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = style.layout_job(ui, label, fg, width);
    job.halign = Align::Center;
    // egui checks for overflow before recording the current space as a
    // possible break. Skia excludes trailing whitespace from the fit test.
    // Try that break only if all visible words still fit the actual width.
    if miuix::typography::uses_platform_metrics(ui) && label.contains(' ') {
        let font = style.font_id(ui);
        let space = ui.fonts(|f| f.glyph_width(&font, ' '));
        let density = ui.pixels_per_point();
        job.wrap.max_width = width + (space * density).ceil() / density;
        let candidate = ui.painter().layout_job(job);
        if candidate.rows.iter().all(|r| r.size.x <= width + 0.001) {
            return candidate;
        }
        job = (*candidate.job).clone();
        job.wrap.max_width = width;
    }
    ui.painter().layout_job(job)
}

mod color_blocks;

fn colors(ui: &mut Ui, retained: miuix::Colors) {
    use miuix::Colors;
    use miuix::typography::{TextStyles, paint_galley};

    // ColorPage's list ends at sliderKeyPointForeground. The additional
    // sliderBackground role belongs to the scheme, not this gallery.
    const COUNT: usize = 52;
    let native = miuix::typography::uses_platform_metrics(ui);
    let density = ui.pixels_per_point();
    let inset = if native {
        12_f32.round_to_pixels(density)
    } else {
        12.
    };
    let grid = SwatchGrid::measure(ui);
    let height = grid.height(COUNT);
    let style = TextStyles::of(ui).main;
    let line_px = (style.line_height_for(ui) * density).round();
    for (section, title) in [
        "Current Theme Colors",
        "Light Theme Colors",
        "Dynamic Light Colors",
        "Dark Theme Colors",
        "Dynamic Dark Colors",
    ]
    .into_iter()
    .enumerate()
    {
        catalog_title(ui, title);
        let (_, mut card) = ui.allocate_space(vec2(ui.available_width(), height));
        ui.add_space(inset);
        if native {
            card = card.round_to_pixels(density);
        }
        let card = card.shrink2(vec2(inset, 0.));
        if !card.is_positive() || !ui.is_rect_visible(card) {
            continue;
        }
        // Defer the scheme lookup and ARGB conversion until the section
        // reaches the viewport, just as a lazy list would for its rows.
        let scheme = match section {
            0 => retained,
            1 => Colors::fixed(false),
            2 => Colors::platform_dynamic(false),
            3 => Colors::fixed(true),
            _ => Colors::platform_dynamic(true),
        };
        let fill = if section == 0 {
            Colors::of(ui).surface_container
        } else {
            scheme.surface_container
        };
        fill_squircle(ui.painter(), card, 16.0, fill);
        let roles = scheme.swatches();
        let mut contours = color_blocks::Contours::default();
        for index in color_blocks::visible(grid, card, ui.clip_rect(), COUNT) {
            let (label, value, partner) = roles[index];
            let rect = grid.cell(card, index);
            if !rect.is_positive() || !ui.is_rect_visible(rect) {
                continue;
            }
            catalog_label(ui, ui.id().with((title, index)), rect, label);
            let label_rect = rect.shrink(inset);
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
            contours.paint(ui.painter(), index, rect, bg, fg);
            if !label_rect.is_positive() || !ui.is_rect_visible(label_rect) {
                continue;
            }
            let text = swatch_text(ui, style, label, fg, label_rect.width().max(1.));
            let mut pos = rect.center() - text.rect.center().to_vec2();
            if native {
                let width = if text.rows.len() == 1 {
                    style
                        .single_line_width(ui, label)
                        .unwrap_or(label_rect.width())
                } else {
                    label_rect.width()
                };
                pos = color_blocks::text_origin(
                    label_rect,
                    density,
                    width,
                    line_px * text.rows.len() as f32,
                );
                // text_origin already centers the measured paragraph in physical pixels.
            }
            let pos = pos + style.galley_offset(ui, &text);
            paint_galley(&ui.painter_at(label_rect), pos, text, fg);
        }
    }
}

fn typography(ui: &mut Ui) {
    use miuix::typography::{FontWeight, TextStyle, TextStyles};

    let scale = TextStyles::default();
    let entries = scale.entries();
    let p = Palette::of(ui);
    let summary = miuix::Colors::of(ui).on_surface_variant_summary;
    let density = ui.pixels_per_point();
    let physical = |dp: f32| (dp * density).round() / density;
    let gap = physical(2.);
    let native = miuix::typography::uses_platform_metrics(ui);
    let spacing = |dp: f32| if native { physical(dp) } else { dp };
    let row_padding = spacing(10.);
    let line_box = |ui: &Ui, style: TextStyle, galley: &egui::Galley| {
        style.line_height_for(ui) * galley.rows.len() as f32
    };
    for (title, styles) in [
        ("Title Styles", &entries[..4]),
        ("Headline Styles", &entries[4..6]),
        ("Body Styles", &entries[6..12]),
        ("Footnote Styles", &entries[12..]),
        ("All Styles Overview", &entries[..]),
    ] {
        catalog_title(ui, title);
        inset(ui, |ui| {
            Card::new().show(ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin::symmetric(16, 0))
                    .show(ui, |ui| {
                        for (index, &(name, style)) in styles.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(gap);
                                ui.add(Divider);
                                // The mobile sample snaps each spacer even when
                                // the host leaves ordinary dp sizes fractional.
                                let stroke = Divider::THICKNESS;
                                ui.add_space(gap + physical(stroke) - spacing(stroke));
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
                            // The unweighted description is measured before the weighted name.
                            let info = layout(scale.footnote2, &detail, summary, width);
                            let info_width = if info.rows.len() == 1 {
                                scale
                                    .footnote2
                                    .single_line_width(ui, &detail)
                                    .unwrap_or(info.size().x)
                            } else {
                                info.size().x
                            };
                            let label = layout(
                                scale.footnote1,
                                name,
                                p.on_surface,
                                (width - info_width).max(1.),
                            );
                            let heading = line_box(ui, scale.footnote1, &label).max(line_box(
                                ui,
                                scale.footnote2,
                                &info,
                            ));
                            let before_samples = row_padding + heading + spacing(8.);
                            let samples = [
                                ("天地玄黄 宇宙洪荒", p.on_surface),
                                ("The Quick Brown Fox Jumps", p.on_surface),
                                ("0123456789 !@#$%&", summary),
                            ]
                            .map(|(text, fg)| (style.layout_galley(ui, text, fg, width), fg));
                            // Accumulate nominal line boxes, including wrapped
                            // lines, before snapping individual glyph baselines.
                            let height = before_samples
                                + (samples.len() - 1) as f32 * gap
                                + row_padding
                                + samples
                                    .iter()
                                    .map(|(g, _)| line_box(ui, style, g))
                                    .sum::<f32>();
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(width, height), Sense::hover());
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let painter = ui.painter().with_clip_rect(rect);
                            let id = ui.id().with((title, name));
                            let start = rect.min + vec2(0., row_padding);
                            let name_width = (width - info_width).max(0.);
                            let name_box = Rect::from_min_size(start, vec2(name_width, heading));
                            let detail_box = Rect::from_min_size(
                                name_box.right_top(),
                                vec2(width - name_width, heading),
                            );
                            catalog_label(ui, id.with("name"), name_box, name);
                            catalog_label(ui, id.with("description"), detail_box, &detail);
                            let heading_offset = |s: TextStyle, g: &egui::Galley| {
                                row_padding
                                    + spacing((heading - line_box(ui, s, g)) * 0.5)
                                    + s.galley_offset(ui, g).y
                            };
                            miuix::typography::paint_galley(
                                &painter,
                                rect.left_top() + vec2(0., heading_offset(scale.footnote1, &label)),
                                label,
                                p.on_surface,
                            );
                            miuix::typography::paint_galley(
                                &painter,
                                rect.right_top()
                                    + vec2(-info_width, heading_offset(scale.footnote2, &info)),
                                info,
                                summary,
                            );
                            let mut pos = rect.min + vec2(0., before_samples);
                            for (i, (sample, color)) in samples.into_iter().enumerate() {
                                let height = line_box(ui, style, &sample);
                                catalog_label(
                                    ui,
                                    id.with(i),
                                    Rect::from_min_size(pos, vec2(width, height)),
                                    sample.text(),
                                );
                                miuix::typography::paint_galley(
                                    &painter,
                                    pos + style.galley_offset(ui, &sample),
                                    sample,
                                    color,
                                );
                                pos.y += height + gap;
                            }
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
        assert_eq!(pages.icons, expected);
        let mut start = 0;
        for section in &pages.icon_sections {
            assert_eq!(section.range.start, start);
            assert!(!section.range.is_empty());
            assert!(
                pages.icons[section.range.clone()]
                    .iter()
                    .all(|&s| icon_initial(s).to_string() == section.label)
            );
            start = section.range.end;
        }
        assert_eq!(start, expected.len());
    }

    #[test]
    fn visible_cells_match_full_scan_including_partial_rows_and_empty_slots() {
        let count = 103;
        for (width, density) in [(256., 1.), (380., 1.75), (910., 1.25)] {
            let layout = IconGrid::new(width, density, 13.);
            let grid =
                Rect::from_min_size(egui::pos2(0., -215.), vec2(width, layout.height(count)));
            for row in [0, 1, 3, count / layout.columns] {
                let first = layout.cell(grid, row * layout.columns);
                let clip = Rect::from_min_size(first.center(), vec2(width, 101.));
                let shown = |&i: &usize| clip.intersects(layout.cell(grid, i));
                let range = layout.visible_cells(grid, clip, count);
                assert!(range.len() <= layout.columns * 3);
                assert_eq!(
                    range.filter(shown).collect::<Vec<_>>(),
                    (0..count).filter(shown).collect::<Vec<_>>()
                );
            }
        }
    }

    #[test]
    fn grid_uses_one_rounded_column_and_preserves_the_reference_row_pitch() {
        let line = miuix::typography::TextStyles::default()
            .footnote2
            .line_height_points();
        // At 175% in both README images the first seven labels are
        // 125 physical pixels apart. Check the far end of a long grid too.
        for (density, pitch) in [
            (1., 71.),
            (1.25, 90.),
            (1.5, 106.),
            (1.75, 125.),
            (2., 142.),
        ] {
            let layout = IconGrid::new(380., density, line);
            let grid = Rect::from_min_size(Pos2::ZERO, vec2(380., layout.height(100)));
            let first = layout.cell(grid, 0);
            for row in [1, 7, 24] {
                let cell = layout.cell(grid, row * layout.columns);
                assert_eq!(
                    ((cell.top() - first.top()) * density).round(),
                    row as f32 * pitch
                );
            }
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
    fn preview_copies_names_and_keeps_grid_weight() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut pages = Pages {
            weight: 412.0,
            ..Default::default()
        };
        let icon = Symbol::Abstract;
        let cell = Id::new(("icon.cell", icon));
        let dialog = Id::new(("icon.preview", icon));
        frame(&ctx, &mut pages, vec![]);
        let notice = click(&ctx, &mut pages, cell, PointerButton::Secondary);
        assert_eq!(notice.as_deref(), Some("Copied \"Abstract\""));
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
        assert_eq!(notice.as_deref(), Some("Copied \"Abstract\""));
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
        assert!(!pages.searching);
        assert!(pages.query.is_empty());
    }
}

#[cfg(test)]
mod layout_tests;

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
            pages.retain_pager_resources(home, first);
            assert_eq!(pages.retained_colors, None);
            pages.retain_pager_resources(neighbor, first);
            pages.retain_pager_resources(2., next);
            pages.retain_pager_resources(4. - neighbor, next);
            assert_eq!(pages.retained_colors, Some(first));
            pages.retain_pager_resources(other, next);
            assert_eq!(pages.retained_colors, None);
            pages.retain_pager_resources(2., next);
            assert_eq!(pages.retained_colors, Some(next));
        }
    }
}
