// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Shape};

struct Scene {
    app: Demo,
    size: Vec2,
    ctx: Context,
    time: f64,
    output: FullOutput,
    native: Option<crate::events::Input>,
}

impl Scene {
    fn new(page: usize) -> Self {
        Self::themed(page, false)
    }

    fn themed(page: usize, dark: bool) -> Self {
        let mut app = Demo::new(page, dark, false);
        app.settings.swipe_back = true;
        Self {
            app,
            size: vec2(1280., 1220.),
            ctx: Context::default(),
            time: 0.,
            output: FullOutput::default(),
            native: None,
        }
    }

    fn frame(&mut self, dt: f64, events: Vec<Event>) {
        self.time += dt;
        let mut raw = match &mut self.native {
            Some(input) => input.take([1280, 1220], 1., self.time),
            None => RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                ..Default::default()
            },
        };
        raw.events.extend(events);
        self.output = self.ctx.run(raw, |ctx| self.app.show(ctx));
    }

    fn settle(&mut self) {
        self.frame(0.016, vec![]);
        self.frame(0.8, vec![]);
        self.frame(0.016, vec![]);
    }

    fn label(&self, text: &str) -> Option<Pos2> {
        self.output
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Text(t) if t.galley.text() == text => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
    }

    fn press(&mut self, pos: Pos2, pressed: bool) {
        self.frame(
            if pressed { 0.016 } else { 0.2 },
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

    fn click(&mut self, text: &str) {
        let pos = self.label(text).unwrap_or_else(|| panic!("missing {text}"));
        self.press(pos, true);
        self.press(pos, false);
    }

    fn select_sidebar(&mut self, index: usize) {
        let id = egui::Id::new("demo.glass-sidebar").with(index);
        let pos = self.ctx.read_response(id).unwrap().interact_rect.center();
        self.press(pos, true);
        self.press(pos, false);
        self.frame(0.016, vec![]);
    }

    fn drag(&mut self, start: Pos2, end: Pos2) {
        self.press(start, true);
        self.frame(0.2, vec![Event::PointerMoved(end)]);
        self.press(end, false);
        self.settle();
    }

    fn bar(&self, texture: egui::TextureId) -> Option<(usize, Rect)> {
        fn face(shape: &Shape, id: egui::TextureId, width: f32) -> Option<&egui::epaint::Mesh> {
            match shape {
                Shape::Vec(shapes) => shapes.iter().find_map(|shape| face(shape, id, width)),
                Shape::Mesh(m) if m.texture_id == id && m.calc_bounds().width() > width => Some(m),
                _ => None,
            }
        }
        let mut bars = self
            .output
            .shapes
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| {
                let m = face(&entry.shape, texture, self.size.x * 0.45)?;
                Some((i, m))
            });
        let (i, mesh) = bars.next()?;
        assert!(bars.next().is_none(), "a second bar escaped the Main layer");
        if self.app.settings.transition_style == 1 {
            for v in &mesh.vertices {
                assert!((v.uv.to_vec2() * self.size - v.pos.to_vec2()).length() < 0.001);
            }
        }
        Some((i, mesh.calc_bounds()))
    }
}

