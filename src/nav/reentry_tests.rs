// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::nav::NavEntryLifecycle;
use egui::{CentralPanel, Frame, RawInput, pos2};

struct Host {
    ctx: Context,
    nav: NavController<u32>,
    display: NavDisplay<u32>,
}

impl Host {
    fn new(stack: &[u32]) -> Self {
        let mut host = Self {
            ctx: Context::default(),
            nav: NavController {
                back_stack: stack.to_vec(),
            },
            display: NavDisplay::new("reentry"),
        };
        host.frame(0.0, vec![]);
        host
    }

    fn frame(&mut self, time: f64, events: Vec<Event>) -> Vec<u32> {
        let mut clicks = vec![];
        let _ = self.ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 600.0))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    self.display
                        .show(ui, &mut self.nav, Color32::WHITE, |ui, key, nav| {
                            // The outgoing page also has a control under the pointer.
                            if ui
                                .interact(ui.max_rect(), ui.id().with("button"), Sense::click())
                                .clicked()
                            {
                                clicks.push(*key);
                                if *key == 1 {
                                    nav.push(2);
                                }
                            }
                        });
                });
            },
        );
        clicks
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
fn source_tap_revives_once_without_jumping_or_losing_state() {
    let mut h = Host::new(&[1, 2]);
    let id = h.display.current_id().unwrap();
    h.ctx.data_mut(|data| data.insert_temp(id, 42_u32));
    h.nav.pop();
    h.frame(0.1, vec![]);
    h.frame(0.18, vec![]);
    assert_eq!(h.display.lifecycle(id), Some(NavEntryLifecycle::Created));
    assert!(h.frame(0.19, vec![button(240.0, true)]).is_empty());
    assert_eq!(h.frame(0.20, vec![button(240.0, false)]), [1]);
    let mut continued_pop = *h.display.driver();
    continued_pop.advance(0.21);
    assert!(continued_pop.velocity() < 0.0);
    h.frame(0.21, vec![]);
    assert_eq!(h.nav.back_stack, [1, 2]);
    assert_eq!(h.display.current_id(), Some(id));
    assert_eq!(h.ctx.data(|data| data.get_temp::<u32>(id)), Some(42));
    assert_eq!(h.display.driver().depth(), continued_pop.depth());
    assert_eq!(h.display.driver().velocity(), 0.0);
    let top = h.display.layers().last().unwrap();
    assert_eq!(top.id, id);
    assert!(!top.removing && top.interactive);
    h.frame(0.26, vec![]);
    assert!(h.display.driver().depth() > continued_pop.depth());
    h.frame(1.0, vec![]);
    assert_eq!(h.display.lifecycle(id), Some(NavEntryLifecycle::Resumed));
    assert_eq!(h.display.driver().phase(), NavPhase::Idle);
}

#[test]
fn moving_off_the_source_does_not_reopen_it() {
    let mut h = Host::new(&[1, 2]);
    h.nav.pop();
    h.frame(0.1, vec![]);
    h.frame(0.18, vec![]);
    h.frame(0.19, vec![button(240.0, true)]);
    h.frame(0.20, vec![Event::PointerMoved(pos2(180.0, 200.0))]);
    assert!(h.frame(0.21, vec![button(180.0, false)]).is_empty());
    h.frame(1.0, vec![]);
    assert_eq!(h.nav.back_stack, [1]);
}

#[test]
fn forward_reentry_clears_the_predictive_commit_context() {
    let mut h = Host::new(&[1, 2]);
    let id = h.display.current_id();
    assert!(h.display.begin_predictive_back(&h.ctx, &h.nav));
    h.display.predict_back(&h.ctx, 0.6);
    assert!(h.display.end_predictive_back(&h.ctx, &mut h.nav, true, 1.5));
    h.frame(0.02, vec![]);
    assert_eq!(h.display.driver().phase(), NavPhase::Commit);
    h.nav.push(2);
    h.frame(0.03, vec![]);
    assert_eq!(h.display.current_id(), id);
    assert_eq!(h.display.driver().phase(), NavPhase::Programmatic);
    let sample = h.display.cross_activity_sample(&h.ctx, h.ctx.screen_rect());
    assert!(sample.gesture.is_none());
    assert_eq!(sample.release_velocity, 0.0);
    assert!(!sample.pop);
}

#[test]
fn multi_pop_reopening_the_last_key_moves_it_without_a_duplicate() {
    let mut h = Host::new(&[1, 2, 3]);
    let id = h.display.current_id().unwrap();
    let superseded = h.display.entries[1].id;
    h.nav.pop_until(|key| *key == 1);
    h.frame(0.1, vec![]);
    h.nav.push(3);
    h.frame(0.15, vec![]);
    assert_eq!(h.display.current_id(), Some(id));
    assert_eq!(h.display.entries.len(), 2);
    assert_eq!(h.display.lifecycle(superseded), None);
    h.frame(1.0, vec![]);
    assert_eq!(h.display.current_id(), Some(id));
    assert_eq!(h.display.driver().depth(), 1.0);
}

#[test]
fn duplicate_routes_and_already_unloaded_keys_get_fresh_ids() {
    let mut h = Host::new(&[1, 2, 2]);
    let old = h.display.current_id().unwrap();
    h.nav.pop();
    h.frame(0.1, vec![]);
    let survivor = h.display.current_id().unwrap();
    h.nav.push(2);
    h.frame(0.2, vec![]);
    assert_ne!(h.display.current_id(), Some(old));
    assert_ne!(h.display.current_id(), Some(survivor));
    assert_eq!(h.display.lifecycle(old), None);
    assert!(h.display.contains(survivor));
    h.nav.pop_until(|key| *key == 1);
    h.frame(0.3, vec![]);
    h.frame(1.3, vec![]);
    assert!(!h.display.contains(survivor));
    h.nav.push(2);
    h.frame(1.4, vec![]);
    assert_ne!(h.display.current_id(), Some(survivor));
}
