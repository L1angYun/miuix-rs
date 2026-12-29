// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
}

fn swipe() -> CrossActivitySample {
    CrossActivitySample {
        size: vec2(400.0, 800.0),
        pixels_per_point: 2.0,
        phase: NavPhase::Gesture,
        gesture: Some(CrossActivityGesture {
            progress: 0.1625,
            edge: CrossActivityEdge::Left,
            touch_delta_y: 400.0,
        }),
        ..Default::default()
    }
}

#[test]
fn reference_cubic_midpoints_and_knot() {
    near(cross_activity_easing(0.089_583_13), 0.0725);
    near(cross_activity_easing(0.166666), 0.4);
    near(cross_activity_easing(0.31770813), 0.8575);
    near(back_easing(0.1625), 0.5375);
    near(cross_activity_easing(1.0), 1.0);
}

#[test]
fn easing_derivative_uses_the_correct_segment_and_tangent_at_the_knot() {
    // At t = 1/2 the common 3/4 factor in both coordinate derivatives
    // cancels. These are the control points in the unscaled AOSP path.
    near(easing_sample(0.).1, 0.);
    near(
        easing_sample(0.089_583_13).1,
        (0.06 + 0.4) / (0.133333 - 0.05 + 0.166666),
    );
    near(
        easing_sample(0.166666).1,
        (0.82 - 0.4) / (0.208333 - 0.166666),
    );
    near(
        easing_sample(0.31770813).1,
        (1. - 0.82 + 1. - 0.4) / (0.25 - 0.208333 + 1. - 0.166666),
    );
    near(easing_sample(1.).1, 0.);
    let mut previous = 0.;
    for index in 1..4096 {
        let (progress, slope) = easing_sample(index as f32 / 4096.);
        assert!((previous..=1.).contains(&progress));
        assert!(slope > 0. && slope.is_finite());
        previous = progress;
    }
}

#[test]
fn classic_fades_are_clock_driven_and_role_gated() {
    let mut s = CrossActivitySample {
        phase: NavPhase::Programmatic,
        ..Default::default()
    };
    near(s.frame(true).translation.x, 96.0);
    near(s.frame(true).opacity, 0.0);
    near(s.frame(false).opacity, 1.0);
    s.elapsed_seconds = 0.0915;
    near(s.frame(true).opacity, 0.5);
    s.pop = true;
    s.elapsed_seconds = 0.0765;
    near(s.frame(true).opacity, 0.5);
    near(s.frame(false).opacity, 1.0);
    s.elapsed_seconds = CROSS_ACTIVITY_DURATION;
    assert_eq!(s.frame(false), CrossActivityFrame::default());
    near(s.frame(true).opacity, 0.0);
    near(s.frame(true).translation.x, 96.0);
    s.phase = NavPhase::Idle;
    near(s.frame_at_depth(-0.42, true).opacity, 0.5);
}

#[test]
fn drag_synchronizes_layers_and_snaps_physical_edges() {
    let mut s = swipe();
    let top = s.frame(true);
    let below = s.frame(false);
    near(top.scale, 0.94625);
    near(top.scale, below.scale);
    near(top.opacity, 1.0);
    near(below.scrim, 1.0);
    near(top.translation.y, 13.5);
    near(top.translation.y, below.translation.y);
    assert!(top.translation.x > 5.0);
    for frame in [top, below] {
        let edge = (frame.translation.x + 200.0 * (1.0 - frame.scale)) * 2.0;
        near(edge, edge.round());
        near(frame.scale * 800.0, (frame.scale * 800.0).round());
    }
    s.gesture.as_mut().unwrap().edge = CrossActivityEdge::Right;
    assert!(s.frame(true).translation.x.abs() <= 0.251);
    near(pixel(-1.5), -1.0);
}