#[test]
fn settings_swipe_reveals_main_bar_below_the_outgoing_surface() {
    use crate::gpu::{NAV_DOCKED, NAV_FLOATING, NAV_GLASS};
    for (kind, texture) in [
        ("glass", NAV_GLASS),
        ("original", NAV_FLOATING),
        ("docked", NAV_DOCKED),
    ] {
        let mut s = Scene::new(4);
        s.size = vec2(360., 720.);
        s.app.navigation(kind, true).unwrap();
        s.app.link_feedback("Main notice");
        s.settle();
        let (_, rest) = s.bar(texture).unwrap();
        let notice = s.label("Main notice").unwrap();
        assert!(notice.y < rest.top());
        s.click("Theme Settings");
        s.frame(0.016, vec![]);
        s.frame(0.09, vec![]);
        assert!(s.bar(texture).unwrap().1.left() < rest.left());
        assert!((s.label("Main notice").unwrap().y - notice.y).abs() < 1.);
        s.settle();
        assert!(s.bar(texture).is_none());
        let start = pos2(24., 350.);
        let short = pos2(104., start.y);
        s.press(start, true);
        s.frame(0.2, vec![Event::PointerMoved(short)]);
        let (index, during) = s.bar(texture).unwrap();
        assert!(during.left() < rest.left());
        assert!((during.bottom() - rest.bottom()).abs() < 0.01);
        assert!(
            s.output.shapes[index + 1..].iter().any(|entry| {
                matches!(&entry.shape, Shape::Rect(r)
                if r.rect.left() > 0. && r.rect.left() < during.right()
                    && r.rect.width() >= s.size.x - 1. && r.rect.bottom() >= s.size.y
                    && r.fill.a() == 255)
            }),
            "{kind}: missing occluding surface"
        );
        s.press(short, false);
        s.settle();
        assert_eq!(s.app.settings.sub, 1);
        assert!(s.bar(texture).is_none());
        let end = pos2(308., start.y);
        s.press(start, true);
        s.frame(0.2, vec![Event::PointerMoved(end)]);
        s.press(end, false);
        assert_eq!(s.app.settings.sub, 0);
        assert!(s.bar(texture).unwrap().1.left() < rest.left());
        // A press begun on the exposed strip cannot become a tab activation
        // when the returning page settles before the corresponding release.
        s.press(rest.center(), true);
        s.frame(0.8, vec![]);
        s.press(rest.center(), false);
        s.settle();
        assert_eq!(s.app.page, 4);
        assert_eq!(s.bar(texture).unwrap().1, rest);
    }
}

#[test]
fn settings_return_remeasures_the_active_scaffold_after_resize_or_style_change() {
    use crate::gpu::{NAV_FLOATING, NAV_GLASS};
    let mut s = Scene::new(5);
    s.size = vec2(420., 840.);
    s.app.transition_style(1);
    s.app.link_feedback("Theme notice");
    s.settle();
    assert!(s.bar(NAV_GLASS).is_none());
    let notice = s.label("Theme notice").unwrap();
    s.app.settings.back();
    s.frame(0.016, vec![]);
    assert!((s.label("Theme notice").unwrap().y - notice.y).abs() < 1.);
    s.frame(0.08, vec![]);
    let (_, moving) = s.bar(NAV_GLASS).unwrap();
    s.size = vec2(960., 720.);
    s.frame(0.016, vec![]);
    assert!(s.bar(NAV_GLASS).is_none());
    s.app.navigation("original", false).unwrap();
    s.size = vec2(320., 640.);
    s.frame(0.016, vec![]);
    assert!(s.bar(NAV_GLASS).is_none());
    let (_, changed) = s.bar(NAV_FLOATING).unwrap();
    assert!(changed.bottom() < moving.bottom());
    s.settle();
    assert!(s.bar(NAV_FLOATING).unwrap().1.left() > changed.left());
}

