// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 example GlassPage.kt, GlassDemoDefaults,
// GlassDialogDemo and GlassBottomSheetDemo.

use crate::effects::Effects;
use crate::gpu::OVERLAY_GLASS;
use egui::{
    Align2, Color32 as C, FontId, Frame, Margin, Popup, PopupCloseBehavior, Rect, Response,
    ScrollArea, Sense, TextureId, Ui, UiBuilder, Vec2, emath::RectAlign, pos2, vec2,
};
use miuix::{
    ArrowPreference, BottomSheet, Card, Divider, GlassActionBar, GlassCard, GlassDialog,
    GlassDialogButton, GlassFloatingActionButton, GlassIconButton, GlassNavigationBar,
    GlassSearchOverlay, GlassSurface, GlassTabRow, GlassTextField, Palette, Preference,
    SheetMotion, SliderPreference, SmallTitle, SwitchPreference, Symbol, VerticalScrollBar,
};

const GLASS: TextureId = TextureId::User(u64::MAX - 1);
const PROGRESSIVE: TextureId = TextureId::User(u64::MAX - 3);
const FOREGROUND: TextureId = TextureId::User(u64::MAX - 4);
const TABS: [&[&str]; 4] = [
    &["Sound", "Haptics"],
    &["Home", "Widget", "Theme", "Paper"],
    &["Privacy", "Security"],
    &["All", "Apps", "Games", "Media", "Tools", "Updates"],
];
const TAB_HEIGHTS: [f32; 4] = [40., 35., 40., 40.];
const NAV: [Symbol; 4] = [
    Symbol::Desktop,
    Symbol::Add,
    Symbol::Image,
    Symbol::Settings,
];
const ACTIONS: [Symbol; 4] = [
    Symbol::Share,
    Symbol::MoveFile,
    Symbol::Delete,
    Symbol::More,
];

#[derive(Clone, Copy)]
struct Finish {
    alpha: f32,
    stroke: usize,
}

impl Finish {
    fn surface(self) -> GlassSurface {
        GlassSurface::new()
            .backdrop_texture(GLASS)
            .surface_alpha(self.alpha)
            .stroke(self.stroke != 0)
    }

    fn icon(self, symbol: Symbol, label: &str) -> GlassIconButton<'_> {
        GlassIconButton::new(symbol, label)
            .icon_size(28.)
            .backdrop_texture(GLASS)
            .surface_alpha(self.alpha)
            .stroke(self.stroke != 0)
    }
}

pub struct GlassPage {
    finish: Finish,
    material: usize,
    radius: f32,
    extension: f32,
    tabs: [usize; 4],
    placement: usize,
    count: usize,
    navigation: usize,
    actions: bool,
    alternate: bool,
    search_button: bool,
    progressive: bool,
    wallpaper: bool,
    sort: usize,
    reversed: bool,
    submenu: bool,
    log: usize,
    long: usize,
    grouped: [usize; 2],
    options: Vec<String>,
    search: bool,
    query: String,
    dialog: bool,
    nested: bool,
    dialog_text: String,
    sheet: bool,
    half: bool,
    sheet_tab: usize,
    sheet_text: String,
}

impl Default for GlassPage {
    fn default() -> Self {
        Self {
            finish: Finish {
                alpha: 1.,
                stroke: 2,
            },
            material: 0,
            radius: 27.,
            extension: miuix::geometry::DEFAULT_EXTENSION,
            tabs: [0; 4],
            placement: 1,
            count: 3,
            navigation: 0,
            actions: false,
            alternate: false,
            search_button: true,
            progressive: true,
            wallpaper: false,
            sort: 0,
            reversed: false,
            submenu: false,
            log: 2,
            long: 0,
            grouped: [2, 0],
            options: (1..=20).map(|i| format!("Option {i}")).collect(),
            search: false,
            query: String::new(),
            dialog: false,
            nested: false,
            dialog_text: String::new(),
            sheet: false,
            half: false,
            sheet_tab: 0,
            sheet_text: String::new(),
        }
    }
}

