// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Drag and nested fling cases for BottomSheetContentLayout.kt (Apache-2.0).

use super::*;
use crate::GlassBottomSheet;
use egui::{Event, PointerButton, Pos2, RawInput};

#[test]
fn recorded_acceleration_and_reversal_match_the_compose_spring_at_50_ms() {
    // Actual physical inputs from the two 60 Hz controls.py traces. At
    // frame 75 the handle centers were 1160.5 and 119.5 px, relative to
    // resting centers of 680.5 and 21.5 px. Both themes gave the same shifts.
    for (height, start, offsets, phase, shift) in [
        (
            904.,
            680.,
            [7., 14., 21., 35., 63., 112.],
            Phase::Fling,
            480.,
        ),
        (
            1563.,
            21.,
            [84., 210., 336., 420., 385., 308.],
            Phase::Settling,
            98.,
        ),
    ] {
        let ctx = Context::default();
        let density = 1.75;
        let screen = vec2(720., 1563.) / density;
        let key = BottomSheet::new(("glass", "trace")).id.with("motion");
        let mut open = true;
        ctx.style_mut(|style| {
            style.spacing.item_spacing.y = 0.;
            style.animation_time = 0.;
        });
        let point = |dy| egui::pos2(360. / density, (start + dy) / density);
        for frame in 57..=72 {
            if frame == 59 {
                ctx.style_mut(|style| style.animation_time = 0.2);
            }
            let events = match frame {
                58 => vec![Event::PointerMoved(point(0.))],
                59 | 72 => vec![Event::PointerButton {
                    pos: point(if frame == 59 { 0. } else { offsets[5] }),
                    pressed: frame == 59,
                    button: PointerButton::Primary,
                    modifiers: Default::default(),
                }],
                66..=71 => vec![Event::PointerMoved(point(offsets[frame - 66]))],
                _ => vec![],
            };
            let mut raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                time: Some(frame as f64 / 60.),
                events,
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let _ = ctx.run(raw, |ctx| {
                GlassBottomSheet::new("trace")
                    .show(ctx, &mut open, |ui| ui.add_space(height / density - 24.));
            });
            if frame == 71 {
                let s = ctx.data(|d| d.get_temp::<State>(key)).unwrap();
                assert_eq!((s.y * density).round(), offsets[5]);
            }
        }
        let s = ctx.data(|d| d.get_temp::<State>(key)).unwrap();
        assert_eq!(s.phase, phase);
        let (spring, target) = if phase == Phase::Fling {
            (Spring::slide(), screen.y)
        } else {
            (Spring::new(0.85, 0.35), 0.)
        };
        // Isolate the initial velocity from the frame scheduler by sampling
        // the release trajectory at exactly the reference play time.
        let (y, _) = spring.step(s.y, s.velocity, target, 0.050 - s.elapsed);
        assert_eq!((y * density).round(), shift);
    }
}

#[test]
fn half_sheet_handle_release_inherits_only_an_active_drag_tween() {
    // Both reference traces hold the pointer still through the initial 100 ms
    // press, then drag. Only the fast release interrupts the second tween.
    for (offsets, release, width) in [
        (&[7., 14., 21., 35., 63., 112.][..], 72, 84.),
        (&[21., 42., 63., 84., 105., 126., 147., 168.][..], 81, 88.),
    ] {
        let ctx = crate::typography::test_metrics_context(true);
        let density = 1.75;
        let screen = vec2(720., 1563.) / density;
        let mut open = true;
        ctx.style_mut(|style| {
            style.spacing.item_spacing.y = 0.;
            style.animation_time = 0.;
        });
        let point = |dy: f32| egui::pos2(360. / density, (680. + dy) / density);
        for frame in 57..=release + 3 {
            if frame == 59 {
                ctx.style_mut(|style| style.animation_time = 0.2);
            }
            let events = match frame {
                58 => vec![Event::PointerMoved(point(0.))],
                _ if frame == 59 || frame == release => vec![Event::PointerButton {
                    pos: point(if frame == 59 {
                        0.
                    } else {
                        *offsets.last().unwrap()
                    }),
                    pressed: frame == 59,
                    button: PointerButton::Primary,
                    modifiers: Default::default(),
                }],
                _ if (66..66 + offsets.len()).contains(&frame) => {
                    vec![Event::PointerMoved(point(offsets[frame - 66]))]
                }
                _ => vec![],
            };
            let mut raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                time: Some(frame as f64 / 60.),
                events,
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let out = ctx.run(raw, |ctx| {
                BottomSheet::new("grip")
                    .drag_handle_color(Color32::RED)
                    .show(ctx, &mut open, |ui| ui.add_space(904. / density - 24.));
            });
            let expected = if frame == 58 {
                79.
            } else if frame == release - 1 || frame == release {
                96.
            } else if frame == release + 3 {
                width
            } else {
                continue;
            };
            let held = (59..release).contains(&frame);
            let tint = Color32::RED.gamma_multiply(if held { 0.35 } else { 0.2 });
            let rect = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Path(p) if p.fill == tint => Some(Rect::from_points(&p.points)),
                    _ => None,
                })
                .expect("handle");
            assert_eq!((rect.width() * density).round(), expected, "frame {frame}");
            assert!(((rect.center().y * density).fract() - 0.5).abs() < 0.001);
            if held {
                // The measured 7 px shape grows 0.525 px on either side.
                assert!((rect.height() * density - 8.05).abs() < 0.001);
                let edges = out.shapes.iter().filter(|s| {
                    matches!(&s.shape, Shape::Path(p) if p.fill == tint.gamma_multiply(0.525))
                        && (s.clip_rect.height() * density - 1.).abs() < 0.001
                });
                assert_eq!(edges.count(), 2);
            }
        }
    }
}