fn reverse_settings_swipe(
    setup: impl Fn(&Context, bool),
    mut capture: impl FnMut(String, &Context, FullOutput) -> crate::Result<()>,
) -> crate::Result<()> {
    use crate::gpu::{NAV_DOCKED, NAV_FLOATING, NAV_GLASS};
    for (style, motion, dark) in [
        (0, "slide", false),
        (1, "cross", false),
        (0, "slide-dark", true),
        (1, "cross-dark", true),
    ] {
        for (kind, texture) in [
            ("glass", NAV_GLASS),
            ("original", NAV_FLOATING),
            ("docked", NAV_DOCKED),
        ] {
            let mut s = Scene::themed(5, dark);
            setup(&s.ctx, dark);
            s.size = vec2(420., 840.);
            s.app.navigation(kind, true)?;
            s.app.transition_style(style);
            let point = |x| pos2(x, 360.);
            let button = |x, pressed| Event::PointerButton {
                pos: point(x),
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let mut output = FullOutput::default();
            let mut last_edge = s.size.x;
            let mut sub = 1;
            // Release still beyond halfway (243 / 420), with the last four
            // samples travelling rapidly in the opposite direction.
            for (dt, events, stage) in [
                (0., vec![], None),
                (0.04, vec![], None),
                (
                    0.02,
                    vec![Event::PointerMoved(point(24.)), button(24., true)],
                    None,
                ),
                (0.16, vec![Event::PointerMoved(point(365.))], None),
                (0.016, vec![Event::PointerMoved(point(335.))], Some("drag")),
                (0.016, vec![Event::PointerMoved(point(305.))], None),
                (
                    0.016,
                    vec![Event::PointerMoved(point(275.)), button(275., false)],
                    Some("reverse"),
                ),
                (0.06, vec![], Some("cancel")),
                (0.9, vec![], Some("cancelled")),
                // Release at the same x after a pause. With no reverse
                // velocity this time the gesture must complete.
                (
                    0.02,
                    vec![Event::PointerMoved(point(24.)), button(24., true)],
                    None,
                ),
                (0.16, vec![Event::PointerMoved(point(275.))], None),
                (0.2, vec![button(275., false)], Some("commit")),
                (0.06, vec![], Some("progress")),
                (0.9, vec![], Some("complete")),
            ] {
                s.frame(dt, events);
                if stage == Some("commit") {
                    sub = 0;
                }
                assert_eq!(
                    (s.app.page, s.app.settings.sub),
                    (4, sub),
                    "{motion}-{kind}-{stage:?}"
                );
                if stage == Some("cancelled") {
                    assert!(s.bar(texture).is_none());
                    assert!(s.app.settings_nav.covers_main());
                    last_edge = 0.;
                } else if stage == Some("complete") {
                    assert!(!s.app.settings_nav.covers_main());
                    let (_, bar) = s.bar(texture).unwrap();
                    assert!((bar.center().x - s.size.x / 2.).abs() < 1.);
                } else if let Some(stage) = stage {
                    let (index, rect) = s.bar(texture).expect("Main must still be visible");
                    let shapes = &s.output.shapes;
                    assert!(shapes[index].clip_rect.contains(rect.center()));
                    assert_eq!(miuix::Colors::installed_in(&s.ctx).unwrap().dark, dark);
                    // Measure the uncovered strip at mid-height, away from
                    // the rounded corners and the fading outgoing content.
                    let cover = shapes[index + 1..]
                        .iter()
                        .find_map(|entry| match &entry.shape {
                            Shape::Rect(r)
                                if r.fill.a() == 255
                                    && r.rect.left() > 0.
                                    && r.rect.height() > s.size.y * 0.85
                                    && r.rect.width() > s.size.x * 0.85 =>
                            {
                                Some(r.rect.intersect(entry.clip_rect))
                            }
                            _ => None,
                        })
                        .expect("missing Theme Settings surface above Main");
                    let edge = cover.left();
                    assert!(edge > rect.left().max(0.) && edge < rect.right());
                    assert!(
                        if sub == 0 {
                            edge > last_edge
                        } else {
                            edge < last_edge
                        },
                        "{motion}-{kind}-{stage}: {last_edge} -> {edge}"
                    );
                    last_edge = edge;
                    if style == 0 {
                        let shift = (edge - s.size.x) * 0.25;
                        assert!((rect.center().x - s.size.x / 2. - shift).abs() < 1.);
                    } else if sub == 1 {
                        assert!(
                            edge < s.size.x * 0.1 && cover.top() > 0. && cover.bottom() < s.size.y
                        );
                    }
                    // The middle symbol follows its slot, including the dock's
                    // new icon row. Its mask keeps local UVs, unlike the face.
                    assert!(
                        shapes[index + 1..].iter().any(|entry| {
                            let Shape::Mesh(m) = &entry.shape else {
                                return false;
                            };
                            let center = m.calc_bounds().center();
                            matches!(m.texture_id, egui::TextureId::Managed(n) if n != 0)
                                && m.vertices.len() == 4
                                && (center.x - rect.center().x).abs() < 8.
                                && rect.contains(center)
                                && entry.clip_rect.contains(center)
                                && m.vertices.iter().any(|v| v.uv == Pos2::ZERO)
                                && m.vertices.iter().any(|v| v.uv == pos2(1., 1.))
                        }),
                        "{motion}-{kind}-{stage}: missing center icon"
                    );
                    if style == 1 {
                        let marker = |entry: &egui::epaint::ClippedShape| {
                            matches!(entry.shape, Shape::Callback(_))
                        };
                        assert!(shapes[..index].iter().any(marker));
                        assert!(shapes[index + 1..].iter().any(marker));
                    }
                    if stage == "drag" && kind == "docked" {
                        s.app.settings.nav_mode = 2;
                    }
                }
                output.append(std::mem::take(&mut s.output));
                if let Some(stage) = stage {
                    capture(
                        format!("{motion}-{kind}-{stage}.png"),
                        &s.ctx,
                        std::mem::take(&mut output),
                    )?;
                }
            }
        }
    }
    Ok(())
}

#[test]
fn settings_reverse_fling_cancels_without_leaking_the_main_bar() -> crate::Result<()> {
    reverse_settings_swipe(|_, _| {}, |_, _, _| Ok(()))
}

#[test]
fn regrabbed_settings_return_accepts_the_first_tab_tap_and_retarget() {
    use crate::gpu::{NAV_DOCKED, NAV_FLOATING, NAV_GLASS};
    for style in [0, 1] {
        for (kind, texture) in [
            ("glass", NAV_GLASS),
            ("original", NAV_FLOATING),
            ("docked", NAV_DOCKED),
        ] {
            let mut s = Scene::new(5);
            s.size = vec2(420., 840.);
            s.app.navigation(kind, true).unwrap();
            s.app.settings.nav_mode = 2;
            s.app.transition_style(style);
            s.settle();
            // Each drag alone is short of halfway. UP follows a 200 ms
            // pause, so only the sampled position can decide the result.
            for (x, sub) in [(144., 1), (214., 0)] {
                s.press(pos2(24., 360.), true);
                let end = pos2(x, 360.);
                s.frame(0.016, vec![Event::PointerMoved(end)]);
                s.press(end, false);
                assert_eq!(s.app.settings.sub, sub, "{style}/{kind} at {x}");
                assert!(s.bar(texture).is_some());
                // No settling frame: regrab the running cancellation.
            }
            // Draw the settled root exactly once, then use its first press.
            s.frame(0.6, vec![]);
            let (_, bar) = s.bar(texture).unwrap();
            for index in [3, 4] {
                let pos = bar.center() + vec2((index as f32 - 2.) * bar.width() / 5., 0.);
                s.press(pos, true);
                s.press(pos, false);
                assert_eq!(s.app.page, index, "{style}/{kind}");
            }
        }
    }
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn settings_return_frames() -> crate::Result<()> {
    let dir = std::env::var_os("MIUIX_SETTINGS_RETURN_PNG").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir)?;
    }
    let mut gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
    let generation = gpu.generation.clone();
    reverse_settings_swipe(
        |ctx, dark| {
            generation.install(ctx);
            let _ = crate::gallery::Gallery::new(ctx, dark);
        },
        |name, ctx, output| {
            if let Some(dir) = &dir {
                return gpu.snapshot(&dir.join(name), [420, 840], ctx, output);
            }
            let data = gpu.readback([420, 840], ctx, output)?;
            assert!(
                data.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255),
                "{name}"
            );
            Ok(())
        },
    )
}

