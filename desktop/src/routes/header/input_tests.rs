// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Event, Frame, PointerButton, Pos2, RawInput, pos2};
use miuix::{ScrollBoundary, take_haptic_events};
use std::time::Duration;

fn frame(ctx: &Context, index: u32, events: Vec<Event>, travel: f32, glass: bool) -> TitleMotion {
    let key = Id::new("shared-title");
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
            time: Some(f64::from(index) / 60.),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut motion = ui
                    .data(|d| d.get_temp::<TitleMotion>(key))
                    .unwrap_or_default();
                let offset = motion.offset(ui, travel, glass);
                let mut out = ScrollArea::vertical()
                    .vertical_scroll_offset(offset)
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |list| {
                        list.set_min_height(900.);
                        TitleMotion::wheel_pending(list)
                    });
                motion.finish(ui, key, &mut out, offset, [0., 0.], &[]);
            });
        },
    );
    ctx.data(|d| d.get_temp::<TitleMotion>(key)).unwrap()
}

fn button(y: f32, pressed: bool) -> Event {
    Event::PointerButton {
        pos: pos2(120., y),
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

#[test]
fn hover_after_pointer_up_preserves_the_owned_kinetic_path_and_boundary_feedback() {
    let trace = |hover| {
        let ctx = Context::default();
        let mut offsets = Vec::new();
        let mut hits = Vec::new();
        for index in 0..12 {
            let mut input = match index {
                1 => vec![Event::PointerMoved(pos2(120., 500.))],
                2 => vec![button(500., true)],
                3 => vec![Event::PointerMoved(pos2(120., 410.))],
                4 => vec![Event::PointerMoved(pos2(120., 320.))],
                5 => vec![button(320., false)],
                _ => vec![],
            };
            if hover && index == 5 {
                input.push(Event::PointerMoved(pos2(120., 590.)));
            }
            let motion = frame(&ctx, index, input, 0., true);
            offsets.push(motion.state.scroll_offset());
            for event in take_haptic_events(&ctx) {
                hits.push((index, event.boundary));
            }
        }
        (offsets, hits)
    };
    let (clean, expected) = trace(false);
    let (batched, actual) = trace(true);
    assert!((clean[4] - 180.).abs() < 0.01);
    assert!((clean[5] - (180. + (3600. - 1000. / 60.) / 60.)).abs() < 0.01);
    assert_eq!(expected.len(), 1);
    assert_eq!(expected[0].1, Some(ScrollBoundary::Bottom));
    assert_eq!(actual, expected);
    for (a, b) in clean.iter().zip(batched) {
        assert!((a - b).abs() < 0.01);
    }
}

#[test]
fn partial_title_sleeps_until_the_wheel_settle_deadline() {
    for predicted_dt in [1. / 30., 1. / 60., 1. / 144.] {
        let ctx = Context::default();
        let mut motion = TitleMotion::default();
        let mut delay = |time, wheel| {
            let input = RawInput {
                time: Some(time),
                predicted_dt,
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                let ui = Ui::new(ctx.clone(), Id::new("title"), UiBuilder::new());
                if wheel {
                    motion.record(&ui, 20., true, false);
                }
                motion.offset(&ui, 40., true);
            });
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        for _ in 0..4 {
            delay(0., false);
        }
        assert_eq!(delay(0., true), Duration::from_millis(180));
        assert_eq!(delay(0.175, false), Duration::from_millis(5));
        assert_eq!(delay(0.180, false), Duration::ZERO);
    }
}

#[cfg(target_os = "windows")]
#[test]
fn an_extra_layout_during_a_short_wheel_impulse_keeps_the_logical_deadline() {
    let ctx = Context::default();
    let mut motion = TitleMotion::default();
    let raw = RawInput {
        time: Some(1.),
        events: vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0., -0.125),
            modifiers: Default::default(),
        }],
        ..Default::default()
    };
    let mut samples = Vec::new();
    let _ = ctx.run(raw, |ctx| {
        let ui = Ui::new(ctx.clone(), Id::new("short-wheel"), UiBuilder::new());
        let visible = motion.offset(&ui, 40., true);
        let first = ctx.current_pass_index() == 0;
        let logical = motion.wheel.after(&ui, first, visible, visible, 40., 800.);
        motion.record(&ui, logical, first, false);
        samples.push((visible, logical, motion.state.settle_deadline()));
        if first {
            ctx.request_discard("Remeasure a nested list");
        }
    });
    assert_eq!(samples, [(0., 5., Some(1.18)); 2]);
}

