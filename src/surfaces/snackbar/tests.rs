// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Shape};

#[derive(Default)]
struct Scene {
    ctx: Context,
    host: SnackbarHostState,
    rows: std::collections::HashMap<Id, Rect>,
    now: f64,
    output: FullOutput,
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

impl Scene {
    fn step(&mut self, dt: f64, events: Vec<Event>) -> Vec<SnackbarEvent> {
        self.step_in(dt, events, Rect::EVERYTHING)
    }

    fn step_in(&mut self, dt: f64, events: Vec<Event>, bounds: Rect) -> Vec<SnackbarEvent> {
        self.now += dt;
        let mut results = Vec::new();
        self.output = self.ctx.run(
            RawInput {
                time: Some(self.now),
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
                ..Default::default()
            },
            |ctx| {
                results.extend(self.host.show_in(ctx, bounds));
                self.rows.clear();
                for bar in &self.host.entries {
                    if let Some(response) = ctx.read_response(bar.id.with("message")) {
                        self.rows.insert(bar.id, response.rect);
                    }
                }
            },
        );
        results
    }

    fn ready(&mut self) {
        assert!(self.step(0., vec![]).is_empty());
        assert!(self.step(0.4, vec![]).is_empty());
        assert!(self.step(0.02, vec![]).is_empty());
    }

    fn row(&self, id: Id) -> Rect {
        self.rows[&id]
    }

    fn repaint_delay(&self) -> Duration {
        self.output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    fn drag(&mut self, id: Id, distance: f32, fast: bool) -> Vec<SnackbarEvent> {
        let start = self.row(id).center();
        self.step(0.02, vec![Event::PointerMoved(start), button(start, true)]);
        let end = start + vec2(distance, 0.);
        self.step(0.025, vec![Event::PointerMoved(end)]);
        if !fast {
            self.step(0.25, vec![Event::PointerMoved(end)]);
        }
        self.step(0.015, vec![button(end, false)])
    }
}

#[test]
fn custom_body_shares_the_row_measurement_ink_and_scoped_corners() {
    let colors = SnackbarColors {
        container: Color32::from_rgb(102, 31, 41),
        content: Color32::WHITE,
        action_container: Color32::YELLOW,
        action_content: Color32::BLACK,
        dismiss_action_content: Color32::LIGHT_GREEN,
    };
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(420., 220.));
    for rtl in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        ctx.memory_mut(|m| m.options.screen_reader = true);
        let mut host = SnackbarHostState::new();
        let cancel = host.enqueue(
            Snackbar::new("Uploading")
                .indefinite()
                .colors(colors)
                .corner_radius(7.)
                .inside_margin(egui::Margin {
                    left: 9,
                    right: 23,
                    top: 7,
                    bottom: 13,
                })
                .custom_body(44.)
                .action("Cancel")
                .close_button(true),
        );
        let retry = host.enqueue(Snackbar::new("Failed").action("Retry"));
        let mut draw = |progress, events| {
            let mut calls = 0;
            let mut body = Rect::NOTHING;
            let mut results = Vec::new();
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(bounds),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let layout = if rtl {
                                egui::Layout::right_to_left(egui::Align::Center)
                            } else {
                                egui::Layout::left_to_right(egui::Align::Center)
                            };
                            ui.with_layout(layout, |ui| {
                                crate::Squircle::new(false).scope(ui, |ui| {
                                    results.extend(host.show_in_ui_with(ui, bounds, |ui, data| {
                                        calls += 1;
                                        assert_eq!((data.id, data.message), (cancel, "Uploading"));
                                        assert_eq!(data.action_label, Some("Cancel"));
                                        assert!(
                                            data.with_dismiss_action && data.duration.is_none()
                                        );
                                        assert_eq!(crate::text::content_color(ui), colors.content);
                                        assert_eq!(ui.layout().prefer_right_to_left(), rtl);
                                        assert!(!crate::Squircle::of(ui).enabled());
                                        body = ui.max_rect();
                                        ui.add(egui::ProgressBar::new(progress).show_percentage());
                                        None
                                    }));
                                });
                            });
                        });
                },
            );
            (output, body, calls, results)
        };
        let (first, body, calls, events) = draw(0.25, vec![]);
        assert_eq!(calls, 1);
        assert!(events.is_empty());
        // events_description() includes only the last of the two live labels.
        let announcements = |out: &FullOutput| {
            out.platform_output
                .events
                .iter()
                .filter(|event| event.widget_info().label.as_deref() == Some("Uploading"))
                .count()
        };
        assert_eq!(announcements(&first), 1);
        assert!(
            !first
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text()=="Uploading"))
        );
        let hit = |id: Id, key: &str| ctx.read_response(id.with(key)).unwrap().rect;
        let row = hit(cancel, "message");
        let action = hit(cancel, "action");
        let close = hit(cancel, "close");
        assert_eq!(row.height(), 64.);
        assert_eq!(body.top(), row.top() + 7.);
        assert_eq!(body.height(), 44.);
        assert_eq!(row.bottom() + 8., hit(retry, "message").top());
        if rtl {
            assert_eq!(body.right(), row.right() - 9.);
            assert_eq!(close.left(), row.left() + 23.);
            assert!((action.right() + 12. - body.left()).abs() < 1e-4);
        } else {
            assert_eq!(body.left(), row.left() + 9.);
            assert_eq!(close.right(), row.right() - 23.);
            assert!((body.right() + 12. - action.left()).abs() < 1e-4);
        }
        let expected = crate::Squircle::new(false).points(row, 7.);
        assert!(first.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Path(p) if p.fill == colors.container && p.points == expected)));
        assert!(first.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Path(p) if p.fill == colors.action_container)));
        let text_color = |text: &str| {
            first.shapes.iter().find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == text => {
                    Some(t.galley.job.sections[0].format.color)
                }
                _ => None,
            })
        };
        assert_eq!(text_color("Cancel"), Some(colors.action_content));
        assert!(text_color("Failed").is_some());
        let pos = action.center();
        let (second, _, _, _) = draw(0.75, vec![Event::PointerMoved(pos), button(pos, true)]);
        assert_eq!(announcements(&second), 0);
        assert!(
            second
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text().contains("75%")))
        );
        let (_, _, _, events) = draw(0.75, vec![button(pos, false)]);
        assert_eq!(
            events,
            [SnackbarEvent {
                id: cancel,
                result: SnackbarResult::ActionPerformed
            }]
        );
        assert_eq!(host.newest(), Some(retry));
        assert!(host.rows.is_empty());
        assert!(host.rows.capacity() >= 2);
    }
}