#[test]
fn native_theme_drives_the_first_frame_and_reenabling_system_keeps_monet() {
    use miuix::Colors;
    use tauri_runtime_wry::tao::{event::WindowEvent, window::Theme};
    let mut s = Scene::new(5);
    s.native = Some(crate::events::Input::for_window(Some(tauri::Theme::Dark)));
    s.app.native_launch();
    s.frame(0., vec![]);
    assert_eq!(Colors::installed_in(&s.ctx), Some(Colors::fixed(true)));
    s.settle();
    s.click("Monet Dynamic Color");
    s.settle();
    assert_eq!(
        Colors::installed_in(&s.ctx),
        Some(Colors::platform_dynamic(true))
    );
    s.click("Light Mode");
    s.settle();
    assert!(!s.app.settings.follow_system);
    assert_eq!(
        Colors::installed_in(&s.ctx),
        Some(Colors::platform_dynamic(false))
    );
    s.click("Follow System");
    s.settle();
    assert!(s.app.settings.follow_system);
    assert_eq!(
        Colors::installed_in(&s.ctx),
        Some(Colors::platform_dynamic(true))
    );
    let change = WindowEvent::ThemeChanged(Theme::Light);
    assert!(s.native.as_mut().unwrap().handle(&change, 1.));
    s.settle();
    assert_eq!(
        Colors::installed_in(&s.ctx),
        Some(Colors::platform_dynamic(false))
    );
}

