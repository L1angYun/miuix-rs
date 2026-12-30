// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the example AppContent.kt.
use crate::{home::Home, options::Options, pages::Pages, settings::Settings};
use egui::{Context, Frame, Key, Rect, Sense, Vec2, pos2, vec2};
use miuix::{Badge, NavigationRail, Symbol, navigation::Navigation};
pub(crate) mod bar_snapshots;
pub(crate) mod benchmark_trace;
mod bottom;
mod feedback;
mod fps;
mod header;
#[cfg(test)]
mod nav_tests;
mod rail;
mod reveal;
pub(crate) use reveal::Reveal;
#[cfg(test)]
mod settings_navigation_tests;
const LABELS: [&str; 5] = ["Home", "Icon", "Color", "TextStyle", "Settings"];
const ICONS: [Symbol; 5] = [
    Symbol::HomeFill,
    Symbol::Photos,
    Symbol::DecorationMaintenance,
    Symbol::Book,
    Symbol::SettingsFill,
];
pub(crate) const BACKDROP: egui::TextureId = egui::TextureId::User(u64::MAX - 1);
pub struct Demo {
    page: usize,
    readme: bool,
    home: Home,
    catalog: Pages,
    settings: Settings,
    dark_start: bool,
    settings_nav: crate::settings::SettingsNavigation,
    options: Options,
    pub routes: crate::routes::Routes,
    bottom: bottom::State,
    #[cfg(test)]
    pub(crate) bottom_cpu: [std::time::Duration; 2],
    feedback: feedback::PageFeedback,
    pager: miuix::PagerState,
    fps: fps::Monitor,
    expanded: bool,
    original_rail_expanded: Option<bool>,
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
            dark_start: false,
            settings_nav: Default::default(),
            options: Options::default(),
            routes: Default::default(),
            bottom: Default::default(),
            #[cfg(test)]
            bottom_cpu: Default::default(),
            feedback: Default::default(),
            pager: miuix::PagerState::new(page.min(4)),
            fps: Default::default(),
            expanded: false,
            original_rail_expanded: None,
            expand_by_default: None,
        }
    }
    pub(crate) fn transition_style(&mut self, style: usize) {
        self.settings.transition_style = style;
    }
    pub(crate) fn density_scale(&self) -> f32 {
        self.settings.applied_scale / 100.
    }
    // --dark overrides the launch appearance only. Keep the real OS
    // preference available if the user re-enables Follow System.
    pub(crate) fn native_launch(&mut self) {
        self.dark_start = self.settings.follow_system && self.settings.dark;
    }
    // egui initializes its glyph atlas before the first UI closure. Match
    // the text coverage of that slot to the launch appearance now, so the
    // first real frame need not reparse all registered font weights.
    pub(crate) fn prime_font_coverage(&self, ctx: &Context, system: Option<egui::Theme>) {
        let slot = system.unwrap_or_else(|| ctx.theme());
        let dark = if self.settings.follow_system && !self.dark_start {
            system.map_or(self.settings.dark, |theme| theme == egui::Theme::Dark)
        } else {
            self.settings.dark
        };
        if ctx.style_of(slot).visuals.dark_mode != dark {
            let visuals = if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            ctx.style_mut_of(slot, |s| {
                s.visuals.text_alpha_from_coverage = visuals.text_alpha_from_coverage;
            });
        }
    }
    pub fn fixed_theme(&mut self) {
        self.settings.follow_system = false;
    }
    pub fn rail_style(&mut self, kind: &str) -> Result<(), &'static str> {
        self.settings.glass_rail = match kind {
            "glass" => true,
            "original" => false,
            _ => return Err("--rail expects glass or original"),
        };
        Ok(())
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
        miuix::typography::set_platform_metrics(ctx, !self.readme);
        miuix::symbols::set_desktop_coverage(ctx, !self.readme);
        if self.dark_start
            && (!self.settings.follow_system || ctx.system_theme() != Some(egui::Theme::Light))
        {
            self.dark_start = false;
        }
        if !self.dark_start {
            self.settings.sync_system(ctx);
        }
        miuix::set_scroll_end_haptic(ctx, self.settings.scroll_end_haptic);
        let s = &mut self.settings;
        let controller = s.controller(s.dark);
        let colors = controller.resolve(ctx);
        let p = colors.apply(ctx);
        let layout = self.rail_layout(ctx);
        let s = &mut self.settings;
        let mut routes = std::mem::take(&mut self.routes);
        routes.start_inset = layout.start;
        routes.title_obstruction = layout.obstruction;
        routes.bar_top = layout.bar_top();
        routes.search_insets = [layout.safe_top, layout.search_top()];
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
        let home_skipped = routes.present(ctx, p, |routes| {
            self.shell(ctx, routes, colors, p, home_owns_back, layout)
        });
        if home_skipped {
            // Even on a deep link, remember the palette when Home enters
            // the composition window, before a pop first exposes its pixels.
            let position = routes.retains_home().then_some(self.pager.position());
            self.catalog.retain_color_page(position, colors);
        }
        self.glass_sidebar(ctx, layout, &mut routes);
        self.fps.show(ctx, self.settings.fps, layout.safe_top);
        self.routes = routes;
    }

    fn shell(
        &mut self,
        ctx: &Context,
        routes: &mut crate::routes::Routes,
        colors: miuix::Colors,
        p: miuix::Palette,
        home_owns_back: bool,
        layout: rail::Layout,
    ) {
        let s = &mut self.settings;
        let controller = s.controller(s.dark);
        if home_owns_back
            && (s.sub != 0 || self.page != 0)
            && !(self.page == 1 && self.catalog.icon_overlay_active())
            && ctx.current_pass_index() == 0
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && ctx.input_mut(|i| {
                let fresh = i.events.iter().any(|e| {
                    matches!(e,egui::Event::Key {
                    key: Key::Escape | Key::BrowserBack, pressed:true, repeat:false, modifiers,..
                } if modifiers.is_none())
                });
                (fresh
                    && (i.consume_key(egui::Modifiers::NONE, Key::Escape)
                        || i.consume_key(egui::Modifiers::NONE, Key::BrowserBack)))
                    || i.pointer.button_pressed(egui::PointerButton::Extra1)
            })
        {
            if s.sub != 0 {
                s.back();
            } else {
                // MainScreenBackHandler returns to Home only at the root.
                self.page = 0;
                self.pager.request_page(0);
            }
        }
        let rail::Layout {
            screen,
            safe_top,
            wide,
            glass: glass_rail,
            progress,
            obstruction,
            start,
        } = layout;
        let before = (self.page, s.sub);
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(p.page_surface))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let mut bounds = ui.max_rect();
                bounds.min.x += start;
                let top = s.top || s.sub == 2;
                let inset = if top { layout.bar_top() } else { safe_top };
                s.set_about_inset(inset);
                s.set_about_background(glass_rail.then_some(screen));
                s.set_about_chrome(obstruction);
                let safe_bottom = if self.readme { 50. / 1.75 } else { 0. };
                #[cfg(test)]
                let measure = std::time::Instant::now();
                // A pop selects Main before the outgoing page has finished
                // moving. Keep the pager and its fixed controls out of that
                // gesture until the actual stack contains only Main.
                let mut outer = s.sub == 0 && (self.page != 4 || !self.settings_nav.covers_main());
                let mut bar =
                    outer.then(|| self.bottom.measure(ui, s, self.page, wide, safe_bottom));
                #[cfg(test)]
                {
                    self.bottom_cpu[0] += measure.elapsed();
                }
                let height = bar.unwrap_or_default().clearance(safe_bottom);
                let bottom = (bounds.bottom() - height).max(bounds.top());
                let gesture = (s.page_scroll && outer && routes.home_gestures_enabled()).then_some(
                    if s.cross_axis {
                        miuix::PagerGesture::CrossAxis
                    } else {
                        miuix::PagerGesture::Horizontal
                    },
                );
                let viewport = Rect::from_min_max(bounds.min, pos2(bounds.right(), bottom));
                self.page = self.pager.update_selection(
                    ctx,
                    self.page,
                    LABELS.len(),
                    viewport,
                    gesture,
                    (glass_rail && self.expanded) || s.sub != 0,
                );
                self.catalog.icon_options(s.glass_top, s.blur);
                self.catalog
                    .icon_search_insets(safe_top, layout.search_top(), height);
                self.catalog
                    .retain_pager_resources(self.pager.position(), colors);
                self.home.retain_search(self.pager.position());
                // Keep the navigation controls' auto IDs independent of how
                // many pages are visible during a spring or drag.
                let mut pages = ui.new_child(
                    miuix::Squircle::new(s.squircle)
                        .attach(egui::UiBuilder::new().id_salt("pages").max_rect(bounds)),
                );
                let moving = self.pager.is_dragging() || self.pager.position() != self.page as f32;
                // Keep the mobile preview on its screen-wide material path.
                let bar_texture = if self.readme {
                    BACKDROP
                } else {
                    crate::gpu::NAV_GLASS
                };
                let floating =
                    |ui: &mut egui::Ui, s: &Settings, mut safe: Rect, inset: f32, bottom: f32| {
                        safe.min.y = (safe.top() + inset).min(safe.bottom());
                        safe.max.y = (safe.bottom() - safe_bottom).max(safe.top());
                        s.floating_actions
                            .show(ui, safe, bottom, s.blur.then_some(BACKDROP));
                    };
                for (page, offset) in self.pager.visible_pages(LABELS.len()) {
                    let viewport = bounds;
                    // Compose places each page in physical pixels. Rounding
                    // the shared origin keeps its title and contents together.
                    let density = ui.pixels_per_point();
                    let dx = (viewport.width() * density * offset).round() / density;
                    let bounds = viewport.translate(vec2(dx, 0.));
                    let mut panel = pages.new_child(
                        egui::UiBuilder::new()
                            .id_salt(("pager", page))
                            .max_rect(bounds),
                    );
                    let ui = &mut panel;
                    ui.shrink_clip_rect(bounds.intersect(viewport));
                    let mut paint = |ui: &mut egui::Ui,
                                     s: &mut Settings,
                                     sub: usize,
                                     layered: bool| {
                        let entry = ui.max_rect();
                        if page == 4 && sub == 0 && self.page == 4 {
                            outer = !layered && s.sub == 0;
                            if !wide && bar.is_none() {
                                bar = Some(self.bottom.measure_main(ui, s, page, safe_bottom));
                            }
                        }
                        let main_bar = bar.unwrap_or_default();
                        let height = if sub == 0 {
                            main_bar.clearance(safe_bottom)
                        } else {
                            safe_bottom
                        };
                        let inset = if s.top || sub == 2 {
                            layout.bar_top()
                        } else {
                            safe_top
                        };
                        let head = header::PrimaryHeader {
                            page,
                            sub,
                            enabled: s.top || sub == 2,
                            wide,
                            glass: s.glass_top,
                            blur: s.blur,
                            primary_title_alpha: progress,
                            center_obstruction_start: obstruction,
                            inset,
                            bottom: height,
                        };
                        let mut message = None;
                        let back =
                            head.show(ui, &mut self.catalog, &mut self.options, |ui, catalog| {
                                message = match page {
                                    0 => self.home.show(ui, routes),
                                    1..=3 => catalog.show(ui, page),
                                    _ => s.show_entry(ui, sub),
                                };
                            });
                        if page == 0 && head.sub == 0 {
                            for &rect in self.home.horizontal_children() {
                                self.pager.register_horizontal_child(rect);
                            }
                        }
                        self.feedback.show(ui, page, head.sub, height, message);
                        if page == 4 && sub == 0 && !outer {
                            // Paint inside the moving Main entry, before the
                            // upper page's scrim, clip and contents. Its bar
                            // and floating actions are visual only for the
                            // whole gesture, including an interrupted return.
                            let mut chrome = ui.new_child(
                                egui::UiBuilder::new()
                                    .id_salt("main-controls")
                                    .max_rect(entry),
                            );
                            chrome.disable();
                            chrome.set_opacity(ui.opacity());
                            let mut selected = page;
                            main_bar.show(&mut chrome, &mut selected, s, bar_texture);
                            let bottom = (entry.bottom() - height).max(entry.top());
                            floating(&mut chrome, s, entry, inset, bottom);
                            if main_bar.height > 0. && ui.is_enabled() {
                                let band =
                                    Rect::from_min_max(pos2(entry.left(), bottom), entry.max);
                                ui.interact(
                                    band,
                                    ui.id().with("main-bar-shield"),
                                    Sense::click_and_drag() - Sense::focusable_noninteractive(),
                                );
                            }
                        }
                        if back && sub == s.sub {
                            s.back();
                        }
                    };
                    if page == 4 {
                        self.settings_nav.show(ui, s, home_owns_back, paint);
                    } else {
                        let sub = s.sub;
                        paint(ui, s, sub, false);
                    }
                }
                self.feedback.finish_frame();
                if moving {
                    // Keep navigation above the shield so it can interrupt travel.
                    // Absorb both streams without looking like a slider to the pager.
                    // The topmost drag-only region still yields to a horizontal swipe.
                    ui.interact(viewport, ui.id().with("paging_click"), Sense::CLICK);
                    ui.interact(viewport, ui.id().with("paging_drag"), Sense::DRAG);
                }
                #[cfg(test)]
                let show = std::time::Instant::now();
                if bar.is_none() {
                    self.bottom.clear();
                }
                let bar = bar.unwrap_or_default();
                if outer {
                    bar.show(ui, &mut self.page, s, bar_texture);
                }
                #[cfg(test)]
                {
                    self.bottom_cpu[1] += show.elapsed();
                }
                if outer && s.sub == 0 {
                    // Floating items paint above both the pager and the navigation
                    // bar. EndOverlay is allowed to overlap the bottom bar.
                    let bottom = (bounds.bottom() - bar.clearance(safe_bottom)).max(bounds.top());
                    floating(ui, s, bounds, inset, bottom);
                }
            });
        if controller != s.controller(s.dark) {
            // Theme Settings chooses the new preview during input, after
            // this pass installed its palette. Redraw both in the same frame.
            ctx.request_discard("Apply the selected color scheme");
            if !ctx.will_discard() {
                ctx.request_repaint();
            }
        } else if before != (self.page, s.sub) {
            ctx.request_repaint();
        }
    }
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
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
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
            let mut app = Demo::new(7, false, false);
            assert_eq!(app.settings.sub, 3);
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
                    egui::epaint::Primitive::Mesh(m) if m.texture_id == crate::gpu::NAV_GLASS => {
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
                            if m.texture_id
                                == (if style == "original" {
                                    crate::gpu::NAV_FLOATING
                                } else {
                                    crate::gpu::NAV_DOCKED
                                }) =>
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
    use egui::Pos2;

    #[test]
    fn cross_activity_keeps_home_glass_in_screen_space_and_releases_its_mask() {
        use egui::epaint::Primitive;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(420., 840.));
        for enabled in [true, false] {
            let ctx = Context::default();
            let mut app = Demo::new(0, false, false);
            app.transition_style(1);
            app.settings.corner_clip = enabled;
            app.settings.top = false;
            let render = |app: &mut Demo, time| {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(time),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| app.show(ctx));
                ctx.tessellate(out.shapes, out.pixels_per_point)
            };
            let glass = |jobs: Vec<egui::ClippedPrimitive>| {
                let mut markers = 0;
                for job in jobs {
                    match job.primitive {
                        Primitive::Callback(_) => markers += 1,
                        Primitive::Mesh(m)
                            if m.texture_id == crate::gpu::NAV_GLASS
                                && m.calc_bounds().width() > screen.width() * 0.5 =>
                        {
                            for v in &m.vertices {
                                let sample = screen.min + v.uv.to_vec2() * screen.size();
                                assert!(sample.distance(v.pos) < 0.001);
                            }
                            return (m.calc_bounds(), markers);
                        }
                        _ => {}
                    }
                }
                panic!("missing Home glass navigation");
            };
            render(&mut app, 0.);
            let (rest, before) = glass(render(&mut app, 0.02));
            app.routes.open("Navigation test").unwrap();
            render(&mut app, 0.04);
            let (pushing, markers) = glass(render(&mut app, 0.15));
            assert!(pushing.left() < rest.left());
            assert_eq!(markers, before + usize::from(enabled));
            render(&mut app, 0.65);
            app.routes.return_to_main();
            let (parked, _) = glass(render(&mut app, 0.70));
            let drift = miuix::nav::CrossActivitySample::default()
                .frame_at_depth(1., false)
                .translation;
            assert!((parked.min - rest.min - drift).length() < 0.001);
            let (returning, markers) = glass(render(&mut app, 0.79));
            assert!(parked.left() < returning.left() && returning.left() < rest.left());
            assert_eq!(markers, before + usize::from(enabled));
            assert_eq!(glass(render(&mut app, 1.30)), (rest, before));
            assert!(
                ctx.layer_transform_to_global(egui::LayerId::background())
                    .is_none()
            );
        }
    }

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
                            if m.texture_id == crate::gpu::NAV_GLASS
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