impl GlassPage {
    pub fn show(&mut self, ui: &mut Ui, effects: &mut Effects) -> bool {
        let search = GlassSearchOverlay::new(ui.id().with("search"))
            .scroll_material_threshold(0.)
            .backdrop_texture(OVERLAY_GLASS)
            .progressive_texture(PROGRESSIVE)
            .foreground_texture(FOREGROUND);
        let (opacity, scale, blur) = search.page_transition(ui.ctx());
        let mut page = ui.new_child(
            UiBuilder::new()
                .id_salt("glass-page")
                .max_rect(ui.max_rect()),
        );
        if self.search || scale < 1. {
            page.disable();
        }
        page.set_opacity(ui.opacity() * opacity);
        let back = self.content(&mut page, effects, scale, blur);
        if ui.is_enabled() {
            self.overlays(ui);
            // GlassPage.kt leaves the results slot empty. Applications with
            // searchable content can provide their own scrolling results.
            search.show(ui.ctx(), &mut self.search, &mut self.query, |_, _| {});
        }
        back
    }

    fn content(&mut self, ui: &mut Ui, effects: &mut Effects, scale: f32, blur: f32) -> bool {
        let screen = ui.max_rect();
        crate::gpu::glass_preview(ui.ctx(), self.material);
        if self.wallpaper {
            effects.background(ui, screen.expand(5.));
        }
        let pinned = self.placement == 0;
        let rows = self.count + 1;
        let pinned_height = if pinned {
            TAB_HEIGHTS[..rows].iter().sum::<f32>() + rows as f32 * 12. + 6.
        } else {
            0.
        };
        let top = 60. + pinned_height;
        let expanded = screen.width() < 600.;
        let scroll = VerticalScrollBar::new()
            .id_salt("glass-content")
            .track_padding(Margin {
                top: top as i8,
                bottom: 82,
                ..Default::default()
            })
            .show(ui, |ui| {
                ui.set_width(screen.width());
                ui.add_space(top + if expanded { 56. } else { 0. });
                if !pinned {
                    ui.add(SmallTitle::new("TabRow"));
                    Frame::NONE
                        .inner_margin(Margin::symmetric(12, 0))
                        .show(ui, |ui| self.tab_rows(ui, 4, false));
                    ui.add_space(12.);
                }
                self.preferences(ui);
                ui.add_space(94.);
            });
        let offset = scroll.state.offset.y;
        if pinned != (self.placement == 0) {
            let mut state = scroll.state;
            state.offset.y = 0.;
            state.store(ui.ctx(), scroll.id);
            ui.ctx().request_repaint();
        }
        let extra = if expanded { (56. - offset).max(0.) } else { 0. };
        let layer = ui.layer_id();
        let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
        let back = self.top_bar(ui, screen, top, extra, offset > 0.);
        if scale < 1. && ui.opacity() > 0. {
            let band = Rect::from_min_size(screen.min, vec2(screen.width(), top + extra));
            let transform =
                egui::emath::TSTransform::new(band.center().to_vec2() * (1. - scale), scale);
            ui.ctx().graphics_mut(|graphics| {
                let shapes = graphics.entry(layer);
                shapes.transform_range(start, shapes.next_idx(), transform);
            });
            if blur > 0. {
                let viewport = ui.ctx().screen_rect();
                let uv = Rect::from_min_max(
                    ((band.min - viewport.min) / viewport.size()).to_pos2(),
                    ((band.max - viewport.min) / viewport.size()).to_pos2(),
                );
                ui.painter()
                    .image(FOREGROUND, band, uv, C::WHITE.gamma_multiply(blur));
            }
        }
        self.bottom_bar(ui, screen);
        back
    }

    fn open_search(&mut self, ctx: &egui::Context) {
        Popup::close_all(ctx);
        self.submenu = false;
        self.search = true;
    }

    fn tab_rows(&mut self, ui: &mut Ui, count: usize, active: bool) {
        ui.spacing_mut().item_spacing.y = 0.;
        for (index, labels) in TABS.iter().enumerate().take(count) {
            if index != 0 {
                ui.add_space(12.);
            }
            let row = GlassTabRow::new(&mut self.tabs[index], labels)
                .backdrop_texture(GLASS)
                .neutral(index == 1)
                .surface_alpha(if active { self.finish.alpha } else { 0. })
                .stroke(self.finish.stroke != 0)
                .height(TAB_HEIGHTS[index]);
            ui.add(match index {
                2 => row.segmented(true),
                3 => row.scrollable(true),
                _ => row,
            });
        }
    }

