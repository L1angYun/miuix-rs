// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 example GlassPage.kt, GlassDemoDefaults,
// GlassDialogDemo and GlassBottomSheetDemo.

pub(crate) mod action_frames;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod search_tests;

use crate::effects::Effects;
use crate::gpu::OVERLAY_GLASS;
use crate::routes::header::{TitleMotion, bar_dimensions, glass_material, glass_scroll};
use egui::{
    Color32 as C, Frame, Margin, Popup, Rect, Response, ScrollArea, Sense, TextureId, Ui,
    UiBuilder, Vec2,
    emath::{GuiRounding, RectAlign},
    pos2, vec2,
};
use miuix::{
    ArrowPreference, Card, Divider, DropdownEntry, DropdownItem, EdgeStroke, GlassActionBar,
    GlassIconButton, GlassIconDropdownMenu, GlassNavigationBar, GlassNavigationLayout,
    GlassSearchOverlay, GlassShadow, GlassSurface, GlassTabRow, GlassTopAppBar, Palette,
    SliderPreference, SmallTitle, SwitchPreference, Symbol, typography::platform_dp,
};

const TITLE: &str = "Glass Component";
const GLASS: TextureId = TextureId::User(u64::MAX - 1);
const PROGRESSIVE: TextureId = TextureId::User(u64::MAX - 3);
const TABS: [&[&str]; 4] = [
    &["Sound", "Haptics"],
    &["Home", "Widget", "Theme", "Paper"],
    &["Privacy", "Security"],
    &["All", "Apps", "Games", "Media", "Tools", "Updates"],
];
const TAB_HEIGHTS: [f32; 4] = [40., 35., 40., 40.];
const BAR_HEIGHT: f32 = 54.;
const BAR_MARGIN: f32 = 24.;
const NAV: [Symbol; 4] = [Symbol::Home, Symbol::Add, Symbol::Image, Symbol::Settings];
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
    fn edge_stroke(self, dark: bool) -> Option<EdgeStroke> {
        match self.stroke {
            1 => Some(EdgeStroke::small(dark)),
            2 => Some(EdgeStroke::middle(dark)),
            3 => Some(EdgeStroke::big(dark)),
            _ => None,
        }
    }

    fn surface(self, dark: bool) -> GlassSurface {
        GlassSurface::new()
            .backdrop_texture(OVERLAY_GLASS)
            .surface_alpha(self.alpha)
            .edge_stroke(self.edge_stroke(dark))
    }
}

pub struct GlassPage {
    pub(crate) squircle: bool,
    pub(crate) blur: bool,
    pub(crate) title_obstruction: Option<f32>,
    pub(crate) bar_top: f32,
    pub(crate) search_insets: [f32; 2],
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
    log: usize,
    long: usize,
    grouped: [usize; 2],
    options: Vec<String>,
    search: bool,
    search_layer: Option<(u64, egui::LayerId)>,
    query: String,
    dialog: bool,
    nested: bool,
    dialog_text: String,
    dialog_password: crate::examples::Password,
    sheet: bool,
    half: bool,
    sheets: crate::routes::sheets::GlassSheets,
}

impl Default for GlassPage {
    fn default() -> Self {
        Self {
            squircle: true,
            blur: true,
            title_obstruction: None,
            bar_top: GlassTopAppBar::MIN_TOP_INSET,
            search_insets: [0.; 2],
            finish: Finish {
                alpha: 1.,
                stroke: 2,
            },
            material: 0,
            radius: BAR_HEIGHT / 2.,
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
            log: 2,
            long: 0,
            grouped: [2, 0],
            options: (1..=20).map(|i| format!("Option {i}")).collect(),
            search: false,
            search_layer: None,
            query: String::new(),
            dialog: false,
            nested: false,
            dialog_text: String::new(),
            dialog_password: Default::default(),
            sheet: false,
            half: false,
            sheets: Default::default(),
        }
    }
}