#[test]
fn theme_click_paints_the_selected_preview_with_the_new_roles_on_release() {
    use miuix::Colors;

    let mut s = Scene::new(5);
    for (action, expected) in [
        ("Dark Mode", Colors::fixed(true)),
        ("Monet Dynamic Color", Colors::platform_dynamic(true)),
        ("Light Mode", Colors::platform_dynamic(false)),
    ] {
        s.settle();
        s.click(action);
        // Check the release output before a later repaint can hide stale ink.
        assert_eq!(Colors::installed_in(&s.ctx), Some(expected), "{action}");
        let selected = if expected.dark {
            "Dark Mode"
        } else {
            "Light Mode"
        };
        let ink = s.output.shapes.iter().find_map(|entry| match &entry.shape {
            Shape::Text(t) if t.galley.text() == selected => Some(t.fallback_color),
            _ => None,
        });
        assert_eq!(ink, Some(expected.primary), "{action}");
    }
}

#[test]
fn single_pass_theme_change_requests_a_follow_up_frame() {
    let mut s = Scene::new(5);
    s.ctx
        .options_mut(|options| options.max_passes = 1.try_into().unwrap());
    s.settle();
    s.click("Dark Mode");
    assert!(s.ctx.has_requested_repaint());
    s.frame(0.016, vec![]);
    assert_eq!(
        miuix::Colors::installed_in(&s.ctx),
        Some(miuix::Colors::fixed(true))
    );
}

#[test]
fn dark_start_and_fixed_mode_do_not_discard_the_native_appearance() {
    for (dark, fixed, native) in [
        (true, false, tauri::Theme::Light),
        (true, true, tauri::Theme::Light),
        (false, true, tauri::Theme::Dark),
    ] {
        let mut s = Scene::new(5);
        s.native = Some(crate::events::Input::for_window(Some(native)));
        s.app = Demo::new(5, dark, false);
        if fixed {
            s.app.fixed_theme();
        }
        s.app.native_launch();
        s.settle();
        assert_eq!(s.app.settings.dark, dark);
        if !fixed {
            s.click("Follow System");
            s.settle();
        }
        assert!(!s.app.settings.follow_system);
        s.click("Follow System");
        s.settle();
        assert!(s.app.settings.follow_system);
        assert_eq!(s.app.settings.dark, native == tauri::Theme::Dark);
    }
}