    fn top_bar(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        height: f32,
        extra: f32,
        scrolled: bool,
    ) -> bool {
        let p = Palette::of(ui);
        let band = Rect::from_min_size(screen.min, vec2(screen.width(), height + extra));
        ui.interact(band, ui.id().with("top-band"), Sense::click());
        if scrolled {
            if self.progressive {
                let viewport = ui.ctx().screen_rect();
                let r = Rect::from_min_max(band.min, band.max + vec2(0., 16.));
                let uv = Rect::from_min_max(
                    ((r.min - viewport.min) / viewport.size()).to_pos2(),
                    ((r.max - viewport.min) / viewport.size()).to_pos2(),
                );
                ui.painter().image(PROGRESSIVE, r, uv, C::WHITE);
            }
            ui.painter().rect_filled(
                band,
                0.,
                p.page_surface
                    .gamma_multiply(if self.progressive { 0.52 } else { 0.95 }),
            );
        }
        let finish = self.finish;
        let mut button = |x: f32, icon, label| {
            let r = Rect::from_min_size(pos2(x, screen.top() + 8.), Vec2::splat(44.));
            let mut child = ui.new_child(UiBuilder::new().id_salt(label).max_rect(r));
            child.add(finish.icon(icon, label).shadow(scrolled))
        };
        let mut back = false;
        if self.alternate {
            if button(screen.left() + 12., Symbol::Close1, "Close action mode").clicked() {
                self.alternate = false;
            }
        } else {
            back = button(screen.left() + 12., Symbol::ChevronBackward, "Back").clicked();
            let search = button(screen.right() - 108., Symbol::Search, "Search");
            if search.clicked() {
                self.open_search(&search.ctx);
            }
            self.sort_menu(button(screen.right() - 56., Symbol::Settings, "Sort"));
        }
        if extra <= 15. {
            let r = Rect::from_min_max(
                screen.min + vec2(64., 0.),
                pos2(screen.right() - 116., screen.top() + 60.),
            );
            let center = if screen.width() < 500. {
                r.center()
            } else {
                pos2(screen.center().x, r.center().y)
            };
            ui.painter_at(r).text(
                center,
                Align2::CENTER_CENTER,
                "Glass Component",
                FontId::proportional(19.),
                p.on_background,
            );
        } else {
            let bounds = Rect::from_min_max(
                screen.min + vec2(0., 60.),
                pos2(screen.right(), screen.top() + 60. + extra),
            );
            ui.painter_at(bounds).text(
                bounds.left_bottom() + vec2(26., -28.),
                Align2::LEFT_CENTER,
                "Glass Component",
                FontId::proportional(31.6),
                p.on_background,
            );
        }
        if self.placement == 0 {
            let area = Rect::from_min_max(
                screen.min + vec2(12., 66. + extra),
                band.max - vec2(12., 0.),
            );
            let mut child = ui.new_child(UiBuilder::new().id_salt("top-tabs").max_rect(area));
            self.tab_rows(&mut child, self.count + 1, scrolled);
        }
        back
    }

    fn bottom_bar(&mut self, ui: &mut Ui, screen: Rect) {
        let search = self.search_button;
        let trailing = if search { 66. } else { 0. };
        let width = (screen.width() - 48.).clamp(1., GlassNavigationBar::max_width(4) + trailing);
        let rect = Rect::from_center_size(screen.center_bottom() - vec2(0., 48.), vec2(width, 54.));
        let nav_id = ui.id().with("bottom-navigation");
        miuix::glass_navigation_transition(
            ui,
            nav_id,
            rect,
            !self.actions,
            Some(GLASS),
            Some(crate::gpu::bar_filter),
            |ui| self.navigation_bar(ui, rect, search, trailing),
        );
        let actions = Rect::from_center_size(
            rect.center(),
            vec2(width.min(GlassNavigationBar::max_width(4)), 54.),
        );
        let mut bar = ui.new_child(UiBuilder::new().id_salt("bottom-actions").max_rect(actions));
        // GlassPage.kt leaves the action callbacks empty. Only the ActionBar
        // preference changes which bar is shown.
        GlassActionBar::new(&["Share", "Move", "Delete", "More"])
            .icons(&ACTIONS)
            .visible(self.actions)
            .enter_delay_millis(100)
            .horizontal_margin(0.)
            .default_window_insets_padding(false)
            .surface_alpha(self.finish.alpha)
            .stroke_width([0., 0.5, 0.8, 1.2][self.finish.stroke])
            .backdrop_texture(GLASS)
            .foreground_filter(crate::gpu::bar_filter)
            .show(&mut bar);
    }