#[cfg(target_os = "windows")]
#[test]
fn a_partial_line_wheel_snap_waits_for_the_terminal_title_tick() {
    for glass in [true, false] {
        let ctx = Context::default();
        for index in 0..=15 {
            let events = if index == 1 {
                vec![
                    Event::PointerMoved(pos2(120., 300.)),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: vec2(0., -1.),
                        modifiers: Default::default(),
                    },
                ]
            } else {
                vec![]
            };
            let motion = frame(&ctx, index, events, 42., glass);
            if (3..=13).contains(&index) {
                // One 30-point line starts with 6 and finishes the remaining
                // 24 ms tween on frame 3. Frame 12 is already 180 ms from
                // the raw event but still only 150 ms from the final tick.
                assert!((motion.state.scroll_offset() - 30.).abs() < 0.01);
                assert!((motion.state.settle_deadline().unwrap() - (3. / 60. + 0.18)).abs() < 1e-6);
                assert!(!motion.state.is_snapping());
            } else if index == 15 {
                assert!(motion.state.scroll_offset() > 30.);
            }
        }
    }
}

fn point_tick(distance: f32) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos2(120., 300.)),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., -distance),
            modifiers: Default::default(),
        },
    ]
}

#[test]
fn the_first_list_drag_counts_only_motion_after_the_press() {
    let moved = |y| Event::PointerMoved(pos2(120., y));
    for (hover, end, expected) in [(306., 300., 6.), (480., 270., 36.), (100., 270., 36.)] {
        let ctx = Context::default();
        frame(&ctx, 0, vec![], 0., true);
        frame(&ctx, 1, point_tick(6.), 0., true);
        frame(&ctx, 2, vec![moved(hover)], 0., true);
        let press = frame(
            &ctx,
            3,
            vec![moved(300.), button(300., true), moved(end)],
            0.,
            true,
        );
        assert_eq!(press.state.scroll_offset(), expected, "hover={hover}");
        let next = frame(&ctx, 4, vec![moved(end - 20.)], 0., true);
        assert_eq!(next.state.scroll_offset(), expected + 20.);
    }
}

#[test]
fn a_precise_tick_finishes_the_title_before_the_body_can_move() {
    for glass in [false, true] {
        let ctx = Context::default();
        frame(&ctx, 0, vec![], 40., glass);
        for index in 1..=6 {
            frame(&ctx, index, point_tick(6.), 40., glass);
        }
        // The last six-point impulse has only four points of title left.
        // onPreScroll consumes all six, leaving no overlap for the buttons.
        let edge = frame(&ctx, 7, point_tick(6.), 40., glass);
        assert_eq!(edge.state.height_offset(), -40.);
        assert_eq!(edge.state.content_offset(), 0.);
        assert_eq!(edge.state.settle_deadline(), None);
        let body = frame(&ctx, 8, point_tick(6.), 40., glass);
        assert_eq!(body.state.content_offset(), -6.);
        let back = frame(&ctx, 9, point_tick(-7.), 40., glass);
        assert_eq!(back.state.height_offset(), -39.);
        assert_eq!(back.state.content_offset(), 0.);
    }
}

#[test]
fn a_smoothed_point_event_settles_from_its_last_consumed_tick() {
    let ctx = Context::default();
    frame(&ctx, 0, vec![], 40., true);
    let mut previous = 0.;
    let mut last = 0;
    for index in 1..=10 {
        let events = if index == 1 { point_tick(12.) } else { vec![] };
        let motion = frame(&ctx, index, events, 40., true);
        let actual = motion.state.scroll_offset();
        if actual > previous {
            last = index;
        }
        let expected = f64::from(last) / 60. + 0.18;
        assert!((motion.state.settle_deadline().unwrap() - expected).abs() < 1e-6);
        assert!(!motion.state.is_snapping());
        previous = actual;
    }
    assert!(last > 1);
    assert!((previous - 12.).abs() < 0.01);
}

#[cfg(target_os = "windows")]
#[test]
fn disabling_motion_does_not_let_a_line_wheel_step_skip_the_title() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    frame(&ctx, 0, vec![], 40., true);
    let event = || {
        vec![
            Event::PointerMoved(pos2(120., 300.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0., -3.),
                modifiers: Default::default(),
            },
        ]
    };
    let first = frame(&ctx, 1, event(), 40., true);
    assert_eq!(first.state.scroll_offset(), 40.);
    let next = frame(&ctx, 2, event(), 40., true);
    assert_eq!(next.state.content_offset(), -90.);
}