#[test]
fn handle_retarget_uses_the_previous_sample_and_respects_reduced_motion() {
    let ctx = Context::default();
    let mut header = HeaderMotion::default();
    let mut sample = |time, held, restart| {
        if restart {
            header.start_handle_drag();
        }
        let mut value = 0.;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    value = header.press(ui, held);
                    assert_eq!(header.press(ui, held), value);
                });
            },
        );
        value
    };
    let ease = crate::easing::fast_out_slow_in;
    assert_eq!(sample(0., true, false), 0.);
    let last = sample(0.037, true, false);
    assert!((last - ease(0.37)).abs() < 1e-5);
    let drag = sample(0.060, true, true);
    assert!((drag - egui::lerp(last..=1., ease(0.23))).abs() < 1e-5);
    let released = sample(0.075, false, false);
    assert!((released - drag * (1. - ease(0.10))).abs() < 1e-5);
    ctx.style_mut(|style| style.animation_time = 0.);
    assert_eq!(sample(0.080, false, false), 0.);
    assert_eq!(sample(0.085, true, true), 1.);
    assert_eq!(sample(0.090, false, false), 0.);
}

#[test]
fn glass_handle_and_nested_body_use_the_final_release_velocity() {
    // At 20 ms per movement, averaging from DOWN through UP would dismiss
    // the reversal and the pause, but reject both accelerating flings.
    // The first two speeds are the endpoint derivatives of the quadratic
    // fits, which exceed the last segments' -3500 and +1800 dp/s.
    for body in [false, true] {
        for (moves, hold, speed, dismiss) in [
            (&[150., 250., 180.][..], 0.020, -5050., false),
            (&[8., 20., 56.][..], 0.020, 1950., true),
            // Each segment is below 800 dp/s, but the fitted speed crosses it.
            (&[8., 20., 35.][..], 0.020, 847.5, true),
            (&[40., 110.][..], 0.050, 0., false),
        ] {
            let ctx = Context::default();
            ctx.style_mut(|style| style.animation_time = 0.);
            let id = BottomSheet::new(("glass", "release")).id;
            let mut open = true;
            let mut frame = |time, events| {
                let mut raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 800.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(1.75);
                let mut response = None;
                let _ = ctx.run(raw, |ctx| {
                    response = Some(
                        GlassBottomSheet::new("release")
                            .title("Downloads")
                            .progressive_blur(true)
                            .body_scroll_id(0)
                            .show(ctx, &mut open, |ui| ui.add_space(1200.)),
                    );
                });
                response.unwrap()
            };
            let state = || {
                ctx.data(|d| d.get_temp::<State>(id.with("motion")))
                    .unwrap()
            };
            frame(0.96, vec![]);
            let panel = frame(0.98, vec![]).rect.unwrap();
            let start = panel.center_top() + vec2(0., if body { 200. } else { 12. });
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Default::default(),
            };
            frame(1., vec![Event::PointerMoved(start), button(start, true)]);
            let mut time = 1.;
            for &dy in moves {
                time += 0.020;
                frame(time, vec![Event::PointerMoved(start + vec2(0., dy))]);
                assert_eq!(state().y, dy);
                assert_eq!(state().scroll_y, 0.);
            }
            ctx.style_mut(|style| style.animation_time = 0.2);
            let dy = *moves.last().unwrap();
            let response = frame(time + hold, vec![button(start + vec2(0., dy), false)]);
            assert!(!response.dismiss_requested && !response.finished);
            let s = state();
            assert!(s.drag.is_none());
            assert!(ctx.data(|d| d.get_temp::<GestureVelocity>(id.with("handle")).is_none()));
            let (spring, target) = if dismiss {
                assert_eq!(s.phase, Phase::Fling);
                (Spring::slide(), 800.)
            } else {
                assert_eq!(s.phase, Phase::Settling);
                (Spring::new(0.85, 0.35), 0.)
            };
            assert_eq!(s.y, dy);
            assert!((s.velocity - speed).abs() < 0.01);
            assert_eq!(s.scroll_y, 0.);
            assert!((s.opacity(true) - (1. - dy / s.height())).abs() < 0.0001);
            let next = frame(time + hold + 0.020, vec![]);
            assert!(!next.dismiss_requested && !next.finished);
            let s = state();
            let (y, v) = spring.step(dy, speed, target, 0.020);
            assert!((s.y - y).abs() < 0.001);
            assert!((s.velocity - v).abs() < 0.01);
            assert_eq!(s.scroll_y, 0.);
            assert!((s.opacity(true) - (1. - y / s.height())).abs() < 0.0001);
            let mut finished = 0;
            for n in 2..=60 {
                let r = frame(time + hold + f64::from(n) * 0.020, vec![]);
                assert_eq!(r.dismiss_requested, r.finished);
                finished += usize::from(r.finished);
            }
            assert_eq!(finished, usize::from(dismiss));
            assert_eq!(open, !dismiss);
            if !dismiss {
                assert_eq!((state().y, state().velocity), (0., 0.));
            }
        }
    }
}