    fn navigation_bar(&mut self, ui: &mut Ui, rect: Rect, search: bool, trailing: f32) {
        let p = Palette::of(ui);
        let mut bar = ui.new_child(UiBuilder::new().id_salt("bottom").max_rect(
            Rect::from_min_size(rect.min, vec2((rect.width() - trailing).max(1.), 54.)),
        ));
        let nav =
            GlassNavigationBar::new(&mut self.navigation, &["Home", "Add", "Image", "Settings"])
                .horizontal_margin(0.)
                .default_window_insets_padding(false)
                .corner_radius(self.radius)
                .corner_extension(self.extension)
                .surface_alpha(self.finish.alpha)
                .stroke_width([0., 0.5, 0.8, 1.2][self.finish.stroke])
                .backdrop_texture(GLASS)
                .icon_painter(|p, i, r, c, _| NAV[i].paint(p, r, c));
        if bar.add(nav).changed() {
            self.search_button = matches!(self.navigation, 0 | 2);
        }
        if search {
            let r = Rect::from_min_size(rect.right_top() - vec2(54., 0.), Vec2::splat(54.));
            self.finish.surface().corner_radius(27.).paint(ui, r);
            let mut child = ui.new_child(UiBuilder::new().id_salt("bottom-search").max_rect(r));
            if child
                .add(
                    GlassFloatingActionButton::new(Symbol::Search, "Search")
                        .size(54.)
                        .icon_size(28.)
                        .fill(C::TRANSPARENT)
                        .content_color(p.on_surface)
                        .stroke(false)
                        .shadow(false),
                )
                .clicked()
            {
                self.open_search(ui.ctx());
            }
        }
    }
}

const MATERIALS: [&str; 7] = [
    "Component default",
    "Pured Thin Glass Light",
    "Pured Thin Glass Dark",
    "Popup View Glass Light",
    "Popup View Glass Dark",
    "Action Bar Mask Light",
    "Action Bar Mask Dark",
];
const LOGS: [&str; 5] = ["Verbose", "Debug", "Info", "Warn", "Error"];
const ORDER: [&str; 3] = ["Updated", "Created", "Title"];
impl Finish {
    fn popup(self, anchor: &Response, align: RectAlign, content: impl FnOnce(&mut Ui)) {
        let id = Popup::default_response_id(anchor);
        if anchor.clicked() {
            Popup::toggle_id(&anchor.ctx, id);
        }
        if !Popup::is_id_open(&anchor.ctx, id) {
            return;
        }
        let available = anchor.ctx.screen_rect().size();
        let width = (available.x - 24.).clamp(60., 244.);
        Popup::from_response(anchor)
            .open_memory(None)
            .align(align)
            .frame(Frame::NONE)
            .width(width)
            .gap(2.)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(width);
                self.surface()
                    .backdrop_texture(OVERLAY_GLASS)
                    .padding(8)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        ScrollArea::vertical()
                            .max_height((available.y - 64.).clamp(36., 380.))
                            .auto_shrink([false, true])
                            .show(ui, content);
                    });
            });
    }

    fn dropdown(
        self,
        ui: &mut Ui,
        title: &str,
        summary: Option<&str>,
        selected: &mut usize,
        labels: &[&str],
    ) {
        let anchor = dropdown_anchor(ui, title, summary);
        self.popup(&anchor, RectAlign::BOTTOM_END, |ui| {
            if choices(ui, selected, labels) {
                ui.close();
            }
        });
    }
}

fn dropdown_anchor(ui: &mut Ui, title: &str, summary: Option<&str>) -> Response {
    let mut row = Preference::new(title).clickable();
    if let Some(text) = summary {
        row = row.summary(text);
    }
    row.show(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(12., 18.), Sense::hover());
        Symbol::CallOutMenu.paint_weighted(
            ui.painter(),
            Rect::from_center_size(r.center(), vec2(14., 32.)),
            Palette::of(ui).on_background_variant,
            250.,
        );
    })
    .response
}