#[test]
fn expanded_rail_is_excluded_and_swipe_back_follows_the_content_viewport() {
    for glass in [false, true] {
        let mut s = Scene::new(7);
        s.app.settings.glass_rail = glass;
        s.settle();
        let first = s.label("Miuix").unwrap();
        assert!(first.x > 100.);
        let from = pos2(first.x, 605.);
        let to = pos2(1150., 605.);
        s.drag(pos2(10., from.y), to);
        assert_eq!(s.app.settings.sub, 3);
        s.drag(from, from + vec2(5., 100.));
        assert_eq!(s.app.settings.sub, 3);
        let short = from + vec2(200., 0.);
        s.press(from, true);
        s.frame(0.2, vec![Event::PointerMoved(short)]);
        let during = s.label("Miuix").unwrap();
        assert!(
            (during.x - first.x - 192.).abs() < 2.,
            "glass={glass}: {during:?}"
        );
        s.press(short, false);
        s.settle();
        assert_eq!(s.app.settings.sub, 3);
        assert!((s.label("Miuix").unwrap().x - first.x).abs() < 1.);
        s.drag(from, to);
        assert_eq!(s.app.settings.sub, 2);
        s.drag(from, to);
        assert_eq!(s.app.settings.sub, 0);
        assert_eq!(s.app.page, 4);
    }
}

#[test]
fn settings_keeps_covered_lists_but_reopening_a_popped_detail_starts_at_the_top() {
    check_settings_scroll(false);
}

#[test]
fn glass_sidebar_retires_hidden_details_without_resetting_the_settings_list() {
    check_settings_scroll(true);
}

