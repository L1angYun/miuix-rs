// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Align, Layout, RawInput, pos2};

fn screen() -> Rect {
    Rect::from_min_size(pos2(20., 50.), vec2(400., 600.))
}

fn entry(key: &u8) -> Option<NavTransitionSpec> {
    match key {
        2 => Some(NavTransition::Modal.with_swipe(NavSwipeDirection::TopToBottom)),
        3 => Some(NavTransition::None.into()),
        4 => Some(NavTransition::Expansion.into()),
        _ => None,
    }
}

fn stack(keys: &[u8]) -> NavDisplay<u8> {
    let mut display = NavDisplay::new("route-presets");
    display.entry_transition = Some(entry);
    display.reconcile(keys, 0.);
    display
}

#[test]
fn modal_tracks_height_and_leaves_the_covered_layer_stationary_through_commit() {
    let mut display = stack(&[0, 1, 2]);
    assert_eq!(
        display.dismiss_direction(),
        Some(NavSwipeDirection::TopToBottom)
    );
    assert!(display.driver.begin_back(0.));
    display.driver.predict_back(0.5);
    let id = display.current_id().unwrap();
    let mut nav = NavController {
        back_stack: vec![0, 1, 2],
    };
    for removing in [false, true] {
        if removing {
            assert!(display.release(&mut nav, 0.1, true, 0.));
        }
        let layers: Vec<_> = display.layers().collect();
        assert_eq!(layers.len(), 3);
        // The bottom boundary belongs to entry 1, which still uses the slide.
        assert_eq!((layers[0].translation, layers[0].opacity), (-0.25, 0.9));
        assert_eq!(
            (
                layers[1].translation,
                layers[1].translation_y,
                layers[1].opacity
            ),
            (0., 0., 1.)
        );
        assert_eq!((layers[2].translation, layers[2].translation_y), (0., 0.5));
        assert_eq!((layers[2].id, layers[2].removing), (id, removing));
        assert_eq!(
            layers.iter().map(|l| l.scrim).collect::<Vec<_>>(),
            [0., 0., 0.25]
        );
        assert_eq!(layers[1].interactive, removing);
    }
    assert_eq!(
        display.dismiss_direction(),
        Some(NavSwipeDirection::LeftToRight)
    );
    // A still-exiting route keeps its policy when registrations change.
    display.entry_transition = None;
    display.reconcile(&nav.back_stack, 0.1);
    assert_eq!(display.transition_for(id), Some(NavTransition::Modal));
    assert_eq!(display.layers().count(), 3);
}

#[test]
fn modal_layout_uses_unsnapped_height_in_both_layout_directions() {
    let ctx = Context::default();
    let mut display = stack(&[0, 2]);
    assert!(display.driver.begin_back(0.));
    display.driver.predict_back(0.125);
    let layer = display.layers().last().unwrap();
    let _ = ctx.run(RawInput::default(), |ctx| {
        for layout in [
            Layout::left_to_right(Align::Min),
            Layout::right_to_left(Align::Min),
        ] {
            let mut ui = Ui::new(
                ctx.clone(),
                Id::new(layout.prefer_right_to_left()),
                UiBuilder::new().layout(layout).max_rect(screen()),
            );
            let viewport = screen().with_max_y(553.);
            let delta = vec2(0., 503. / 8.);
            layer.show(&mut ui, viewport, Color32::WHITE, |page| {
                assert_eq!(page.max_rect(), viewport.translate(delta));
                assert_eq!(
                    page.clip_rect(),
                    viewport.intersect(viewport.translate(delta))
                );
            });
        }
    });
}