fn choices(ui: &mut Ui, selected: &mut usize, labels: &[&str]) -> bool {
    let mut changed = false;
    for (i, label) in labels.iter().enumerate() {
        if menu_item(ui, label, *selected == i) {
            *selected = i;
            changed = true;
        }
    }
    changed
}

fn menu_item(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let p = Palette::of(ui);
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
    if hit.hovered() || hit.has_focus() || selected {
        ui.painter().rect_filled(
            r,
            14.,
            if selected {
                p.primary.gamma_multiply(0.11)
            } else {
                p.on_surface.gamma_multiply(0.06)
            },
        );
    }
    let ink = if selected { p.primary } else { p.on_surface };
    ui.painter_at(r).text(
        r.left_center() + vec2(12., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(16.),
        ink,
    );
    if selected {
        Symbol::Ok.paint(
            ui.painter(),
            Rect::from_center_size(r.right_center() - vec2(22., 0.), Vec2::splat(21.)),
            ink,
        );
    }
    hit.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            hit.enabled(),
            selected,
            label,
        )
    });
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn group(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    ui.add(SmallTitle::new(title));
    Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| {
            Card::new().show(ui, content);
        });
    ui.add_space(12.);
}

fn popup_action(
    ui: &mut Ui,
    symbol: Symbol,
    title: &str,
    subtitle: Option<&str>,
    back: bool,
) -> bool {
    let p = Palette::of(ui);
    let height = if subtitle.is_some() { 60. } else { 48. };
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let painter = ui.painter_at(r);
    if hit.hovered() || hit.has_focus() {
        painter.rect_filled(r, 14., p.on_surface.gamma_multiply(0.06));
    }
    symbol.paint(
        &painter,
        Rect::from_center_size(r.left_center() + vec2(25., 0.), Vec2::splat(25.)),
        p.on_surface,
    );
    let origin = r.left_center() + vec2(48., 0.);
    let mut title_y = 0.;
    if let Some(text) = subtitle {
        title_y = -9.;
        painter.text(
            origin + vec2(0., 11.),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(13.),
            p.on_background_variant,
        );
        let arrow = if back {
            Symbol::ChevronBackward
        } else {
            Symbol::ChevronForward
        };
        arrow.paint(
            &painter,
            Rect::from_center_size(r.right_center() - vec2(20., 0.), Vec2::splat(18.)),
            p.on_background_variant,
        );
    }
    painter.text(
        origin + vec2(0., title_y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(16.),
        p.on_surface,
    );
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, hit.enabled(), title));
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl GlassPage {
    fn sort_menu(&mut self, settings: Response) {
        if settings.clicked() {
            self.submenu = false;
        }
        if self.submenu
            && Popup::is_id_open(&settings.ctx, Popup::default_response_id(&settings))
            && settings
                .ctx
                .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.submenu = false;
        }
        self.finish.popup(&settings, RectAlign::BOTTOM_END, |ui| {
            if self.submenu {
                if popup_action(ui, Symbol::Edit, "Sort By", Some(ORDER[self.sort]), true) {
                    self.submenu = false;
                }
                ui.add(Divider);
                if choices(ui, &mut self.sort, &ORDER) {
                    self.submenu = false;
                }
                ui.add(Divider);
                if menu_item(ui, "Reverted", self.reversed) {
                    self.reversed = !self.reversed;
                }
            } else {
                if popup_action(ui, Symbol::Image, "View", Some("List View"), false) {
                    ui.close();
                }
                if popup_action(ui, Symbol::Edit, "Sort By", Some(ORDER[self.sort]), false) {
                    self.submenu = true;
                }
                if popup_action(ui, Symbol::Settings, "Settings", None, false) {
                    ui.close();
                }
            }
        });
    }

    fn preferences(&mut self, ui: &mut Ui) {
        let finish = self.finish;
        group(ui, "Popup", |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 68.), Sense::hover());
            let labels = ["Start", "Center", "End"];
            for (i, align) in [
                RectAlign::BOTTOM_START,
                RectAlign::BOTTOM,
                RectAlign::BOTTOM_END,
            ]
            .into_iter()
            .enumerate()
            {
                let center = pos2(
                    egui::lerp((rect.left() + 38.)..=(rect.right() - 38.), i as f32 * 0.5),
                    rect.center().y,
                );
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .id_salt(labels[i])
                        .max_rect(Rect::from_center_size(center, Vec2::splat(44.))),
                );
                let anchor = child.add(
                    GlassIconButton::new(Symbol::More, labels[i])
                        .icon_size(28.)
                        .fill(C::TRANSPARENT)
                        .stroke(false)
                        .shadow(false),
                );
                finish.popup(&anchor, align, |ui| {
                    if choices(ui, &mut self.sort, &ORDER) {
                        ui.close();
                    }
                });
            }
        });
        group(ui, "Dropdown", |ui| {
            finish.dropdown(
                ui,
                "Bluetooth Stack Log",
                Some("Select a Bluetooth logging level"),
                &mut self.log,
                &LOGS,
            );
            let options: Vec<_> = self.options.iter().map(String::as_str).collect();
            finish.dropdown(
                ui,
                "Scrollable Dropdown",
                Some("Scroll through a long list of options"),
                &mut self.long,
                &options,
            );
            let anchor = dropdown_anchor(
                ui,
                "Grouped Dropdown",
                Some("Multiple option groups with dividers"),
            );
            finish.popup(&anchor, RectAlign::BOTTOM_END, |ui| {
                choices(ui, &mut self.grouped[0], &LOGS);
                ui.add(Divider);
                choices(ui, &mut self.grouped[1], &["Plain", "Threadtime"]);
            });
        });
        group(ui, "Layout", |ui| {
            ui.add(SwitchPreference::new(
                "TopAppBar Progressive Blur",
                &mut self.progressive,
            ));
            ui.add(SwitchPreference::new(
                "Toggle TopAppBar Button",
                &mut self.alternate,
            ));
            ui.add(SwitchPreference::new(
                "NavigationBar Search Button",
                &mut self.search_button,
            ));
            ui.add(SwitchPreference::new("ActionBar", &mut self.actions));
            finish.dropdown(
                ui,
                "TabRow Placement",
                None,
                &mut self.placement,
                &["TopAppBar", "List"],
            );
            if self.placement == 0 {
                finish.dropdown(
                    ui,
                    "TopAppBar TabRow Count",
                    None,
                    &mut self.count,
                    &["1", "2", "3", "4"],
                );
            }
        });
        group(ui, "Material", |ui| {
            finish.dropdown(ui, "Material", None, &mut self.material, &MATERIALS);
            finish.dropdown(
                ui,
                "Bloom Stroke",
                None,
                &mut self.finish.stroke,
                &["None", "Small", "Middle", "Big"],
            );
            ui.add(SwitchPreference::new("Wallpaper", &mut self.wallpaper));
            for (label, summary, open) in [
                (
                    "GlassDialog",
                    "Dialog with a glass backdrop",
                    &mut self.dialog,
                ),
                (
                    "GlassBottomSheet",
                    "Sheet with a glass backdrop",
                    &mut self.sheet,
                ),
                (
                    "Half GlassBottomSheet",
                    "Half-height sheet with a glass backdrop",
                    &mut self.half,
                ),
            ] {
                if ui
                    .add(ArrowPreference::new(label).summary(summary))
                    .clicked()
                {
                    *open = true;
                }
            }
            ui.add(Divider);
            for (label, value, range) in [
                ("Navigation Bar Corner Radius", &mut self.radius, 0.0..=64.0),
                (
                    "Navigation Bar Corner Extension",
                    &mut self.extension,
                    1.0..=2.0,
                ),
                ("Alpha", &mut self.finish.alpha, 0.0..=1.0),
            ] {
                let text = if *range.end() > 2. {
                    format!("{value:.0}")
                } else {
                    format!("{value:.2}")
                };
                ui.add(SliderPreference::new(label, value, range).value_text(&text));
            }
        });
    }
}