#[test]
fn live_rows_respect_visibility_disabled_scopes_repeated_passes_and_timeouts() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut host = SnackbarHostState::new();
    let old = host.enqueue(
        Snackbar::new("Old")
            .custom_body(36.)
            .duration(Duration::from_millis(50)),
    );
    let top = host.enqueue(Snackbar::new("New").custom_body(36.).indefinite());
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(320., 80.));
    let mut draw = |time: f64, enabled: bool, finish: bool| {
        let mut calls = Vec::new();
        let mut events = Vec::new();
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(bounds),
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        if !enabled {
                            ui.disable();
                        }
                        events.extend(host.show_in_ui_with(ui, bounds, |ui, row| {
                            calls.push(row.id);
                            assert_eq!(ui.is_enabled(), enabled);
                            if finish && row.id == top {
                                if enabled {
                                    ui.ctx().request_discard("repeat after completion");
                                }
                                Some(SnackbarResult::ActionPerformed)
                            } else {
                                None
                            }
                        }));
                    });
            },
        );
        (calls, events)
    };
    assert_eq!(draw(0., false, true), (vec![top], vec![]));
    assert_eq!(draw(1., true, false), (vec![top], vec![]));
    let (calls, events) = draw(1.1, true, true);
    assert_eq!(calls, [top, old]);
    assert_eq!(
        events,
        [SnackbarEvent {
            id: top,
            result: SnackbarResult::ActionPerformed
        }]
    );
    assert_eq!(draw(1.14, true, false), (vec![old], vec![]));
    assert_eq!(
        draw(1.16, true, false),
        (
            vec![],
            vec![SnackbarEvent {
                id: old,
                result: SnackbarResult::Dismissed
            }]
        )
    );
    assert!(host.is_empty());
}