#[test]
fn cancelled_back_restores_the_offset_then_the_scrim_under_a_new_sheet() {
    // BottomSheetContentLayout.resetGesture runs two 150 ms tweens in sequence.
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut open = true;
        let mut top = false;
        let mut draw = |ms, progress, mount| {
            top |= mount;
            let mut layer = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 720.))),
                    time: Some(1. + f64::from(ms) / 1000.),
                    ..Default::default()
                },
                |ctx| {
                    let body = |ui: &mut Ui| {
                        ui.add_space(220.);
                        ui.layer_id()
                    };
                    let response = if glass {
                        GlassBottomSheet::new("preview")
                            .back_progress(progress)
                            .show(ctx, &mut open, body)
                    } else {
                        BottomSheet::new("preview")
                            .back_progress(progress)
                            .show(ctx, &mut open, body)
                    };
                    layer = response.inner;
                    BottomSheet::new("top").show(ctx, &mut top, |ui| ui.add_space(120.));
                },
            );
            assert!(open);
            let key = layer.unwrap().id.with("motion");
            ctx.data(|d| d.get_temp::<State>(key)).unwrap()
        };
        draw(-60, 0., false);
        draw(-40, 0., false);
        ctx.style_mut(|style| style.animation_time = 0.2);
        let preview = draw(-20, 0.5, false);
        assert_eq!(preview.y, 0.5 * preview.height());
        let start = draw(0, 0., true);
        assert_eq!(start.y, preview.y);
        let mid = draw(75, 0., false);
        assert!((mid.y / preview.y - 0.2244).abs() < 0.001);
        assert_eq!(mid.opacity(true), 0.5);
        let aligned = draw(150, 0., false);
        assert_eq!((aligned.y, aligned.opacity(true)), (0., 0.5));
        assert!(aligned.moving());
        let fading = draw(225, 0., false);
        assert!((fading.opacity(true) - 0.8878).abs() < 0.001);
        let idle = draw(300, 0., false);
        assert_eq!((idle.y, idle.opacity(true)), (0., 1.));
        assert!(!idle.moving());
    }
}

#[test]
fn released_springs_sample_whole_milliseconds_from_pointer_up() {
    // sheet-dismiss and half-sheet-rebound: the finger stopped before UP.
    let viewport = 1563. / 1.75;
    for (motion, phase, y, target, response) in [
        (SheetMotion::Default, Phase::Fling, 192., viewport, 0.4),
        (SheetMotion::Glass, Phase::Settling, 96., 0., 0.35),
    ] {
        let mut state = State::new(viewport);
        state.dim = 1.;
        state.y = y;
        state.begin(Phase::Settling);
        state.drag = Some(Drag {
            last: egui::pos2(0., y),
            body: false,
            pending: false,
            can_pull: None,
        });
        let mut input = egui::InputState::default();
        let held = state.frame_delta(&input, Some(Phase::Settling));
        state.advance(held, viewport, motion, true);
        assert_eq!(state.y, y);
        state.drag = None;
        if phase == Phase::Fling {
            state.begin(phase);
        }
        let spring = Spring::new(0.85, response);
        for (frame, ms) in [(0, 0), (1, 16), (2, 33), (3, 50), (9, 150)] {
            input.time = 1. + f64::from(frame) / 60.;
            let previous = if frame == 0 { Phase::Settling } else { phase };
            let dt = state.frame_delta(&input, Some(previous));
            state.advance(dt, viewport, motion, true);
            let (expected_y, expected_v) = spring.step(y, 0., target, ms as f32 / 1000.);
            assert!((state.y - expected_y).abs() < 0.001);
            assert!((state.velocity - expected_v).abs() < 0.01);
        }
    }
}
