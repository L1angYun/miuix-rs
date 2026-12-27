// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{Context, Event, Frame, FullOutput, Modifiers, MouseWheelUnit, Pos2, RawInput, Shape};

struct Scene {
    page: LoadMore,
    ctx: Context,
    out: FullOutput,
    now: f64,
    size: Vec2,
    show_top: bool,
}

impl Scene {
    fn new(show_top: bool) -> Self {
        let mut scene = Self {
            page: LoadMore::default(),
            ctx: Context::default(),
            out: FullOutput::default(),
            now: 0.,
            size: vec2(420., 560.),
            show_top,
        };
        scene.step(vec![]);
        scene
    }

    fn step(&mut self, events: Vec<Event>) -> bool {
        self.now += 0.016;
        let mut back = false;
        self.out = self.ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.now),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        back = self.page.show(ui, self.show_top);
                    });
            },
        );
        back
    }

    fn wheel(&mut self, down: f32) {
        // Keep each trackpad event below egui's wheel smoothing threshold.
        let packets = (down.abs() / 7.).ceil().max(1.) as usize;
        let mut events = vec![Event::PointerMoved(pos2(200., 300.))];
        events.extend((0..packets).map(|_| Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -down / packets as f32),
            modifiers: Modifiers::NONE,
        }));
        self.step(events);
    }

    fn label(&self, label: &str) -> Option<Pos2> {
        self.out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == label => Some(t.pos),
            _ => None,
        })
    }

    fn rows(&self) -> Rect {
        self.out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Path(path) => {
                    let rect = Rect::from_points(&path.points);
                    (rect.height() > 1000.).then_some(rect)
                }
                _ => None,
            })
            .unwrap()
    }

    fn fling(&mut self) {
        let start = pos2(140., 450.);
        let end = pos2(140., 150.);
        self.step(vec![Event::PointerMoved(start)]);
        self.step(vec![button(start, true)]);
        self.step(vec![Event::PointerMoved(start.lerp(end, 0.5))]);
        self.step(vec![Event::PointerMoved(end)]);
        self.step(vec![button(end, false)]);
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn a_partial_twenty_eighth_row_triggers_one_footer_and_preserves_the_scroll_position() {
    let mut s = Scene::new(false);
    assert!(s.label(TITLE).is_none());
    assert!(s.label(HINT).is_some());
    assert!(s.label("Items: 30 · Pages loaded: 0").is_some());
    assert!(s.label("Item 1").is_some());
    assert!(s.label("Item 28").is_none());
    let rows = s.rows();
    assert_eq!(rows.left(), 12.);
    let pitch = rows.height() / 30.;
    s.wheel(rows.top() + 27. * pitch - s.size.y - 1.);
    assert!(s.label("Item 27").is_some());
    assert!(s.label("Item 28").is_none());
    assert!(s.page.deadline.is_none());
    s.wheel(2.);
    assert!(s.label("Item 28").is_some());
    let deadline = s.page.deadline.unwrap();
    assert_eq!(deadline, s.now + 0.8);
    s.wheel(220.);
    assert!(s.label("Loading more…").is_some());
    assert!(s.out.shapes.iter().any(|s| matches!(&s.shape,
        Shape::Circle(c) if c.radius == 8. && c.stroke.width == 4.)));
    assert!(s.page.motion.over < 0.);
    let offset = s.page.motion.scroll;
    s.now = deadline - 0.017;
    s.step(vec![]);
    assert_eq!(s.page.deadline, Some(deadline));
    assert_eq!(s.page.pages, 0);
    s.step(vec![]);
    assert_eq!(s.page.count(), 50);
    assert!(s.page.deadline.is_none());
    assert!(s.label("Loading more…").is_none());
    assert!(s.label("Item 31").is_some());
    assert_eq!(s.page.motion.scroll, offset);
    assert!(s.page.motion.over < 0.);
    s.wheel(-3000.);
    assert!(s.label("Items: 50 · Pages loaded: 1").is_some());
}

#[test]
fn another_fling_after_a_bounce_reaches_the_next_page() {
    let mut s = Scene::new(false);
    s.fling();
    let released = s.page.motion.scroll;
    s.step(vec![]);
    assert!(s.page.motion.scroll > released);
    let mut overscrolled = false;
    for _ in 0..80 {
        s.step(vec![]);
        overscrolled |= s.page.motion.over < -1.;
    }
    assert!(overscrolled);
    assert_eq!(s.page.pages, 1);
    assert_eq!(s.page.motion.over, 0.);
    let before = s.page.motion.scroll;
    s.fling();
    let released = s.page.motion.scroll;
    assert!(released > before);
    s.step(vec![]);
    assert!(s.page.motion.scroll > released);
    for _ in 0..80 {
        s.step(vec![]);
    }
    assert_eq!(s.page.pages, 2);
    assert_eq!(s.page.count(), 70);
}

#[test]
fn leaving_the_threshold_while_loading_neither_cancels_nor_restarts_the_deadline() {
    let mut s = Scene::new(false);
    s.wheel(1200.);
    let deadline = s.page.deadline.unwrap();
    s.wheel(-400.);
    s.wheel(400.);
    assert_eq!(s.page.deadline, Some(deadline));
    s.wheel(-400.);
    let scroll = s.page.motion.scroll;
    for _ in 0..120 {
        s.step(vec![]);
    }
    assert_eq!(s.page.count(), 50);
    assert_eq!(s.page.motion.scroll, scroll);
    assert_eq!(s.page.deadline, None);
}

#[test]
fn the_header_consumes_scroll_once_and_back_is_only_active_when_visible() {
    let mut s = Scene::new(true);
    assert!(s.label(TITLE).is_some());
    let initial = s.label("Item 1").unwrap().y;
    s.wheel(24.);
    s.step(vec![]);
    let moved = initial - s.label("Item 1").unwrap().y;
    assert!((moved - 24.).abs() < 0.1, "shift was {moved}");
    let back = pos2(36., 26.);
    assert!(!s.step(vec![Event::PointerMoved(back), button(back, true)]));
    assert!(s.step(vec![button(back, false)]));
    s.show_top = false;
    s.step(vec![]);
    assert!(s.label(TITLE).is_none());
    assert!(!s.step(vec![button(back, true), button(back, false)]));
}

#[test]
fn a_touch_starts_at_its_own_origin_and_cancel_cannot_launch_a_fling() {
    let mut s = Scene::new(false);
    s.step(vec![Event::PointerMoved(pos2(160., 460.))]);
    let touch = |phase, pos| Event::Touch {
        device_id: egui::TouchDeviceId(2),
        id: egui::TouchId(3),
        phase,
        pos,
        force: None,
    };
    let start = pos2(160., 300.);
    s.step(vec![
        touch(egui::TouchPhase::Start, start),
        Event::PointerMoved(start),
        button(start, true),
    ]);
    assert_eq!(s.page.motion.scroll, 0.);
    let end = pos2(160., 220.);
    s.step(vec![
        touch(egui::TouchPhase::Move, end),
        Event::PointerMoved(end),
    ]);
    assert_eq!(s.page.motion.scroll, 80.);
    s.step(vec![touch(egui::TouchPhase::Cancel, end)]);
    s.step(vec![button(end, false)]);
    for _ in 0..8 {
        s.step(vec![]);
    }
    assert_eq!(s.page.motion.scroll, 80.);
}

#[test]
fn dragging_back_from_the_upper_bounce_spends_stretch_before_scrolling() {
    let mut s = Scene::new(false);
    let start = pos2(180., 260.);
    s.step(vec![Event::PointerMoved(start), button(start, true)]);
    let pull = start + vec2(0., 70.);
    s.step(vec![Event::PointerMoved(pull)]);
    assert_eq!(s.page.motion.scroll, 0.);
    assert!((s.page.motion.over - 61.61458).abs() < 0.01);
    s.step(vec![Event::PointerMoved(pull - vec2(0., 32.))]);
    assert_eq!(s.page.motion.scroll, 0.);
    s.step(vec![Event::PointerMoved(start - vec2(0., 30.))]);
    assert!((s.page.motion.scroll - 30.).abs() < 0.01);
    assert!(s.page.motion.over.abs() < 0.01);
}