#[test]
fn custom_message_falls_back_to_text_and_keeps_its_swipe_behavior() {
    let mut s = Scene::default();
    let id = s
        .host
        .enqueue(Snackbar::new("Uploading").custom_body(60.).indefinite());
    s.ready();
    assert!(
        s.output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text()=="Uploading"))
    );
    assert_eq!(s.row(id).height(), 48.);
    let mut frame = |time, events| {
        let mut result = Vec::new();
        let mut measured = None;
        let _ = s.ctx.run(
            RawInput {
                time: Some(time),
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
                ..Default::default()
            },
            |ctx| {
                result.extend(s.host.show_with(ctx, |ui, data| {
                    assert_eq!(data.id, id);
                    // read_response prefers this pass. egui swaps the current
                    // and previous widget maps at the end of Context::run.
                    let row = ctx.read_response(id.with("message")).unwrap().rect;
                    measured = Some((row, ui.max_rect()));
                    ui.label("Working");
                    None
                }));
            },
        );
        (result, measured)
    };
    let (events, measured) = frame(0.5, vec![]);
    assert!(events.is_empty());
    let (row, body) = measured.expect("first live pass paints the custom body");
    assert_eq!(row.height(), 84.);
    assert_eq!(body, row.shrink(12.));
    let start = row.center();
    let end = start - vec2(row.width() * 0.8, 0.);
    assert!(
        frame(0.6, vec![Event::PointerMoved(start), button(start, true)])
            .0
            .is_empty()
    );
    assert!(frame(0.7, vec![Event::PointerMoved(end)]).0.is_empty());
    assert!(frame(0.8, vec![button(end, false)]).0.is_empty());
    assert_eq!(
        frame(1.1, vec![]).0,
        [SnackbarEvent {
            id,
            result: SnackbarResult::Dismissed
        }]
    );
    assert!(frame(1.5, vec![]).0.is_empty());
}

#[test]
#[should_panic(expected = "duration must be positive")]
fn zero_custom_snackbar_duration_is_invalid() {
    let _ = Snackbar::new("Custom").duration(Duration::ZERO);
}

#[test]
fn absent_viewport_defers_the_timer_but_not_explicit_completions() {
    for animate in [false, true] {
        let mut s = Scene::default();
        if !animate {
            s.ctx.style_mut(|style| style.animation_time = 0.);
        }
        let timed = s.host.enqueue(Snackbar::new("Timed"));
        let undo = s.host.enqueue(Snackbar::new("Undo").action("Undo"));
        assert!(s.step_in(0., vec![], Rect::NOTHING).is_empty());
        assert!(s.host.perform_action(undo));
        let outside = Rect::from_min_size(egui::pos2(500., 20.), vec2(100., 80.));
        assert_eq!(
            s.step_in(5., vec![], outside),
            [SnackbarEvent {
                id: undo,
                result: SnackbarResult::ActionPerformed,
            }]
        );
        assert!(s.step(5., vec![]).is_empty());
        assert!(s.step(3.99, vec![]).is_empty());
        assert_eq!(s.step(0.02, vec![])[0].id, timed);
        assert!(s.step(1., vec![]).is_empty());
    }
}

#[test]
fn a_translated_host_keeps_its_full_width_and_only_clips_the_visible_part() {
    let mut s = Scene::default();
    let id = s.host.enqueue(
        Snackbar::new("This entire line keeps its layout")
            .action("Undo")
            .indefinite(),
    );
    s.ready();
    let screen = s.ctx.screen_rect();
    let first = s.row(id);
    for x in [-220., 205., 0.] {
        let shift = vec2(x, 0.);
        let bounds = screen.translate(shift);
        for _ in 0..2 {
            s.step_in(0.02, vec![], bounds);
        }
        assert_eq!(s.row(id), first.translate(shift));
        let hit = s.ctx.read_response(id.with("message")).unwrap();
        assert_eq!(hit.interact_rect, hit.rect.intersect(screen));
        assert!(s.output.shapes.iter().any(|shape| matches!(
            &shape.shape, Shape::Text(t) if t.galley.text() == "This entire line keeps its layout"
                && t.galley.rows.len() == 1 && shape.clip_rect == bounds.intersect(screen)
        )));
    }
}

#[test]
fn a_short_drag_on_a_half_visible_host_uses_the_full_swipe_distance() {
    let mut s = Scene::default();
    let id = s.host.enqueue(Snackbar::new("Swipe").indefinite());
    let bounds = Rect::from_min_size(egui::pos2(-200., 0.), vec2(400., 600.));
    for dt in [0., 0.4, 0.02] {
        s.step_in(dt, vec![], bounds);
    }
    let start = egui::pos2(20., s.row(id).center().y);
    let end = start + vec2(125., 0.);
    s.step_in(
        0.02,
        vec![Event::PointerMoved(start), button(start, true)],
        bounds,
    );
    s.step_in(0.03, vec![Event::PointerMoved(end)], bounds);
    s.step_in(0.25, vec![Event::PointerMoved(end)], bounds);
    s.step_in(0.02, vec![button(end, false)], bounds);
    assert!(s.step_in(0.3, vec![], bounds).is_empty());
    assert_eq!(s.host.newest(), Some(id));
}

