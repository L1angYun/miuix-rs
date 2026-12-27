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

fn assert_cancel_stays_paused(mut h: Host) {
    assert_eq!(h.display.driver().phase(), NavPhase::Cancel);
    assert!(h.display.driver().depth() < 0.5);
    let start = h.ctx.input(|input| input.time);
    for frame in 0..=60 {
        if h.display.driver().phase() == NavPhase::Idle {
            break;
        }
        assert!(h.display.blocks_input());
        assert!(h.display.layers().all(|l| !l.resumed && !l.interactive));
        h.frame(start + (frame + 1) as f64 / 60.0, vec![]);
    }
    assert_eq!(h.display.driver().phase(), NavPhase::Idle);
    assert_eq!(h.nav.back_stack, [1, 2]);
    let top = h.display.layers().next().unwrap();
    assert_eq!(*top.key, 2);
    assert!(top.resumed && top.interactive);
}

#[test]
fn reversing_a_swipe_beyond_halfway_never_resumes_the_covered_entry() {
    let mut h = Host::new();
    h.frame(0.0, vec![button(10.0, true)]);
    h.frame(0.20, vec![Event::PointerMoved(pos2(318.0, 200.0))]);
    assert_eq!(h.display.driver().progress(), 0.75);
    assert!(h.display.layers().all(|l| !l.resumed));
    h.frame(0.22, vec![Event::PointerMoved(pos2(278.0, 200.0))]);
    h.frame(0.23, vec![button(278.0, false)]);
    assert_cancel_stays_paused(h);
}

#[test]
fn denied_predictive_back_keeps_the_pointer_release_path() {
    for (x, phase) in [(118., NavPhase::Cancel), (318., NavPhase::Commit)] {
        let mut h = Host::new();
        h.frame(0., vec![button(10., true)]);
        h.frame(0.2, vec![Event::PointerMoved(pos2(x, 200.))]);
        let progress = h.display.driver().progress();
        assert_eq!(h.display.driver().phase(), NavPhase::Gesture);
        assert!(!h.display.begin_predictive_back(&h.ctx, &h.nav));

        // Late callbacks from the rejected stream cannot move or release
        // the active pointer gesture.
        h.display.predict_back(&h.ctx, 0.95);
        assert_eq!(h.display.driver().progress(), progress);
        assert!(!h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 2.));
        assert_eq!(h.display.driver().phase(), NavPhase::Gesture);
        h.frame(0.4, vec![button(x, false)]);
        assert_eq!(h.display.driver().phase(), phase);
        h.frame(1.4, vec![]);
        assert_eq!(h.display.driver().phase(), NavPhase::Idle);
        assert!(!h.display.blocks_input());
        assert_eq!(
            h.nav.current().copied(),
            Some(if phase == NavPhase::Commit { 1 } else { 2 })
        );
    }
}

#[test]
fn predictive_back_can_take_over_before_pointer_engagement() {
    let mut h = Host::new();
    h.frame(0., vec![button(10., true)]);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.25);
    h.frame(
        0.2,
        vec![Event::PointerMoved(pos2(330., 200.)), button(330., false)],
    );
    assert_eq!(h.display.driver().phase(), NavPhase::Gesture);
    assert_eq!(h.display.driver().progress(), 0.25);
    assert!(h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 0.));
    assert_eq!(h.nav.back_stack, [1]);
}

#[test]
fn cancelled_predictive_back_stays_paused_through_the_return_spring() {
    let mut h = Host::new();
    h.frame(0.0, vec![]);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    for progress in [0.25, 0.75, 0.45, 0.80] {
        h.display.predict_back(&h.ctx, progress);
        assert!(h.display.layers().all(|l| !l.resumed));
    }
    assert!(
        !h.display
            .end_predictive_back(&h.ctx, &mut h.nav, false, 0.0)
    );
    assert_cancel_stays_paused(h);
}

#[test]
fn commit_hands_input_to_the_top_and_resumes_it_at_the_midpoint() {
    let mut h = Host::new();
    h.frame(0.0, vec![]);
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.5);
    assert!(h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 0.0));
    assert!(!h.display.blocks_input());
    assert!(h.display.layers().next().unwrap().interactive);
    assert!(h.display.layers().all(|l| !l.resumed));
    h.frame(0.048, vec![]);
    assert_eq!(h.display.driver().phase(), NavPhase::Commit);
    let layers: Vec<_> = h.display.layers().collect();
    assert_eq!(layers.len(), 2);
    assert!(layers[0].resumed && layers[0].interactive);
    assert!(layers[1].removing && !layers[1].resumed && !layers[1].interactive);
}

#[test]
fn blank_leaving_layer_passes_clicks_to_the_new_top() {
    let mut h = Host::new();
    let mut frame = |time: f64, events, pop: bool| {
        if pop {
            assert!(h.nav.pop());
        }
        let mut hits = [false; 2];
        let _ = h.ctx.run(
            RawInput {
                time: Some(time),
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 600.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        hits[0] |= ui
                            .interact(ui.max_rect(), ui.id().with("outside"), egui::Sense::click())
                            .clicked();
                        h.display
                            .show(ui, &mut h.nav, egui::Color32::WHITE, |ui, key, _| {
                                if *key == 1 {
                                    hits[1] |= ui
                                        .interact(
                                            ui.max_rect(),
                                            ui.id().with("root"),
                                            egui::Sense::click(),
                                        )
                                        .clicked();
                                }
                            });
                    });
            },
        );
        hits
    };
    frame(0.0, vec![], false);
    let click = || vec![button(200.0, true), button(200.0, false)];
    assert_eq!(frame(0.1, click(), false), [false, false]);
    frame(0.9, vec![], true);
    frame(0.98, vec![], false);
    assert_eq!(frame(0.99, click(), false), [false, true]);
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
fn shorter_replacement_keeps_unsuperseded_pages_until_each_exits() {
    let mut h = Host::new();
    h.frame(0., vec![]);
    let old_second = h.display.current_id().unwrap();
    h.nav.back_stack.extend([3, 4]);
    h.frame(0.1, vec![]);
    h.frame(0.7, vec![]);
    let fourth = h.display.current_id().unwrap();

    h.nav.back_stack = vec![1, 9];
    h.frame(0.8, vec![]);
    let replacement = h.display.current_id().unwrap();
    assert!(!h.display.contains(old_second));
    assert_ne!(replacement, old_second);
    let top = h.display.layers().last().unwrap();
    assert_eq!(top.id, fourth);
    assert!(top.removing && !top.interactive);

    h.frame(0.85, vec![]);
    let third = h.display.layers().next().unwrap();
    assert_eq!(*third.key, 3);
    assert!(third.removing && !third.interactive);
    let third = third.id;
    assert!(h.display.contains(fourth));
    assert!(h.display.blocks_input());

    h.frame(1., vec![]);
    assert!(!h.display.contains(fourth));
    let layers = h.display.layers().collect::<Vec<_>>();
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].id, replacement);
    assert!(layers[0].interactive && !layers[0].removing);
    assert_eq!(layers[1].id, third);
    assert!(layers[1].removing && !layers[1].interactive);

    h.frame(1.5, vec![]);
    assert!(!h.display.contains(third));
    assert_eq!(h.display.current_id(), Some(replacement));
    assert_eq!(h.display.layers().count(), 1);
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