#[test]
fn pointer_direction_is_opt_in_and_uses_the_top_routes_actual_extent() {
    let ctx = Context::default();
    let mut display = stack(&[0, 2]);
    let mut nav = NavController {
        back_stack: vec![0, 2],
    };
    for (time, event) in [
        (
            0.,
            Event::PointerButton {
                pos: pos2(120., 100.),
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ),
        (0.1, Event::PointerMoved(pos2(120., 408.))),
    ] {
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                events: vec![event],
                screen_rect: Some(screen()),
                ..Default::default()
            },
            |ctx| {
                display.update(ctx, &mut nav, screen(), true);
            },
        );
    }
    assert_eq!(display.driver.phase(), NavPhase::Gesture);
    assert_eq!(display.layers().last().unwrap().translation_y, 0.5);
    display.swipe_enabled = false;
    let _ = ctx.run(
        RawInput {
            time: Some(0.1),
            screen_rect: Some(screen()),
            ..Default::default()
        },
        |ctx| display.update(ctx, &mut nav, screen(), true),
    );
    assert_eq!(display.driver.phase(), NavPhase::Cancel);
    assert_eq!(display.layers().last().unwrap().translation_y, 0.5);
    display.swipe_enabled = true;
    display.transition = Some(NavTransition::Modal.into());
    display.entry_transition = None;
    display.reconcile(&[0, 2], 0.1);
    assert_eq!(display.dismiss_direction(), None);
}

#[test]
fn programmatic_modal_reverses_without_changing_the_covered_page() {
    let mut display = stack(&[0]);
    display.reconcile(&[0, 2], 0.);
    display.driver.advance(0.1);
    let shift = 1. - display.driver.depth();
    assert!(shift > 0. && shift < 1.);
    assert_eq!(display.layers().last().unwrap().translation_y, shift);
    display.reconcile(&[0], 0.1);
    assert_eq!(display.layers().last().unwrap().translation_y, shift);
    display.driver.advance(0.15);
    let layers: Vec<_> = display.layers().collect();
    assert_eq!((layers[0].translation, layers[0].opacity), (0., 1.));
    assert!(layers[1].removing && layers[1].translation_y > shift);
}