#[test]
fn embedded_rows_respect_the_ancestor_clip_for_paint_and_touch() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut host = SnackbarHostState::new();
    let id = host.enqueue(Snackbar::new("Action").action("Undo").indefinite());
    let view = Rect::from_min_size(Pos2::ZERO, vec2(400., 600.));
    let clip = Rect::from_min_max(egui::pos2(40., 0.), egui::pos2(290., 600.));
    let mut frame = |x, events| {
        let mut result = Vec::new();
        let mut action = Rect::NOTHING;
        let mut behind = false;
        let output = ctx.run(
            RawInput {
                events,
                screen_rect: Some(view),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        behind = ui
                            .interact(view, Id::new("behind"), Sense::click())
                            .clicked();
                        let bounds = view.translate(vec2(x, 0.));
                        let mut panel = ui.new_child(UiBuilder::new().max_rect(bounds));
                        panel.shrink_clip_rect(clip);
                        result.extend(host.show_in_ui(&mut panel, bounds));
                        if let Some(hit) = ctx.read_response(id.with("action")) {
                            action = hit.rect;
                            if hit.interact_rect.is_positive() {
                                assert!(clip.contains_rect(hit.interact_rect));
                            }
                        }
                    });
            },
        );
        for shape in &output.shapes {
            if matches!(&shape.shape, Shape::Text(t) if t.galley.text() == "Undo") {
                // A wholly hidden button has an empty (negative) clip rect.
                assert_eq!(shape.clip_rect, action.intersect(clip));
            }
        }
        (action, behind, result)
    };
    let touch = |pos, down| {
        vec![
            Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase: if down {
                    egui::TouchPhase::Start
                } else {
                    egui::TouchPhase::End
                },
                pos,
                force: None,
            },
            Event::PointerMoved(pos),
            button(pos, down),
        ]
    };
    let (button, _, _) = frame(0., vec![]);
    let p = button.center();
    assert!(!clip.contains(p));
    frame(0., touch(p, true));
    let (_, clicked, events) = frame(0., touch(p, false));
    assert!(clicked && events.is_empty());
    let (moved, _, _) = frame(-125., vec![]);
    assert_eq!(moved, button.translate(vec2(-125., 0.)));
    let p = moved.center();
    assert!(clip.contains(p));
    frame(-125., touch(p, true));
    let (_, clicked, events) = frame(-125., touch(p, false));
    assert!(!clicked);
    assert_eq!(
        events,
        [SnackbarEvent {
            id,
            result: SnackbarResult::ActionPerformed
        }]
    );
}

#[test]
fn covered_rows_have_a_full_timeout_when_they_first_appear() {
    for animate in [false, true] {
        let mut s = Scene::default();
        if !animate {
            s.ctx.style_mut(|style| style.animation_time = 0.);
        }
        let old = s.host.enqueue(Snackbar::new("Covered"));
        let front = s.host.enqueue(Snackbar::new("Front").indefinite());
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(400., 66.));
        assert!(s.step_in(0., vec![], bounds).is_empty());
        assert!(s.step_in(0.5, vec![], bounds).is_empty());
        assert!(s.step_in(8., vec![], bounds).is_empty());
        assert!(s.host.dismiss(front));
        assert_eq!(s.step(0., vec![])[0].id, front);
        assert!(s.step(3.99, vec![]).is_empty());
        assert_eq!(s.step(0.02, vec![])[0].id, old);
    }
}

#[test]
fn expanding_a_burst_never_starts_or_announces_rows_behind_the_front() {
    let mut s = Scene::default();
    s.ctx.memory_mut(|m| m.options.screen_reader = true);
    for _ in 0..32 {
        s.host.enqueue(Snackbar::new("Covered"));
    }
    let next = s.host.newest().unwrap();
    let front = s.host.enqueue(Snackbar::new("Front").indefinite());
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(400., 66.));
    // The intermediate frames exercise the compressed, overlapping slots.
    for dt in [0., 0.016, 0.025, 0.05, 0.1, 0.25, 4.5] {
        assert!(s.step_in(dt, vec![], bounds).is_empty());
        assert!(
            s.host
                .entries
                .iter()
                .all(|bar| { bar.id == front || (bar.start.is_none() && !bar.announced) })
        );
    }
    assert!(s.host.dismiss(front));
    assert_eq!(s.step_in(0., vec![], bounds)[0].id, front);
    assert!(s.step_in(0.4, vec![], bounds).is_empty());
    assert_eq!(s.host.newest(), Some(next));
    assert!(s.step_in(3.99, vec![], bounds).is_empty());
    assert_eq!(s.step_in(0.02, vec![], bounds)[0].id, next);
}