fn check_settings_scroll(sidebar: bool) {
    let mut s = Scene::new(4);
    let wide = vec2(1280., 540.);
    s.size = wide;
    if !sidebar {
        s.ctx.style_mut(|style| style.animation_time = 0.);
    }
    s.settle();
    let scroll = |s: &mut Scene, label: &str| {
        let before = s.label(label).unwrap();
        s.frame(
            0.016,
            vec![
                Event::PointerMoved(before),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -6.),
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        s.settle();
        let after = s.label(label).unwrap();
        assert!(after.y < before.y - 5.);
        (before.y, after.y)
    };
    let (_, main) = scroll(&mut s, "Theme Settings");
    s.click("Theme Settings");
    s.settle();
    let (initial, detail) = scroll(&mut s, "Follow System");
    s.size = vec2(420., 800.);
    s.settle();
    s.size = wide;
    s.settle();
    assert_eq!(s.label("Follow System").unwrap().y, detail);
    if sidebar {
        // Select Icon while the expanded glass rail can snap the pager.
        // Settings is no longer drawn, so a deferred pop would replay the
        // departed detail the next time its root becomes visible.
        s.select_sidebar(1);
        assert_eq!((s.app.page, s.app.settings.sub), (1, 0));
        assert!(!s.app.settings_nav.covers_main());
        s.size = vec2(420., 800.);
        s.settle();
        s.size = wide;
        s.settle();
        s.select_sidebar(4);
        assert_eq!(s.app.page, 4);
        assert!(s.label("Follow System").is_none());
        assert_eq!(s.label("Theme Settings").unwrap().y, main);
    } else {
        s.app.settings.back();
    }
    s.settle();
    assert_eq!(s.label("Theme Settings").unwrap().y, main);
    s.click("Theme Settings");
    s.settle();
    assert_eq!(s.label("Follow System").unwrap().y, initial);
    if sidebar {
        // The next ordinary Back still uses the configured animation.
        s.app.settings.back();
        s.frame(0.016, vec![]);
        assert!(s.app.settings_nav.covers_main());
        s.settle();
        assert!(!s.app.settings_nav.covers_main());
    }
}

#[test]
fn glass_sidebar_switches_secondary_routes_without_replaying_a_covered_page() {
    let mut s = Scene::new(7);
    s.size = vec2(1280., 800.);
    s.app.transition_style(1);
    s.settle();
    s.select_sidebar(5);
    assert!(s.app.routes.current_preferences().is_some());
    assert!(!s.app.settings_nav.covers_main());
    s.select_sidebar(4);
    assert_eq!((s.app.page, s.app.settings.sub), (4, 0));
    assert!(s.app.routes.home_active());
    assert!(s.label("Theme Settings").is_some());
    assert!(s.label("Third Party Licenses").is_none());
}

#[test]
fn settings_links_open_with_the_selected_transition_and_return_in_order() {
    for style in [1, 2] {
        let mut s = Scene::new(4);
        s.app.settings.transition_style = style;
        s.app.settings.blur = false;
        s.settle();
        for (name, target) in [("About", 2), ("Third Party Licenses", 3)] {
            s.click(name);
            assert_eq!(s.app.settings.sub, target);
            s.frame(0.016, vec![]);
            s.frame(0.09, vec![]);
            assert!(
                s.output
                    .shapes
                    .iter()
                    .any(|e| matches!(e.shape, Shape::Callback(_)))
            );
            s.settle();
        }
        for target in [2, 0] {
            s.drag(pos2(340., 600.), pos2(1150., 600.));
            assert_eq!(s.app.settings.sub, target);
        }
    }
}

#[test]
fn changing_transition_style_in_theme_settings_changes_its_own_return_motion() {
    let mut s = Scene::new(4);
    s.app.settings.transition_style = 2;
    s.settle();
    s.click("Theme Settings");
    s.settle();
    assert_eq!(s.app.settings.sub, 1);
    s.app.settings.transition_style = 0;
    let before = s.label("Follow System").unwrap();
    let end = before + vec2(200., 0.);
    s.press(before, true);
    s.frame(0.2, vec![Event::PointerMoved(end)]);
    let during = s.label("Follow System").unwrap();
    assert!((during.x - before.x - 192.).abs() < 2.);
    s.press(end, false);
    s.settle();
    assert_eq!(s.app.settings.sub, 1);
    s.drag(before, pos2(1150., before.y));
    assert_eq!(s.app.settings.sub, 0);
}

#[test]
fn a_drag_started_while_the_about_license_dialog_is_open_cannot_dismiss_about() {
    let mut s = Scene::new(6);
    s.settle();
    s.click("License");
    s.settle();
    assert!(s.label("GNU GPL v3.0").is_some());
    s.drag(pos2(340., 220.), pos2(1140., 220.));
    assert_eq!(s.app.settings.sub, 2);
}

#[test]
fn theme_and_license_respect_hidden_bars_and_disabled_swipe() {
    for (page, title) in [(5, "Theme Settings"), (7, "Third Party Licenses")] {
        let mut s = Scene::new(page);
        s.app.settings.top = false;
        s.app.settings.swipe_back = false;
        s.settle();
        assert!(s.label(title).is_none());
        s.drag(pos2(340., 230.), pos2(1140., 230.));
        assert_eq!(s.app.settings.sub, page - 4);
        s.app.settings.top = true;
        s.settle();
        assert!(s.label(title).is_some());
    }
}

#[test]
fn license_end_and_wheel_stop_at_the_same_last_card() {
    let mut scene = Scene::new(7);
    scene.settle();
    let first = scene.label("Miuix").unwrap();
    let events = |key| {
        [true, false].map(|pressed| Event::Key {
            key,
            pressed,
            physical_key: None,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
    };
    scene.frame(0.016, events(Key::End).into());
    scene.settle();
    let last = include_str!("../settings/licenses/windows.tsv")
        .lines()
        .next_back()
        .unwrap()
        .split('\t')
        .nth(1)
        .unwrap();
    let position = scene.label(last).unwrap();
    scene.frame(
        0.016,
        vec![
            Event::PointerMoved(position),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -6.),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    scene.settle();
    assert_eq!(scene.label(last), Some(position));

    scene.frame(0.016, events(Key::Home).into());
    scene.settle();
    assert_eq!(scene.label("Miuix"), Some(first));
}
