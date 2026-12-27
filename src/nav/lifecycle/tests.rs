// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::super::{NavController, NavDisplay};
use super::*;
use NavEntryLifecycle::{Created, Destroyed, Resumed, Started};
use egui::{Context, RawInput, Sense, emath::TSTransform, pos2, vec2};

fn source(x: f32) -> NavExpandSourceBounds {
    let full = Rect::from_min_size(pos2(x, 10.), vec2(80., 50.));
    let visible = Rect::from_min_size(pos2(x, 20.), vec2(80., 40.));
    NavExpandSourceBounds::new(full, visible)
}

#[test]
fn endpoint_and_midpoints_belong_to_only_one_lifecycle_window() {
    for (d, expected) in [
        (-2., Created),
        (-1., Created),
        (-0.999, Started),
        (-0.501, Started),
        (-0.5, Resumed),
        (0., Resumed),
        (0.499, Resumed),
        (0.5, Started),
        (3., Started),
    ] {
        assert_eq!(nav_max_lifecycle_for(d, false, false), expected);
        assert_eq!(nav_max_lifecycle_for(d, false, true), expected.min(Started));
        for active in [true, false] {
            assert_eq!(nav_max_lifecycle_for(d, true, active), Created);
        }
    }
}

#[test]
fn covered_entries_do_not_begin_a_return_during_the_upper_gesture() {
    for phase in [
        NavPhase::Idle,
        NavPhase::Programmatic,
        NavPhase::Gesture,
        NavPhase::Cancel,
        NavPhase::Commit,
    ] {
        assert!(!nav_is_returning(false, phase, true));
        assert!(nav_is_returning(true, phase, true));
        assert!(nav_is_returning(true, phase, false));
        assert_eq!(
            nav_is_returning(false, phase, false),
            !matches!(phase, NavPhase::Idle | NavPhase::Programmatic)
        );
    }
}

#[test]
fn retained_endpoint_can_reverse_before_the_host_is_destroyed() {
    let id = Id::new("detail");
    let mut entries = NavLifecycle::default();
    assert_eq!(entries.state(id), None);
    assert_eq!(entries.update(id, 0., false, false), Resumed);
    assert_eq!(entries.update(id, -0.2, false, true), Started);
    assert_eq!(entries.update(id, -1., true, false), Created);
    assert_eq!(entries.update(id, -0.9, false, false), Started);
    assert!(entries.update(id, -0.5, false, false).resumed());
    assert_eq!(entries.remove(id), Some(Destroyed));
    assert_eq!(entries.state(id), None);
    assert_eq!(entries.remove(id), None);
}

#[test]
fn fallback_is_frozen_until_cancellation_settles_or_the_anchor_changes() {
    let id = Id::new("detail");
    let anchor = Id::new("row");
    let mut entries = NavLifecycle::default();
    let unexpected = || -> Option<NavExpandSourceBounds> {
        panic!("a locked fallback or a reset must not measure")
    };
    assert_eq!(entries.return_bounds(id, anchor, true, None), None);
    for phase in [NavPhase::Gesture, NavPhase::Cancel] {
        let returning = nav_is_returning(false, phase, false);
        assert_eq!(
            entries.return_bounds_with(id, anchor, returning, unexpected),
            None
        );
    }
    assert_eq!(
        entries.return_bounds_with(id, anchor, false, unexpected),
        None
    );
    let current = Some(source(20.));
    assert_eq!(entries.return_bounds(id, anchor, true, current), current);
    let other = anchor.with(2);
    assert_eq!(entries.return_bounds(id, other, true, None), None);
    assert_eq!(entries.return_bounds(id, other, true, current), None);
    assert_eq!(entries.return_bounds(id, anchor, true, current), current);
}

#[test]
fn live_return_follows_scroll_retains_both_rectangles_and_recovers() {
    let id = Id::new("detail");
    let anchor = Id::new("row");
    let mut entries = NavLifecycle::default();
    for x in [12., 26., 44.] {
        assert_eq!(
            entries.return_bounds(id, anchor, true, Some(source(x))),
            Some(source(x))
        );
    }
    let last = source(44.).with_live_visibility(false);
    for current in [None, Some(source(20.).with_live_visibility(false)), None] {
        let returning = nav_is_returning(true, NavPhase::Commit, false);
        assert_eq!(
            entries.return_bounds(id, anchor, returning, current),
            Some(last)
        );
    }
    let restored = Some(source(50.));
    assert_eq!(entries.return_bounds(id, anchor, true, restored), restored);
}

