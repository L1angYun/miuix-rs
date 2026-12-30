// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Shared rows composed from public NumberPickers. Use the actual item
//! centers and pitch, including on passes repeated at the same timestamp.

use miuix::{
    NumberPicker,
    egui::{
        CentralPanel, Context, Event, Frame, FullOutput, Modifiers, PointerButton, Pos2, RawInput,
        Rect, Shape, Ui, vec2,
    },
};
use std::ops::RangeInclusive;

const PITCH: f32 = 40.;

fn wheel(value: &mut i32, range: RangeInclusive<i32>) -> NumberPicker<'_> {
    NumberPicker::new(value, range)
        .width(120.)
        .item_height(PITCH)
        .click_to_select(false)
        .wrap_around(true)
}

fn draw(ctx: &Context, events: Vec<Event>, mut row: impl FnMut(&mut Ui)) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 320.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.horizontal(&mut row);
            });
        },
    )
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn passing_february_clamps_the_day_even_when_the_month_returns_in_one_frame() {
    // NumberPickerSection.kt clamps on every month callback. March and
    // January both have 31 days, so observing only the final month is too late.
    // A single jump to March has no February callback and keeps the 31st.
    for (february, samples, expected_day) in [
        (28, &[2, 3][..], 28),
        (29, &[2, 1][..], 29),
        (28, &[3][..], 31),
    ] {
        let ctx = Context::default();
        let mut month = 1;
        let mut day = 31;
        let mut changes = Vec::new();
        let last_day = |m| if m == 2 { february } else { 31 };
        let mut frame = |events, retry| {
            let mut center = Pos2::ZERO;
            let _ = draw(&ctx, events, |ui| {
                let response = ui.add(wheel(&mut month, 1..=12).on_value_change(|m| {
                    changes.push(m);
                    day = day.min(last_day(m));
                }));
                center = response.rect.center();
                ui.add(wheel(&mut day, 1..=last_day(month)));
                if retry && ctx.current_pass_index() == 0 {
                    ctx.request_discard("repeat the date row");
                }
            });
            (center, month, day)
        };
        let (start, _, _) = frame(vec![], false);
        frame(vec![Event::PointerMoved(start), button(start, true)], false);
        let moves = samples
            .iter()
            .map(|&m| Event::PointerMoved(start - vec2(0., (m - 1) as f32 * PITCH)))
            .collect();
        let (_, m, d) = frame(moves, true);
        assert_eq!((m, d), (*samples.last().unwrap(), expected_day));
        assert_eq!(changes, samples);
    }
}

