// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

// Mirror MainPagerState's feedback loop: each frame reads the selection
// that the previous update returned unless a navigation item changed it.
struct Tabs {
    ctx: Context,
    pager: PagerState,
    selected: usize,
    mode: PagerGesture,
    now: f64,
}

impl Tabs {
    fn new(page: usize) -> Self {
        Self {
            ctx: Context::default(),
            pager: PagerState::new(page),
            selected: page,
            mode: PagerGesture::CrossAxis,
            now: 0.,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> usize {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400., 800.));
        self.now += 1. / 60.;
        let _ = self.ctx.run(
            RawInput {
                time: Some(self.now),
                screen_rect: Some(rect),
                events,
                ..Default::default()
            },
            |ctx| {
                self.selected = self.pager.update_selection(
                    ctx,
                    self.selected,
                    5,
                    rect,
                    Some(self.mode),
                    false,
                );
            },
        );
        self.selected
    }
}

#[test]
fn crossing_the_midpoint_and_returning_keeps_the_same_drag_alive() {
    for mode in [PagerGesture::Horizontal, PagerGesture::CrossAxis] {
        for reverse in [false, true] {
            let mut t = Tabs::new(0);
            t.mode = mode;
            t.pager.set_layout_direction(reverse, false);
            let x = |p| if reverse { 400. - p } else { p };
            t.frame(finger(TouchPhase::Start, x(350.)));
            for (p, expected) in [(250., 0), (70., 1), (70., 1), (230., 0), (50., 1)] {
                assert_eq!(t.frame(finger(TouchPhase::Move, x(p))), expected);
                let held = t.pager.position();
                assert_eq!(t.frame(vec![]), expected);
                assert_eq!(t.pager.position(), held);
                assert!(t.pager.is_dragging());
            }
            assert_eq!(t.frame(finger(TouchPhase::Cancel, x(50.))), 1);
            assert!(!t.pager.is_dragging());
            for _ in 0..60 {
                assert_eq!(t.frame(vec![]), 1);
            }
            assert_eq!(t.pager.position(), 1.);
        }
    }
}

#[test]
fn fling_updates_the_tab_only_when_the_new_page_is_nearest() {
    let mut t = Tabs::new(1);
    t.frame(finger(TouchPhase::Start, 350.));
    t.frame(finger(TouchPhase::Move, 280.));
    t.frame(finger(TouchPhase::End, 280.));
    assert!(t.pager.position() < 1.5);
    assert_eq!(t.selected, 1);
    for _ in 0..60 {
        let tab = t.frame(vec![]);
        assert_eq!(tab, t.pager.position().round() as usize);
    }
    assert_eq!((t.pager.position(), t.selected), (2., 2));
}

#[test]
fn wheel_selection_can_reverse_before_settling() {
    let mut t = Tabs::new(2);
    let pan = |x| wheel(vec2(x, 0.), MouseWheelUnit::Point, Modifiers::NONE);
    assert_eq!(t.frame(pan(-270.)), 3);
    assert_eq!(t.frame(vec![]), 3);
    assert!(t.pager.is_dragging());
    assert_eq!(t.frame(pan(150.)), 2);
    assert!(t.pager.is_dragging());
    for _ in 0..60 {
        assert_eq!(t.frame(vec![]), 2);
    }
    assert_eq!(t.pager.position(), 2.);
}

#[test]
fn programmatic_travel_keeps_the_latest_destination_selected_in_both_directions() {
    let mut t = Tabs::new(0);
    t.selected = 4;
    let mut passed = [false; 5];
    for _ in 0..60 {
        assert_eq!(t.frame(vec![]), 4);
        passed[t.pager.position().round() as usize] = true;
    }
    assert!(passed[1..4].iter().all(|p| *p));
    assert_eq!(t.pager.position(), 4.);
    for (destination, frames) in [(0, 5), (4, 3), (2, 4), (0, 60)] {
        t.pager.request_page(destination);
        for _ in 0..frames {
            assert_eq!(t.frame(vec![]), destination);
        }
    }
    assert_eq!(t.pager.position(), 0.);
}

#[test]
fn the_latest_explicit_request_wins_over_feedback_and_a_late_touch_end() {
    for reverse in [false, true] {
        let mut t = Tabs::new(2);
        t.pager.set_layout_direction(false, reverse);
        t.frame(finger(TouchPhase::Start, 350.));
        let page = t.frame(finger(TouchPhase::Move, 60.));
        assert_eq!(page, if reverse { 1 } else { 3 });
        t.pager.request_page(0);
        t.pager.request_page(4);
        assert_eq!(t.frame(finger(TouchPhase::End, 60.)), 4);
        assert!(!t.pager.is_dragging());
        let position = t.pager.position();
        t.pager.request_page(0);
        assert_eq!(t.frame(vec![]), 0);
        assert!(t.pager.position() < position);
        t.ctx.style_mut(|style| style.animation_time = 0.);
        t.pager.request_page(4);
        assert_eq!(t.frame(vec![]), 4);
        assert_eq!(t.pager.position(), 4.);
    }
}

#[test]
fn user_takeover_and_click_back_to_the_old_target_supersede_previous_motion() {
    let mut t = Tabs::new(0);
    t.selected = 4;
    assert_eq!(t.frame(vec![]), 4);
    assert_eq!(t.frame(finger(TouchPhase::Start, 140.)), 4);
    let tab = t.frame(finger(TouchPhase::Move, 280.));
    assert!(t.pager.is_dragging());
    assert_eq!(tab, t.pager.position().round() as usize);
    assert_ne!(tab, 4);
    t.selected = 4;
    assert_eq!(t.frame(vec![]), 4);
    assert!(!t.pager.is_dragging());
    assert_eq!(t.frame(finger(TouchPhase::Cancel, 280.)), 4);
    for _ in 0..60 {
        assert_eq!(t.frame(vec![]), 4);
    }
    assert_eq!(t.pager.position(), 4.);
}