// GlassPage pads each side before widthIn and BottomCenter. An odd
// spare pixel is resolved here, outside GlassNavigationLayout.
fn bottom_bar_span(screen: Rect, density: f32, min_width: f32, max_width: f32) -> (f32, f32) {
    let screen_px = (screen.width() * density).round();
    let available_px = screen_px - 2. * (BAR_MARGIN * density).round();
    let width_px = available_px.clamp((min_width * density).round(), (max_width * density).round());
    let left = screen.left() + ((screen_px - width_px) * 0.5).round() / density;
    (left, width_px / density)
}

// NavigationBarInsets applies the desktop gap independently of the glass
// body's minimum height. Rounding their sum can move both controls a pixel.
fn bottom_bar_rect(screen: Rect, density: f32) -> Rect {
    let height = BAR_HEIGHT.round_to_pixels(density);
    let gap = 21_f32.round_to_pixels(density);
    let (left, width) = bottom_bar_span(
        screen,
        density,
        1.,
        GlassNavigationBar::max_width(NAV.len()) + BAR_HEIGHT + 12.,
    );
    let top = screen.bottom().round_to_pixels(density) - gap - height;
    Rect::from_min_size(pos2(left, top), vec2(width, height))
}

#[derive(Clone, Copy)]
struct HeaderLayout {
    wide: bool,
    fixed: f32,
    travel: f32,
}

impl HeaderLayout {
    fn measure(ui: &Ui, top: f32, pinned_rows: usize) -> Self {
        // The sidebar can narrow this destination without changing the window class.
        let wide = crate::demo::Demo::is_wide_screen(ui.ctx());
        let (mut fixed, travel) = bar_dimensions(ui, TITLE, "", top, true, wide);
        if pinned_rows > 0 {
            fixed += 6.;
            for &height in &TAB_HEIGHTS[..pinned_rows] {
                fixed += platform_dp(ui, height) + 12.;
            }
        }
        Self {
            wide,
            fixed,
            travel,
        }
    }

    fn height(self, offset: f32) -> f32 {
        self.fixed + (self.travel - offset).max(0.)
    }
}

impl GlassPage {
    pub fn show(&mut self, ui: &mut Ui, effects: &mut Effects) -> bool {
        let screen = ui.ctx().screen_rect();
        let bounds = ui.max_rect();
        let [safe_top, search_top] = self.search_insets;
        let search = GlassSearchOverlay::new(ui.id().with("search"))
            .top_inset(safe_top)
            .search_top_padding(search_top)
            .horizontal_insets(
                bounds.left() - screen.left(),
                screen.right() - bounds.right(),
            )
            .scroll_material_threshold(0.)
            .blur_enabled(self.blur)
            .backdrop_texture(crate::gpu::SEARCH_GLASS)
            .backdrop_capture(crate::gpu::search_capture)
            .progressive_texture(PROGRESSIVE)
            .progressive_capture(crate::pages::search_header_capture)
            .foreground_filter(crate::gpu::popup_filter);
        let (opacity, scale, blur) = search.page_transition(ui.ctx());
        let covered = self.search || scale < 1.;
        let mut page = ui.new_child(
            UiBuilder::new()
                .id_salt("glass-page")
                .ui_stack_info(miuix::nav::page_stack_info(ui, !covered))
                .max_rect(bounds),
        );
        if covered {
            page.disable();
            page.set_opacity(ui.opacity());
        }
        // The search surface and modal stack draw independently. Keep their
        // material, but skip the page (including blur callbacks) at zero alpha.
        // The scroll area restores its offset from the same ID on fade-in.
        crate::gpu::glass_preview(ui.ctx(), self.material);
        let was_searching = self.search;
        let back =
            opacity > 0. && page.opacity() > 0. && self.content(&mut page, effects, scale, blur);
        // Only the full-window demo has a solid route and empty results.
        // Keep the three regular fills for clipped or interrupted compositions.
        let fading = scale < 1. && crate::gpu::begin_search_fade(ui, bounds, opacity);
        if opacity > 0. && opacity < 1. {
            // Scaffold fades as a single layer over the route's solid surface.
            // Fade the composed page once, including overlapping ink and glass.
            ui.painter().rect_filled(
                bounds,
                0.,
                Palette::of(ui).page_surface.gamma_multiply(1. - opacity),
            );
        }
        if ui.is_enabled() {
            self.overlays(ui);
            // The empty results layer sits below the sidebar through exit.
            self.search_layer = search
                .defer_entry(!was_searching && self.search)
                .show(ui.ctx(), &mut self.search, &mut self.query, |ui, _| {
                    if fading {
                        crate::gpu::end_search_fade(ui);
                    }
                    ui.layer_id()
                })
                .map(|out| (ui.ctx().cumulative_pass_nr(), out.inner));
        }
        back
    }

