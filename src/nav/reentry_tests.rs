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
fn reviving_a_page_during_pop_saves_its_original_state_and_covered_pages() {
    let mut h = Host::new(&[1, 2, 42]);
    let top = h.display.current_id().unwrap();
    let drafts = HashMap::from([
        (h.display.entries[0].id, "home"),
        (h.display.entries[1].id, "list"),
        (top, "first draft"),
    ]);
    assert!(h.nav.pop());
    h.frame(0.1, vec![]);
    h.frame(0.164, vec![]);
    h.nav.push(42);
    h.frame(0.165, vec![]);
    h.frame(1., vec![]);

    assert_eq!(h.display.current_id(), Some(top));
    assert!(h.display.layers().all(|layer| *layer.key != 1));
    let saved = h
        .display
        .save_entry_states_with(&h.nav, |id, key| (*key, drafts[&id]));
    assert_eq!(
        saved,
        Some(vec![(1, "home"), (2, "list"), (42, "first draft")])
    );
}

#[test]
fn popped_instance_never_runs_its_saver_even_with_an_identical_live_route() {
    let mut h = Host::new(&[1, 42, 42]);
    let root = h.display.entries[0].id;
    let sibling = h.display.entries[1].id;
    let old = h.display.current_id().unwrap();
    let mut old_saves = 0;
    let mut save = |id, _: &u32| {
        if id == old {
            old_saves += 1;
        }
        id
    };

    assert!(h.nav.pop());
    assert_eq!(h.display.save_entry_states_with(&h.nav, &mut save), None);
    h.frame(0.1, vec![]);
    assert!(h.display.contains(old));
    assert_eq!(
        h.display.save_entry_states_with(&h.nav, &mut save),
        Some(vec![root, sibling])
    );
    h.frame(1., vec![]);
    assert!(!h.display.contains(old));
    assert_eq!(
        h.display.save_entry_states_with(&h.nav, &mut save),
        Some(vec![root, sibling])
    );

    h.nav.push(42);
    h.frame(1.1, vec![]);
    let fresh = h.display.current_id().unwrap();
    assert_ne!(fresh, old);
    assert_eq!(
        h.display.save_entry_states_with(&h.nav, &mut save),
        Some(vec![root, sibling, fresh])
    );
    assert_eq!(old_saves, 0);
}

#[test]
fn pending_replacement_does_not_save_any_state_under_the_wrong_key() {
    let mut h = Host::new(&[1, 42]);
    h.nav.replace(7);
    let mut calls = 0;
    let saved = h.display.save_entry_states_with(&h.nav, |_, _| calls += 1);
    assert!(saved.is_none());
    assert_eq!(calls, 0);
}

#[test]
fn opt_in_blocking_swallows_reentry_until_the_pop_settles() {
    let mut h = Host::new(&[1, 2]);
    h.display.effects.block_input_during_transition = true;
    h.nav.pop();
    h.frame(0.1, vec![]);
    h.frame(0.18, vec![]);
    assert!(h.display.blocks_input());
    assert!(h.display.layers().all(|layer| !layer.interactive));
    assert!(h.frame(0.19, vec![button(240.0, true)]).is_empty());
    assert!(h.frame(0.20, vec![button(240.0, false)]).is_empty());
    assert_eq!(h.nav.back_stack, [1]);
    h.frame(1.0, vec![]);
    assert!(!h.display.blocks_input());
    assert!(h.frame(1.01, vec![button(240.0, true)]).is_empty());
    assert_eq!(h.frame(1.02, vec![button(240.0, false)]), [1]);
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
    let top = h.display.layers().last().unwrap();
    assert_eq!(top.translation, 0.);
    assert_eq!(top.opacity, 1.);
    h.frame(1.0, vec![]);
    assert_eq!(h.display.current_id(), Some(id));
    assert_eq!(h.display.driver().depth(), 1.0);
}

#[test]
fn top_change_clears_old_focus_before_new_content_can_request_it() {
    let mut h = Host::new(&[1]);
    let old = Id::new("old-field");
    let new = Id::new("new-field");
    let draw = |h: &mut Host, time, request| {
        let _ = h.ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    h.display
                        .show(ui, &mut h.nav, Color32::WHITE, |ui, key, _| {
                            let id = if *key == 1 { old } else { new };
                            let response = ui.interact(ui.max_rect(), id, Sense::click());
                            if ui.is_enabled() && request == Some(id) {
                                response.request_focus();
                            }
                        });
                });
            },
        );
    };
    draw(&mut h, 0.1, Some(old));
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(old));
    h.nav.push(2);
    draw(&mut h, 0.2, None);
    assert_eq!(h.ctx.memory(|m| m.focused()), None);
    draw(&mut h, 0.3, Some(new));
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(new));
    draw(&mut h, 0.4, None);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(new));
}

