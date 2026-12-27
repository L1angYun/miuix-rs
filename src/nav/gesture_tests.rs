// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

struct Host {
    ctx: Context,
    display: NavDisplay<u32>,
    nav: NavController<u32>,
}

impl Host {
    fn new() -> Self {
        let mut nav = NavController::new(1);
        nav.push(2);
        Self {
            nav,
            ctx: Context::default(),
            display: NavDisplay::new("test"),
        }
    }

    fn frame(&mut self, time: f64, events: Vec<Event>) {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 600.0));
        let _ = self.ctx.run(
            RawInput {
                time: Some(time),
                events,
                screen_rect: Some(bounds),
                ..Default::default()
            },
            |ctx| self.display.update(ctx, &mut self.nav, bounds, true),
        );
    }
}

fn button(x: f32, pressed: bool) -> Event {
    Event::PointerButton {
        pos: pos2(x, 200.0),
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn swipe_cancel_reveals_live_root_then_returns_to_the_same_entry() {
    let mut h = Host::new();
    h.frame(0.0, vec![button(10.0, true)]);
    let id = h.display.current_id();
    h.frame(0.2, vec![Event::PointerMoved(pos2(118.0, 200.0))]);
    {
        let layers: Vec<_> = h.display.layers().collect();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].translation, -0.1875);
        assert_eq!(layers[1].translation, 0.25);
        assert_eq!(layers[1].scrim, 0.375);
        assert!(layers.iter().all(|layer| !layer.interactive));
    }
    h.frame(0.4, vec![button(118.0, false)]);
    assert_eq!(h.display.driver().phase(), NavPhase::Cancel);
    assert_eq!(h.display.driver().depth(), 0.75);
    h.frame(1.4, vec![]);
    assert_eq!(h.nav.back_stack, [1, 2]);
    assert_eq!(h.display.current_id(), id);
    assert!(h.display.layers().next().unwrap().interactive);
}

#[test]
fn short_fling_commits_but_keeps_the_outgoing_entry_until_settled() {
    let mut h = Host::new();
    h.frame(0.0, vec![button(10.0, true)]);
    let id = h.display.current_id().unwrap();
    h.frame(0.04, vec![Event::PointerMoved(pos2(58.0, 200.0))]);
    h.frame(0.06, vec![button(58.0, false)]);
    assert_eq!(h.nav.back_stack, [1]);
    assert_eq!(h.display.driver().phase(), NavPhase::Commit);
    assert!((h.display.driver().velocity() + 2.0).abs() < 1e-4);
    assert!(h.display.layers().last().unwrap().removing);
    assert!(h.display.contains(id));
    h.frame(1.0, vec![]);
    assert!(!h.display.contains(id));
    assert_eq!(h.display.layers().count(), 1);
}

#[test]
fn vertical_drag_locks_out_navigation_and_pointer_loss_cancels() {
    let mut h = Host::new();
    h.frame(0.0, vec![button(10.0, true)]);
    h.frame(0.1, vec![Event::PointerMoved(pos2(12.0, 220.0))]);
    h.frame(
        0.2,
        vec![
            Event::PointerMoved(pos2(350.0, 200.0)),
            button(350.0, false),
        ],
    );
    assert_eq!(h.display.driver().phase(), NavPhase::Idle);
    h.frame(0.3, vec![button(10.0, true)]);
    h.frame(0.4, vec![Event::PointerMoved(pos2(350.0, 200.0))]);
    h.frame(0.5, vec![Event::PointerGone]);
    assert_eq!(h.display.driver().phase(), NavPhase::Cancel);
    assert_eq!(h.nav.current(), Some(&2));
}

#[test]
fn repeated_routes_have_distinct_ids_and_multi_pop_sweeps_the_stack() {
    let mut h = Host::new();
    h.nav.pop();
    h.frame(0.0, vec![]);
    let root = h.display.current_id().unwrap();
    h.nav.back_stack.extend([2, 2, 2]);
    h.frame(0.1, vec![]);
    h.frame(0.2, vec![]);
    let ids = h.display.layers().map(|layer| layer.id).collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    h.frame(0.7, vec![]);
    h.nav.pop_until(|key| *key == 1);
    h.frame(0.8, vec![]);
    h.frame(0.9, vec![]);
    assert!(
        h.display
            .layers()
            .all(|layer| layer.removing && !layer.interactive)
    );
    h.frame(1.4, vec![]);
    assert_eq!(h.display.current_id(), Some(root));
    assert!(ids.iter().all(|&id| !h.display.contains(id)));
}

#[test]
fn predictive_completion_honors_reverse_fling_and_reduced_motion() {
    let mut h = Host::new();
    h.ctx.style_mut(|style| style.animation_time = 0.0);
    h.frame(0.0, vec![]);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.8);
    assert!(
        !h.display
            .end_predictive_back(&h.ctx, &mut h.nav, true, -1.0)
    );
    h.frame(0.1, vec![]);
    assert_eq!(h.display.driver().depth(), 1.0);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.1);
    assert!(h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 0.0));
    h.frame(0.2, vec![]);
    assert_eq!(h.display.driver().depth(), 0.0);
    assert_eq!(h.nav.back_stack, [1]);
}