#[test]
fn commit_separates_bounce_travel_and_wall_clock_alpha() {
    let mut s = swipe();
    let start = s.frame(true);
    s.phase = NavPhase::Commit;
    near(s.frame(true).scale, start.scale);
    near(s.frame(true).translation.x, start.translation.x);
    s.elapsed_seconds = 0.045;
    let slow = s.frame(true);
    near(slow.opacity, 0.5);
    near(s.frame(false).scrim, 0.9);
    s.release_velocity = 4.0;
    let fast = s.frame(true);
    assert!(fast.scale < slow.scale);
    near(fast.scale, s.frame(false).scale);
    near(fast.opacity, slow.opacity);
    s.elapsed_seconds = 0.09;
    near(s.frame(true).opacity, 0.0);
    s.elapsed_seconds = CROSS_ACTIVITY_DURATION;
    assert_eq!(s.frame(false), CrossActivityFrame::default());
    let tap = CrossActivityGesture::default();
    assert!((0.96..0.97).contains(&bounce_scale(tap, 0.0, 0.08)));
    near(bounce_scale(tap, 1e6, 0.08), bounce_scale(tap, 100.0, 0.08));
}

#[test]
fn cancellation_retraces_the_gesture_without_commit_fade() {
    let mut s = swipe();
    let start = s.frame(true);
    s.phase = NavPhase::Cancel;
    assert_eq!(s.frame(true), start);
    s.elapsed_seconds = 0.05;
    let returning = s.frame(true);
    assert!(returning.scale > start.scale && returning.scale < 1.0);
    near(returning.opacity, 1.0);
    near(s.frame(false).scrim, 1.0);
    s.elapsed_seconds = 0.5;
    assert_eq!(s.frame(true), CrossActivityFrame::default());
    near(s.frame(false).translation.x, -96.0);
}

#[test]
fn centered_transforms_keep_pixel_edges_at_fractional_density() {
    let mut sample = swipe();
    sample.pixels_per_point = 1.75;
    sample.size = vec2(720., 1563.) / sample.pixels_per_point;
    sample.gesture.as_mut().unwrap().touch_delta_y = -42.;
    let host = Rect::from_min_size(egui::pos2(24., 84.), sample.size);
    for upper in [false, true] {
        let frame = sample.frame(upper);
        let transformed = frame.transform(host) * host;
        assert!(frame.translation.y < 0.);
        assert!(
            transformed
                .center()
                .distance(host.center() + frame.translation)
                < 0.001
        );
        for x in [transformed.left(), transformed.right(), transformed.top()] {
            let pixel = x * sample.pixels_per_point;
            assert!((pixel - pixel.round()).abs() < 0.001);
        }
    }
}

#[test]
fn resident_top_never_inherits_the_other_layers_fade() {
    for pop in [false, true] {
        let sample = CrossActivitySample {
            pop,
            phase: NavPhase::Programmatic,
            elapsed_seconds: if pop { 0.44 } else { 0. },
            ..Default::default()
        };
        for depth in [-0.001, 0., 0.5] {
            near(sample.frame_at_depth(depth, pop).opacity, 1.);
        }
        near(sample.frame_at_depth(-0.2, !pop).opacity, 1.);
        near(sample.frame_at_depth(-0.2, pop).opacity, 0.);
    }
}

#[test]
fn regrab_retains_depth_fade_and_gesture_cap_keeps_the_lower_layer_parked() {
    let mut sample = swipe();
    let span = sample.depth_fraction();
    let depth = span * (1. - 0.5 / 3.5) - 1.;
    near(sample.frame_at_depth(depth, true).opacity, 0.5);
    near(sample.frame_at_depth(depth, false).opacity, 1.);
    sample.gesture.as_mut().unwrap().progress = 1.25;
    near(sample.depth_fraction(), MIN_SPAN);
    near(sample.frame(false).scrim, 1.);
    near(sample.frame(false).translation.x, -96.);
    near(sample.frame(true).opacity, 1.);
}
