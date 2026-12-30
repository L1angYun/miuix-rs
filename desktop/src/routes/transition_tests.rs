// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Exercise the actual page tree, hit testing and handoff to the compositor.
//! Resolve the control positions with the font and layout used by the demo.

use super::*;
use egui::{
    Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Shape, TouchDeviceId,
    TouchId, TouchPhase, pos2,
};

type Target = (&'static str, usize);
const SINGLE: Target = ("Push another Navigation page", 0);
const TRIPLE: Target = ("Push three pages at once", 0);
const POP_ALL: Target = ("Pop all Navigation pages", 0);
const BAR: Target = ("Push another Navigation page", 1);
const CARD: Target = ("Title", 0);
const CIRCLE: Target = ("Title", 1);
const STAR: Target = ("Title", 2);
const BACK: Pos2 = pos2(32., 30.);

struct Screen {
    ctx: Context,
    routes: Routes,
    time: f64,
    finger: u64,
    layout: FullOutput,
    size: Vec2,
}

impl Screen {
    fn new() -> Self {
        Self::at("Navigation test", vec2(420., 840.))
    }

    fn at(route: &'static str, size: Vec2) -> Self {
        let mut s = Self {
            ctx: Context::default(),
            routes: Routes::default(),
            time: 0.,
            finger: 0,
            layout: FullOutput::default(),
            size,
        };
        s.routes.open(route).unwrap();
        s.layout = s.wait(0.);
        s
    }

    fn frame(&mut self, seconds: f64, events: Vec<Event>) -> FullOutput {
        self.time += seconds;
        self.ctx.run(
            RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            },
            |ctx| {
                Palette::LIGHT.apply(ctx);
                self.routes.show(ctx, Palette::LIGHT);
            },
        )
    }

    fn wait(&mut self, seconds: f64) -> FullOutput {
        self.frame(seconds, vec![])
    }

    // Native touch backends also send pointer events for the primary finger.
    fn touch(&mut self, seconds: f64, pos: Pos2, phase: TouchPhase) -> FullOutput {
        if phase == TouchPhase::Start {
            self.finger += 1;
        }
        let mut events = vec![Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(self.finger),
            phase,
            pos,
            force: None,
        }];
        if matches!(phase, TouchPhase::Start | TouchPhase::Move) {
            events.push(Event::PointerMoved(pos));
        }
        if matches!(phase, TouchPhase::Start | TouchPhase::End) {
            events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: phase == TouchPhase::Start,
                modifiers: Modifiers::NONE,
            });
        }
        if phase == TouchPhase::End {
            events.push(Event::PointerGone);
        }
        self.frame(seconds, events)
    }

    fn position(&self, target: Target) -> Pos2 {
        snapshots::target(&self.layout, target.0, target.1)
            .unwrap_or_else(|| panic!("Missing navigation control {target:?}"))
    }

    fn tap(&mut self, target: Target) -> FullOutput {
        self.tap_at(self.position(target))
    }

    fn tap_at(&mut self, pos: Pos2) -> FullOutput {
        self.touch(0.016, pos, TouchPhase::Start);
        self.touch(0.016, pos, TouchPhase::End)
    }

    fn wheel(&mut self, delta: f32) {
        self.frame(
            0.02,
            vec![
                Event::PointerMoved(pos2(200., 400.)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., delta),
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }

    fn escape(&mut self) {
        let events = [true, false].map(|pressed| Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        self.frame(0.016, events.into());
    }

    fn phase(&self) -> NavPhase {
        self.routes.display.driver().phase()
    }

    fn current(&self) -> Id {
        self.routes.display.current_id().unwrap()
    }
}

#[test]
fn a_fresh_back_immediately_after_dialog_dismissal_reaches_the_live_route() {
    for label in [
        "Standard overlay dialog",
        "Standard dialog in a separate window",
    ] {
        let mut scene = Screen::at("Dialog", vec2(420., 860.));
        scene.layout = scene.wait(0.1);
        scene.tap((label, 0));
        scene.wait(0.016);
        scene.wait(1.);
        assert!(scene.ctx.memory(|m| m.top_modal_layer().is_some()));
        scene.escape();
        assert_eq!(scene.routes.current_route(), "Dialog");

        // One fresh physical press in the very next frame, while the
        // recorded dialog is still fading. Both aliases must be consumed.
        scene.frame(
            0.016,
            vec![
                Event::Key {
                    key: Key::BrowserBack,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: pos2(40., 40.),
                    button: PointerButton::Extra1,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert_eq!(scene.routes.current_route(), "Home", "{label}");
        assert!(!scene.ctx.input(|i| i.key_pressed(Key::BrowserBack)));
    }
}

#[test]
fn component_headers_follow_appearance_and_collapse_to_a_pinned_wide_row() {
    for (route, label) in [
        ("Preferences", "SwitchPreference"),
        ("Slider", "Range Slider"),
        ("Texture Blur", "Settings"),
        (NESTED_ROUTE, "Back semantics"),
        ("Navigation test", "Continuous depth"),
    ] {
        let mut s = Screen::at(route, vec2(420., 840.));
        let y = |out: &FullOutput| {
            snapshots::target(out, label, 0)
                .unwrap_or_else(|| panic!("Missing {label} on {route}"))
                .y
        };
        let expanded = y(&s.layout);
        s.routes.show_top_app_bar = false;
        let hidden = y(&s.wait(0.02));
        assert!(expanded - hidden > 64., "{route}: {expanded} vs {hidden}");
        s.size = vec2(920., 720.);
        let wide_hidden = y(&s.wait(0.02));
        s.routes.show_top_app_bar = true;
        // PageUtils uses TopAppBar(expandable = false) on wide layouts.
        // Its 4dp bottom padding remains even without a large title.
        for (glass, height) in [(true, 64.), (false, 64.)] {
            s.routes.glass_top = glass;
            let delta = y(&s.wait(0.02)) - wide_hidden;
            assert!(
                (delta - height).abs() < 1.,
                "{route}, glass={glass}: {delta}"
            );
        }
    }
}

#[test]
fn wheel_settles_the_title_at_either_end_and_rotation_preserves_list_distance() {
    let mut s = Screen::new();
    let y = |out: &FullOutput| snapshots::target(out, "Continuous depth", 0).unwrap().y;
    let expanded = y(&s.layout);
    s.routes.show_top_app_bar = false;
    let hidden = y(&s.wait(0.02));
    s.routes.show_top_app_bar = true;
    let collapsed = hidden + 64.;
    let travel = expanded - collapsed;
    s.wait(0.02);
    for (fraction, end) in [(0.3, expanded), (0.7, collapsed)] {
        s.wheel(-travel * fraction);
        for _ in 0..3 {
            s.wait(0.03);
        }
        let mid = y(&s.wait(0.03));
        assert!(
            collapsed < mid && mid < expanded,
            "{collapsed} {mid} {expanded}"
        );
        for _ in 0..14 {
            s.wait(0.04);
        }
        assert!((y(&s.wait(0.03)) - end).abs() < 1.);
    }
    s.wheel(-22.);
    for _ in 0..10 {
        s.wait(0.05);
    }
    let scrolled = y(&s.wait(0.03));
    assert!(scrolled < collapsed - 20.);
    s.size = vec2(920., 720.);
    assert!((y(&s.wait(0.03)) - scrolled).abs() < 1.);
    s.size = vec2(420., 840.);
    assert!((y(&s.wait(0.03)) - scrolled).abs() < 1.);
}

#[test]
fn scrolling_under_the_header_applies_only_its_own_blur_and_blocks_click_through() {
    use egui::{TextureId, epaint::Primitive};

    for (glass, blur) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut s = Screen::at("Navigation test", vec2(420., 510.));
        s.routes.glass_top = glass;
        s.routes.blur = blur;
        let initial = s.wait(0.02);
        let y = snapshots::target(&initial, SINGLE.0, 0).unwrap().y;
        s.wheel(34. - y);
        for _ in 0..12 {
            s.wait(0.05);
        }
        let out = s.wait(0.05);
        let covered = snapshots::target(&out, SINGLE.0, 0).unwrap();
        assert!(covered.y < 60., "{covered:?}");
        let draws = s.ctx.tessellate(out.shapes.clone(), out.pixels_per_point);
        let uses = |id| {
            draws
                .iter()
                .any(|p| matches!(&p.primitive, Primitive::Mesh(m) if m.texture_id == id))
        };
        assert_eq!(uses(crate::gpu::NAV_BLUR), !glass && blur);
        assert_eq!(uses(TextureId::User(u64::MAX - 3)), glass && blur);
        assert_eq!(uses(TextureId::User(u64::MAX - 1)), glass && blur);
        let preview = out.shapes.iter().find_map(|s| {
            let Shape::Callback(c) = &s.shape else {
                return None;
            };
            c.callback.downcast_ref::<crate::effects::Preview>()
        });
        assert_eq!(preview.is_some(), glass && blur);
        if let Some(p) = preview {
            assert_eq!(
                (p.config.direction, p.config.radius, p.config.curve),
                (0, 20., 1.)
            );
        }
        s.tap_at(covered);
        assert_eq!(s.routes.nav.back_stack.len(), 2);
        s.tap_at(BACK);
        assert_eq!(s.routes.nav.back_stack.len(), 1);
    }
}

// Incoming content and the replay of the moving trigger follow the first
// GPU group marker. Only count the original source page underneath them.
fn underneath(out: &FullOutput, label: &str) -> usize {
    out.shapes
        .iter()
        .take_while(|s| !matches!(s.shape, Shape::Callback(_)))
        .filter(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == label))
        .count()
}

fn groups(out: &FullOutput) -> usize {
    out.shapes
        .iter()
        .filter(|s| matches!(s.shape, Shape::Callback(_)))
        .count()
        / 2
}

#[test]
fn expansion_detail_deep_link_keeps_the_navigation_parent_and_depth() {
    let mut screen = Screen::at("Expansion detail", vec2(420., 840.));
    assert_eq!(underneath(&screen.layout, "Navigate Test 2"), 1);
    assert_eq!(screen.routes.nav.current(), Some(&"Expansion detail"));
    assert!(screen.routes.anchors.is_empty());
    screen.escape();
    assert_eq!(underneath(&screen.wait(0.6), "Navigate Test 1"), 1);
    screen.escape();
    assert_eq!(screen.routes.nav.current(), Some(&"Home"));
}

#[test]
fn expansion_hands_off_each_shape_and_restores_the_original_on_return() {
    let mut s = Screen::new();
    let first = s.current();
    let mut anchors = std::collections::HashSet::new();
    for point in [BAR, CARD, CIRCLE, STAR] {
        let label = if point == BAR {
            "Push another Navigation page"
        } else {
            "Title"
        };
        let total = if point == BAR { 2 } else { 3 };
        let click = s.tap(point);
        assert_eq!(
            s.routes.nav.current(),
            Some(&"Expansion detail"),
            "{point:?}"
        );
        assert_eq!(underneath(&click, label), total);
        let zero = s.wait(0.016);
        assert_eq!(underneath(&zero, label), total);
        assert_eq!(s.phase(), NavPhase::Programmatic);
        let detail = s.current();
        let source = &s.routes.anchors[&detail];
        assert!(anchors.insert(source.anchor));
        assert!(source.bounds.full.contains(s.position(point)));
        match &source.shape {
            NavSourceShape::Corners(corners) => {
                assert!(point == BAR || point == CARD);
                assert_eq!(*corners, [16.; 4]);
                assert_eq!(
                    source.bounds.full.width(),
                    if point == BAR { 396. } else { 104. }
                );
            }
            NavSourceShape::Circle => assert_eq!(point, CIRCLE),
            NavSourceShape::Polygon(points) => {
                assert_eq!(point, STAR);
                assert_eq!(points.len(), 10);
            }
        }
        let moving = s.wait(0.064);
        assert!(groups(&moving) > 0);
        assert_eq!(underneath(&moving, label), total - 1);
        let settled = s.wait(0.6);
        assert_eq!(s.phase(), NavPhase::Idle);
        assert_eq!(underneath(&settled, "Navigate Test 2"), 1);
        s.escape();
        assert_eq!(s.current(), first);
        let leaving = s.wait(0.13);
        assert!(groups(&leaving) > 0);
        assert!(s.routes.pages.contains_key(&detail));
        let restored = s.wait(0.6);
        assert_eq!(underneath(&restored, label), total);
        assert_eq!(underneath(&restored, "Navigate Test 1"), 1);
        assert!(!s.routes.pages.contains_key(&detail));
        assert!(s.routes.anchors.is_empty());
    }
}

#[test]
fn three_pushes_share_a_transition_and_pop_all_returns_to_home() {
    let mut s = Screen::new();
    let first = s.current();
    s.tap(TRIPLE);
    assert_eq!(s.routes.nav.back_stack.len(), 5);
    s.wait(0.016);
    assert!(s.routes.display.blocks_input());
    assert!(s.routes.anchors.is_empty());
    let moving = s.wait(0.065);
    assert_eq!(groups(&moving), 0);
    assert!(s.routes.display.driver().depth() > 1.);
    let end = s.wait(0.6);
    assert_eq!(underneath(&end, "Navigate Test 4"), 1);
    let fourth = s.current();
    assert_ne!(first, fourth);
    s.tap_at(BACK);
    s.wait(0.016);
    assert_ne!(s.current(), fourth);
    assert!(s.routes.pages.contains_key(&fourth));
    let third = s.wait(0.6);
    assert_eq!(underneath(&third, "Navigate Test 3"), 1);
    assert!(!s.routes.pages.contains_key(&fourth));
    let third_id = s.current();
    s.tap(POP_ALL);
    assert_eq!(s.routes.nav.back_stack, ["Home"]);
    s.wait(0.016);
    assert!(s.routes.pages.contains_key(&third_id));
    s.wait(0.12);
    assert_eq!(s.phase(), NavPhase::Programmatic);
    assert!(!s.routes.pages.contains_key(&third_id));
    assert!(s.routes.pages.contains_key(&first));
    s.wait(0.6);
    assert_eq!(s.phase(), NavPhase::Idle);
    assert!(s.routes.pages.is_empty());
}

#[test]
fn cancelled_swipe_keeps_the_star_destination_then_a_committed_swipe_releases_it() {
    let mut s = Screen::new();
    let first = s.current();
    s.tap(STAR);
    s.wait(0.016);
    s.wait(0.6);
    let detail = s.current();
    let anchor = s.routes.anchors[&detail].anchor;
    for (x, commit) in [(120., false), (336., true)] {
        s.touch(0.016, pos2(12., 620.), TouchPhase::Start);
        let drag = s.touch(0.2, pos2(x, 635.), TouchPhase::Move);
        assert_eq!(s.phase(), NavPhase::Gesture);
        assert!(s.routes.display.blocks_input());
        assert!(groups(&drag) > 0);
        assert_eq!(s.current(), detail);
        // Hold still before lifting so only drag distance decides the outcome.
        s.touch(0.2, pos2(x, 635.), TouchPhase::End);
        assert_eq!(
            s.phase(),
            if commit {
                NavPhase::Commit
            } else {
                NavPhase::Cancel
            }
        );
        assert!(s.routes.pages.contains_key(&detail));
        assert_eq!(s.routes.anchors[&detail].anchor, anchor);
        if !commit {
            assert!(s.routes.display.blocks_input());
            s.tap(TRIPLE);
            assert_eq!(s.routes.nav.back_stack.len(), 3);
        }
        let settled = s.wait(0.9);
        assert_eq!(s.phase(), NavPhase::Idle);
        assert!(!s.routes.display.blocks_input());
        if commit {
            assert_eq!(s.current(), first);
            assert_eq!(underneath(&settled, "Title"), 3);
            assert!(!s.routes.pages.contains_key(&detail));
            assert!(s.routes.anchors.is_empty());
        } else {
            assert_eq!(s.current(), detail);
            assert_eq!(s.routes.nav.current(), Some(&"Expansion detail"));
            assert_eq!(s.routes.anchors[&detail].anchor, anchor);
        }
    }
}

#[test]
fn cancelled_offscreen_return_rechecks_the_star_on_the_next_back() {
    let mut s = Screen::new();
    s.tap(STAR);
    s.wait(0.016);
    s.wait(0.6);
    let detail = s.current();
    let anchor = s.routes.anchors[&detail].anchor;

    // Start with the source clipped out. Making it visible mid-gesture
    // must not replace the fallback while this attempt is still active.
    let full = s.size;
    s.size.y = 240.;
    s.wait(0.016);
    s.touch(0.016, pos2(12., 200.), TouchPhase::Start);
    s.touch(0.2, pos2(120., 200.), TouchPhase::Move);
    assert_eq!(s.phase(), NavPhase::Gesture);
    assert!(s.routes.lifecycle.state(detail).is_some());
    s.size = full;
    s.wait(0.016);
    assert!(
        s.routes
            .lifecycle
            .return_bounds(detail, anchor, true, None)
            .is_none()
    );
    s.touch(0.2, pos2(120., 200.), TouchPhase::End);
    assert_eq!(s.phase(), NavPhase::Cancel);
    s.wait(0.9);
    assert_eq!(s.current(), detail);
    assert_eq!(s.phase(), NavPhase::Idle);
    assert_eq!(s.routes.anchors[&detail].anchor, anchor);

    // The second attempt now has a live trigger. A stale centered
    // fallback would reject its measurement until the page unloads.
    s.escape();
    let landing = s
        .routes
        .lifecycle
        .return_bounds(detail, anchor, true, None)
        .unwrap();
    assert!(landing.full.contains(s.position(STAR)));
}

#[test]
fn tab_cannot_reactivate_a_covered_editor_during_push_or_a_shielded_pop() {
    for style in [0, 1] {
        let ctx = Context::default();
        let mut routes = Routes {
            style,
            ..Default::default()
        };
        let home = Id::new("home-editor");
        let mut value = String::new();
        let mut draw = |routes: &mut Routes, time, typing| {
            let events = if typing {
                let mut events = [true, false]
                    .map(|pressed| Event::Key {
                        key: Key::Tab,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    })
                    .to_vec();
                events.push(Event::Text("a".into()));
                events
            } else {
                vec![]
            };
            let mut painted = false;
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    routes.present(ctx, Palette::LIGHT, |_| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let hit = ui.add(egui::TextEdit::singleline(&mut value).id(home));
                            assert!(hit.enabled());
                            if typing {
                                assert!(!hit.has_focus());
                                assert!(!hit.changed());
                            }
                            painted = true;
                        });
                    });
                },
            );
            if typing {
                assert!(painted);
                assert_ne!(ctx.memory(|m| m.focused()), Some(home));
            }
        };
        draw(&mut routes, 0., false);
        ctx.memory_mut(|m| m.request_focus(home));
        routes.open("Navigation test").unwrap();
        draw(&mut routes, 0.1, false);
        draw(&mut routes, 0.18, true);
        draw(&mut routes, 0.8, false);
        routes.block_input = true;
        routes.return_to_main();
        draw(&mut routes, 0.9, false);
        draw(&mut routes, 0.98, true);
        assert!(value.is_empty());
    }
}