impl GlassPage {
    fn overlays(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx();
        GlassDialog::new("Glass Dialog")
            .id(ui.id().with("glass-dialog"))
            .summary("Blurred background with the dialog's own three-layer material.")
            .backdrop_texture(OVERLAY_GLASS)
            .before_scrim(crate::gpu::dialog_capture)
            .stroke(self.finish.stroke != 0)
            .allow_dismiss(!self.nested)
            .show(ctx, &mut self.dialog, |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(12.);
                ui.add(GlassTextField::new(&mut self.dialog_text).hint("Input something..."));
                if ui
                    .add(GlassDialogButton::new("Show Another Dialog").width(ui.available_width()))
                    .clicked()
                {
                    self.nested = true;
                }
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 12.).max(2.) * 0.5;
                    let cancel = ui.add(GlassDialogButton::new("Cancel").width(width));
                    let confirm = ui.add(GlassDialogButton::new("Confirm").primary().width(width));
                    if cancel.clicked() || confirm.clicked() {
                        ui.close();
                    }
                });
            });
        GlassDialog::new("Another Glass Dialog")
            .id(ui.id().with("glass-dialog-child"))
            .summary("Stacked over the first dialog.")
            .backdrop_texture(OVERLAY_GLASS)
            .before_scrim(crate::gpu::dialog_capture)
            .stroke(self.finish.stroke != 0)
            .show(ctx, &mut self.nested, |ui| {
                if ui
                    .add(
                        GlassDialogButton::new("Close")
                            .primary()
                            .width(ui.available_width()),
                    )
                    .clicked()
                {
                    ui.close();
                }
            });
        for (half, open) in [(false, &mut self.sheet), (true, &mut self.half)] {
            let finish = self.finish;
            BottomSheet::new(ui.id().with(("glass-sheet", half)))
                .motion(SheetMotion::Glass)
                .inside_margin(vec2(12., 16.))
                .background_color(C::TRANSPARENT)
                .title(if half {
                    "Half BottomSheet"
                } else {
                    "Glass BottomSheet"
                })
                .start_action(|ui| {
                    // The action row lies 30 points below the handle strip and
                    // shares the body's 12-point inset. Extend the surface below
                    // the window to keep its lower corners offscreen when dragged.
                    let row = ui.max_rect();
                    let bottom = ui.ctx().screen_rect().bottom().max(row.bottom());
                    let panel = Rect::from_min_max(
                        row.min - vec2(12., 30.),
                        pos2(row.right() + 12., bottom + 64.),
                    );
                    finish
                        .surface()
                        .backdrop_texture(OVERLAY_GLASS)
                        .surface_alpha(0.78)
                        .corner_radius(32.)
                        .paint(ui, panel);
                    if finish.icon(Symbol::Close1, "Close").show(ui).clicked() {
                        ui.close();
                    }
                })
                .end_action(|ui| {
                    if finish.icon(Symbol::Ok, "Confirm").show(ui).clicked() {
                        ui.close();
                    }
                })
                .show(ctx, open, |ui| {
                    ui.spacing_mut().item_spacing.y = 12.;
                    if half {
                        half_sheet(ui, &mut self.sheet_text);
                    } else {
                        full_sheet(ui, &mut self.sheet_tab);
                    }
                });
        }
    }
}