#[test]
fn none_has_identity_geometry_but_still_accepts_system_back() {
    let mut display = stack(&[0, 3]);
    let ctx = Context::default();
    let mut nav = NavController {
        back_stack: vec![0, 3],
    };
    assert_eq!(display.dismiss_direction(), None);
    let _ = ctx.run(
        RawInput {
            events: vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ctx| display.update(ctx, &mut nav, screen(), true),
    );
    assert_eq!(nav.back_stack, [0]);
    display.driver.advance(ctx.input(|i| i.time) + 0.1);
    assert!(display.layers().last().unwrap().removing);
    assert!(
        display
            .layers()
            .all(|l| (l.translation, l.translation_y, l.opacity) == (0., 0., 1.))
    );
}

#[test]
fn stack_changes_use_live_content_identities_and_survive_redraws() {
    let mut display = NavDisplay::<u8>::new_with_content_identity("edits", |a, b| a / 10 == b / 10);
    assert_eq!(display.change(), NavChange::None);
    for (i, (keys, expected)) in [
        (&[10][..], NavChange::Push),
        (&[20][..], NavChange::Replace),
        (&[20, 30, 40][..], NavChange::MultiPush(2)),
        // Refresh payloads during the push without restarting it.
        (&[21, 31, 41][..], NavChange::MultiPush(2)),
        (&[21][..], NavChange::MultiPop(2)),
        // The two exiting entries are still presented but no longer live.
        (&[21, 50][..], NavChange::Push),
        (&[21, 60][..], NavChange::Replace),
        (&[70][..], NavChange::ReplaceAll),
        (&[][..], NavChange::Pop),
    ]
    .into_iter()
    .enumerate()
    {
        let now = i as f64 * 0.01;
        display.reconcile(keys, now);
        display.reconcile(keys, now);
        assert_eq!(display.change(), expected);
        for entry in &display.entries {
            assert_eq!(display.layer_scope(entry, 0.).change, expected);
        }
    }
}

#[test]
fn predictive_direction_and_committed_change_are_independent() {
    let mut display = stack(&[0, 1]);
    let mut nav = NavController {
        back_stack: vec![0, 1],
    };
    for (now, commit) in [(0., false), (1., true)] {
        assert!(display.driver.begin_back(now));
        display.driver.predict_back(0.4);
        let scope = display.layer_scope(&display.entries[1], -0.4);
        assert!(scope.pop);
        assert_eq!(scope.change, NavChange::MultiPush(2));
        assert_eq!(display.release(&mut nav, now, commit, 0.), commit);
        display.reconcile(&nav.back_stack, now);
        let expected = if commit {
            NavChange::Pop
        } else {
            NavChange::MultiPush(2)
        };
        assert_eq!(
            display.layer_scope(&display.entries[1], -0.4).change,
            expected
        );
        display.driver.advance(now + 0.8);
    }
}

#[test]
fn directional_policy_selects_pure_pop_and_keeps_gesture_branch_through_release() {
    let mut display = NavDisplay::new("directional");
    let spec = NavTransitionSpec::directional(
        NavTransition::None,
        NavTransition::MiuixDefault,
        NavTransition::Modal,
    );
    assert_eq!(spec.opaque_depth(), 2);
    display.transition = Some(spec);
    display.reconcile(&[0], 0.);
    display.reconcile(&[0, 1, 2], 0.);
    let id = display.current_id().unwrap();
    display.driver.advance(0.1);
    assert_eq!(display.transition_for(id), Some(NavTransition::None));
    display.driver.advance(0.6);
    assert_eq!(display.layers().count(), 3);
    display.reconcile(&[0], 0.6);
    display.driver.advance(0.65);
    assert!(display.layers().last().unwrap().translation > 0.);
    assert_eq!(
        display.transition_for(id),
        Some(NavTransition::MiuixDefault)
    );
    // A mixed replacement that shortens the stack is still forward.
    display.reconcile(&[0, 1, 2], 0.7);
    display.driver.advance(2.);
    display.reconcile(&[0, 5], 2.);
    assert_eq!(display.transition_for(id), Some(NavTransition::None));
    display.driver.advance(3.);
    let id = display.current_id().unwrap();
    for commit in [false, true] {
        assert!(display.driver.begin_back(3.));
        display.driver.predict_back(0.25);
        assert_eq!(display.transition_for(id), Some(NavTransition::Modal));
        display.driver.release_back(3., commit, 0.);
        assert_eq!(display.transition_for(id), Some(NavTransition::Modal));
        display.driver.advance(4.);
    }
}

#[test]
fn expansion_owns_both_sides_only_when_bound_to_the_right_instance() {
    let mut display = stack(&[0, 4, 4]);
    let top = display.current_id().unwrap();
    assert!(display.driver.begin_back(0.));
    display.driver.predict_back(0.5);
    let layers: Vec<_> = display.layers().collect();
    assert_eq!(display.transition_for(top), Some(NavTransition::Expansion));
    for id in [Id::NULL, layers[0].id] {
        let fallback: Vec<_> = display.layers_with_expansion(id).collect();
        assert_eq!(
            (fallback[0].translation, fallback[1].translation),
            (-0.125, 0.5)
        );
    }
    assert!(display.layers_with_expansion(top).all(|l| (
        l.translation,
        l.translation_y,
        l.opacity
    ) == (0., 0., 1.)));
}

#[test]
fn custom_route_owns_both_sides_the_covered_scrim_and_its_exit_clock() {
    use crate::nav::{NavGraphicsTransition, NavMotion, NavSettleSpec, NavTransform};
    use std::time::Duration;

    static SLIDE: NavGraphicsTransition = NavGraphicsTransition {
        motion: NavMotion {
            programmatic: NavSettleSpec::linear(Duration::from_millis(250)),
            ..NavMotion::DEFAULT
        },
        opaque_depth: 3,
        scrim: Some(|covered| {
            assert_eq!(covered.index, 2);
            covered.relative_depth.powi(2)
        }),
        ..NavGraphicsTransition::new(|s| {
            assert_eq!(s.bounds, screen());
            NavTransform {
                translation: -s.relative_depth.max(0.) * 0.5,
                translation_y: if s.pop {
                    s.relative_depth
                } else {
                    -s.relative_depth
                },
                opacity: 1. + s.relative_depth.min(0.),
            }
        })
    };
    let ctx = Context::default();
    let mut display = NavDisplay::new("custom-route");
    display.entry_transition =
        Some(|key| (*key == 3).then_some(NavTransition::Custom(&SLIDE).into()));
    let mut nav = NavController {
        back_stack: vec![0, 1, 2],
    };
    let frame = |display: &mut NavDisplay<u8>, nav: &mut NavController<u8>, time| {
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                display.update(ctx, nav, screen(), true);
            },
        );
    };
    frame(&mut display, &mut nav, 0.);
    nav.push(3);
    for (t, pop) in [(1., false), (2., true)] {
        if pop {
            assert!(nav.pop());
            display.entry_transition = None;
        }
        frame(&mut display, &mut nav, t);
        frame(&mut display, &mut nav, t + 0.125);
        assert_eq!(display.driver().depth(), 2.5);
        let layers: Vec<_> = display.layers().collect();
        assert_eq!(layers.len(), 4);
        assert_eq!(layers[2].translation, -0.25);
        assert_eq!(layers[3].translation_y, if pop { -0.5 } else { 0.5 });
        assert_eq!((layers[3].opacity, layers[3].scrim), (0.5, 0.125));
        assert_eq!(layers[3].removing, pop);
        frame(&mut display, &mut nav, t + 0.25);
        assert_eq!(display.driver().phase(), NavPhase::Idle);
        if !pop {
            assert_eq!(display.layers().count(), 4);
        }
    }
}