#[test]
fn covered_home_preserves_tab_text_ime_and_modified_mouse_input_for_the_foreground() {
    use egui::{ImeEvent, TextEdit};
    let ctx = Context::default();
    let mut routes = Routes::default();
    let mut old = String::new();
    let mut current = String::new();
    let editor = Id::new("foreground-editor");
    let covered = Id::new("background-editor");
    let mut target = Pos2::ZERO;
    for step in 0..5 {
        let modifiers = if step == 4 {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        let button = |pressed| Event::PointerButton {
            pos: target,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        let events = match step {
            0 => [true, false]
                .map(|pressed| Event::Key {
                    key: Key::Tab,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                })
                .into(),
            1 => vec![Event::Text("x".into())],
            2 => vec![
                Event::Ime(ImeEvent::Enabled),
                Event::Ime(ImeEvent::Preedit("zi".into())),
            ],
            3 => vec![Event::Ime(ImeEvent::Commit("字".into()))],
            _ => vec![Event::PointerMoved(target), button(true), button(false)],
        };
        let _ = ctx.run(
            RawInput {
                events: events.clone(),
                modifiers,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    routes.paint_covered_home(ctx, |_| {
                        assert!(ui.input(|i| i.events.is_empty()
                            && i.raw.events.is_empty()
                            && i.modifiers.is_none()
                            && i.raw.modifiers.is_none()
                            && !i.pointer.any_pressed()));
                        // A controlled search bar can request focus a frame
                        // after expanding, when the new route already owns it.
                        if step > 0 {
                            ui.memory_mut(|m| m.request_focus(covered));
                        }
                        let hit = ui.add(TextEdit::singleline(&mut old).id(covered));
                        assert!(hit.enabled() && !hit.changed());
                    });
                    assert!(ctx.output(|o| o.ime.is_none()));
                    ui.input(|i| {
                        assert_eq!(i.events, events);
                        assert_eq!(i.raw.events, events);
                        assert_eq!(i.modifiers, modifiers);
                        assert_eq!(i.raw.modifiers, modifiers);
                    });
                    let hit = ui.add(TextEdit::singleline(&mut current).id(editor));
                    assert!(hit.has_focus());
                    target = hit.rect.center();
                    if step == 4 {
                        assert!(hit.clicked());
                    }
                });
            },
        );
        assert_eq!(ctx.memory(|m| m.focused()), Some(editor));
        assert!(old.is_empty());
    }
    assert_eq!(current, "x字");
}