#[test]
fn a_focused_controlled_day_announces_only_confirmed_values_across_passes() {
    use miuix::egui::{Key, WidgetType, output::OutputEvent};

    let ctx = Context::default();
    let mut day = 31;
    let mut first = true;
    let mut frame = |mut month: i32, key: Option<Key>, accept: Option<i32>| {
        let mut requests = Vec::new();
        let events = key
            .into_iter()
            .flat_map(|key| {
                [true, false].map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
            })
            .collect();
        let out = draw(&ctx, events, |ui| {
            ui.add(wheel(&mut month, 1..=12));
            let last = if month == 2 { 28 } else { 31 };
            let row = ui.add(
                wheel(&mut day, 1..=last)
                    .label(|d| format!("Day {d:02}"))
                    .controlled(true)
                    .on_value_change(|d| requests.push(d)),
            );
            assert!(!row.changed());
            if first {
                row.request_focus();
                first = false;
            }
            assert!(row.has_focus());
            if ctx.current_pass_index() == 0 {
                if let Some(value) = accept {
                    day = value;
                }
                ctx.request_discard("remeasure both date columns");
            }
        });
        assert!(out.platform_output.num_completed_passes > 1);
        let announcements = out
            .platform_output
            .events
            .into_iter()
            .filter_map(|event| match event {
                OutputEvent::ValueChanged(info) if info.typ == WidgetType::Slider => {
                    Some((info.value.unwrap() as i32, info.label.unwrap()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        (requests, announcements)
    };
    assert_eq!(frame(1, None, None), (vec![], vec![]));
    // A rejected wrap to 1 must not be announced as a change.
    assert_eq!(frame(1, Some(Key::ArrowDown), None), (vec![1], vec![]));
    assert_eq!(
        frame(1, Some(Key::ArrowUp), Some(30)),
        (vec![30], vec![(30, "Day 30, 1 - 31".into())])
    );
    // February changes the displayed day before the owner normalizes it.
    assert_eq!(
        frame(2, None, None),
        (vec![], vec![(28, "Day 28, 1 - 28".into())])
    );
    assert_eq!(frame(2, None, Some(28)), (vec![], vec![]));
    assert_eq!(frame(2, Some(Key::ArrowUp), None), (vec![27], vec![]));
    assert_eq!(
        frame(2, None, Some(27)),
        (vec![], vec![(27, "Day 27, 1 - 28".into())])
    );
    assert_eq!(frame(2, None, None), (vec![], vec![]));
}

#[test]
fn changing_hour_range_with_a_pending_echo_rebases_only_that_column() {
    let ctx = Context::default();
    let mut minute = 59;
    let mut requests = Vec::new();
    let mut frame = |mut hour, range: RangeInclusive<i32>, events| {
        let mut centers = [Pos2::ZERO; 2];
        let model = hour;
        let output = draw(&ctx, events, |ui| {
            centers[0] = ui
                .add(
                    wheel(&mut hour, range.clone())
                        .controlled(true)
                        .on_value_change(|h| requests.push(h)),
                )
                .rect
                .center();
            centers[1] = ui.add(wheel(&mut minute, 0..=59)).rect.center();
        });
        assert_eq!(hour, model);
        (centers, minute, output, requests.len())
    };
    let ([h, m], ..) = frame(6, 0..=23, vec![]);
    frame(6, 0..=23, vec![Event::PointerMoved(h), button(h, true)]);
    let step = vec2(0., PITCH);
    let end = h - step * 2.;
    frame(6, 0..=23, vec![Event::PointerMoved(h - step)]);
    frame(6, 0..=23, vec![Event::PointerMoved(end)]);
    let (_, _, _, before) = frame(6, 0..=23, vec![button(end, false)]);

    // An acknowledgement of 7 still belongs to the pending queue, but the
    // new 1-based domain must cancel the old fling even on a matching echo.
    let (_, value, out, _) = frame(7, 1..=12, vec![]);
    assert_eq!(value, 59);
    let row = out.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == "7" => Some(t.pos.y + t.galley.rect.center().y),
        _ => None,
    });
    assert!((row.unwrap() - h.y).abs() < 0.01);

    frame(7, 1..=12, vec![Event::PointerMoved(m), button(m, true)]);
    let (_, value, _, _) = frame(7, 1..=12, vec![Event::PointerMoved(m - step)]);
    assert_eq!(value, 0);
    assert_eq!(requests.len(), before);
    assert!(requests.starts_with(&[7, 8]), "{requests:?}");
}

#[test]
fn accepting_a_controlled_wheel_step_preserves_exact_half_rows_across_relayout() {
    use miuix::{egui::MouseWheelUnit, typography::TextStyle};

    // Even and odd domains, including fewer items than visible rows.
    for (max, start, first, second, wrap) in [
        (1, 1, 0, 1, true),
        (2, 2, 0, 1, true),
        (23, 23, 0, 1, true),
        (30, 30, 0, 1, true),
        (59, 12, 13, 14, false),
    ] {
        for resize in [false, true] {
            let ctx = Context::default();
            let mut center = Pos2::ZERO;
            let mut packet = |mut model, high, rows: usize, size, scroll| {
                let mut events = vec![Event::PointerMoved(center)];
                if scroll {
                    // Three unsmoothed trackpad increments total half a row.
                    events.extend((0..3).map(|_| Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0., -7.),
                        modifiers: Modifiers::NONE,
                    }));
                }
                let mut requests = Vec::new();
                let supplied = model;
                let output = draw(&ctx, events, |ui| {
                    let response = ui.add(
                        NumberPicker::new(&mut model, 0..=high)
                            .controlled(true)
                            .on_value_change(|v| requests.push(v))
                            .width(160.)
                            .item_height(42.)
                            .visible_item_count(rows)
                            .wrap_around(wrap)
                            .text_style(TextStyle::new(size)),
                    );
                    assert!(!response.changed());
                    assert_eq!(model, supplied);
                    assert_eq!(response.rect.height(), (rows.max(3) | 1) as f32 * 42.);
                    center = response.rect.center();
                    if ctx.current_pass_index() == 0 {
                        ctx.request_discard("retry before the parent accepts the wheel step");
                    }
                });
                assert!(output.platform_output.num_completed_passes > 1);
                requests
            };
            assert!(packet(start, max, 4, 32., false).is_empty());
            assert_eq!(packet(start, max, 4, 32., true), [first]);
            let rows = if resize { 6 } else { 5 };
            // Acknowledgement arrives after layout retry. Two half packets
            // equal one whole row, even when the new font overlaps rows.
            assert!(packet(first, max, rows, 72., true).is_empty());
            assert_eq!(packet(first, max, rows, 72., true), [second]);
            // Matching the request in a different domain must still reset
            // the carry. An unrelated parent correction must reset it too.
            assert_eq!(packet(second, max + 1, rows, 72., true), [second + 1]);
            assert_eq!(packet(0, max + 1, rows, 72., true), [1]);
        }
    }
}