#[test]
fn mirrored_entry_snap_uses_the_same_half_pixel_rule_as_the_upstream_slide() {
    let ctx = Context::default();
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            for (layout, expected) in [
                (egui::Layout::left_to_right(egui::Align::Min), 13.),
                (egui::Layout::right_to_left(egui::Align::Min), -12.),
            ] {
                let mut parent = ui.new_child(UiBuilder::new().layout(layout));
                let viewport = Rect::from_min_size(pos2(50., 50.), vec2(100., 100.));
                let layer = NavLayer {
                    id: parent.unique_id().with("slide"),
                    key: &2,
                    index: 1,
                    translation: 0.125,
                    translation_y: 0.,
                    opacity: 1.,
                    scrim: 0.,
                    interactive: true,
                    resumed: true,
                    removing: false,
                };
                let x = layer.show(&mut parent, viewport, Color32::WHITE, |ui| {
                    ui.max_rect().left()
                });
                assert_eq!(x - viewport.left(), expected);
            }
        });
    });
}

#[test]
fn reopening_on_the_first_frame_after_a_pop_settles_gets_fresh_state() {
    let mut h = Host::new(&[1, 2]);
    let old = h.display.current_id().unwrap();
    h.ctx.data_mut(|data| data.insert_temp(old, 42_u32));
    assert!(h.nav.pop());
    h.frame(0.1, vec![]);
    assert!(h.display.contains(old));
    let root = h.display.current_id().unwrap();
    h.ctx.data_mut(|data| data.insert_temp(root, 7_u32));

    // No idle frame between the exit animation and the next stack edit.
    h.nav.push(2);
    h.frame(1.1, vec![]);
    let new = h.display.current_id().unwrap();
    assert_ne!(new, old);
    assert_eq!(h.display.lifecycle(old), None);
    assert_eq!(h.ctx.data(|data| data.get_temp::<u32>(new)), None);
    assert_eq!(h.ctx.data(|data| data.get_temp::<u32>(root)), Some(7));
}