#[test]
fn directional_motion_takes_full_steps_from_pop_and_freezes_predictive_release() {
    use crate::nav::{NavGraphicsTransition, NavMotion, NavSettleSpec, NavTransform};
    use std::time::Duration;
    static POP: NavGraphicsTransition = NavGraphicsTransition {
        motion: NavMotion {
            programmatic: NavSettleSpec::linear(Duration::from_millis(250)),
            ..NavMotion::DEFAULT
        },
        ..NavGraphicsTransition::new(|_| NavTransform::default())
    };
    static BACK: NavGraphicsTransition = NavGraphicsTransition {
        motion: NavMotion {
            commit: NavSettleSpec::linear(Duration::from_millis(100)),
            cancel: NavSettleSpec::linear(Duration::from_millis(200)),
            ..NavMotion::DEFAULT
        },
        ..NavGraphicsTransition::new(|s| {
            assert!(s.pop);
            NavTransform {
                translation: s.gesture.unwrap().progress,
                translation_y: s.release_velocity,
                opacity: s.elapsed_seconds,
            }
        })
    };
    for commit in [true, false] {
        let mut d = NavDisplay::new("directional");
        d.transition = Some(NavTransitionSpec::directional(
            NavTransition::None,
            NavTransition::Custom(&POP),
            NavTransition::Custom(&BACK),
        ));
        d.reconcile(&[0], 0.);
        d.reconcile(&[0, 1], 1.);
        d.driver.advance(1.125);
        assert_eq!(d.driver.depth(), 0.5);
        assert_eq!(d.layers().last().unwrap().translation, 0.);
        assert!(d.driver.begin_back(1.25));
        d.driver.predict_back(0.25);
        d.driver.release_back(2., commit, 0.5);
        let elapsed = if commit { 0.05 } else { 0.1 };
        d.driver.advance(2. + elapsed);
        let layer = d.layers().last().unwrap();
        assert_eq!((layer.translation, layer.translation_y), (0.25, 0.5));
        assert_eq!(layer.opacity, elapsed as f32);
        assert_eq!(d.driver.depth(), if commit { 0.375 } else { 0.875 });
    }
}

#[test]
fn back_on_the_unload_frame_uses_the_new_tops_motion() {
    use crate::nav::{NavGraphicsTransition, NavMotion, NavSettleSpec, NavTransform};
    use std::time::Duration;

    const fn slide(millis: u64) -> NavGraphicsTransition {
        NavGraphicsTransition {
            motion: NavMotion {
                programmatic: NavSettleSpec::linear(Duration::from_millis(millis)),
                ..NavMotion::DEFAULT
            },
            ..NavGraphicsTransition::new(|s| NavTransform {
                translation: -s.relative_depth.min(0.),
                ..Default::default()
            })
        }
    }
    static FAST: NavGraphicsTransition = slide(250);
    static SLOW: NavGraphicsTransition = slide(500);
    let ctx = Context::default();
    let mut d = NavDisplay::new("consecutive-pops");
    d.entry_transition = Some(|key| match key {
        2 => Some(NavTransition::Custom(&FAST).into()),
        1 => Some(NavTransition::Custom(&SLOW).into()),
        _ => None,
    });
    let mut nav = NavController {
        back_stack: vec![0_u8, 1, 2],
    };
    for (time, expected) in [(0., 2.), (1., 2.), (1.25, 1.), (1.5, 0.5), (1.75, 0.)] {
        if time == 1. || time == 1.25 {
            assert!(nav.pop());
        }
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                d.update(ctx, &mut nav, screen(), true);
            },
        );
        assert_eq!(d.driver().depth(), expected);
    }
    assert_eq!(d.driver().phase(), NavPhase::Idle);
    assert_eq!(nav.back_stack, [0]);
}