#[test]
fn enqueuing_a_burst_keeps_the_previously_visible_row_during_expansion() {
    let mut s = Scene::default();
    let old = s
        .host
        .enqueue(Snackbar::new("Already visible").indefinite());
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(400., 66.));
    for dt in [0., 0.4, 0.02] {
        assert!(s.step_in(dt, vec![], bounds).is_empty());
    }
    let rest = s.row(old);
    s.host.enqueue(Snackbar::new("Covered"));
    s.host.enqueue(Snackbar::new("Front"));
    assert!(s.step_in(0., vec![], bounds).is_empty());
    assert!(s.step_in(0.05, vec![], bounds).is_empty());
    assert!(s.row(old).top() < rest.top());
    assert!(s.output.shapes.iter().any(|shape| matches!(
        &shape.shape, Shape::Text(text) if text.galley.text() == "Already visible"
    )));
}

#[test]
fn idle_deadline_includes_the_final_subframe_and_late_wake_does_not_replay_exit() {
    let mut s = Scene::default();
    let id = s.host.enqueue(Snackbar::new("Timed"));
    s.ready();
    for _ in 0..3 {
        assert!(s.step(0., vec![]).is_empty());
    }
    assert_eq!(s.repaint_delay(), Duration::from_millis(3580));
    assert!(s.step(3.575, vec![]).is_empty());
    assert_eq!(s.repaint_delay(), Duration::from_millis(5));
    assert_eq!(
        s.step(30., vec![]),
        [SnackbarEvent {
            id,
            result: SnackbarResult::Dismissed
        }]
    );
    assert!(s.host.is_empty());
    assert!(!s.output.shapes.iter().any(|shape| matches!(
        &shape.shape, Shape::Text(text) if text.galley.text() == "Timed"
    )));
}

#[test]
fn clipped_exit_wakes_once_to_release_the_entry_without_animating_offscreen() {
    let mut s = Scene::default();
    let id = s.host.enqueue(Snackbar::new("Offscreen").indefinite());
    s.ready();
    assert!(s.host.dismiss(id));
    assert_eq!(s.step_in(0., vec![], Rect::NOTHING)[0].id, id);
    for _ in 0..3 {
        assert!(s.step_in(0.01, vec![], Rect::NOTHING).is_empty());
    }
    let delay = s.repaint_delay();
    assert!(!s.host.is_empty() && !delay.is_zero() && delay < Duration::from_millis(400));
    assert!(
        s.step_in(delay.as_secs_f64(), vec![], Rect::NOTHING)
            .is_empty()
    );
    assert!(s.host.is_empty());
    assert_eq!(s.repaint_delay(), Duration::MAX);
}

#[test]
fn external_actions_do_not_require_a_button_and_drained_bursts_release_capacity() {
    let mut s = Scene::default();
    for _ in 0..128 {
        let id = s.host.enqueue(Snackbar::new("Queued"));
        assert!(s.host.perform_action(id));
        assert!(!s.host.dismiss(id));
    }
    let peak = s.host.entries.capacity();
    let events = s.step_in(0., vec![], Rect::NOTHING);
    assert_eq!(events.len(), 128);
    assert!(
        events
            .iter()
            .all(|event| event.result == SnackbarResult::ActionPerformed)
    );
    assert!(s.host.is_empty());
    assert!(s.host.entries.capacity() < peak);
    assert!(s.step(0., vec![]).is_empty());
}

#[test]
fn empty_action_label_affects_accessibility_timeout_but_creates_no_button() {
    let mut s = Scene {
        host: SnackbarHostState::new().timeout_policy(|d, action| (!action).then_some(d)),
        ..Default::default()
    };
    let id = s.host.enqueue(Snackbar::new("Message").action(""));
    s.ready();
    assert!(s.ctx.read_response(id.with("action")).is_none());
    assert!(s.step(5., vec![]).is_empty());
    assert_eq!(s.host.newest(), Some(id));
}