#[test]
fn multi_pop_only_retires_keys_that_crossed_the_exit_boundary() {
    use crate::nav::{NavGraphicsTransition, NavMotion, NavSettleSpec, NavTransform};
    use std::time::Duration;

    static LINEAR: NavGraphicsTransition = NavGraphicsTransition {
        motion: NavMotion {
            programmatic: NavSettleSpec::linear(Duration::from_secs(1)),
            ..NavMotion::DEFAULT
        },
        ..NavGraphicsTransition::new(|_| NavTransform::default())
    };
    let mut h = Host::new(&[1, 2, 3]);
    h.display.transition = Some(NavTransition::Custom(&LINEAR).into());
    let middle = h.display.entries[1].id;
    let top = h.display.entries[2].id;
    let mut pages = HashMap::from([(middle, 2), (top, 3)]);
    h.nav.pop_until(|key| *key == 1);
    h.frame(1.0, vec![]);

    // The top reaches -1 precisely as the still-visible middle page reopens.
    h.nav.back_stack.extend([2, 3]);
    h.frame(1.5, vec![]);
    assert_eq!(h.display.driver().depth(), 1.0);
    assert_eq!(h.display.entries[1].id, middle);
    assert_ne!(h.display.current_id(), Some(top));
    pages.retain(|id, _| h.display.contains(*id));
    assert_eq!(pages, HashMap::from([(middle, 2)]));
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

#[test]
fn reordering_routes_and_restoring_a_mixed_stack_keep_surviving_state() {
    let mut h = Host::new(&[1, 2, 3]);
    let ids = h.display.entries.iter().map(|e| e.id).collect::<Vec<_>>();
    h.ctx.data_mut(|d| d.insert_temp(ids[1], 73_u32));
    h.nav.back_stack.swap(1, 2);
    h.frame(0.1, vec![]);
    assert_eq!(h.display.current_id(), Some(ids[1]));
    assert_eq!(h.display.driver().phase(), NavPhase::Idle);
    assert_eq!(
        h.display.lifecycle(ids[1]),
        Some(NavEntryLifecycle::Resumed)
    );
    assert_eq!(
        h.display.lifecycle(ids[2]),
        Some(NavEntryLifecycle::Started)
    );
    let rendered = h
        .display
        .visible_layers(true, None)
        .map(|l| (*l.key, l.id, l.interactive))
        .collect::<Vec<_>>();
    assert_eq!(rendered, [(3, ids[2], false), (2, ids[1], true)]);
    assert_eq!(
        h.frame(0.2, vec![button(220., true), button(220., false)]),
        [2]
    );
    h.nav
        .try_restore_state_with("new,2,3", |_| Ok::<_, ()>(vec![9, 2, 3]))
        .unwrap();
    h.frame(0.3, vec![]);
    assert!(!h.display.contains(ids[0]));
    assert_eq!(h.display.current_id(), Some(ids[2]));
    assert_eq!(h.display.entries[1].id, ids[1]);
    assert_eq!(
        h.ctx.data(|d| d.get_temp::<u32>(h.display.entries[1].id)),
        Some(73)
    );
    h.nav
        .try_restore_state_with("", |_| Ok::<_, ()>(vec![]))
        .unwrap();
    h.frame(0.4, vec![]);
    assert_eq!(h.display.current_id(), None);
    assert!(h.display.layers().next().is_none());
    assert!(ids.iter().all(|id| h.display.lifecycle(*id).is_none()));
}

#[test]
fn multiple_revived_keys_keep_their_state_without_reindexing_a_leaving_neighbour() {
    let mut h = Host::new(&[1, 2, 3, 4, 5]);
    let ids = h.display.entries.iter().map(|e| e.id).collect::<Vec<_>>();
    h.nav.pop_until(|k| *k == 1);
    h.frame(0.1, vec![]);
    h.nav.back_stack.extend([4, 2]);
    h.frame(0.11, vec![]);
    assert_eq!(h.display.current_id(), Some(ids[1]));
    assert_eq!(h.display.entries[1].id, ids[3]);
    assert_eq!(h.display.lifecycle(ids[2]), None);
    let layers = h
        .display
        .layers()
        .map(|l| (l.index, l.id, l.removing))
        .collect::<Vec<_>>();
    assert_eq!(layers, [(2, ids[1], false), (4, ids[4], true)]);
    h.frame(1., vec![]);
    assert!(!h.display.contains(ids[4]));
    assert_eq!(
        h.display.lifecycle(ids[1]),
        Some(NavEntryLifecycle::Resumed)
    );
}

#[test]
fn same_content_key_adopts_new_route_arguments_without_restarting_the_transition() {
    #[derive(Clone)]
    struct Detail(u32, &'static str);
    impl PartialEq for Detail {
        fn eq(&self, other: &Self) -> bool {
            self.0 == other.0
        }
    }
    let mut display = NavDisplay::new("detail");
    display.reconcile(&[Detail(1, "info")], 0.);
    let id = display.current_id();
    display.reconcile(&[Detail(1, "reviews")], 1.);
    assert_eq!(display.current_id(), id);
    assert_eq!(display.driver().phase(), NavPhase::Idle);
    assert_eq!(display.layers().next().unwrap().key.1, "reviews");
}

#[test]
fn explicit_content_identity_reuses_payloads_across_redraw_restore_and_reorder() {
    use std::{cell::Cell, rc::Rc};
    #[derive(PartialEq)]
    struct Detail(u32, String, Rc<Cell<usize>>);
    impl Clone for Detail {
        fn clone(&self) -> Self {
            self.2.set(self.2.get() + 1);
            Self(self.0, self.1.clone(), self.2.clone())
        }
    }
    let clones = Rc::new(Cell::new(0));
    let detail = |id, section: &str| Detail(id, section.into(), clones.clone());
    let mut nav = NavController::new(detail(1, "root"));
    nav.push(detail(2, "info"));
    let mut display = NavDisplay::new_with_content_identity("document", |a: &Detail, b| a.0 == b.0);
    display.reconcile(&nav.back_stack, 0.);
    let root = display.entries[0].id;
    let top = display.current_id().unwrap();
    assert_eq!(clones.get(), 2);
    for _ in 0..3 {
        display.reconcile(&nav.back_stack, 0.);
    }
    assert_eq!(clones.get(), 2);
    assert!(display.driver.begin_back(0.1));
    display.driver.predict_back(0.25);
    nav.replace(detail(2, "reviews"));
    display.reconcile(&nav.back_stack, 0.2);
    assert_eq!(display.current_id(), Some(top));
    assert_eq!(display.driver().phase(), NavPhase::Gesture);
    assert_eq!(display.driver().depth(), 0.75);
    assert_eq!(display.entries[1].key.1, "reviews");
    assert_eq!(clones.get(), 3);
    nav.try_restore_state_with("reordered", |_| {
        Ok::<_, ()>(vec![detail(2, "reviews"), detail(1, "root")])
    })
    .unwrap();
    display.reconcile(&nav.back_stack, 0.3);
    assert_eq!(display.current_id(), Some(root));
    assert_eq!(display.indices.get(&top), Some(&0));
    assert_eq!(display.indices.get(&root), Some(&1));
    assert_eq!(clones.get(), 3);
    nav.replace(detail(3, "other"));
    display.reconcile(&nav.back_stack, 0.4);
    assert!(!display.contains(root));
    assert!(display.contains(top));
    assert_eq!(display.indices.len(), 2);
    assert_eq!(clones.get(), 4);
    nav.back_stack.clear();
    display.reconcile(&nav.back_stack, 0.5);
    assert!(display.indices.is_empty());
}
