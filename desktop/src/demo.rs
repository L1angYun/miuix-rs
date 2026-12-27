// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the example AppContent.kt.
use crate::{home::Home, options::Options, pages::Pages, settings::Settings};
use egui::{Align2, Color32, Context, FontId, Frame, Key, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use miuix::{
    Badge, FloatingNavigationBar, GlassNavigationBar, NavigationBar, NavigationBarDisplayMode,
    NavigationRail, Snackbar, Symbol, navigation::Navigation,
};
pub(crate) mod bar_snapshots;
const LABELS: [&str; 5] = ["Home", "Icon", "Color", "TextStyle", "Settings"];
const ICONS: [Symbol; 5] = [
    Symbol::HomeScreen,
    Symbol::Photos,
    Symbol::DecorationMaintenance,
    Symbol::Book,
    Symbol::AppSettings,
];
const BACKDROP: egui::TextureId = egui::TextureId::User(u64::MAX - 1);
pub struct Demo {
    page: usize,
    readme: bool,
    home: Home,
    catalog: Pages,
    settings: Settings,
    options: Options,
    pub routes: crate::routes::Routes,
    message: Option<Snackbar>,
    pager: miuix::PagerState,
    fps: f32,
    last_time: f64,
    expanded: bool,
    expand_by_default: Option<bool>,
}
impl Demo {
    pub fn new(page: usize, dark: bool, readme: bool) -> Self {
        let mut settings = Settings::new(dark);
        settings.sub = page.saturating_sub(4);
        Self {
            page: page.min(4),
            readme,
            home: Home::default(),
            catalog: Pages::default(),
            settings,
            options: Options::default(),
            routes: Default::default(),
            message: None,
            pager: miuix::PagerState::new(page.min(4)),
            fps: 0.,
            last_time: 0.,
            expanded: false,
            expand_by_default: None,
        }
    }
    pub(crate) fn transition_style(&mut self, style: usize) {
        self.settings.transition_style = style;
    }
    pub fn navigation(&mut self, kind: &str, badges: bool) -> Result<(), &'static str> {
        let s = &mut self.settings;
        (s.floating, s.glass) = match kind {
            "glass" => (true, true),
            "original" => (true, false),
            "docked" => (false, false),
            _ => return Err("--bar expects glass, original or docked"),
        };
        s.badges = badges;
        Ok(())
    }

    pub fn show(&mut self, ctx: &Context) {
        self.settings.sync_system(ctx);
        let s = &mut self.settings;
        let controller = s.controller(s.dark);
        let colors = controller.resolve(ctx);
        let p = colors.apply(ctx);
        let mut routes = std::mem::take(&mut self.routes);
        routes.show_top_app_bar = s.top;
        routes.glass_top = s.glass_top;
        routes.blur = s.blur;
        routes.swipe_back = s.swipe_back;
        routes.style = s.transition_style;
        routes.corner_clip = s.corner_clip;
        routes.block_input = s.block_input;
        routes.dim = s.dim;
        routes.squircle = s.squircle;
        // A pointer side button is still readable after the outer display
        // has popped. Take the owner before dispatch, not during repaint.
        let home_owns_back = routes.home_active();
        routes.present(ctx, p, |routes| {
            self.shell(ctx, routes, colors, p, home_owns_back)
        });
        self.routes = routes;
    }

    fn shell(
        &mut self,
        ctx: &Context,
        routes: &mut crate::routes::Routes,
        colors: miuix::Colors,
        p: miuix::Palette,
        home_owns_back: bool,
    ) {
        let s = &mut self.settings;
        let controller = s.controller(s.dark);
        if home_owns_back
            && s.sub != 0
            && ctx.current_pass_index() == 0
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, Key::Escape)
                    || i.consume_key(egui::Modifiers::NONE, Key::BrowserBack)
                    || i.pointer.button_pressed(egui::PointerButton::Extra1)
            })
        {
            s.back();
        }
        let screen = ctx.available_rect();
        let wide = screen.width() >= 840.
            || (screen.width() >= 600. && screen.height() < 1.2 * screen.width());
        let initial_expansion = screen.width() >= 1200.;
        if self.expand_by_default != Some(initial_expansion) {
            self.expanded = initial_expansion;
            self.expand_by_default = Some(initial_expansion);
        }
        let before = (self.page, s.sub, controller);
        s.wide = wide;
        let glass_rail = wide && s.nav && s.glass_rail;
        if glass_rail && self.expanded {
            egui::SidePanel::left("glass-gutter")
                .frame(Frame::NONE.fill(p.page_surface))
                .resizable(false)
                .exact_width(miuix::GlassNavigationRail::width())
                .show(ctx, |_| {});
        } else if wide && s.nav {
            let rail =
                NavigationRail::new(&mut self.page, &LABELS).expanded_state(&mut self.expanded);
            if destinations(rail, s.badges)
                .show_side_panel(ctx, "sidebar")
                .changed()
            {
                s.sub = 0;
            }
        }
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(p.page_surface))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let bounds = ui.max_rect();
                let bar = s.nav && !wide && s.sub == 0;
                let inset = if glass_rail && !self.expanded {
                    58.
                } else if self.readme {
                    44.
                } else {
                    0.
                };
                s.set_about_inset(inset);
                let top = s.top || s.sub != 0;
                let gap = if self.readme { 50. / 1.75 } else { 21. };
                let mode = match s.nav_mode {
                    1 => NavigationBarDisplayMode::IconOnly,
                    2 => NavigationBarDisplayMode::IconWithSelectedLabel,
                    _ => NavigationBarDisplayMode::IconAndText,
                };
                let height = if !bar {
                    0.
                } else if s.floating {
                    gap + if s.glass {
                        54.
                    } else {
                        FloatingNavigationBar::new(&mut self.page, &LABELS)
                            .default_window_insets_padding(false)
                            .height(ui)
                    }
                } else {
                    NavigationBar::new(&mut self.page, &LABELS)
                        .symbols(&ICONS)
                        .mode(mode)
                        .height(ui)
                };
                let bottom = bounds.bottom() - height;
                let gesture = (s.page_scroll && s.sub == 0 && s.nav).then_some(if s.cross_axis {
                    miuix::PagerGesture::CrossAxis
                } else {
                    miuix::PagerGesture::Horizontal
                });
                let viewport = Rect::from_min_max(bounds.min, pos2(bounds.right(), bottom));
                self.page = self.pager.update(
                    ctx,
                    self.page,
                    LABELS.len(),
                    viewport,
                    gesture,
                    (glass_rail && self.expanded) || s.sub != 0,
                );
                self.catalog.icon_options(s.glass_top, s.blur);
                self.catalog
                    .retain_color_page(self.pager.position(), colors);
                // Keep the navigation controls' auto IDs independent of how
                // many pages are visible during a spring or drag.
                let mut pages =
                    ui.new_child(egui::UiBuilder::new().id_salt("pages").max_rect(bounds));
                let moving = self.pager.is_dragging() || self.pager.position() != self.page as f32;
                for (page, offset) in self.pager.visible_pages(LABELS.len()) {
                    let viewport = bounds;
                    let bounds = viewport.translate(vec2(viewport.width() * offset, 0.));
                    let mut panel = pages.new_child(
                        egui::UiBuilder::new()
                            .id_salt(("pager", page))
                            .max_rect(bounds),
                    );
                    let ui = &mut panel;
                    ui.shrink_clip_rect(bounds.intersect(viewport));
                    let title = match s.sub {
                        1 => "Theme Settings",
                        2 => "About",
                        3 => "Third Party Licenses",
                        _ if page == 3 => "Text Style",
                        _ => LABELS[page],
                    };
                    let header = if !top || s.sub == 2 {
                        0.
                    } else if page == 4 && s.sub != 3 {
                        128.6 + inset
                    } else {
                        92. + inset
                    };
                    if page == 1 {
                        self.catalog.icon_viewport(bounds, inset, header);
                    }
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt(("content", page, s.sub))
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(bounds.width());
                            let y = ui.cursor().top();
                            if header > 0. {
                                ui.add_space(header);
                                ui.painter().text(
                                    pos2(bounds.left() + 25.5, y + inset + 72.6),
                                    Align2::LEFT_CENTER,
                                    title,
                                    FontId::proportional(31.6),
                                    p.on_background,
                                );
                                if page == 4 && s.sub == 0 {
                                    ui.painter().text(
                                        pos2(bounds.left() + 26., y + inset + 99.),
                                        Align2::LEFT_CENTER,
                                        concat!("v", env!("CARGO_PKG_VERSION")),
                                        FontId::proportional(14.),
                                        p.foreground_variant,
                                    );
                                }
                            } else if s.sub != 2 {
                                ui.add_space(inset + 12.);
                            }
                            let message = match page {
                                0 => self.home.show(ui, routes),
                                1..=3 => self.catalog.show(ui, page),
                                _ => s.show(ui),
                            };
                            if let Some(text) = message {
                                self.message = Some(Snackbar::new(text));
                            }
                            if s.sub != 2 {
                                ui.add_space(if bar {
                                    104.
                                } else if s.sub == 1 {
                                    12.
                                } else {
                                    16.
                                });
                            }
                        });
                    miuix::VerticalScrollBar::new()
                        .id_salt(("track", page, s.sub))
                        .track_padding(egui::Margin {
                            top: if top { 56 } else { 0 },
                            bottom: if bar { 78 } else { 0 },
                            ..Default::default()
                        })
                        .attach(ui, &mut scroll);
                    if top {
                        let y = bounds.top() + inset + 28.;
                        let collapsed = scroll.state.offset.y > 41. && s.sub != 2;
                        if collapsed {
                            let r = Rect::from_min_max(bounds.min, pos2(bounds.right(), y + 28.));
                            if s.glass_top && s.blur {
                                let uv = Rect::from_min_max(
                                    pos2((r.min.x - screen.min.x) / screen.width(), 0.),
                                    pos2(
                                        (r.max.x - screen.min.x) / screen.width(),
                                        (r.max.y - screen.min.y) / screen.height(),
                                    ),
                                );
                                ui.painter().image(BACKDROP, r, uv, Color32::WHITE);
                            } else {
                                ui.painter().rect_filled(r, 0., p.page_surface);
                            }
                            ui.painter().text(
                                pos2(bounds.center().x, y),
                                Align2::CENTER_CENTER,
                                title,
                                FontId::proportional(20.),
                                p.on_background,
                            );
                        }
                        if s.sub != 0 {
                            if action(
                                ui,
                                Symbol::ChevronBackward,
                                pos2(bounds.left() + 33.5, y),
                                p.on_background,
                            )
                            .clicked()
                            {
                                s.back();
                            }
                        } else if page == 0 {
                            for (sym, offset, more) in
                                [(Symbol::Tune, 87., false), (Symbol::More, 34., true)]
                            {
                                let r = action(
                                    ui,
                                    sym,
                                    pos2(bounds.right() - offset, y),
                                    p.on_background,
                                );
                                if r.clicked() {
                                    self.options.toggle(more, r.rect);
                                }
                            }
                        } else if page == 1
                            && s.glass_top
                            && action(
                                ui,
                                Symbol::Search,
                                pos2(bounds.right() - 34., y),
                                p.on_background,
                            )
                            .clicked()
                        {
                            self.catalog.toggle_search();
                        }
                    }
                    if page == 1 && !s.glass_top {
                        self.catalog.icon_search_bar(ui, scroll.state.offset.y);
                    }
                }
                if moving {
                    // Keep navigation above the shield so it can interrupt travel.
                    ui.interact(viewport, ui.id().with("paging"), Sense::click_and_drag());
                }
                if bar {
                    // Anchor to the lower safe edge, even with two lines of text.
                    let end = bounds.bottom() - if s.floating { gap } else { 0. };
                    let r =
                        Rect::from_min_max(pos2(bounds.left(), bottom), pos2(bounds.right(), end));
                    let mut nav = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("navigation")
                            .layout(egui::Layout::bottom_up(egui::Align::Center))
                            .max_rect(r),
                    );
                    if !s.floating {
                        let mut bar = NavigationBar::new(&mut self.page, &LABELS).mode(mode);
                        if s.blur {
                            bar = bar.backdrop_texture(crate::gpu::NAV_BLUR);
                        }
                        nav.add(destinations(bar, s.badges));
                    } else if s.glass {
                        let mut glass = GlassNavigationBar::new(&mut self.page, &LABELS)
                            .icon_painter(|p, i, r, c, _| ICONS[i].paint(p, r, c))
                            .default_window_insets_padding(false);
                        if s.badges {
                            glass = glass.badge(1, Badge::new("8")).badge(3, Badge::dot());
                        }
                        if s.blur {
                            glass = glass.backdrop_texture(BACKDROP);
                        }
                        nav.add(glass);
                    } else {
                        let align = match s.floating_position {
                            1 => egui::Align::Min,
                            2 => egui::Align::Max,
                            _ => egui::Align::Center,
                        };
                        let mut bar = FloatingNavigationBar::new(&mut self.page, &LABELS)
                            .horizontal_alignment(align)
                            .default_window_insets_padding(false);
                        if s.blur {
                            bar = bar.backdrop_texture(crate::gpu::NAV_BLUR);
                        }
                        nav.add(destinations(bar, s.badges));
                    }
                }
                if s.sub == 0 {
                    // Floating items paint above both the pager and the navigation
                    // bar. EndOverlay is allowed to overlap the bottom bar.
                    let mut safe = bounds;
                    safe.min.y = (safe.top() + inset).min(safe.bottom());
                    if self.readme {
                        safe.max.y = (safe.bottom() - gap).max(safe.top());
                    }
                    s.floating_actions
                        .show(ui, safe, bottom, s.blur.then_some(BACKDROP));
                }
                if glass_rail {
                    let mut layer = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("glass-sidebar")
                            .max_rect(screen),
                    );
                    layer.set_clip_rect(screen);
                    let mut selected = self.page;
                    let labels = [
                        "Home",
                        "Icon",
                        "Color",
                        "TextStyle",
                        "Settings",
                        "Preferences",
                        "Glass",
                    ];
                    let icons = [
                        ICONS[0],
                        ICONS[1],
                        ICONS[2],
                        ICONS[3],
                        ICONS[4],
                        Symbol::Custom,
                        Symbol::Wallpaper,
                    ];
                    let mut rail = miuix::GlassNavigationRail::new(&mut selected, &labels, &icons)
                        .overlay(true)
                        .expanded(&mut self.expanded)
                        .secondary_start(5);
                    if s.badges {
                        rail = rail.badge(1, Badge::new("8")).badge(3, Badge::dot());
                    }
                    if s.blur {
                        rail = rail.backdrop_texture(BACKDROP);
                    }
                    let response = layer.add(rail);
                    if selected >= 5 {
                        routes
                            .open(if selected == 5 {
                                "Preferences"
                            } else {
                                "Glass Component"
                            })
                            .expect("valid secondary route");
                        ctx.request_repaint();
                    } else if selected != self.page || response.changed() {
                        self.page = selected;
                        s.sub = 0;
                    }
                }
                if s.fps {
                    let t = ui.input(|i| i.time);
                    if self.last_time > 0. && t > self.last_time {
                        let rate = (t - self.last_time).recip() as f32;
                        self.fps = if self.fps == 0. {
                            rate
                        } else {
                            0.9 * self.fps + 0.1 * rate
                        };
                    }
                    self.last_time = t;
                    let rect = Rect::from_min_size(
                        bounds.left_top() + vec2(12., inset + 10.),
                        vec2(76., 26.),
                    );
                    ui.painter()
                        .rect_filled(rect, 10., Color32::from_black_alpha(190));
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        format!("{:.0} FPS", self.fps),
                        FontId::proportional(13.),
                        Color32::WHITE,
                    );
                    ctx.request_repaint();
                }
            });
        if before != (self.page, s.sub, s.controller(s.dark)) {
            ctx.request_repaint();
        }
        self.options.opaque = !s.blur || !s.glass_top;
        self.options.show(ctx);
        if let Some(message) = &mut self.message
            && message.show(ctx).finished
        {
            self.message = None;
        }
    }
}
fn action(ui: &mut Ui, symbol: Symbol, at: Pos2, color: Color32) -> egui::Response {
    let r = ui.interact(
        Rect::from_center_size(at, Vec2::splat(44.)),
        ui.make_persistent_id(("action", symbol, at.x.to_bits())),
        Sense::click(),
    );
    if r.is_pointer_button_down_on() || r.has_focus() && !r.hovered() {
        ui.painter()
            .circle_filled(at, 22., color.gamma_multiply(0.08));
    }
    symbol.paint(
        ui.painter(),
        Rect::from_center_size(at, Vec2::splat(28.)),
        color,
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
fn destinations<const V: bool, const F: bool>(
    nav: Navigation<'_, V, F>,
    badges: bool,
) -> Navigation<'_, V, F> {
    let nav = nav.symbols(&ICONS);
    if badges {
        nav.badge(1, Badge::new("8")).badge(3, Badge::dot())
    } else {
        nav
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};
    fn frame(ctx: &Context, app: &mut Demo, events: Vec<Event>) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| app.show(ctx))
    }
    fn click(ctx: &Context, app: &mut Demo, pos: Pos2) {
        frame(ctx, app, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        frame(ctx, app, vec![]);
    }
    #[test]
    fn one_system_back_cannot_dismiss_both_a_route_and_a_settings_page() {
        for key in [Some(Key::Escape), Some(Key::BrowserBack), None] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut app = Demo::new(5, false, false);
            app.routes.open("Slider").unwrap();
            frame(&ctx, &mut app, vec![]);
            let event = |pressed| match key {
                Some(key) => Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                None => Event::PointerButton {
                    pos: pos2(40., 40.),
                    button: PointerButton::Extra1,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            };
            for expected in [1, 0] {
                frame(&ctx, &mut app, vec![event(true)]);
                frame(&ctx, &mut app, vec![event(false)]);
                assert_eq!(app.settings.sub, expected, "{key:?}");
            }
        }
    }

    #[test]
    fn dependency_list_returns_to_about_before_the_main_settings_page() {
        for key in [Key::Escape, Key::BrowserBack] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut app = Demo::new(6, false, false);
            app.settings.sub = 3;
            frame(&ctx, &mut app, vec![]);
            for target in [2, 0] {
                for pressed in [true, false] {
                    frame(
                        &ctx,
                        &mut app,
                        vec![Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        }],
                    );
                }
                assert_eq!(app.settings.sub, target);
                assert_eq!(app.page, 4);
            }
        }
    }

    #[test]
    fn default_demo_selects_all_five_pages_above_scroll_content() {
        let ctx = Context::default();
        let mut app = Demo::new(0, false, false);
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![]);
        }
        for i in [1, 2, 3, 4, 0] {
            click(&ctx, &mut app, pos2(67.6 + 71.2 * i as f32, 792.));
            assert_eq!(app.page, i);
            let result = frame(&ctx, &mut app, vec![]);
            let jobs = ctx.tessellate(result.shapes, result.pixels_per_point);
            let bounds = jobs
                .iter()
                .find_map(|j| match &j.primitive {
                    egui::epaint::Primitive::Mesh(m) if m.texture_id == BACKDROP => {
                        Some(m.calc_bounds())
                    }
                    _ => None,
                })
                .expect("visible glass material");
            assert!((bounds.left() - 24.).abs() < 1.);
            assert!((bounds.bottom() - 819.).abs() < 1.);
        }
    }
    #[test]
    fn navigation_release_survives_the_last_frame_of_page_travel() {
        let ctx = Context::default();
        let mut app = Demo::new(0, false, false);
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, pos2(352.4, 792.));
        assert_eq!(app.page, 4);
        assert!(app.pager.position() > 0. && app.pager.position() < 4.);
        let pos = pos2(138.8, 792.);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![Event::PointerMoved(pos), button(true)]);
        // Finish the previous transition while keeping the pointer down.
        ctx.style_mut(|s| s.animation_time = 0.);
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.pager.position(), 4.);
        frame(&ctx, &mut app, vec![button(false)]);
        assert_eq!(app.page, 1);
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.pager.position(), 1.);
        assert_eq!(app.settings.sub, 0);
    }

    #[test]
    fn original_bar_alignment_blur_and_docked_safe_edge() {
        for (style, mode, left) in [
            ("original", 0, 54.),
            ("original", 1, 36.),
            ("original", 2, 72.),
            ("docked", 0, 0.),
            ("docked", 1, 0.),
            ("docked", 2, 0.),
        ] {
            let ctx = Context::default();
            let mut app = Demo::new(0, false, false);
            app.navigation(style, true).unwrap();
            app.settings.floating_position = mode;
            app.settings.nav_mode = mode;
            let bar = |app: &mut Demo| {
                let out = frame(&ctx, app, vec![]);
                ctx.tessellate(out.shapes, out.pixels_per_point)
                    .into_iter()
                    .find_map(|j| match j.primitive {
                        egui::epaint::Primitive::Mesh(m)
                            if m.texture_id == crate::gpu::NAV_BLUR =>
                        {
                            Some(m.calc_bounds())
                        }
                        _ => None,
                    })
            };
            bar(&mut app);
            let r = bar(&mut app).expect("navigation backdrop");
            assert!((r.left() - left).abs() < 1.1, "{style} {mode} {r:?}");
            let end = if style == "original" { 819. } else { 840. };
            assert!((r.bottom() - end).abs() < 1.1, "{style} {mode} {r:?}");
            app.settings.blur = false;
            assert!(bar(&mut app).is_none());
        }
    }

    #[test]
    fn classic_and_docked_modes_remain_interactive() {
        for floating in [true, false] {
            let ctx = Context::default();
            let mut app = Demo::new(0, true, false);
            app.settings.floating = floating;
            app.settings.glass = false;
            for _ in 0..3 {
                frame(&ctx, &mut app, vec![]);
            }
            click(
                &ctx,
                &mut app,
                pos2(210., if floating { 793. } else { 812. }),
            );
            assert_eq!(app.page, 2);
        }
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test]
    fn glass_preserves_bottom_gap_with_wrapped_captions_and_sidebar_replaces_it_on_wide_screens() {
        for (width, height) in [
            (320., 640.),
            (390., 850.),
            (420., 840.),
            (820., 1100.),
            (960., 640.),
            (1200., 800.),
        ] {
            let ctx = Context::default();
            let mut app = Demo::new(0, false, false);
            let mut bar = None;
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| app.show(ctx));
                bar = ctx
                    .tessellate(out.shapes, out.pixels_per_point)
                    .into_iter()
                    .find_map(|job| match job.primitive {
                        egui::epaint::Primitive::Mesh(m)
                            if m.texture_id == BACKDROP
                                && m.calc_bounds().width() > width * 0.5 =>
                        {
                            Some(m.calc_bounds())
                        }
                        _ => None,
                    });
            }
            if width >= 840. {
                assert!(bar.is_none());
                assert_eq!(app.expanded, width >= 1200.);
            } else {
                let bar = bar.unwrap();
                assert!((height - bar.bottom() - 21.).abs() < 1., "{width} {bar:?}");
            }
        }
    }
}