#[test]
fn a_new_entry_turns_the_previous_bottom_exit_into_a_fade() {
    let mut s = Scene::default();
    let leaving = s.host.enqueue(Snackbar::new("Leaving").indefinite());
    s.ready();
    assert!(s.host.dismiss(leaving));
    assert_eq!(s.step(0., vec![])[0].id, leaving);
    assert!(s.step(0.065, vec![]).is_empty());
    let slide_y = s.row(leaving).top();
    let alpha = |s: &Scene| {
        s.output
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Path(path) => Some(path.fill.a()),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(alpha(&s), 255);
    s.host.enqueue(Snackbar::new("Next").indefinite());
    assert!(s.step(0., vec![]).is_empty());
    assert!(s.row(leaving).top() < slide_y);
    assert!(alpha(&s) < 255 && alpha(&s) > 0);
    assert!(s.step(1., vec![]).is_empty());
}

#[test]
fn explicit_action_during_swipe_keeps_one_result_and_freezes_offset_on_resize() {
    let mut s = Scene::default();
    let id = s
        .host
        .enqueue(Snackbar::new("Resize").action("Undo").indefinite());
    s.ready();
    let start = s.row(id).left_center() + vec2(12., 0.);
    let moved = start + vec2(95., 0.);
    s.step(0.01, vec![Event::PointerMoved(start), button(start, true)]);
    s.step(0.02, vec![Event::PointerMoved(moved)]);
    s.step(0.01, vec![]);
    let x = s.row(id).left();
    assert!((x - 107.).abs() < 0.01, "drag at {x}");
    assert!(s.host.perform_action(id));
    assert_eq!(
        s.step(0.01, vec![]),
        [SnackbarEvent {
            id,
            result: SnackbarResult::ActionPerformed
        }]
    );
    let narrower = Rect::from_min_size(Pos2::ZERO, vec2(285., 600.));
    assert!(
        s.step_in(0.03, vec![button(moved, false)], narrower)
            .is_empty()
    );
    assert!((s.row(id).left() - x).abs() < 0.01);
    assert!(!s.host.dismiss(id));
    assert!(s.step(0.4, vec![]).is_empty());
}

#[test]
fn stack_has_independent_deadlines_and_closes_the_gap_during_exit() {
    let mut s = Scene::default();
    let old = s.host.enqueue(Snackbar::new("Persistent").indefinite());
    s.ready();
    let rest = s.row(old);
    assert_eq!(rest.bottom(), 588.);
    assert_eq!(rest.height(), 48.);
    let timed = s
        .host
        .enqueue(Snackbar::new("Timed").duration(Duration::from_secs(2)));
    s.step(0., vec![]);
    s.step(0.06, vec![]);
    let entering = s.row(timed);
    assert!(entering.top() > rest.top() && entering.top() < 600.);
    assert!(s.row(old).bottom() < rest.bottom());
    s.step(0.4, vec![]);
    assert_eq!(s.row(timed), rest);
    assert_eq!(s.row(old).bottom(), rest.top() - 8.);
    assert!(s.step(1.53, vec![]).is_empty());
    let event = s.step(0.02, vec![]);
    assert_eq!(
        event,
        [SnackbarEvent {
            id: timed,
            result: SnackbarResult::Dismissed
        }]
    );
    assert_eq!(s.host.oldest(), Some(old));
    assert_eq!(s.host.newest(), Some(old));
    assert!(!s.host.dismiss(timed));
    assert!(s.step(0.08, vec![]).is_empty());
    assert!(s.row(timed).top() > rest.top());
    assert!(s.row(old).bottom() > rest.top() - 8.);
    assert!(s.step(0.4, vec![]).is_empty());
    assert_eq!(s.row(old), rest);
    assert_eq!(s.host.entries.len(), 1);
}

#[test]
fn duplicate_messages_can_be_resolved_once_in_either_order() {
    let mut s = Scene::default();
    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(
            s.host
                .enqueue(Snackbar::new("Saved").action("Undo").indefinite()),
        );
    }
    s.ready();
    assert_eq!(s.host.oldest(), Some(ids[0]));
    assert_eq!(s.host.newest(), Some(ids[2]));
    assert!(s.host.dismiss(ids[0]));
    assert!(!s.host.perform_action(ids[0]));
    assert_eq!(s.host.oldest(), Some(ids[1]));
    assert!(s.host.perform_action(ids[2]));
    assert_eq!(s.host.newest(), Some(ids[1]));
    assert_eq!(
        s.step(0.01, vec![]),
        [
            SnackbarEvent {
                id: ids[0],
                result: SnackbarResult::Dismissed
            },
            SnackbarEvent {
                id: ids[2],
                result: SnackbarResult::ActionPerformed
            }
        ]
    );
    assert!(s.host.entries[0].exit.is_some());
    assert!(s.host.entries[2].exit.is_some());
    assert!(s.step(0.5, vec![]).is_empty());
    assert_eq!(s.host.entries.len(), 1);
}