#[test]
fn transition_roles_use_the_inclusive_top_band_and_removal_not_pop_direction() {
    use crate::nav::NavRole;
    let mut display = stack(&[0, 1]);
    let id = display.current_id().unwrap();
    let mut scope = display.transition_scope(id).unwrap();
    assert!(!scope.is_running());
    for removing in [true, false] {
        scope.removing = removing;
        for depth in [-0.001, 0., 0.001] {
            scope.relative_depth = depth;
            assert_eq!(scope.role(), NavRole::Top);
        }
        scope.relative_depth = 0.0011;
        assert_eq!(scope.role(), NavRole::Covered);
        scope.relative_depth = -0.0011;
        assert_eq!(
            scope.role(),
            if removing {
                NavRole::Outgoing
            } else {
                NavRole::Incoming
            }
        );
    }

    let mut nav = NavController {
        back_stack: vec![0, 1],
    };
    assert!(display.driver.begin_back(0.));
    display.driver.predict_back(0.25);
    let held = display.transition_scope(id).unwrap();
    assert!(held.pop && held.is_running());
    assert_eq!(held.role(), NavRole::Incoming);
    assert!(display.release(&mut nav, 0.1, true, 0.));
    let leaving = display.transition_scope(id).unwrap();
    assert!(leaving.is_running() && leaving.removing);
    assert_eq!(leaving.role(), NavRole::Outgoing);
}

#[test]
fn scoped_pages_keep_duplicate_keys_distinct_through_exit_and_unload() {
    use crate::nav::NavRole;
    let ctx = Context::default();
    let mut display = NavDisplay::new("scoped-pages");
    let mut nav = NavController {
        back_stack: vec![4_u8, 4],
    };
    let mut host = NavExpansionHost::new(|_, _, _, _| {}, true);
    let mut frame = |time: f64, display: &mut NavDisplay<u8>, nav: &mut NavController<u8>| {
        let mut pages = Vec::new();
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                pages.clear();
                let mut ui = Ui::new(
                    ctx.clone(),
                    Id::new("scoped"),
                    UiBuilder::new().max_rect(screen()),
                );
                if time == 0. {
                    display.show_scoped(&mut ui, nav, Color32::WHITE, |_, key, _, scope| {
                        pages.push((*key, scope));
                    });
                } else {
                    display.show_with_expansion_scoped(
                        &mut ui,
                        nav,
                        Color32::WHITE,
                        &mut host,
                        |_, key, _, scope| {
                            pages.push((*key, scope));
                            None
                        },
                    );
                }
            },
        );
        pages
    };
    let pages = frame(0., &mut display, &mut nav);
    let &[(4, root), (4, top)] = pages.as_slice() else {
        panic!("missing duplicate entry")
    };
    assert_ne!(root.id, top.id);
    assert_eq!(root.change, NavChange::MultiPush(2));
    assert_eq!(root.change, top.change);
    assert_eq!(root.role(), NavRole::Covered);
    assert_eq!(top.role(), NavRole::Top);
    assert!(nav.pop());
    let _ = frame(1., &mut display, &mut nav);
    let leaving = frame(1.1, &mut display, &mut nav);
    let &[(4, below), (4, exit)] = leaving.as_slice() else {
        panic!("missing exit")
    };
    assert_eq!((below.id, exit.id), (root.id, top.id));
    assert_eq!(exit.role(), NavRole::Outgoing);
    assert_eq!(exit.change, NavChange::Pop);
    assert_eq!(below.change, exit.change);
    assert!(exit.is_running());
    assert_eq!(
        display.transition_scope(exit.id).unwrap().relative_depth,
        exit.relative_depth
    );
    let settled = frame(2., &mut display, &mut nav);
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].1.id, root.id);
    assert!(!settled[0].1.is_running());
    assert!(display.transition_scope(exit.id).is_none());
}