    pub(crate) fn search_layer(&self, ctx: &egui::Context) -> Option<egui::LayerId> {
        let (pass, layer) = self.search_layer?;
        (pass == ctx.cumulative_pass_nr()).then_some(layer)
    }

    fn content(&mut self, ui: &mut Ui, effects: &mut Effects, scale: f32, blur: f32) -> bool {
        let screen = ui.max_rect();
        if self.wallpaper {
            effects.background(ui, screen.expand(5.));
        }
        let pinned = self.placement == 0;
        let layout =
            HeaderLayout::measure(ui, self.bar_top, if pinned { self.count + 1 } else { 0 });
        let key = ui.make_persistent_id("glass-title-motion");
        let mut motion = ui
            .data(|d| d.get_temp::<TitleMotion>(key))
            .unwrap_or_default();
        let offset = motion.offset(ui, layout.travel, true);
        let mut scroll = ScrollArea::vertical()
            .id_salt("glass-content")
            .vertical_scroll_offset(offset)
            .min_scrolled_height(0.)
            .min_scrolled_width(0.)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.set_width(screen.width());
                ui.set_min_height(screen.height() + layout.travel);
                ui.add_space(layout.height(0.));
                if !pinned {
                    ui.add(SmallTitle::new("TabRow"));
                    Frame::NONE
                        .inner_margin(Margin::symmetric(12, 0))
                        .show(ui, |ui| self.tab_rows(ui, 4, false));
                    ui.add_space(12.);
                }
                self.preferences(ui);
                ui.add_space(94.);
                TitleMotion::wheel_pending(ui)
            });
        // TitleMotion attaches the single scrollbar with floating-point
        // insets, including all pinned tabs and the visible title.
        let offset = if pinned == (self.placement == 0) {
            motion.finish(
                ui,
                key,
                &mut scroll,
                offset,
                [layout.height(offset), 82.],
                &[],
            )
        } else {
            // A placement change resets the list, the collapse and any pending fling.
            ui.data_mut(|d| {
                d.remove::<TitleMotion>(key);
                d.remove::<egui::scroll_area::State>(scroll.id);
            });
            ui.ctx()
                .request_discard("Reset scroll after relocating glass tabs");
            ui.ctx().request_repaint();
            0.
        };
        let layer = ui.layer_id();
        let start = (scale < 1. || blur > 0.).then(|| ui.painter().add(egui::Shape::Noop));
        let (back, band) = self.top_bar(ui, screen, layout, offset);
        if let Some(start) = start {
            let transform =
                egui::emath::TSTransform::new(band.center().to_vec2() * (1. - scale), scale);
            ui.ctx().graphics_mut(|graphics| {
                let shapes = graphics.entry(layer);
                shapes.transform_range(start, shapes.next_idx(), transform);
            });
            // glassSearchBarTransition blurs the recorded header by up to
            // 50 physical pixels. GlassPage fades the entire Scaffold later.
            crate::gpu::popup_filter(ui.painter(), start, band, 1., 50. * blur);
        }
        self.bottom_bar(ui, screen);
        back
    }

    fn open_search(&mut self, ctx: &egui::Context) {
        Popup::close_all(ctx);
        self.search = true;
    }

    fn tab_rows(&mut self, ui: &mut Ui, count: usize, active: bool) {
        ui.spacing_mut().item_spacing.y = 0.;
        let stroke = self.finish.edge_stroke(Palette::of(ui).dark);
        for (index, labels) in TABS.iter().enumerate().take(count) {
            if index != 0 {
                ui.add_space(12.);
            }
            let row = GlassTabRow::new(&mut self.tabs[index], labels)
                .backdrop_texture(GLASS)
                .neutral(index == 1)
                .surface_alpha(f32::from(active))
                .alpha(self.finish.alpha)
                .edge_stroke(stroke)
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
        layout: HeaderLayout,
        offset: f32,
    ) -> (bool, Rect) {
        // GlassPage.kt uses LazyListState.canScrollBackward. Collapsing
        // the large title alone does not float the controls or the tabs.
        let scrolled = offset > layout.travel;
        let mut header = ui.new_child(UiBuilder::new().id_salt("glass-header").max_rect(screen));
        header.interact(
            Rect::from_min_size(screen.min, vec2(screen.width(), layout.height(offset))),
            header.id().with("cover"),
            Sense::click_and_drag() - Sense::focusable_noninteractive(),
        );
        let mut back = false;
        let mut close = false;
        let mut search = false;
        let mut settings = None;
        let mut bar = GlassTopAppBar::new(TITLE)
            .top_inset(self.bar_top)
            .expandable(!layout.wide);
        if let Some(x) = self.title_obstruction {
            bar = bar.center_obstruction_start(x);
        }
        let bar = glass_scroll(bar, offset, layout.travel, scrolled);
        // The demo's switch controls the band independently of the floating buttons.
        let bar = glass_material(bar, true)
            .progressive_blur(self.progressive)
            .surface_alpha(self.finish.alpha)
            .edge_stroke(self.finish.edge_stroke(Palette::of(ui).dark))
            .show_alternate_buttons(self.alternate)
            .alternate_navigation_icon(|nav| {
                close = nav
                    .icon_button(Symbol::Close, "Close action mode")
                    .clicked();
            })
            .alternate_actions(|_| {})
            .show_with_bottom(
                &mut header,
                |nav| back = nav.icon_button(Symbol::ChevronBackward, "Back").clicked(),
                |actions| {
                    settings = Some(actions.icon_button(Symbol::Settings, "Sort"));
                    search = actions.icon_button(Symbol::Search, "Search").clicked();
                },
                |ui| {
                    if self.placement == 0 {
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 12,
                                right: 12,
                                top: 6,
                                bottom: 12,
                            })
                            .show(ui, |ui| self.tab_rows(ui, self.count + 1, scrolled));
                    }
                },
            );
        if close {
            self.alternate = false;
        }
        if search {
            self.open_search(ui.ctx());
        }
        if let Some(trigger) = settings {
            self.sort_menu(&trigger);
        }
        (back, bar.rect)
    }

    fn bottom_bar(&mut self, ui: &mut Ui, screen: Rect) {
        let density = ui.pixels_per_point();
        let rect = bottom_bar_rect(screen, density);
        let nav_id = ui.id().with("bottom-navigation");
        miuix::glass_navigation_transition(
            ui,
            nav_id,
            rect,
            !self.actions,
            Some(GLASS),
            Some(crate::gpu::bar_filter),
            |ui| self.navigation_bar(ui, rect),
        );
        let (left, width) = bottom_bar_span(
            screen,
            density,
            0.,
            GlassNavigationBar::max_width(ACTIONS.len()),
        );
        let actions = Rect::from_min_size(pos2(left, rect.top()), vec2(width, rect.height()));
        // heightIn is a minimum. Let wrapped captions grow upward without
        // a second measurement or changing the navigation inset.
        let mut bar = ui.new_child(
            UiBuilder::new()
                .id_salt("bottom-actions")
                .max_rect(actions)
                .layout(egui::Layout::bottom_up(ui.layout().horizontal_placement())),
        );
        // GlassPage.kt leaves the action callbacks empty. Only the ActionBar
        // preference changes which bar is shown.
        GlassActionBar::new(&["Share", "Move", "Delete", "More"])
            .icons(&ACTIONS)
            .visible(self.actions)
            .enter_delay_millis(100)
            .min_height(rect.height())
            .horizontal_margin(0.)
            .squircle_enabled(self.squircle)
            .default_window_insets_padding(false)
            .surface_alpha(self.finish.alpha)
            .edge_stroke(self.finish.edge_stroke(Palette::of(ui).dark))
            .backdrop_texture(GLASS)
            .foreground_filter(crate::gpu::bar_filter)
            .show(&mut bar);
    }

    fn navigation_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let p = Palette::of(ui);
        let stroke = self.finish.edge_stroke(p.dark);
        let nav =
            GlassNavigationBar::new(&mut self.navigation, &["Home", "Add", "Image", "Settings"])
                .horizontal_margin(0.)
                .default_window_insets_padding(false)
                .corner_radius(self.radius)
                .corner_extension(self.extension)
                .squircle_enabled(self.squircle)
                .surface_alpha(self.finish.alpha)
                .edge_stroke(stroke)
                .backdrop_texture(GLASS)
                .icon_painter(|p, i, r, c, _| NAV[i].paint(p, r, c));
        let (tabs, search) = GlassNavigationLayout::new("bottom", Vec2::splat(rect.height()))
            .capsule_max_width(GlassNavigationBar::max_width(NAV.len()))
            .layer_backdrop_texture(GLASS)
            .foreground_filter(crate::gpu::trailing_action_filter)
            .show_retained_at(
                ui,
                rect,
                self.search_button.then_some(Symbol::Search),
                |bar| bar.add(nav),
                |action, &icon| {
                    action
                        .add(
                            GlassIconButton::new(icon, "Search")
                                .icon_size(28.)
                                .backdrop_texture(GLASS)
                                .surface_alpha(self.finish.alpha)
                                .size(rect.height())
                                .content_color(p.on_surface)
                                .edge_stroke(stroke)
                                .shadow_style(GlassShadow::FLOAT),
                        )
                        .clicked()
                },
            );
        if tabs.changed() {
            self.search_button = matches!(self.navigation, 0 | 2);
        }
        if search == Some(true) {
            self.open_search(ui.ctx());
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
    fn popup(
        self,
        anchor: &miuix::GlassPopupAnchor,
        dark: bool,
        align: RectAlign,
        content: impl FnOnce(&mut Ui),
    ) {
        miuix::GlassTransformPopup::anchored(anchor)
            .transparent_anchor()
            .foreground_filter(crate::gpu::popup_filter)
            .align(align)
            .surface(self.surface(dark))
            .show(content);
    }

    fn dropdown(
        self,
        ui: &mut Ui,
        title: &str,
        summary: Option<&str>,
        selected: &mut usize,
        labels: &[&str],
    ) {
        let mut preference = miuix::GlassDropdownPreference::new(title, selected, labels)
            .surface(self.surface(ui.visuals().dark_mode));
        if let Some(text) = summary {
            preference = preference.summary(text);
        }
        preference.show(ui);
    }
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

impl GlassPage {
    fn sort_menu(&mut self, trigger: &Response) {
        let actions = [
            DropdownItem::new("View")
                .icon(Symbol::Image)
                .summary("List View"),
            DropdownItem::new("Sort By")
                .icon(Symbol::Edit)
                .summary(ORDER[self.sort]),
            DropdownItem::new("Settings").icon(Symbol::Settings),
        ];
        let options: Vec<_> = ORDER
            .iter()
            .enumerate()
            .map(|(i, name)| DropdownItem::new(name).selected(self.sort == i))
            .chain([DropdownItem::new("Reverted").selected(self.reversed)])
            .collect();
        let groups = [DropdownEntry::new(&actions), DropdownEntry::new(&options)];
        let result = GlassIconDropdownMenu::new(Symbol::Settings, "Sort", &groups)
            .submenu((0, 1), 1)
            .collapse_on_selection(false)
            .width(244.)
            .surface(self.finish.surface(trigger.ctx.style().visuals.dark_mode))
            .show_at(trigger);
        match result.activated {
            Some((0, _)) => {
                Popup::close_id(&trigger.ctx, Popup::default_response_id(trigger));
                trigger.request_focus();
                trigger.ctx.request_discard("Dismiss the glass action menu");
            }
            Some((1, index)) if index < ORDER.len() => {
                self.sort = index;
                GlassIconDropdownMenu::back(trigger);
            }
            Some((1, _)) => self.reversed = !self.reversed,
            _ => {}
        }
    }

    // GlassPage.kt uses SpaceBetween. Place each button at an integral
    // offset within the padded row, including when the middle gap is odd.
    fn popup_button(row: Rect, index: usize, ppp: f32) -> Rect {
        let inset = (16. * ppp).round();
        let side = (44. * ppp).round();
        let span = (row.width() * ppp).round() - 2. * inset - side;
        let dx = inset + (span * index as f32 * 0.5).round();
        let left = ((row.left() * ppp).round() + dx) / ppp;
        Rect::from_min_size(
            pos2(left, row.center().y - side * 0.5 / ppp),
            Vec2::splat(side / ppp),
        )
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
                let bounds = Self::popup_button(rect, i, ui.pixels_per_point());
                let mut child = ui.new_child(UiBuilder::new().id_salt(labels[i]).max_rect(bounds));
                let anchor = miuix::GlassPopupAnchor::show(&mut child, |ui| {
                    ui.add(
                        GlassIconButton::new(Symbol::More, labels[i])
                            .size(bounds.width())
                            .icon_size(28.)
                            .fill(C::TRANSPARENT)
                            .stroke(false)
                            .shadow(false),
                    )
                });
                finish.popup(&anchor, ui.visuals().dark_mode, align, |ui| {
                    // GlassPage keeps the aligned menu open after a choice.
                    for (index, label) in ORDER.iter().enumerate() {
                        let item = miuix::GlassPopupItem::new(label).selected(self.sort == index);
                        if ui.add(item).clicked() {
                            self.sort = index;
                            ui.ctx().request_repaint();
                        }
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
            let groups = [&LOGS[..], &["Plain", "Threadtime"][..]];
            let items: Vec<Vec<_>> = groups
                .iter()
                .enumerate()
                .map(|(g, labels)| {
                    labels
                        .iter()
                        .enumerate()
                        .map(|(i, text)| {
                            miuix::DropdownItem::new(text).selected(self.grouped[g] == i)
                        })
                        .collect()
                })
                .collect();
            let entries = items
                .iter()
                .map(|group| miuix::DropdownEntry::new(group))
                .collect::<Vec<_>>();
            let grouped =
                miuix::GlassDropdownPreference::from_entries("Grouped Dropdown", &entries)
                    .summary("Multiple option groups with dividers")
                    .collapse_on_selection(false)
                    .surface(finish.surface(ui.visuals().dark_mode))
                    .show(ui);
            if let Some((group, index)) = grouped.activated {
                self.grouped[group] = index;
            }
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
                    .add(
                        ArrowPreference::new(label)
                            .summary(summary)
                            .hold_down_state(*open),
                    )
                    .clicked()
                {
                    *open = true;
                }
            }
            ui.add(Divider);
            self.material_sliders(ui);
        });
    }

    fn material_sliders(&mut self, ui: &mut Ui) {
        let margin = Margin {
            bottom: 0,
            ..Margin::same(16)
        };
        let radius = (self.radius as u32).to_string();
        ui.add(
            SliderPreference::new("Navigation Bar Corner Radius", &mut self.radius, 0.0..=64.0)
                .inside_margin(margin)
                .value_text(&radius),
        );
        // A round corner always shows 1.0. Keep the user's previous
        // extension available when the global squircle switch returns.
        let mut circular = 1.;
        let extension = if self.squircle {
            &mut self.extension
        } else {
            &mut circular
        };
        let text = decimal(*extension);
        ui.add_enabled(
            self.squircle,
            SliderPreference::new("Navigation Bar Corner Extension", extension, 1.0..=2.0)
                .inside_margin(margin)
                .value_text(&text),
        );
        let alpha = decimal(self.finish.alpha);
        ui.add(
            SliderPreference::new("Alpha", &mut self.finish.alpha, 0.0..=1.0).value_text(&alpha),
        );
    }
}

// GlassPage truncates the hundredths before displaying a Float.
fn decimal(value: f32) -> String {
    let hundredths = (value * 100.) as u32;
    if hundredths.is_multiple_of(10) {
        format!("{}.{}", hundredths / 100, hundredths / 10 % 10)
    } else {
        format!("{}.{:02}", hundredths / 100, hundredths % 100)
    }
}

impl GlassPage {
    fn overlays(&mut self, ui: &mut Ui) {
        let stroke = self.finish.edge_stroke(Palette::of(ui).dark);
        crate::examples::dialog::glass_dialogs(
            ui,
            &mut self.dialog,
            &mut self.nested,
            &mut self.dialog_text,
            &mut self.dialog_password,
            stroke,
        );
        self.sheets
            .show(ui, &mut self.sheet, &mut self.half, stroke);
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
    fn progressive_header_uses_the_measured_tab_height_and_respects_the_switch() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut page = GlassPage::default();
        let mut draw = |pinned: bool, enabled, offset| {
            page.placement = usize::from(!pinned);
            page.progressive = enabled;
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(420., 840.));
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            let layout = HeaderLayout::measure(
                                ui,
                                page.bar_top,
                                if pinned { page.count + 1 } else { 0 },
                            );
                            page.top_bar(ui, screen, layout, offset);
                        });
                },
            );
            let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
            let mut band = None;
            for (index, job) in jobs.iter().enumerate() {
                if let Primitive::Callback(marker) = &job.primitive
                    && let Some(effect) = marker.callback.downcast_ref::<crate::effects::Preview>()
                    && effect.texture == PROGRESSIVE
                {
                    let Primitive::Mesh(mesh) = &jobs[index + 1].primitive else {
                        panic!("missing progressive band after its marker");
                    };
                    assert_eq!(mesh.texture_id, PROGRESSIVE);
                    assert_eq!(mesh.calc_bounds(), marker.rect);
                    let c = effect.config;
                    assert_eq!((c.radius, c.direction, c.end, c.curve), (20., 0, 1., 1.));
                    assert!(band.replace((marker.rect.height(), c.start)).is_none());
                }
            }
            assert_eq!(jobs.iter().any(|job| {
                matches!(&job.primitive, Primitive::Mesh(mesh) if mesh.texture_id == PROGRESSIVE)
            }), band.is_some());
            band
        };
        assert!(draw(false, true, 0.).is_none());
        let (base, start) = draw(false, true, 240.).unwrap();
        assert_eq!(start, 0.);
        let (height, start) = draw(true, true, 240.).unwrap();
        assert!(height > base);
        assert!((start - (height - base) / height).abs() < 0.001);
        assert!(draw(true, false, 240.).is_none());
    }

    #[test]
    fn sort_reversal_is_independent_and_selection_returns_to_actions() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut page = GlassPage::default();
        let render = |page: &mut GlassPage, pointer: Option<(Pos2, bool)>, open: bool| {
            let events = pointer.map_or_else(Vec::new, |(pos, pressed)| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]
            });
            let mut id = egui::Id::NULL;
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let trigger = ui.button("Sort");
                        id = Popup::default_response_id(&trigger);
                        if open {
                            Popup::open_id(ctx, id);
                        }
                        page.sort_menu(&trigger);
                    });
                },
            );
            // Each level has its own hit map. Follow the rendered labels so
            // this also exercises the measured title and summary heights.
            let labels = output
                .shapes
                .into_iter()
                .filter_map(|item| {
                    let egui::Shape::Text(text) = item.shape else {
                        return None;
                    };
                    let center = text.pos + text.galley.size() * 0.5;
                    item.clip_rect
                        .contains(center)
                        .then(|| (text.galley.text().to_owned(), center))
                })
                .collect::<std::collections::HashMap<_, _>>();
            (ctx.read_response(id).map(|response| response.rect), labels)
        };
        let tap = |page: &mut GlassPage, pos| {
            render(page, Some((pos, true)), false);
            render(page, Some((pos, false)), false);
        };
        render(&mut page, None, true);
        render(&mut page, None, false);
        let (actions, labels) = render(&mut page, None, false);
        let actions = actions.unwrap();
        tap(&mut page, labels["Sort By"]);
        render(&mut page, None, false);
        let (inactive, options) = render(&mut page, None, false);
        assert!(inactive.is_none());
        tap(&mut page, options["Reverted"]);
        assert!(page.reversed);
        assert_eq!(page.sort, 0);
        tap(&mut page, options[ORDER[2]]);
        assert_eq!(page.sort, 2);
        assert!(page.reversed);
        assert!(Popup::is_any_open(&ctx));
        render(&mut page, None, false);
        let (returned, labels) = render(&mut page, None, false);
        assert_eq!(returned.unwrap(), actions);
        assert!(!labels.contains_key("Reverted"));
        tap(&mut page, labels["Settings"]);
        assert!(!Popup::is_any_open(&ctx));
    }

    #[test]
    fn grouped_dropdown_displays_both_live_selections() {
        let ctx = Context::default();
        let mut page = GlassPage::default();
        for (selection, value) in [
            (page.grouped, "Info\nPlain"),
            ([0, 0], "Verbose\nPlain"),
            ([0, 1], "Verbose\nThreadtime"),
        ] {
            page.grouped = selection;
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 840.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.preferences(ui));
                },
            );
            assert!(
                output.shapes.iter().any(|item| {
                    matches!(&item.shape, egui::Shape::Text(t)
                    if t.galley.text() == value && t.galley.rows.len() == 2 && !t.galley.elided)
                }),
                "missing grouped value {value:?}"
            );
        }
    }

    #[test]
    fn navigation_centers_the_measured_bar_in_physical_pixels() {
        for (density, origin, available, left, width) in [
            (1., 81., 519., 136., 410.),
            (1.25, 0., 1024., 256., 513.),
            (1., 0., 660., 125., 410.),
            (1.75, 0., 720., 42., 636.),
        ] {
            let screen =
                Rect::from_min_size(pos2(origin / density, 0.), vec2(available / density, 720.));
            let rect = bottom_bar_rect(screen, density);
            assert!((rect.left() * density - left).abs() < 0.001);
            assert!((rect.width() * density - width).abs() < 0.001);
        }
    }

    #[test]
    fn navigation_height_and_bottom_gap_round_independently() {
        let screen = Rect::from_min_size(pos2(10., 24.), vec2(420., 840.));
        for (density, body_px, gap_px) in [
            (1., 54., 21.),
            (1.25, 68., 26.),
            (1.5, 81., 32.),
            (1.75, 95., 37.),
            (2., 108., 42.),
        ] {
            let rect = bottom_bar_rect(screen, density);
            assert!((rect.height() * density - body_px).abs() < 0.001);
            assert!(((screen.bottom() - rect.bottom()) * density - gap_px).abs() < 0.001);
            assert_eq!(rect.center().x, screen.center().x);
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
    fn tab_overlap_controls_the_backdrop_independently_of_alpha_and_stroke() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |active, alpha, stroke| {
            let mut page = GlassPage {
                finish: Finish { alpha, stroke },
                ..Default::default()
            };
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 120.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.tab_rows(ui, 1, active));
                },
            );
            output
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Mesh(m) => Some(m),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert!(draw(false, 0., 2).is_empty());
        let glass = draw(true, 0., 2);
        assert_eq!(glass.len(), TABS[0].len());
        assert!(glass.iter().all(|m| m.texture_id == GLASS));
        // Even with no bloom, the unselected primary pill has a resting rim.
        let rims = [0, 1, 2, 3].map(|stroke| draw(false, 1., stroke));
        assert!(rims.iter().all(|meshes| meshes.len() == 1));
        assert!(rims.windows(2).all(|pair| pair[0] != pair[1]));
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