#[test]
fn horizontal_drag_threshold_and_fling_work_in_both_directions() {
    for sign in [1., -1.] {
        for fast in [false, true] {
            let mut s = Scene::default();
            s.ctx.style_mut(|style| style.animation_time = 0.);
            let id = s.host.enqueue(Snackbar::new("Swipe").indefinite());
            s.ready();
            assert!(s.drag(id, sign * 190., false).is_empty());
            s.step(0.2, vec![]);
            assert_eq!(s.row(id).center().x, 200.);
            let events = s.drag(id, sign * if fast { 70. } else { 205. }, fast);
            assert_eq!(
                events,
                [SnackbarEvent {
                    id,
                    result: SnackbarResult::Dismissed
                }]
            );
            assert_eq!(s.host.newest(), None);
        }
    }
}

#[test]
fn a_pending_action_wins_against_swipe_and_timeout_without_disturbing_the_newest_row() {
    let mut s = Scene::default();
    let id = s.host.enqueue(
        Snackbar::new("First")
            .action("Undo")
            .duration(Duration::from_secs(1)),
    );
    s.ready();
    assert!(s.drag(id, -220., false).is_empty());
    let next = s.host.enqueue(Snackbar::new("Next").indefinite());
    assert!(s.step(0.05, vec![]).is_empty());
    assert!(s.host.perform_action(id));
    assert!(!s.host.dismiss(id));
    assert_eq!(
        s.step(0.3, vec![]),
        [SnackbarEvent {
            id,
            result: SnackbarResult::ActionPerformed
        }]
    );
    assert_eq!(s.host.newest(), Some(next));
    assert!(s.step(0.5, vec![]).is_empty());
    assert_eq!(s.row(next).bottom(), 588.);
    assert_eq!(s.host.entries.len(), 1);
}