fn half_sheet(ui: &mut Ui, text: &mut String) {
    ui.add(GlassTextField::new(text).hint("Text field"));
    GlassCard::new().show(ui, |ui| {
        for i in 1..=5 {
            Preference::new(&format!("Setting {i}")).show(ui, |_| {});
        }
    });
    let more = GlassCard::new().clickable(true).show(ui, |ui| {
        Preference::new("More settings").show(ui, |_| {});
    });
    if more.response.clicked() {
        ui.close();
    }
}

fn full_sheet(ui: &mut Ui, tab: &mut usize) {
    ui.add(
        GlassTabRow::new(tab, &["Featured", "Shortcuts"])
            .segmented(true)
            .backdrop_texture(GLASS),
    );
    let featured = *tab == 0;
    if featured {
        GlassCard::new().show(ui, |ui| {
            Preference::new("Drag or scroll")
                .summary("Drag the handle or scroll the content to try the sheet material.")
                .show(ui, |_| {});
        });
    }
    let label = if featured { "Sheet item" } else { "Shortcut" };
    let summary = if featured {
        "Content stays sharp above the blurred page."
    } else {
        "Tap the tabs to switch pages."
    };
    for group in 0..4 {
        GlassCard::new().show(ui, |ui| {
            for i in 1..=4 {
                Preference::new(&format!("{label} {}", group * 4 + i))
                    .summary(summary)
                    .show(ui, |_| {});
            }
        });
    }
    if featured
        && ui
            .add(
                GlassDialogButton::new("Done")
                    .primary()
                    .width(ui.available_width()),
            )
            .clicked()
    {
        ui.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, epaint::Primitive};

    fn frame(ctx: &Context, page: &mut GlassPage, events: Vec<Event>) -> Vec<TextureId> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    page.show(ui, &mut Effects::default());
                });
        });
        ctx.tessellate(output.shapes, output.pixels_per_point)
            .iter()
            .filter_map(|item| {
                if let Primitive::Mesh(m) = &item.primitive {
                    Some(m.texture_id)
                } else {
                    None
                }
            })
            .collect()
    }

    fn click(ctx: &Context, page: &mut GlassPage, pos: Pos2) {
        for pressed in [true, false] {
            frame(
                ctx,
                page,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    }

    #[test]
    fn bottom_selection_updates_the_trailing_search_button() {
        let ctx = Context::default();
        let mut page = GlassPage::default();
        assert!(frame(&ctx, &mut page, vec![]).contains(&GLASS));
        click(&ctx, &mut page, pos2(140., 792.));
        assert_eq!(page.navigation, 1);
        assert!(!page.search_button);
        frame(&ctx, &mut page, vec![]);
        click(&ctx, &mut page, pos2(250., 792.));
        assert_eq!(page.navigation, 2);
        assert!(page.search_button);
        frame(&ctx, &mut page, vec![]);
        click(&ctx, &mut page, pos2(369., 792.));
        assert!(page.search);
    }

    #[test]
    fn action_click_keeps_the_contextual_bar_until_the_preference_changes() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut page = GlassPage {
            actions: true,
            ..Default::default()
        };
        frame(&ctx, &mut page, vec![]);
        click(&ctx, &mut page, pos2(160., 792.));
        assert!(page.actions);
        assert_eq!(page.navigation, 0);
        page.actions = false;
        frame(&ctx, &mut page, vec![]);
        click(&ctx, &mut page, pos2(140., 792.));
        assert_eq!(page.navigation, 1);
    }

    #[test]
    fn search_entries_share_the_query_editor_and_cancel_does_not_open_sort() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut page = GlassPage::default();
        for entry in [pos2(334., 30.), pos2(369., 792.)] {
            for _ in 0..2 {
                frame(&ctx, &mut page, vec![]);
            }
            click(&ctx, &mut page, entry);
            assert!(page.search);
            frame(&ctx, &mut page, vec![]);
            frame(&ctx, &mut page, vec![Event::Text("搜索".into())]);
            assert_eq!(page.query, "搜索");
            click(&ctx, &mut page, pos2(386., 26.));
            assert!(!page.search && page.query.is_empty());
            assert!(!Popup::is_any_open(&ctx));
        }
    }

    #[test]
    fn pinned_rows_keep_their_independent_selection() {
        let ctx = Context::default();
        let mut page = GlassPage {
            placement: 0,
            ..Default::default()
        };
        frame(&ctx, &mut page, vec![]);
        click(&ctx, &mut page, pos2(310., 142.));
        click(&ctx, &mut page, pos2(360., 191.));
        click(&ctx, &mut page, pos2(310., 241.));
        assert_eq!(page.tabs, [1, 3, 1, 0]);
        page.placement = 1;
        frame(&ctx, &mut page, vec![]);
        assert_eq!(page.tabs, [1, 3, 1, 0]);
    }

    #[test]
    fn nested_dialog_and_sheets_capture_the_layers_below() {
        for mode in 0..3 {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut page = GlassPage {
                dialog: mode == 0,
                nested: mode == 0,
                sheet: mode == 1,
                half: mode == 2,
                ..Default::default()
            };
            for _ in 0..3 {
                frame(&ctx, &mut page, vec![]);
            }
            let textures = frame(&ctx, &mut page, vec![]);
            let captures = textures.iter().filter(|&&id| id == OVERLAY_GLASS).count();
            assert!(
                captures >= if mode == 0 { 2 } else { 1 },
                "missing material in overlay {mode}"
            );
        }
    }
}