#[test]
fn custom_transform_and_scrim_share_the_page_context_through_release() {
    use crate::nav::{NavBackEvent, NavGraphicsTransition, NavTransform};
    use egui::{Direction, emath::TSTransform};

    static SLIDE: NavGraphicsTransition = NavGraphicsTransition::new(|s| NavTransform {
        translation: -s.relative_depth,
        ..Default::default()
    });
    let ctx = Context::default();
    let mut display = NavDisplay::new("custom-context");
    let mut nav = NavController::new(0_u8);
    nav.push(1);
    display.entry_transition =
        Some(|key| (*key == 1).then_some(NavTransition::Custom(&SLIDE).into()));
    display.transform_with_context = Some(|style, page| {
        assert!(std::ptr::eq(style, &SLIDE));
        assert_eq!(*page.route_key, page.scope.index as u8);
        assert_eq!(page.layout_direction, Direction::RightToLeft);
        assert_eq!(
            page.window_to_local(pos2(167., 86.)),
            Some(pos2(23.5, 10.5))
        );
        assert!(page.swipe.is_none());
        let touch = page.predictive.unwrap();
        assert_eq!(touch.initial_touch_x, None);
        assert_eq!(touch.touch_x, Some(90.));
        Some(NavTransform {
            translation_y: (touch.touch_y - touch.initial_touch_y) / 100.,
            ..(style.transform)(page.scope)
        })
    });
    display.scrim_with_context = Some(|style, covered| {
        assert!(std::ptr::eq(style, &SLIDE));
        assert_eq!(*covered.route_key, 0);
        assert_eq!(covered.layout_direction, Direction::RightToLeft);
        assert_eq!(covered.layout_position_in_window(), pos2(120., 65.));
        assert_eq!(covered.predictive.unwrap().initial_touch_y, 50.);
        Some(covered.predictive.unwrap().touch_y / 100.)
    });
    let _ = ctx.run(RawInput::default(), |ctx| {
        let ui = Ui::new(
            ctx.clone(),
            Id::new("host"),
            UiBuilder::new()
                .layout(Layout::top_down(Align::Max))
                .max_rect(screen()),
        );
        ctx.set_transform_layer(ui.layer_id(), TSTransform::new(vec2(80., -35.), 2.));
        display.update_in(&ui, &mut nav, screen(), true);
    });
    let mut stream = display.begin_predictive_back_stream(&ctx, &nav).unwrap();
    let down = NavBackEvent {
        touch_y: 50.,
        ..Default::default()
    };
    let half = NavBackEvent {
        progress: 0.5,
        touch_y: 75.,
        ..down
    };
    assert!(stream.progress(&mut display, &ctx, down));
    assert!(stream.progress_sample(&mut display, &ctx, half.with_touch_x(90.)));
    let check = |display: &NavDisplay<u8>, removing| {
        let layers: Vec<_> = display.layers().collect();
        assert_eq!(layers[0].translation_y, 0.25);
        let top = &layers[1];
        assert_eq!(top.removing, removing);
        assert_eq!(
            (top.translation, top.translation_y, top.scrim),
            (0.5, 0.25, 0.375)
        );
    };
    check(&display, false);
    assert!(stream.finish(&mut display, &ctx, &mut nav, true));
    check(&display, true);
}

#[test]
fn displacement_only_prediction_falls_back_without_synthesizing_a_touch() {
    use crate::nav::{NavGraphicsTransition, NavTransform};

    static STYLE: NavGraphicsTransition = NavGraphicsTransition {
        scrim: Some(|_| 0.25),
        ..NavGraphicsTransition::new(|_| NavTransform {
            opacity: 0.75,
            ..Default::default()
        })
    };
    let ctx = Context::default();
    let mut display = NavDisplay::new("no-touch");
    let mut nav = NavController::new(0_u8);
    nav.push(1);
    display.transition = Some(NavTransition::Custom(&STYLE).into());
    display.transform_with_context = Some(|_, page| {
        assert!(page.scope.gesture.is_some());
        assert!(page.swipe.is_none() && page.predictive.is_none());
        None
    });
    display.scrim_with_context = Some(|_, page| {
        assert!(page.swipe.is_none() && page.predictive.is_none());
        None
    });
    let _ = ctx.run(RawInput::default(), |_| {});
    assert!(display.begin_predictive_back(&ctx, &nav));
    display.predict_back(&ctx, 0.5);
    let top = display.layers().last().unwrap();
    assert_eq!((top.opacity, top.scrim), (0.75, 0.125));
}

