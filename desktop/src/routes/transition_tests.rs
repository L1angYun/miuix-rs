// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Exercise the actual page tree, hit testing and handoff to the compositor.
//! Coordinates are logical points on the 420 × 840 desktop sample viewport.

use super::*;
use egui::{
    Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Shape, TouchDeviceId,
    TouchId, TouchPhase, pos2,
};

const SINGLE: Pos2 = pos2(180., 125.);
const TRIPLE: Pos2 = pos2(180., 196.);
const POP_ALL: Pos2 = pos2(180., 266.);
const BAR: Pos2 = pos2(180., 390.);
const CARD: Pos2 = pos2(64., 492.);
const CIRCLE: Pos2 = pos2(180., 492.);
const STAR: Pos2 = pos2(296., 492.);
const BACK: Pos2 = pos2(32., 30.);

struct Screen {
    ctx: Context,
    routes: Routes,
    time: f64,
    finger: u64,
}

impl Screen {
    fn new() -> Self {
        let mut s = Self {
            ctx: Context::default(),
            routes: Routes::default(),
            time: 0.,
            finger: 0,
        };
        s.routes.open("Navigation test").unwrap();
        s.wait(0.);
        s
    }

    fn frame(&mut self, seconds: f64, events: Vec<Event>) -> FullOutput {
        self.time += seconds;
        self.ctx.run(
            RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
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

    fn tap(&mut self, pos: Pos2) -> FullOutput {
        self.touch(0.016, pos, TouchPhase::Start);
        self.touch(0.016, pos, TouchPhase::End)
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
        assert!(source.bounds.full.contains(point));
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
    s.tap(BACK);
    s.wait(0.016);
    assert_ne!(s.current(), fourth);
    assert!(s.routes.pages.contains_key(&fourth));
    let third = s.wait(0.6);
    assert_eq!(underneath(&third, "Navigate Test 3"), 1);
    assert!(!s.routes.pages.contains_key(&fourth));
    s.tap(POP_ALL);
    assert_eq!(s.routes.nav.back_stack, ["Home"]);
    s.wait(0.016);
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
fn transition_shield_blocks_a_second_push_on_the_newly_revealed_page() {
    for block in [false, true] {
        let mut s = Screen::new();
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
        frame(&mut app, 0.6, None);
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