#[test]
fn covered_home_keeps_horizontal_wheel_available_to_the_opening_route() {
    let ctx = Context::default();
    let mut app = crate::demo::Demo::new(0, false, false);
    let draw = |app: &mut crate::demo::Demo, time, events| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| app.show(ctx),
        );
    };
    draw(&mut app, 0., vec![]);
    assert!(app.routes.home_gestures_enabled());
    app.routes.open("Overscroll + Load More Test").unwrap();
    draw(&mut app, 0.1, vec![]);
    draw(
        &mut app,
        0.28,
        vec![
            Event::PointerMoved(pos2(300., 360.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(-6., 0.),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert_eq!(app.routes.display.layers().count(), 2);
    assert!(!app.routes.home_gestures_enabled());
    assert_eq!(ctx.input(|i| i.raw_scroll_delta.x), -6.);
}

#[test]
fn home_horizontal_gestures_resume_only_when_unshielded_and_interactive() {
    for block in [false, true] {
        let mut s = Screen::new();
        s.routes.block_input = block;
        assert!(!s.routes.home_gestures_enabled());
        s.escape();
        s.wait(0.08);
        assert_eq!(s.phase(), NavPhase::Programmatic);
        assert_eq!(s.routes.home_gestures_enabled(), !block);
        s.wait(0.6);
        assert!(s.routes.home_gestures_enabled());
    }
}

#[test]
fn transition_shield_blocks_a_second_push_on_the_newly_revealed_page() {
    for (style, block) in [(0, false), (0, true), (1, false), (1, true)] {
        let mut s = Screen::new();
        s.routes.style = style;
        s.routes.block_input = block;
        s.tap(SINGLE);
        s.wait(0.016);
        s.wait(0.6);
        assert_eq!(s.routes.nav.back_stack.len(), 3);
        s.escape();
        s.wait(0.065);
        assert_eq!(s.phase(), NavPhase::Programmatic);
        assert_eq!(s.routes.nav.back_stack.len(), 2);
        s.tap(SINGLE);
        assert_eq!(s.routes.nav.back_stack.len(), if block { 2 } else { 3 });
        if block {
            s.wait(0.6);
            s.tap(SINGLE);
            assert_eq!(s.routes.nav.back_stack.len(), 3);
        }
    }
}

#[test]
fn a_push_above_an_expansion_uses_the_new_top_clock_in_both_directions() {
    let mut s = Screen::new();
    s.routes.style = 1;
    s.tap(STAR);
    s.wait(0.016);
    let expansion = s.current();
    assert!(s.routes.anchors.contains_key(&expansion));
    s.wait(0.075);
    let expansion_depth = 1. + miuix::nav::nav_settle(0.075 / 0.5);
    assert!((s.routes.display.driver().depth() - expansion_depth).abs() < 0.0001);
    s.wait(0.5);
    s.tap(SINGLE);
    s.wait(0.016);
    assert_ne!(s.current(), expansion);
    assert!(s.routes.display.cross_activity);
    let progress = miuix::nav::cross_activity_easing(0.075 / miuix::nav::CROSS_ACTIVITY_DURATION);
    s.wait(0.075);
    assert!((s.routes.display.driver().depth() - (2. + progress)).abs() < 0.0001);
    s.wait(0.38);
    assert_eq!(s.phase(), NavPhase::Idle);
    s.escape();
    assert_eq!(s.current(), expansion);
    s.wait(0.075);
    assert!((s.routes.display.driver().depth() - (3. - progress)).abs() < 0.0001);
    s.wait(0.38);
    assert_eq!(s.phase(), NavPhase::Idle);
    s.escape();
    s.wait(0.075);
    let leaving = 2. - miuix::nav::nav_settle(0.075 / 0.5);
    assert!((s.routes.display.driver().depth() - leaving).abs() < 0.0001);
}

#[test]
fn expansion_style_captures_the_top_corners_of_the_single_push() {
    let mut s = Screen::new();
    s.routes.style = 2;
    s.tap(SINGLE);
    s.wait(0.016);
    let source = &s.routes.anchors[&s.current()];
    assert!(matches!(source.shape, NavSourceShape::Corners(r) if r == [16., 16., 0., 0.]));
    let moving = s.wait(0.08);
    assert!(groups(&moving) > 0);
    assert_eq!(underneath(&moving, "Single push (animatedTop N -> N+1)"), 0);
    assert_eq!(underneath(&moving, "Push three pages at once"), 1);
}

#[test]
fn settings_apply_aosp_and_input_options_to_the_next_navigation() {
    use crate::demo::Demo;
    let ctx = Context::default();
    let mut app = Demo::new(5, false, false);
    let mut time = 0.;
    let mut frame = |app: &mut Demo, seconds: f64, pointer: Option<(Pos2, bool)>| {
        time += seconds;
        let events = pointer.map_or_else(Vec::new, |(pos, pressed)| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ]
        });
        ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 1800.))),
                events,
                ..Default::default()
            },
            |ctx| app.show(ctx),
        )
    };
    let mut out = frame(&mut app, 0., None);
    for label in [
        "Transition Style",
        "AOSP",
        "Enable Corner Clip",
        "Enable Dim",
        "Block Input During Transition",
        "Enable Swipe Back",
    ] {
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing setting {label}"));
        frame(&mut app, 0.016, Some((pos, true)));
        frame(&mut app, 0.016, Some((pos, false)));
        let mut remaining = 0.6;
        if matches!(label, "Transition Style" | "AOSP") {
            assert_eq!(egui::Popup::is_any_open(&ctx), label == "Transition Style");
            // A glass preference mounts, publishes its target and samples
            // animation time zero on separate frames. Keep the same 600 ms
            // budget, but service those repaints before skipping ahead.
            for _ in 0..3 {
                assert!(ctx.has_requested_repaint(), "stalled menu after {label}");
                frame(&mut app, 0.016, None);
                remaining -= 0.016;
            }
        }
        frame(&mut app, remaining, None);
        out = frame(&mut app, 0.016, None);
    }
    assert_eq!(app.routes.style, 1);
    assert!(!app.routes.corner_clip && !app.routes.dim);
    assert!(app.routes.block_input && app.routes.swipe_back);
    app.routes.open("Navigation test").unwrap();
    frame(&mut app, 0.016, None);
    let moving = frame(&mut app, 0.2, None);
    assert!(app.routes.display.cross_activity);
    assert!(groups(&moving) > 0);
    assert_eq!(app.routes.display.driver().phase(), NavPhase::Programmatic);
    frame(&mut app, 0.26, None);
    assert_eq!(app.routes.display.driver().phase(), NavPhase::Idle);
}

#[test]
fn a_moving_page_keeps_enabled_label_colors_and_a_fixed_backdrop() {
    let mut screen = Screen::new();
    let label = |out: &FullOutput| {
        out.shapes
            .iter()
            .find_map(|c| match &c.shape {
                Shape::Text(t) if t.galley.text() == "Component expansion" => {
                    Some(t.fallback_color)
                }
                _ => None,
            })
            .unwrap()
    };
    let before = label(&screen.wait(0.02));
    screen.routes.style = 1;
    screen.tap(SINGLE);
    screen.wait(0.02);
    let moving = screen.wait(0.08);
    assert_eq!(label(&moving), before);
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(420., 840.));
    assert!(moving.shapes.iter().take_while(|s|!matches!(s.shape,Shape::Callback(_)))
        .any(|s|matches!(&s.shape,Shape::Rect(r) if r.rect==bounds && r.fill==Palette::LIGHT.surface)));
}