#[test]
fn page_context_uses_the_whole_transformed_host_and_resets_for_window_updates() {
    use egui::{Direction, emath::TSTransform};
    let ctx = Context::default();
    let mut display = NavDisplay::new("context-layout");
    let mut nav = NavController::new(5_u8);
    let window = pos2(167., 86.);
    let _ = ctx.run(RawInput::default(), |ctx| {
        let mut ui = Ui::new(
            ctx.clone(),
            Id::new("host"),
            UiBuilder::new()
                .layout(Layout::top_down(Align::Max))
                .max_rect(screen()),
        );
        ui.set_clip_rect(screen().shrink(30.));
        ctx.set_transform_layer(ui.layer_id(), TSTransform::new(vec2(80., -35.), 2.));
        let mut seen = None;
        display.show_with_context(&mut ui, &mut nav, Color32::WHITE, |_, page, _| {
            seen = Some(page.scope.id);
            assert_eq!(*page.route_key, 5);
            assert_eq!(page.layout_direction, Direction::RightToLeft);
            assert_eq!(page.layout_position_in_window(), pos2(120., 65.));
            assert_eq!(page.window_to_local(window), Some(pos2(23.5, 10.5)));
            assert_eq!(page.window_to_local(pos2(90., 45.)), Some(pos2(-15., -10.)));
        });
        let id = seen.unwrap();
        display.update_in(&ui, &mut nav, screen(), false);
        let page = display.transition_context(id).unwrap();
        assert_eq!(page.layout_direction, Direction::RightToLeft);
        assert_eq!(page.window_to_local(window), Some(pos2(23.5, 10.5)));
        display.update(ctx, &mut nav, screen(), false);
        let page = display.transition_context(id).unwrap();
        assert_eq!(page.layout_direction, Direction::LeftToRight);
        assert_eq!(page.window_to_local(window), Some(pos2(147., 36.)));
        assert_eq!(page.window_to_local(pos2(f32::NAN, 0.)), None);
        display.host_scale = 0.;
        assert_eq!(
            display
                .transition_context(id)
                .unwrap()
                .window_to_local(window),
            None
        );
    });
}

#[test]
fn expansion_context_keeps_the_removed_key_and_excludes_page_motion() {
    let ctx = Context::default();
    let mut display = NavDisplay::new("context-exit");
    display.entry_transition = Some(entry);
    let mut nav = NavController {
        back_stack: vec![1, 4],
    };
    let mut host = NavExpansionHost::new(|_, _, _, _| {}, true);
    let mut exiting = None;
    for time in [0., 1., 1.1, 2.] {
        if time == 1. {
            exiting = display.current_id();
            assert!(nav.pop());
        }
        let mut moving = false;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                let mut ui = Ui::new(
                    ctx.clone(),
                    Id::new("viewport"),
                    UiBuilder::new().max_rect(screen()),
                );
                display.show_with_expansion_context(
                    &mut ui,
                    &mut nav,
                    Color32::WHITE,
                    &mut host,
                    |ui, page, _| {
                        if page.scope.removing {
                            assert_eq!(Some(page.scope.id), exiting);
                            assert_eq!(*page.route_key, 4);
                            assert_eq!(page.window_to_local(screen().min), Some(Pos2::ZERO));
                            moving = ui.max_rect().min.x > screen().min.x;
                        }
                        None
                    },
                );
            },
        );
        if time == 1.1 {
            assert!(moving);
            let page = display.transition_context(exiting.unwrap()).unwrap();
            assert_eq!(*page.route_key, 4);
            assert_eq!(nav.current(), Some(&1));
        }
    }
    assert!(display.transition_context(exiting.unwrap()).is_none());
}