#[test]
fn an_invalid_or_fully_clipped_initial_source_cannot_become_a_landing_target() {
    let mut entries = NavLifecycle::default();
    let anchor = Id::new("control");
    let full = source(0.).full;
    for (i, bounds) in [
        NavExpandSourceBounds::new(Rect::EVERYTHING, full),
        NavExpandSourceBounds::new(full, Rect::NOTHING),
        NavExpandSourceBounds::new(full, full.translate(vec2(100., 0.))),
        NavExpandSourceBounds::new(full, Rect::ZERO),
        source(0.).with_live_visibility(false),
    ]
    .into_iter()
    .enumerate()
    {
        let id = anchor.with(i);
        assert_eq!(entries.return_bounds(id, anchor, true, Some(bounds)), None);
        assert_eq!(
            entries.return_bounds(id, anchor, true, Some(source(1.))),
            None
        );
    }
}

#[test]
fn response_measurement_combines_layer_transform_ancestor_clip_and_window_clip() {
    let ctx = Context::default();
    let _ = ctx.run(RawInput::default(), |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let delta = vec2(100., 40.);
                ctx.set_transform_layer(ui.layer_id(), TSTransform::from_translation(delta));
                let measured = source(10.);
                ui.set_clip_rect(measured.visible);
                let response = ui.interact(measured.full, Id::new("item"), Sense::click());
                let host = Rect::from_min_max(pos2(120., 0.), pos2(400., 400.));
                let actual = NavLifecycle::source_bounds(&response, host).unwrap();
                assert_eq!(actual.full, measured.full.translate(delta));
                assert_eq!(
                    actual.visible,
                    Rect::from_min_max(pos2(120., 60.), pos2(190., 100.))
                );
                assert!(actual.is_live_visible);
                assert!(
                    NavLifecycle::source_bounds(&response, host.translate(vec2(500., 0.)))
                        .is_none()
                );
            });
    });
}

#[test]
fn duplicate_route_instances_keep_separate_sources_through_commit_and_unload() {
    let ctx = Context::default();
    let mut controller = NavController::new(2_u32);
    controller.push(2);
    let mut display = NavDisplay::new("stack");
    let mut entries = NavLifecycle::default();
    let frame = |display: &mut NavDisplay<u32>, nav: &mut NavController<u32>, time| {
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                display.update(ctx, nav, ctx.screen_rect(), true);
            },
        );
    };
    frame(&mut display, &mut controller, 0.);
    let leaving = display.current_id().unwrap();
    assert!(display.begin_predictive_back(&ctx, &controller));
    display.predict_back(&ctx, 0.65);
    let anchor = Id::new("same-anchor");
    let covered = display.layers().find(|entry| entry.index == 0).unwrap().id;
    assert_ne!(covered, leaving);
    for layer in display.layers() {
        let state = entries.update_layer(&layer, display.driver());
        assert_eq!(state, Started);
        assert_eq!(state.resumed(), layer.resumed);
    }
    assert_eq!(entries.return_bounds(covered, anchor, true, None), None);
    let source = source(12.);
    assert_eq!(
        entries.return_bounds(leaving, anchor, true, Some(source)),
        Some(source)
    );
    assert!(display.end_predictive_back(&ctx, &mut controller, true, 0.));
    entries.retain(|id| display.contains(id));
    for layer in display.layers() {
        let state = entries.update_layer(&layer, display.driver());
        assert_eq!(state.resumed(), layer.resumed);
    }
    assert_eq!(entries.state(covered), Some(Resumed));
    assert_eq!(entries.state(leaving), Some(Created));
    assert_eq!(
        entries.return_bounds(leaving, anchor, true, None),
        Some(source.with_live_visibility(false))
    );
    assert_eq!(
        entries.return_bounds(covered, anchor, true, Some(source)),
        None
    );
    frame(&mut display, &mut controller, 2.);
    entries.retain(|id| display.contains(id));
    assert_eq!(entries.state(leaving), None);
    assert_eq!(entries.state(covered), Some(Resumed));
    assert_eq!(entries.return_bounds(leaving, anchor, true, None), None);
}