#[test]
fn exiting_actions_do_not_offer_a_click_or_repeat_on_release() {
    let mut s = Scene::default();
    let id = s.host.enqueue(
        Snackbar::new("Busy")
            .action("Undo")
            .close_button(true)
            .indefinite(),
    );
    s.ready();
    let pos = s
        .ctx
        .read_response(id.with("action"))
        .unwrap()
        .rect
        .center();
    s.step(0.02, vec![Event::PointerMoved(pos), button(pos, true)]);
    assert!(s.host.dismiss(id));
    let events = s.step(0.01, vec![button(pos, false)]);
    assert_eq!(
        events,
        [SnackbarEvent {
            id,
            result: SnackbarResult::Dismissed
        }]
    );
    assert!(s.step(0.01, vec![Event::PointerMoved(pos)]).is_empty());
    assert_ne!(
        s.output.platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
    assert!(s.step(0.5, vec![]).is_empty());
}

#[test]
fn swiped_message_stops_painting_while_the_slot_collapses() {
    let mut s = Scene::default();
    let old = s.host.enqueue(Snackbar::new("Keep").indefinite());
    let last = s.host.enqueue(Snackbar::new("Swipe").indefinite());
    s.ready();
    let y = s.row(old).bottom();
    assert!(s.drag(last, 240., false).is_empty());
    assert!(s.step(0.1, vec![]).is_empty());
    assert_eq!(s.host.newest(), Some(last));
    assert_eq!(s.step(0.1, vec![])[0].id, last);
    assert_eq!(s.host.entries.len(), 2);
    assert!(
        !s.output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Swipe"))
    );
    assert_eq!(s.row(old).bottom(), y);
    s.step(0.08, vec![]);
    assert!(s.row(old).bottom() > y);
    s.step(0.4, vec![]);
    assert_eq!(s.row(old).bottom(), 588.);
}

#[test]
fn a_cancelled_or_disabled_swipe_does_not_dismiss() {
    for enabled in [true, false] {
        let mut s = Scene {
            host: SnackbarHostState::new().can_swipe_to_dismiss(enabled),
            ..Default::default()
        };
        let id = s.host.enqueue(Snackbar::new("Stay").indefinite());
        s.ready();
        let start = s.row(id).left_center() + vec2(8., 0.);
        s.step(0.01, vec![Event::PointerMoved(start), button(start, true)]);
        let end = start + vec2(260., 0.);
        s.step(0.05, vec![Event::PointerMoved(end)]);
        let mut events = vec![button(end, false)];
        if enabled {
            events.insert(0, Event::WindowFocused(false));
        }
        assert!(s.step(0.02, events).is_empty());
        assert!(s.step(0.4, vec![]).is_empty());
        assert_eq!(s.host.newest(), Some(id));
        assert_eq!(s.row(id).center().x, 200.);
    }
}

#[test]
fn timeout_freezes_the_drag_and_cannot_fire_twice() {
    let mut s = Scene::default();
    let id = s
        .host
        .enqueue(Snackbar::new("Timeout").duration(Duration::from_secs(1)));
    s.ready();
    let start = s.row(id).left_center() + vec2(18., 0.);
    let end = start + vec2(104., 0.);
    s.step(0.01, vec![Event::PointerMoved(start), button(start, true)]);
    s.step(0.02, vec![Event::PointerMoved(end)]);
    assert_eq!(s.step(0.56, vec![])[0].result, SnackbarResult::Dismissed);
    let at = s.row(id).left();
    assert!((at - 116.).abs() < 0.01);
    let release = end + vec2(150., 0.);
    assert!(
        s.step(
            0.04,
            vec![Event::PointerMoved(release), button(release, false)]
        )
        .is_empty()
    );
    assert_eq!(s.row(id).left(), at);
    assert!(s.step(1., vec![]).is_empty());
    assert!(s.host.entries.is_empty());
}

#[test]
fn vertical_drag_reveals_older_messages_without_swiping_them() {
    let mut s = Scene::default();
    for index in 1..=15 {
        s.host
            .enqueue(Snackbar::new(format!("Message {index}")).indefinite());
    }
    s.ready();
    let has = |s: &Scene, label: &str| {
        s.output.shapes.iter().any(|shape| {
            matches!(
                &shape.shape, Shape::Text(t) if t.galley.text() == label
            )
        })
    };
    assert!(has(&s, "Message 15"));
    assert!(!has(&s, "Message 1"));
    let from = egui::pos2(140., 120.);
    let to = egui::pos2(155., 500.);
    s.step(0.02, vec![Event::PointerMoved(from), button(from, true)]);
    s.step(0.02, vec![Event::PointerMoved(to)]);
    assert!(s.step(0.02, vec![button(to, false)]).is_empty());
    s.step(0.4, vec![]);
    assert!(has(&s, "Message 1"));
    assert!(!has(&s, "Message 15"));
    assert_eq!(s.host.entries.len(), 15);
}

#[test]
fn holding_a_vertical_drag_still_does_not_request_continuous_repaints() {
    let mut s = Scene::default();
    for _ in 0..15 {
        s.host.enqueue(Snackbar::new("Message").indefinite());
    }
    s.ready();
    let from = egui::pos2(140., 120.);
    let to = from + vec2(0., 64.);
    s.step(0.02, vec![Event::PointerMoved(from), button(from, true)]);
    s.step(0.02, vec![Event::PointerMoved(to)]);
    for _ in 0..5 {
        assert!(s.step(0.05, vec![]).is_empty());
    }
    assert_eq!(s.host.scroll, 64.);
    assert_eq!(s.repaint_delay(), Duration::MAX);
    assert!(s.step(0.02, vec![button(to, false)]).is_empty());
}

#[test]
fn reader_gets_full_text_once_and_keyboard_can_trigger_an_action() {
    let mut s = Scene::default();
    s.ctx.memory_mut(|m| m.options.screen_reader = true);
    let message = "A long message that must be announced in full. ".repeat(7);
    let id = s
        .host
        .enqueue(Snackbar::new(&message).action("Undo").close_button(true));
    s.step(0., vec![]);
    s.step(0.4, vec![]);
    assert!(
        s.output
            .platform_output
            .events_description()
            .contains(&message)
    );
    assert!(s.output.shapes.iter().any(|s| matches!(
        &s.shape, Shape::Text(t) if t.galley.elided && t.galley.rows.len() == 2
    )));
    s.step(0.01, vec![]);
    assert!(s.output.platform_output.events.is_empty());
    s.ctx.memory_mut(|m| m.request_focus(id.with("action")));
    let event = s.step(
        0.01,
        vec![Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert_eq!(
        event,
        [SnackbarEvent {
            id,
            result: SnackbarResult::ActionPerformed
        }]
    );
}

#[test]
fn accessibility_timeout_can_extend_text_and_keep_actions_available() {
    let mut s = Scene {
        host: SnackbarHostState::new().timeout_policy(|d, action| (!action).then_some(d * 2)),
        ..Default::default()
    };
    let text = s.host.enqueue(Snackbar::new("Text"));
    let action = s.host.enqueue(Snackbar::new("Action").action("Undo"));
    s.ready();
    assert!(s.step(4., vec![]).is_empty());
    assert_eq!(s.step(4., vec![])[0].id, text);
    assert!(s.step(100., vec![]).is_empty());
    assert_eq!(s.host.newest(), Some(action));
}
