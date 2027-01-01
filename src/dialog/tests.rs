// SPDX-License-Identifier: GPL-3.0-only
// DialogMotion.kt, DialogContentLayout.kt and DialogPredictiveBackTest.kt.

use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Sense, pos2};

const PHONE: Vec2 = Vec2::new(420., 840.);
const DESKTOP: Vec2 = Vec2::new(960., 640.);

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}

#[test]
fn both_breakpoints_are_inclusive_and_an_explicit_mode_takes_priority() {
    let dialog = Dialog::new("");
    let desktop = Bounds::new(&dialog, vec2(840., 480.));
    assert!(desktop.centered);
    assert_eq!(
        (desktop.width, desktop.height, desktop.bottom),
        (420., 320., 12.)
    );
    assert_eq!(desktop.margin, Vec2::splat(24.));
    for size in [vec2(839., 480.), vec2(840., 479.)] {
        let phone = Bounds::new(&dialog, size);
        assert!(!phone.centered);
        assert_eq!(phone.height, size.y - 12.);
    }
    let compact = Bounds::new(
        &Dialog::new("")
            .large_screen(false)
            .outside_margin(vec2(20., 30.))
            .max_width(300.),
        DESKTOP,
    );
    assert!(!compact.centered);
    assert_eq!((compact.width, compact.height), (300., 610.));
    let tiny = Bounds::new(&dialog.large_screen(true), vec2(18., 11.));
    assert!(tiny.centered);
    assert_eq!((tiny.width, tiny.height, tiny.margin), (1., 1., Vec2::ZERO));
}

#[test]
fn native_dialog_reflows_in_the_client_and_keeps_caption_taps_modal() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut open = true;
    let mut render = |size, left, events| {
        let window = Rect::from_min_size(pos2(10., 20.), size);
        let frame = crate::WindowComponentFrame {
            insets: crate::SafeInsets {
                left,
                right: 32.,
                top: 60.,
                bottom: 36.,
            },
            ..Default::default()
        };
        let mut sample = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(window),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let caption = ui.interact(window, Id::new("underlay"), Sense::click());
                    let dialog = frame
                        .scope(ui, |ui| {
                            Dialog::new("")
                                .window(true)
                                .window_insets(60., 36.)
                                .horizontal_insets(left, 32.)
                                .inside_margin(Vec2::ZERO)
                                .outside_margin(Vec2::ZERO)
                                .max_width(1200.)
                                .show_in_ui(ui, &mut open, |ui| {
                                    assert_eq!(crate::WindowComponentFrame::of(ui), Some(frame));
                                    ui.allocate_response(Vec2::splat(1500.), Sense::click())
                                })
                        })
                        .inner;
                    sample = Some((dialog, caption.clicked()));
                });
            },
        );
        let (dialog, clicked) = sample.unwrap();
        assert!(!clicked);
        assert_eq!(crate::take_window_popup(&ctx), dialog.rect.is_some());
        (dialog, frame.bounds(window))
    };
    for (size, left, height) in [
        (PHONE, 24., 744.),
        (vec2(960., 600.), 232., 400.),
        (vec2(960., 600.), 72., 400.),
    ] {
        render(size, left, vec![]);
        let (dialog, client) = render(size, left, vec![]);
        let panel = dialog.rect.unwrap();
        assert_eq!(panel.size(), vec2(client.width(), height));
        assert_eq!(panel.center(), client.center());
        assert!(dialog.inner.unwrap().interact_rect.contains(panel.center()));
    }
    assert!(render(PHONE, 500., vec![]).0.rect.is_none());
    render(PHONE, 24., vec![]);
    render(PHONE, 24., vec![]);
    let pos = pos2(180., 46.);
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    render(PHONE, 24., vec![Event::PointerMoved(pos), button(true)]);
    assert!(render(PHONE, 24., vec![button(false)]).0.dismiss_requested);
}

#[test]
fn native_frame_corner_dismisses_without_activating_the_underlying_button() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let frame = crate::WindowComponentFrame {
        top_corner_radius: 120.,
        ..Default::default()
    };
    let mut open = true;
    let mut render = |events| {
        let mut result = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    frame.scope(ui, |ui| {
                        result = Some(
                            Dialog::new("")
                                .window(true)
                                .inside_margin(Vec2::ZERO)
                                .outside_margin(Vec2::ZERO)
                                .show_in_ui(ui, &mut open, |ui| {
                                    ui.allocate_response(Vec2::splat(1500.), Sense::click())
                                }),
                        );
                    });
                });
            },
        );
        result.unwrap()
    };
    let tap = |pos| {
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos), button(true), button(false)]
    };
    render(vec![]);
    let corner = pos2(6., 6.);
    assert!(render(vec![]).inner.unwrap().interact_rect.contains(corner));
    let inside = render(tap(pos2(200., 120.)));
    assert!(inside.inner.unwrap().clicked() && !inside.dismiss_requested);
    let outside = render(tap(corner));
    assert!(!outside.inner.unwrap().clicked());
    assert!(outside.dismiss_requested);
}

#[test]
fn plain_dialog_samples_motion_only_at_each_visibility_change() {
    use crate::DialogMotion::{Default as Classic, Glass};

    for (window, close_inside) in [(false, true), (true, false)] {
        let ctx = Context::default();
        let id = Id::new("plain launcher motion");
        let frame = |time, mut open, preset, close| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    Dialog::new("")
                        .id(id)
                        .window(window)
                        .motion(preset)
                        .show_open(ctx, &mut open, |ui| {
                            ui.add_space(120.);
                            if close {
                                ui.close();
                            }
                        });
                },
            );
            let state = ctx
                .data(|d| d.get_temp::<State>(id.with("miuix.dialog")))
                .unwrap();
            assert!(state.picture.unwrap().glass.is_none());
            state.motion
        };

        frame(0., true, Glass, false);
        // A mid-entry rebuild does not replace the linear 100 ms fade.
        near(frame(0.05, true, Classic, false).dim, 0.5);
        near(frame(0.10, true, Classic, false).dim, 1.);
        frame(1., true, Glass, false);

        // Both a content request and an external flag sample the new preset.
        let exiting = frame(1.1, close_inside, Classic, close_inside);
        assert!(!exiting.is_open());
        // A content request starts its animation clock on the next frame.
        frame(1.12, false, Glass, false);
        let sample = if close_inside { 1.17 } else { 1.15 };
        near(
            frame(sample, false, Glass, false).position,
            0.75_f32.powi(3),
        );
    }
}

#[test]
fn first_visible_dialog_frame_uses_the_current_custom_action() {
    // OverlayContentUpdateTest.kt changes caller state before the first
    // visible content. Keep the same dialog identity across title changes.
    let ctx = Context::default();
    let id = Id::new("loading dialog");
    let mut open = true;
    let mut frame = |time, title: &str, action: Option<(&str, bool)>, events| {
        let mut hit = None;
        let mut clicks = Vec::new();
        let out = ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                events,
                ..Default::default()
            },
            |ctx| {
                let dialog = Dialog::new(title).id(id).show_open(ctx, &mut open, |ui| {
                    action.map(|(label, enabled)| {
                        let row = crate::Button::new(label)
                            .width(144.)
                            .corner_radius(0.)
                            .enabled(enabled)
                            .show(ui, |row| {
                                row.label(label);
                                row.is_enabled()
                            });
                        if row.response.clicked() {
                            clicks.push(label.to_owned());
                        }
                        (row.response, row.inner)
                    })
                });
                hit = dialog.inner.flatten();
            },
        );
        let labels = out
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>();
        if time == 0. {
            assert!(labels.is_empty());
        } else {
            let mut expected = vec![title];
            if let Some((label, enabled)) = action {
                expected.push(label);
                let (button, child_enabled) = hit.as_ref().unwrap();
                assert_eq!((button.enabled(), *child_enabled), (enabled, enabled));
            } else {
                assert!(hit.is_none());
            }
            assert_eq!(labels, expected);
        }
        // Tap the row padding, outside the child label's hit region.
        let point = hit.map(|(button, _)| button.rect.left_center() + vec2(12., 0.));
        (point, clicks)
    };
    frame(0., "Loading", Some(("Retry", true)), vec![]);
    let ready = Some(("Continue", false));
    assert!(frame(1. / 60., "Ready", ready, vec![]).1.is_empty());
    // Include the intervening 60 Hz frames without a content resize.
    for i in 2..=4 {
        frame(f64::from(i) / 60., "Ready", ready, vec![]);
    }
    frame(0.08, "Ready", None, vec![]);
    frame(0.10, "Ready", None, vec![]);
    frame(0.15, "Ready", ready, vec![]);

    let active = Some(("Continue", true));
    let pos = frame(1., "Ready", active, vec![]).0.unwrap();
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    let down = || vec![Event::PointerMoved(pos), button(true)];
    frame(1.1, "Ready", active, down());
    // A replaced, disabled action cannot inherit the previous press.
    let (_, clicks) = frame(
        1.12,
        "Complete",
        Some(("Close", false)),
        vec![button(false)],
    );
    assert!(clicks.is_empty());
    let close = Some(("Close", true));
    frame(1.2, "Complete", close, vec![]);
    frame(1.3, "Complete", close, down());
    assert_eq!(
        frame(1.32, "Complete", close, vec![button(false)]).1,
        ["Close"]
    );
}

#[test]
fn pointer_dialog_uses_the_first_render_frame_for_both_panel_and_scrim() {
    for glass in [false, true] {
        let ctx = Context::default();
        let id = Id::new("timed dialog");
        let mut open = false;
        let mut frame = |time, events| {
            let mut center = Pos2::ZERO;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let trigger = ui.button("Open");
                        center = trigger.rect.center();
                        if trigger.clicked() {
                            open = true;
                            ctx.request_discard("Reflow on activation");
                        }
                    });
                    let body = |ui: &mut Ui| ui.add_space(120.);
                    if glass {
                        Dialog::glass("").id(id).show(ctx, &mut open, body);
                    } else {
                        Dialog::new("").id(id).show_open(ctx, &mut open, body);
                    }
                },
            );
            let state = ctx.data(|d| d.get_temp::<State>(id.with("miuix.dialog")));
            (center, state.map(|s| s.motion))
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let trigger = frame(0., vec![]).0;
        frame(
            0.1,
            vec![Event::PointerMoved(trigger), button(trigger, true)],
        );
        frame(0.12, vec![button(trigger, false)]);
        let first = frame(0.13, vec![]).1.unwrap();
        assert!(first.is_open());
        assert_eq!((first.position, first.dim), (0., 0.));
        frame(0.1467, vec![]);
        let entering = frame(0.1634, vec![]).1.unwrap();
        let mut reference = Motion::new(glass);
        reference.update(0., true, false, 0., 180., true);
        reference.update(0.033, true, false, 0., 180., true);
        near(entering.position, reference.position);
        near(
            entering.dim,
            if glass {
                0.334
            } else {
                1. - (1. - 0.0334_f32 / 0.3).powi(3)
            },
        );

        frame(1., vec![]);
        let outside = pos2(60., 180.);
        frame(
            1.1,
            vec![Event::PointerMoved(outside), button(outside, true)],
        );
        frame(1.12, vec![button(outside, false)]);
        let first = frame(1.145, vec![]).1.unwrap();
        assert!(!first.is_open());
        assert_eq!((first.position, first.dim), (1., 1.));
        let exiting = frame(1.195, vec![]).1.unwrap();
        assert!(exiting.dim > 0. && exiting.dim < 1.);
        if glass {
            near(exiting.dim, 0.5);
            assert!(exiting.position > 0.5 && exiting.position < 1.);
        } else {
            near(exiting.position, 0.75_f32.powi(3));
        }
        assert!(frame(2., vec![]).1.is_none());
    }
}

#[test]
fn entrance_uses_physical_pixels_and_keeps_its_initial_spring_after_resize() {
    let mut large = Motion::default();
    large.update(0., true, true, 0., 180., true);
    near(large.scale(0.), 0.8);
    near(large.scale(240.), 0.8);
    near(large.scale(600.), 0.9);
    near(large.scale(1200.), 0.95);
    let mut resized = large;
    let mut small = Motion::default();
    small.update(0., true, false, 0., 180., true);
    for time in [0.05, 0.15, 0.25] {
        large.update(time, true, true, 0., 180., true);
        resized.update(time, true, false, 0., 180., true);
        small.update(time, true, false, 0., 180., true);
        near(resized.position, large.position);
        if time == 0.15 {
            near(large.dim, 0.875);
        }
    }
    assert!(large.position > small.position && small.position > 1.);
    small.update(1., true, false, 0., 180., true);
    assert!(!small.moving());
    small.update(1.1, true, false, 0.25, 127., true);
    // 31.75 points at 150% scale rounds to 48 physical pixels.
    near(small.slide(127., 1.5), 32.);
}

#[test]
fn compact_entry_stays_opaque_when_resized_and_reduced_motion_stays_settled() {
    for glass in [false, true] {
        let mut m = Motion::new(glass);
        m.update(0., true, false, 0., 180., true);
        m.update(0.04, true, true, 0., 180., true);
        assert!(m.position > 0. && m.position < 1.);
        near(m.centered_alpha(), 1.);
        m.update(0.05, true, true, 0., 180., false);
        m.update(0.06, true, true, 0., 180., true);
        near(m.dim, 1.);
        assert!(!m.moving());
    }
}

#[test]
fn interrupted_slide_and_centered_fade_keep_separate_progress_after_resize() {
    for glass in [false, true] {
        let mut m = Motion::new(glass);
        m.update(0., true, false, 0., 180., true);
        m.update(0.05, true, true, 0., 180., true);
        let slide = m.position;
        assert!(slide > 0. && slide < 1.);
        near(m.centered_alpha(), 1.);

        // Dismiss before the slide settles. The centered tween starts
        // fully opaque even though the panel hasn't reached unit scale.
        m.update(0.05, false, true, 0., 180., true);
        near(m.centered_alpha(), 1.);
        m.update(0.15, false, true, 0., 180., true);
        near(m.centered_alpha(), 0.125);
        near(m.position, slide * 0.125);

        // A re-open starts both springs at their own current values.
        m.update(0.15, true, true, 0., 180., true);
        near(m.centered_alpha(), 0.125);
        let mut reference = Motion::new(glass);
        reference.update(0.15, true, true, 0., 180., true);
        reference.update(0.20, true, true, 0., 180., true);
        m.update(0.20, true, true, 0., 180., true);
        near(m.centered_alpha(), 0.125 + 0.875 * reference.position);
        m.update(1., true, true, 0., 180., true);
        assert!(!m.moving());

        // A compact exit never starts a new opacity animation. When
        // centered again the last alpha of the cancelled entry is visible.
        let mut m = Motion::new(glass);
        m.update(0., true, true, 0., 180., true);
        m.update(0.05, true, false, 0., 180., true);
        let fade = m.centered_alpha();
        m.update(0.05, false, false, 0., 180., true);
        m.update(0.08, false, true, 0., 180., true);
        near(m.centered_alpha(), fade);
    }
}

#[test]
fn disabled_scrim_does_not_start_an_invisible_dim_animation() {
    let mut m = Motion::default();
    m.set_preset(DialogMotion::Default, false);
    m.update(0., true, true, 0., 180., true);
    m.update(1., true, true, 0., 180., true);
    near(m.dim, 0.);
    assert!(!m.moving());
}

#[test]
fn compact_exit_stops_one_point_from_the_edge_and_keeps_committed_back() {
    for (back, exit_ms) in [(0., 150.), (0.5, 40.)] {
        let mut m = Motion::default();
        m.update(0., true, false, 0., 64., false);
        m.update(1., true, false, back, 64., true);
        m.update(2., false, false, 0., 64., true);
        near(m.slide(64., 1.), back * 64.);
        m.update(2. + exit_ms / 2000., false, false, 0., 64., true);
        near(m.dim, 0.125);
        m.update(2. + (exit_ms - 1.) / 1000., false, false, 0., 64., true);
        assert!(m.moving() && !m.finished());
        m.update(2. + exit_ms / 1000., false, false, 0., 64., true);
        assert!(m.finished() && !m.moving());
        assert_eq!((m.position, m.dim), (0., 0.));
    }
}

#[test]
fn centered_exit_ends_the_longer_scrim_tween_and_reverses_without_a_jump() {
    let mut m = Motion::default();
    m.update(0., true, true, 0., 180., false);
    m.update(12., false, true, 0., 180., true);
    m.update(12.1, false, false, 0., 180., true);
    near(m.position, 0.125);
    near(m.dim, (5_f32 / 7.).powi(3));
    near(m.scale(600.), 0.9125);
    let mut reversed = m;
    reversed.update(12.1, true, true, 0., 180., true);
    near(reversed.position, m.position);
    near(reversed.dim, m.dim);
    reversed.update(13., true, true, 0., 180., true);
    assert!(!reversed.finished() && !reversed.moving());
    near(reversed.scale(600.), 1.);
    m.update(12.2, false, true, 0., 180., true);
    assert!(m.finished() && !m.moving());
    assert_eq!((m.position, m.dim), (0., 0.));
}

#[derive(Default)]
struct Sample {
    rect: Option<Rect>,
    button: Option<(Id, Pos2)>,
    requested: bool,
    finished: bool,
    window: bool,
    dim: u8,
    painted_body: bool,
}

struct Scene {
    ctx: Context,
    screen: Rect,
    open: bool,
    window: bool,
    allow: bool,
    back: f32,
    calls: usize,
    clicks: usize,
}

impl Scene {
    fn new(size: Vec2) -> Self {
        Self {
            ctx: Context::default(),
            screen: Rect::from_min_size(pos2(16., 32.), size),
            open: true,
            window: false,
            allow: true,
            back: 0.,
            calls: 0,
            clicks: 0,
        }
    }

    fn frame(&mut self, time: f64, events: Vec<Event>) -> Sample {
        let raw = RawInput {
            time: Some(time),
            screen_rect: Some(self.screen),
            events,
            ..Default::default()
        };
        let mut sample = Sample::default();
        let out = self.ctx.run(raw, |ctx| {
            let response = Dialog::new("")
                .id(Id::new("dialog test"))
                .window(self.window)
                .allow_dismiss(self.allow)
                .back_progress(self.back)
                .show_open(ctx, &mut self.open, |ui| {
                    self.calls += 1;
                    let (rect, hit) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 120.), Sense::click());
                    ui.painter().rect_filled(rect, 0., Color32::RED);
                    if hit.clicked() {
                        self.clicks += 1;
                        ui.close();
                    }
                    (hit.id, rect.center())
                });
            sample.button = response.inner;
            sample.rect = response.rect;
            sample.requested |= response.dismiss_requested;
            sample.finished |= response.finished;
        });
        sample.window = crate::take_window_popup(&self.ctx);
        assert!(!crate::take_window_popup(&self.ctx));
        for item in out.shapes {
            if let Shape::Rect(rect) = item.shape {
                if rect.rect == self.screen {
                    sample.dim = sample.dim.max(rect.fill.a());
                } else if rect.fill.r() > 0 && rect.fill.g() == 0 && rect.fill.b() == 0 {
                    sample.painted_body = true;
                }
            }
        }
        sample
    }

    fn idle(&mut self, time: f64) -> Sample {
        self.frame(time, vec![])
    }

    fn settle(&mut self) -> Sample {
        self.idle(0.);
        self.idle(0.05);
        self.idle(0.8);
        self.idle(1.)
    }

    fn tap(&mut self, time: f64, pos: Pos2) -> Sample {
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        self.frame(time, vec![Event::PointerMoved(pos), button(true)]);
        self.frame(time + 0.016, vec![button(false)])
    }
}

fn key(key: Key) -> Vec<Event> {
    [true, false]
        .into_iter()
        .map(|pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .collect()
}

#[test]
fn actual_panel_uses_the_client_origin_and_bottom_inset_in_both_layouts() {
    for (size, centered) in [
        (PHONE, false),
        (vec2(840., 479.), false),
        (vec2(840., 480.), true),
    ] {
        let mut s = Scene::new(size);
        let sample = s.settle();
        assert!(sample.painted_body && !sample.window);
        let rect = sample.rect.unwrap();
        near(rect.width(), (size.x - 24.).min(420.));
        near(rect.height(), 168.);
        near(rect.center().x, s.screen.center().x);
        if centered {
            near(rect.center().y, s.screen.center().y - 6.);
        } else {
            near(rect.bottom(), s.screen.bottom() - 12.);
        }
    }
}

#[test]
fn live_reflow_and_frozen_exit_follow_the_current_viewport() {
    let mut s = Scene::new(PHONE);
    s.settle();
    s.screen = Rect::from_min_size(pos2(40., 20.), DESKTOP);
    let wide = s.idle(1.1).rect.unwrap();
    near(wide.center().x, s.screen.center().x);
    near(wide.center().y, s.screen.center().y - 6.);
    near(wide.width(), 420.);
    s.idle(1.2);
    let calls = s.calls;
    s.open = false;
    s.idle(1.3);
    s.screen = Rect::from_min_size(pos2(14., 36.), PHONE);
    let narrow = s.idle(1.34);
    let panel = narrow.rect.unwrap();
    assert!(narrow.painted_body);
    assert!((panel.center().x - s.screen.center().x).abs() < 0.1);
    assert!((panel.width() - (PHONE.x - 24.)).abs() < 0.1);
    assert!(panel.bottom() > s.screen.bottom() - 12.);
    assert!(panel.top() < s.screen.bottom());
    assert_eq!(s.calls, calls);
    assert!(s.idle(1.6).finished);
}

#[test]
fn cancelling_back_restores_the_panel_before_the_scrim() {
    let mut s = Scene::new(PHONE);
    let rest = s.settle();
    let top = rest.rect.unwrap().top();
    let dim = |sample: &Sample| sample.dim as f32 / rest.dim as f32;
    assert!(rest.dim > 0);
    s.back = 0.6;
    let held = s.idle(1.1);
    near(held.rect.unwrap().top() - top, 108.);
    s.back = 0.;
    assert_eq!(s.idle(1.2).rect, held.rect);
    let returning = s.idle(1.275);
    near(returning.rect.unwrap().top() - top, 24.);
    assert!((dim(&returning) - 0.4).abs() < 0.02);
    let reset = s.idle(1.35);
    assert_eq!(reset.rect, rest.rect);
    assert_eq!(reset.dim, held.dim);
    let fading = s.idle(1.425);
    assert!((dim(&fading) - 0.8653).abs() < 0.02);
    assert_eq!(s.idle(1.5).dim, rest.dim);
    s.idle(1.6);
    s.idle(1.7);
    assert!(!s.ctx.has_requested_repaint());
    assert!(s.open);
}

#[test]
fn window_and_glass_recordings_live_through_the_last_exit_frame_at_60_hz() {
    for glass in [false, true] {
        let ctx = Context::default();
        let id = Id::new("exit recording");
        let key = id.with("miuix.dialog");
        let frame = |tick, mut open| {
            let mut response = None;
            let _ = ctx.run(
                RawInput {
                    time: Some(f64::from(tick) / 60.),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                    ..Default::default()
                },
                |ctx| {
                    let content = |ui: &mut Ui| ui.add_space(120.);
                    response = Some(if glass {
                        Dialog::glass("").id(id).show(ctx, &mut open, content)
                    } else {
                        Dialog::new("")
                            .id(id)
                            .window(true)
                            .show_open(ctx, &mut open, content)
                    });
                },
            );
            let response = response.unwrap();
            assert_eq!(
                crate::take_window_popup(&ctx),
                !glass && response.rect.is_some()
            );
            response
        };
        for tick in [0, 1, 30, 56, 57] {
            frame(tick, true);
        }
        assert!(!ctx.has_requested_repaint());
        let recording = ctx.data(|data| {
            let picture = data.get_temp::<State>(key).unwrap().picture.unwrap();
            Arc::downgrade(&picture.content)
        });
        let mut finished = false;
        for tick in 60..=108 {
            let response = frame(tick, false);
            assert!(response.inner.is_none());
            if response.finished {
                assert!(!finished && tick > 60);
                finished = true;
            }
            assert_eq!(response.rect.is_some(), !finished);
            assert_eq!(recording.upgrade().is_some(), !finished);
            if !finished {
                assert!(ctx.has_requested_repaint());
            }
        }
        assert!(finished && !ctx.has_requested_repaint());
    }
}

#[test]
fn identical_dialogs_release_only_the_disappearing_viewports_recording() {
    use egui::ViewportId;
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let child = ViewportId::from_hash_of("second window");
        let root = ViewportId::ROOT;
        let draw = |viewport_id, child_present, mut open| {
            let mut input = RawInput {
                viewport_id,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                ..Default::default()
            };
            if child_present {
                input.viewports.entry(child).or_default().parent = Some(root);
            }
            let mut response = None;
            let _ = ctx.run(input, |ctx| {
                let content = |ui: &mut Ui| {
                    ui.add_space(1200.);
                    ui.layer_id()
                };
                response = Some(if glass {
                    Dialog::glass("Same").show(ctx, &mut open, content)
                } else {
                    Dialog::new("Same")
                        .window(true)
                        .show_open(ctx, &mut open, content)
                });
            });
            response.unwrap()
        };
        let session = |layer: LayerId| {
            let state = ctx
                .data(|d| d.get_temp::<State>(layer.id.with("miuix.dialog")))
                .unwrap();
            (
                Arc::downgrade(&state.picture.unwrap().content),
                state.scroll.unwrap(),
            )
        };
        let owner = draw(root, true, true).inner.unwrap();
        let hidden = draw(child, true, false);
        assert!(!hidden.finished && hidden.rect.is_none());
        let peer = draw(child, true, true).inner.unwrap();
        assert_ne!(owner, peer);
        let (recording, scroll) = session(peer);
        assert_ne!(scroll, session(owner).1);
        assert_eq!(draw(root, true, true).inner, Some(owner));
        assert!(recording.upgrade().is_some());
        assert!(egui::scroll_area::State::load(&ctx, scroll).is_some());
        // The child is destroyed without evaluating its dialog again.
        assert_eq!(draw(root, false, true).inner, Some(owner));
        assert!(recording.upgrade().is_none());
        assert!(egui::scroll_area::State::load(&ctx, scroll).is_none());
        let (recording, scroll) = session(owner);
        // A route change can also unmount the owner on a live viewport.
        let _ = ctx.run(RawInput::default(), |_| {});
        assert!(recording.upgrade().is_none());
        assert!(egui::scroll_area::State::load(&ctx, scroll).is_none());
    }
}

#[test]
fn exiting_window_replays_only_the_picture_and_finishes_once() {
    let mut s = Scene::new(DESKTOP);
    s.window = true;
    let live = s.settle();
    assert!(live.window && live.painted_body);
    let (id, at) = live.button.unwrap();
    s.open = false;
    let calls = s.calls;
    let start = s.idle(1.1);
    assert!(!start.requested && start.window && start.button.is_none());
    let exit = s.tap(1.15, at);
    assert!(exit.window && exit.painted_body && exit.button.is_none());
    assert!(exit.rect.unwrap().width() < live.rect.unwrap().width());
    assert!(s.ctx.read_response(id).is_none());
    assert_eq!((s.calls, s.clicks), (calls, 0));
    let gone = s.idle(1.31);
    assert!(gone.finished && !gone.window && gone.rect.is_none());
    assert!(!s.idle(1.4).finished);
}

#[test]
fn dismiss_during_entry_then_reopen_has_no_stale_back_offset_or_completion() {
    let mut s = Scene::new(PHONE);
    let resting = s.settle().rect;
    s.open = false;
    s.idle(1.1);
    assert!(s.idle(1.4).finished);
    s.open = true;
    s.idle(1.5);
    s.idle(1.58);
    s.back = 0.45;
    s.idle(1.60);
    let dismissed = s.frame(1.61, key(Key::BrowserBack));
    assert!(dismissed.requested && !s.open && !dismissed.finished);
    s.back = 0.;
    s.open = true;
    assert!(!s.idle(1.62).finished);
    let reopened = s.idle(2.62);
    assert!(s.open && !reopened.finished && !reopened.requested);
    assert_eq!(reopened.rect, resting);
}

#[test]
fn reduced_motion_honors_dismiss_policy_and_explicit_close() {
    for allow in [false, true] {
        for action in [Some(Key::Escape), Some(Key::BrowserBack), None] {
            let mut s = Scene::new(PHONE);
            s.ctx.style_mut(|style| style.animation_time = 0.);
            s.allow = allow;
            s.open = false;
            assert!(!s.idle(0.).finished);
            s.open = true;
            let live = s.settle();
            let result = if let Some(k) = action {
                s.frame(1.1, key(k))
            } else {
                s.tap(1.1, s.screen.min + vec2(24., 24.))
            };
            assert_eq!(
                (s.open, result.requested, result.finished),
                (!allow, allow, allow)
            );
            if !allow {
                s.back = 0.9;
                assert_eq!(s.idle(1.2).rect, live.rect);
                let button = s.tap(1.3, live.button.unwrap().1);
                assert!(button.requested && button.finished && !s.open);
                assert_eq!(s.clicks, 1);
            }
            let hidden = s.idle(1.4);
            assert!(!hidden.finished && hidden.rect.is_none() && hidden.button.is_none());
        }
    }
}

#[test]
fn synchronous_locked_dialog_blocks_scrim_taps_and_allows_an_explicit_close() {
    let ctx = Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, PHONE);
    let pos = screen.min + vec2(24., 24.);
    let frame = |events, allow, explicit| {
        let mut close = false;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(
                        !ui.interact(screen, Id::new("page"), Sense::click())
                            .clicked()
                    );
                });
                let modal = Dialog::new("Locked").allow_dismiss(allow).show(ctx, |ui| {
                    ui.add_space(60.);
                    if explicit {
                        ui.close();
                    }
                });
                close |= modal.should_close();
            },
        );
        close
    };
    let press = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    frame(vec![], false, false);
    frame(vec![], false, false);
    for allow in [false, true] {
        assert!(!frame(
            vec![Event::PointerMoved(pos), press(true)],
            allow,
            false
        ));
        assert_eq!(frame(vec![press(false)], allow, false), allow);
    }
    // A save can lock the dialog between pointer-down and release.
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT, Modifiers::ALT] {
        assert!(!frame(
            vec![Event::PointerMoved(pos), press(true)],
            true,
            false
        ));
        let mut release = key(Key::Escape);
        for event in &mut release {
            if let Event::Key {
                modifiers: keys, ..
            } = event
            {
                *keys = modifiers;
            }
        }
        release.push(press(false));
        assert!(!frame(release, false, false));
        assert!(!ctx.memory(|m| m.has_focus(Id::new("page"))));
        ctx.input(|i| {
            assert!(!i.key_pressed(Key::Escape));
            assert!(i.key_released(Key::Escape));
        });
    }
    assert!(!frame(key(Key::Escape), false, false));
    assert!(frame(vec![], false, true));
}

#[test]
fn synchronous_dialog_consumes_only_unmodified_browser_back_presses_and_keeps_releases() {
    let ctx = Context::default();
    let frame = |events| {
        let mut close = false;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                events,
                ..Default::default()
            },
            |ctx| {
                close |= Dialog::new("Owner")
                    .show(ctx, |ui| ui.add_space(60.))
                    .should_close();
            },
        );
        close
    };
    frame(vec![]);
    frame(vec![]);
    for modifiers in [Modifiers::SHIFT, Modifiers::CTRL, Modifiers::NONE] {
        let mut events = key(Key::BrowserBack);
        for event in &mut events {
            if let Event::Key {
                modifiers: current, ..
            } = event
            {
                *current = modifiers;
            }
        }
        events.extend(key(Key::F4));
        let back = modifiers == Modifiers::NONE;
        assert_eq!(frame(events), back);
        ctx.input(|i| {
            assert_eq!(i.key_pressed(Key::BrowserBack), !back);
            assert!(i.key_released(Key::BrowserBack) && i.key_pressed(Key::F4));
        });
    }
}

#[test]
fn one_hardware_back_dismisses_only_the_inner_dialog_even_with_key_aliases_and_repeats() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut parent = true;
    let mut child = false;
    let mut frame = |events, add_child| {
        child |= add_child;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                events,
                ..Default::default()
            },
            |ctx| {
                Dialog::new("parent").show_open(ctx, &mut parent, |ui| ui.label("parent"));
                Dialog::glass("child").show(ctx, &mut child, |ui| ui.label("child"));
                assert!(
                    !ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::BrowserBack))
                );
                assert!(!ctx.input_mut(crate::nav::take_discrete_back));
            },
        );
        (parent, child)
    };
    let side = |pressed| Event::PointerButton {
        pos: PHONE.to_pos2() * 0.5,
        button: PointerButton::Extra1,
        modifiers: Modifiers::NONE,
        pressed,
    };
    let aliases = || vec![key(Key::Escape).remove(0), key(Key::BrowserBack).remove(0)];
    frame(vec![], false);
    frame(vec![], true);
    frame(vec![], false);
    let mut down = aliases();
    down.push(side(true));
    assert_eq!(frame(down, false), (true, false));
    // egui marks these as repeats while both physical keys remain down.
    assert_eq!(frame(aliases(), false), (true, false));
    assert_eq!(frame(vec![side(false)], false), (true, false));
    assert_eq!(frame(vec![side(true)], false), (false, false));
}

#[test]
fn consecutive_back_events_visit_only_the_live_top_dialog() {
    for animate in [false, true] {
        let ctx = Context::default();
        if !animate {
            ctx.style_mut(|s| s.animation_time = 0.);
        }
        let mut open = [false; 3];
        let mut frame = |time, add: Option<usize>, back: Option<Key>| {
            if let Some(index) = add {
                open[index] = true;
            }
            let mut dismissed = [false; 3];
            let mut leftover = false;
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                    events: back.map(key).unwrap_or_default(),
                    ..Default::default()
                },
                |ctx| {
                    for (index, visible) in open.iter_mut().enumerate() {
                        let body = |ui: &mut Ui| {
                            let trigger = ui.button("Open");
                            if add == Some(index + 1) {
                                trigger.request_focus();
                            }
                        };
                        let id = Id::new(("stack", index));
                        let result = if index == 1 {
                            Dialog::glass("").id(id).show(ctx, visible, body)
                        } else {
                            Dialog::new("").id(id).show_open(ctx, visible, body)
                        };
                        dismissed[index] |= result.dismiss_requested;
                    }
                    leftover |= back.is_some_and(|key| ctx.input(|i| i.key_pressed(key)));
                },
            );
            (dismissed, leftover)
        };
        frame(0., Some(0), None);
        frame(1., Some(1), None);
        frame(2., Some(2), None);
        // The previous egui modal can still be the middle layer after the
        // last dialog's first sizing pass.
        assert_eq!(
            frame(3., None, Some(Key::Escape)),
            ([false, false, true], false)
        );
        assert_eq!(
            frame(3.016, None, Some(Key::BrowserBack)),
            ([false, true, false], false)
        );
        assert_eq!(
            frame(3.032, None, Some(Key::Escape)),
            ([true, false, false], false)
        );
        assert!(ctx.memory(|memory| memory.focused().is_none()));
        // The frozen panels are still visible with animation enabled.
        assert_eq!(
            frame(3.048, None, Some(Key::BrowserBack)),
            ([false; 3], true)
        );
        assert_eq!(frame(4., None, Some(Key::Escape)), ([false; 3], true));
        frame(4.1, None, None);
        frame(4.2, None, None);
        assert!(!ctx.has_requested_repaint());
        let key = BackLayer::registry(&ctx);
        assert!(ctx.data(|data| data.get_temp::<BackLayers>(key).is_none()));
    }
}

#[test]
fn externally_reopened_windows_keep_their_layer_and_retire_abandoned_back_handlers() {
    use egui::ViewportId;

    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.2);
    let id = Id::new("details");
    let child = ViewportId::from_hash_of("child");
    let root = ViewportId::ROOT;
    let frame = |viewport_id, time, mut open, has_child| {
        let mut raw = RawInput {
            viewport_id,
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
            ..Default::default()
        };
        if has_child {
            raw.viewports.entry(child).or_default().parent = Some(root);
        }
        let mut result = None;
        let _ = ctx.run(raw, |ctx| {
            let title = if time < 1. { "First" } else { "Updated" };
            let response = Dialog::new(title)
                .id(id)
                .window(true)
                .show_open(ctx, &mut open, |ui| ui.layer_id());
            result = Some((response, BackLayer::registry(ctx)));
        });
        let (response, key) = result.unwrap();
        assert!(!response.dismiss_requested);
        assert_eq!(
            crate::take_window_popup_for(&ctx, viewport_id),
            response.rect.is_some()
        );
        (response, key)
    };
    let active = |key| ctx.data(|d| d.get_temp::<BackLayers>(key).is_some());
    let (owner, owner_key) = frame(root, 0., true, true);
    let owner = owner.inner.unwrap();
    assert_eq!(owner.id, id);
    let (peer, peer_key) = frame(child, 0., true, true);
    let peer = peer.inner.unwrap();
    assert_ne!(peer, owner);
    assert_eq!(frame(child, 0.8, true, true).0.inner, Some(peer));
    assert!(!frame(child, 0.9, false, true).0.finished);
    let reversed = frame(child, 1., true, true).0;
    assert!(!reversed.finished);
    assert_eq!(reversed.inner, Some(peer));
    assert!(!frame(child, 1.8, true, true).0.finished);
    assert!(!frame(child, 1.9, false, true).0.finished);
    assert!(frame(child, 2.3, false, true).0.finished);
    assert!(!frame(child, 2.4, false, true).0.finished);
    assert_eq!(frame(child, 2.5, true, true).0.inner, Some(peer));
    assert!(active(peer_key) && active(owner_key));
    // Removing the viewport skips the explicit close path.
    assert_eq!(frame(root, 2.6, true, false).0.inner, Some(owner));
    assert!(!active(peer_key) && active(owner_key));
    // The owner can also navigate away without another modal pass.
    let _ = ctx.run(RawInput::default(), |_| {});
    assert!(!active(owner_key));
}

#[test]
fn replay_moves_the_dialog_ime_but_leaves_a_nested_popup_in_viewport_points() {
    for (glass, nested) in [(false, false), (true, false), (true, true)] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let editor = Id::new("dialog editor");
        let mut text = if glass { "a\nb\nc" } else { "abc" }.to_owned();
        let mut open = true;
        let mut popup = true;
        let mut frame = |progress, events| {
            let mut raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                events,
                ..Default::default()
            };
            raw.viewports
                .get_mut(&raw.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(1.75);
            let mut panel = None;
            let mut recorded = None;
            let output = ctx.run(raw, |ctx| {
                panel = Dialog::new("")
                    .window(true)
                    .back_progress(progress)
                    .show_open(ctx, &mut open, |ui| {
                        ui.set_min_size(vec2(260., 120.));
                        let mut draw = |ui: &mut Ui| {
                            if glass {
                                ui.add(
                                    crate::GlassTextField::new(&mut text)
                                        .id(editor)
                                        .max_lines(2),
                                );
                            } else {
                                ui.add(
                                    crate::TextField::new(&mut text)
                                        .id(editor)
                                        .single_line(true),
                                );
                            }
                            recorded = ctx.output(|o| o.ime);
                        };
                        if nested {
                            let _ = crate::PopupLayout::new("editor popup")
                                .enable_back_handler(false)
                                .show(ui, &mut popup, draw);
                        } else {
                            draw(ui);
                        }
                    })
                    .rect;
            });
            (panel.unwrap(), recorded, output)
        };
        frame(0., vec![]);
        frame(0., vec![]);
        ctx.memory_mut(|m| m.request_focus(editor));
        let (rest, _, _) = frame(0., vec![]);
        let mark = Event::Ime(egui::ImeEvent::Preedit("mi".into()));
        let (panel, recorded, output) = frame(0.5, vec![mark]);
        assert!((panel.width() - rest.width() * 0.9).abs() < 0.1);
        assert_eq!(output.pixels_per_point, 1.75);
        let transform = if nested {
            TSTransform::IDENTITY
        } else {
            TSTransform::new(panel.center().to_vec2() * 0.1, 0.9)
        };
        let original = recorded.unwrap();
        let ime = output.platform_output.ime.unwrap();
        for (before, after) in [
            (original.rect, ime.rect),
            (original.cursor_rect, ime.cursor_rect),
        ] {
            let expected = transform * before;
            assert!(expected.min.distance(after.min) < 0.001);
            assert!(expected.max.distance(after.max) < 0.001);
        }
    }
}

#[test]
fn predictive_back_affects_only_the_top_dialog_and_yields_to_popups() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = [true; 2];
    let mut frame = |progress, popup| {
        let mut widths = [0.; 2];
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                events: if popup { key(Key::Escape) } else { vec![] },
                ..Default::default()
            },
            |ctx| {
                let id = Id::new("inner popup");
                if popup {
                    Popup::open_id(ctx, id);
                }
                let outer = Dialog::new("Parent").back_progress(progress).show_open(
                    ctx,
                    &mut open[0],
                    |_| {},
                );
                let inner =
                    Dialog::glass("Child")
                        .back_progress(progress)
                        .show(ctx, &mut open[1], |_| {
                            if popup {
                                Popup::close_id(ctx, id);
                            }
                        });
                assert!(!outer.dismiss_requested && !inner.dismiss_requested);
                widths = [outer.rect.unwrap().width(), inner.rect.unwrap().width()];
            },
        );
        widths
    };
    frame(0., false);
    let rest = frame(0., false);
    let held = frame(0.5, false);
    assert_eq!(held[0], rest[0]);
    assert!((held[1] - rest[1] * 0.9).abs() < 0.1);
    assert_eq!(frame(0.5, true), rest);
}

#[test]
fn locked_top_dialog_consumes_back_until_explicitly_hidden() {
    for back in [Key::Escape, Key::BrowserBack] {
        let mut s = Scene::new(PHONE);
        s.allow = false;
        s.settle();
        assert!(!s.frame(1.1, key(back)).requested);
        assert!(s.open && !s.ctx.input(|i| i.key_pressed(back)));
        s.open = false;
        assert!(!s.frame(1.2, key(back)).requested);
        assert!(s.ctx.input(|i| i.key_pressed(back)));
    }
}

#[test]
fn held_back_does_not_close_the_owner_and_a_fresh_mouse_back_does() {
    for sheet in [false, true] {
        for back in [Key::Escape, Key::BrowserBack] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut open = [true, false];
            let mut frame = |events, mount| {
                open[1] |= mount;
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        let body = |ui: &mut Ui| ui.add_space(240.);
                        if sheet {
                            crate::sheets::BottomSheet::new("owner").window(true).show(
                                ctx,
                                &mut open[0],
                                body,
                            );
                        } else {
                            Dialog::new("Owner")
                                .window(true)
                                .show_open(ctx, &mut open[0], body);
                        }
                        Dialog::new("Child")
                            .window(true)
                            .show_open(ctx, &mut open[1], |ui| ui.add_space(80.));
                    },
                );
                assert!(!ctx.input(|i| i.key_pressed(back)));
                open
            };
            frame(vec![], false);
            frame(vec![], true);
            frame(vec![], false);
            let press = |pressed| Event::Key {
                key: back,
                physical_key: Some(back),
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            assert_eq!(frame(vec![press(true)], false), [true, false]);
            frame(vec![], false);
            // egui marks another down without a release as auto-repeat.
            assert_eq!(frame(vec![press(true)], false), [true, false]);
            assert!(crate::take_window_popup(&ctx));
            frame(vec![press(false)], false);
            let mouse = Event::PointerButton {
                pos: PHONE.to_pos2() / 2.,
                button: PointerButton::Extra1,
                pressed: true,
                modifiers: Modifiers::NONE,
            };
            assert_eq!(frame(vec![mouse], false), [false, false]);
            frame(vec![], false);
            assert!(!crate::take_window_popup(&ctx));
        }
    }
}

#[test]
fn detached_dialog_actions_follow_owner_direction_while_system_insets_stay_physical() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut open = true;
        for rtl in [false, false, true, false] {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let align = if rtl { Align::Max } else { Align::Min };
                        ui.with_layout(egui::Layout::top_down(align), |owner| {
                            let actions = |ui: &mut Ui| {
                                assert_eq!(crate::controls::reading_rtl(ui), rtl);
                                ui.horizontal(|ui| {
                                    let cancel = ui.button("Cancel");
                                    let confirm = ui.button("Confirm");
                                    assert_eq!(
                                        cancel.rect.center().x > confirm.rect.center().x,
                                        rtl
                                    );
                                });
                            };
                            let output = if glass {
                                Dialog::glass("Actions")
                                    .horizontal_insets(36., 12.)
                                    .show_in_ui(owner, &mut open, actions)
                            } else {
                                Dialog::new("Actions")
                                    .horizontal_insets(36., 12.)
                                    .show_in_ui(owner, &mut open, actions)
                            };
                            near(output.rect.unwrap().center().x, PHONE.x * 0.5 + 12.);
                        });
                    });
                },
            );
        }
    }
}

#[test]
fn keyboard_and_asymmetric_system_bars_move_the_panel_without_changing_breakpoints() {
    for (size, insets, x, y) in [
        (vec2(400., 800.), true, 210., 488.),
        (vec2(400., 800.), false, 200., 788.),
        (DESKTOP, true, 490., 184.),
        (DESKTOP, false, 480., 334.),
    ] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut rect = Rect::NOTHING;
        let mut open = true;
        for _ in 0..4 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                let result = Dialog::new("")
                    .window_insets(40., 300.)
                    .horizontal_insets(30., 10.)
                    .default_window_insets_padding(insets)
                    .show_open(ctx, &mut open, |ui| {
                        ui.add_space(40.);
                    });
                rect = result.rect.unwrap();
            });
        }
        near(rect.center().x, x);
        if size == DESKTOP {
            near(rect.center().y, y);
        } else {
            near(rect.bottom(), y);
            near(rect.width(), if insets { 336. } else { 376. });
        }
        assert!(rect.top() >= 40.);
    }
}

#[test]
fn custom_dialog_padding_preserves_large_and_fractional_pixel_insets() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut open = true;
        let margin = vec2(152.5, 18.5);
        for _ in 0..2 {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(2.);
            let _ = ctx.run(input, |ctx| {
                let body = |ui: &mut Ui| {
                    near(ui.available_width(), 560. - 2. * margin.x);
                    ui.allocate_space(vec2(ui.available_width(), 40.));
                };
                let output = if glass {
                    Dialog::glass("")
                        .max_width(560.)
                        .inside_margin(margin)
                        .show(ctx, &mut open, body)
                } else {
                    Dialog::new("")
                        .max_width(560.)
                        .inside_margin(margin)
                        .show_open(ctx, &mut open, body)
                };
                let panel = output.rect.unwrap();
                near(panel.width(), 560.);
                near(panel.height(), 40. + 2. * margin.y);
            });
        }
    }
}

#[test]
fn short_window_preserves_wrapped_headers_and_scrolls_the_panel() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = true;
    let mut body_top = 0.;
    let mut rect = Rect::NOTHING;
    for _ in 0..4 {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 150.))),
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            let result = Dialog::new("Full title\non two lines")
                .summary("Summary")
                .scrollable(false)
                .min_body_height(110.)
                .show_open(ctx, &mut open, |ui| {
                    body_top = ui.cursor().top();
                    ui.add_space(110.);
                });
            rect = result.rect.unwrap();
        });
    }
    assert!(body_top > rect.top() + 24. + 2. * 18. + 16. + 24.);
    near(rect.bottom(), 138.);
    assert!(rect.top() >= 0. && rect.height() <= 138.);
}

#[test]
fn glass_springs_share_centered_scale_and_stop_at_the_back_adjusted_edge() {
    let mut state = Motion::new(true);
    state.update(0., true, true, 0., 300., true);
    near(state.scale(120.), 0.8);
    near(state.scale(600.), 0.9);
    state.update(0.05, true, true, 0., 300., true);
    near(state.dim, 0.5);
    assert!(state.position > 0. && state.position < 1.);
    state.update(1., true, true, 1., 300., true);
    assert!(!state.moving());
    near(state.scale(600.), 0.8);
    state.update(1., false, true, 0., 300., true);
    state.update(1.11, false, false, 0., 300., true);
    near(state.dim, 0.);
    assert!(state.moving());
    state.update(1.21, false, false, 0., 300., true);
    assert!(state.finished() && !state.moving());

    let mut sheet = Motion::new(true);
    sheet.update(0., true, false, 0., 300., false);
    let mut held = sheet;
    held.update(0.5, true, false, 0.8, 300., true);
    for motion in [&mut held, &mut sheet] {
        motion.update(1., false, false, 0., 300., true);
        motion.update(1.02, false, false, 0., 300., true);
    }
    near(sheet.dim, 0.8);
    assert!(held.dim < sheet.dim && held.dim > 0.);
    held.update(1.08, false, false, 0., 300., true);
    sheet.update(1.08, false, false, 0., 300., true);
    assert!(held.finished() && sheet.moving());
    sheet.update(2., true, false, 0.6, 300., true);
    sheet.update(3., true, false, 0., 300., true);
    near(sheet.back, 0.6);
    sheet.update(3.15, true, false, 0., 300., true);
    near(sheet.back, 0.);
    near(sheet.back_dim, 0.6);
    sheet.update(3.3, true, false, 0., 300., true);
    near(sheet.back_dim, 0.);
}

#[test]
fn long_content_scrolls_inside_the_panel_and_reopening_resets_the_viewport() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let screen = Rect::from_min_size(pos2(10., 20.), vec2(240., 180.));
        let frame = |time, events, mut open| {
            let mut result = None;
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let content = |ui: &mut Ui| {
                        let first = ui.cursor().min;
                        ui.allocate_space(vec2(320., 450.));
                        first
                    };
                    let title = "A title that wraps on narrow screens";
                    result = Some(if glass {
                        Dialog::glass(title)
                            .summary("Summary")
                            .show(ctx, &mut open, content)
                    } else {
                        Dialog::new(title)
                            .summary("Summary")
                            .show_open(ctx, &mut open, content)
                    });
                },
            );
            result.unwrap()
        };
        frame(0., vec![], true);
        let rest = frame(0.1, vec![], true);
        let bounds = rest.rect.unwrap();
        near(bounds.top(), screen.top());
        near(bounds.bottom(), screen.bottom() - 12.);
        near(bounds.width(), 216.);
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., -32.),
            modifiers: Modifiers::NONE,
        };
        frame(0.2, vec![Event::PointerMoved(bounds.center()), wheel], true);
        let scrolled = frame(0.3, vec![], true);
        assert_eq!(scrolled.rect, rest.rect);
        assert!(scrolled.inner.unwrap().y < rest.inner.unwrap().y);
        assert!(frame(0.4, vec![], false).finished);
        let reopened = frame(0.5, vec![], true);
        assert_eq!(reopened.inner, rest.inner);
    }
}

#[test]
fn shrinking_a_scrollable_dialog_moves_the_text_input_with_its_picture() {
    for glass in [false, true] {
        for viewport in [PHONE, DESKTOP] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let screen = Rect::from_min_size(pos2(10., 20.), viewport);
            let mut text = String::new();
            let mut open = true;
            let mut frame = |spacer, events| {
                let mut sample = None;
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        let body = |ui: &mut Ui| {
                            ui.add_space(spacer);
                            let edit = ui.add(
                                egui::TextEdit::singleline(&mut text)
                                    .desired_width(ui.available_width()),
                            );
                            (edit.id, edit.interact_rect)
                        };
                        let result = if glass {
                            Dialog::glass("").show(ctx, &mut open, body)
                        } else {
                            Dialog::new("").show_open(ctx, &mut open, body)
                        };
                        assert!(!result.dismiss_requested);
                        sample = Some((result.rect.unwrap(), result.inner.unwrap()));
                    },
                );
                sample.unwrap()
            };
            frame(viewport.y, vec![]);
            let (large, _) = frame(viewport.y, vec![]);
            let (compact, (field, hit)) = frame(0., vec![]);
            assert!(compact.height() < large.height());
            let pos = compact.center();
            assert!(
                hit.contains(pos),
                "glass={glass}: {hit:?} missed {compact:?}"
            );
            let press = |pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            frame(0., vec![Event::PointerMoved(pos), press(true)]);
            frame(0., vec![press(false)]);
            assert_eq!(ctx.memory(|m| m.focused()), Some(field));
            frame(0., vec![Event::Text("x".into())]);
            assert_eq!(text, "x");
        }
    }
}

#[test]
fn tab_reveals_the_last_permission_action_on_a_short_landscape_screen() {
    for window in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(360., 168.));
        let mut open = true;
        let mut frame = |time, events| {
            let mut sample = None;
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let dialog = Dialog::new("")
                        .window(window)
                        .show_open(ctx, &mut open, |ui| {
                            ui.spacing_mut().item_spacing.y = 12.;
                            ui.add(crate::Button::new("Allow Once").primary());
                            let middle = ui.add(crate::Button::new("Always Allow"));
                            if time == 1. {
                                middle.request_focus();
                            }
                            let deny = ui.add(crate::Button::new("Deny"));
                            if deny.clicked() {
                                ui.close();
                            }
                            (deny.id, deny.interact_rect.contains(deny.rect.center()))
                        });
                    sample = Some((dialog.inner.unwrap(), dialog.dismiss_requested));
                },
            );
            sample.unwrap()
        };
        frame(0., vec![]);
        frame(0.5, vec![]);
        let ((deny, visible), _) = frame(1., vec![]);
        assert!(!visible);
        frame(1.1, key(Key::Tab));
        assert_eq!(ctx.memory(|m| m.focused()), Some(deny));
        frame(1.5, vec![]);
        let ((_, visible), _) = frame(2., vec![]);
        assert!(visible);
        assert!(frame(2.1, key(Key::Enter)).1);
    }
}

#[test]
fn synchronous_close_needs_no_hidden_call_and_does_not_steal_focus() {
    #[derive(Clone, Copy)]
    enum Next {
        Idle,
        Disabled,
        Replaced,
        Refocused,
    }
    for next in [Next::Idle, Next::Disabled, Next::Replaced, Next::Refocused] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut open = false;
        let mut finished = false;
        let mut frame = |step, events| {
            let mut ids = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let enabled = step < 3 || !matches!(next, Next::Disabled);
                        let first = ui.add_enabled(enabled, egui::Button::new("Open"));
                        let other = ui.button("Other");
                        ids = Some((first.id, other.id));
                        if step == 0 {
                            first.request_focus();
                            open = true;
                        } else if step == 3 && matches!(next, Next::Refocused) {
                            other.request_focus();
                        }
                    });
                    if !finished {
                        let result = Dialog::new("First").show_open(ctx, &mut open, |ui| {
                            let action = ui.button("Action");
                            if step == 1 {
                                action.request_focus();
                            }
                        });
                        finished = result.finished;
                    } else if matches!(next, Next::Replaced) {
                        let mut replacement = true;
                        Dialog::new("Replacement").show_open(ctx, &mut replacement, |_| {});
                    }
                },
            );
            (ids.unwrap(), finished)
        };
        let ((trigger, other), _) = frame(0, vec![]);
        frame(1, vec![]);
        assert!(frame(2, key(Key::Escape)).1);
        for step in 3..=4 {
            frame(step, vec![]);
            let expected = match next {
                Next::Idle => Some(trigger),
                Next::Refocused => Some(other),
                Next::Disabled | Next::Replaced => None,
            };
            assert_eq!(ctx.memory(|m| m.focused()), expected);
        }
    }
}

#[test]
fn back_releases_only_the_focused_child_and_returns_focus_to_the_opener() {
    for animate in [false, true] {
        let ctx = Context::default();
        if !animate {
            ctx.style_mut(|s| s.animation_time = 0.);
        }
        let frame = |time, events, mut child: bool, allow| {
            let mut parent = true;
            let mut outcome = None;
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let outer = Dialog::new("Outer").allow_dismiss(!child).show_open(
                        ctx,
                        &mut parent,
                        |ui| {
                            let trigger = ui.button("Open");
                            if time == 1. {
                                trigger.request_focus();
                            }
                            trigger.id
                        },
                    );
                    let inner =
                        Dialog::glass("Inner")
                            .allow_dismiss(allow)
                            .show(ctx, &mut child, |ui| {
                                let close = ui.button("Close");
                                if time == 2. {
                                    close.request_focus();
                                }
                                close.id
                            });
                    assert!(parent);
                    outcome = Some((outer.inner.unwrap(), inner.inner, inner.dismiss_requested));
                },
            );
            outcome.unwrap()
        };
        frame(0., vec![], false, false);
        let (opener, _, _) = frame(1., vec![], true, false);
        let (_, focused, _) = frame(2., vec![], true, false);
        assert!(focused.is_some());
        assert_eq!(ctx.memory(|m| m.focused()), focused);
        assert!(!frame(2.1, key(Key::BrowserBack), true, false).2);
        assert!(frame(2.2, key(Key::BrowserBack), true, true).2);
        assert_ne!(ctx.memory(|m| m.focused()), focused);
        let (_, body, requested) = frame(2.25, vec![], false, true);
        assert!(body.is_none() && !requested);
        assert_eq!(ctx.memory(|m| m.focused()), Some(opener));
        assert_eq!(
            ctx.memory(|m| m.top_modal_layer()),
            Some(LayerId::new(Order::Foreground, Dialog::new("Outer").id))
        );
    }
}

#[test]
fn closing_a_stacked_dialog_without_focus_keeps_the_outer_ime_open() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let outer_editor = Id::new("outer dialog editor");
    let inner_editor = Id::new("inner dialog editor");
    let mut outer_text = String::new();
    let mut inner_text = String::new();
    let mut frame = |time: f64,
                     mut open_outer: bool,
                     mut open_inner: bool,
                     focus_outer: bool,
                     focus_inner: bool| {
        ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                ..Default::default()
            },
            |ctx| {
                let _ = Dialog::new("Outer")
                    .id(Id::new("outer"))
                    .window(true)
                    .show_open(ctx, &mut open_outer, |ui| {
                        let response = ui.add(
                            crate::TextField::new(&mut outer_text)
                                .id(outer_editor)
                                .single_line(true),
                        );
                        if focus_outer {
                            response.request_focus();
                        }
                        let _ = Dialog::new("Inner")
                            .id(Id::new("inner"))
                            .window(true)
                            .show_open(ctx, &mut open_inner, |ui| {
                                let response = ui.add(
                                    crate::TextField::new(&mut inner_text)
                                        .id(inner_editor)
                                        .single_line(true),
                                );
                                if focus_inner {
                                    response.request_focus();
                                }
                            });
                    });
            },
        )
        .platform_output
        .ime
        .is_some()
    };

    let _ = frame(0., true, false, true, false);
    assert!(frame(0.5, true, false, false, false));
    assert_eq!(ctx.memory(|m| m.focused()), Some(outer_editor));

    // Keep rendering past the sizing pass and the first modal registration.
    // The covered field must retain its session even once egui rejects input
    // below the inner dialog.
    for time in [1., 1.1, 1.2, 1.3] {
        assert!(frame(time, true, true, false, false));
        assert_eq!(ctx.memory(|m| m.focused()), Some(outer_editor));
    }
    assert_eq!(
        ctx.memory(|m| m.top_modal_layer()),
        Some(LayerId::new(Order::Foreground, Id::new("inner")))
    );

    // Closing it must not surrender the outer field's focus or hide the IME.
    assert!(frame(2., true, false, false, false));
    assert_eq!(ctx.memory(|m| m.focused()), Some(outer_editor));
    assert!(frame(2.1, true, false, false, false));

    // Closing the dialog that owns focus hides the IME.
    assert!(!frame(3., false, false, false, false));
    assert_eq!(ctx.memory(|m| m.focused()), None);

    // On a later presentation, a real focus transfer takes priority over
    // retaining the outer session, even with the same dialog and editor ids.
    let _ = frame(4., true, false, true, false);
    assert!(frame(4.5, true, false, false, false));
    assert!(frame(5., true, true, false, false));
    assert!(frame(5.1, true, true, false, false));
    assert!(frame(5.2, true, true, false, false));
    let _ = frame(5.3, true, true, false, true);
    assert_eq!(ctx.memory(|m| m.focused()), Some(inner_editor));
    assert!(frame(5.4, true, true, false, false));
    assert_eq!(ctx.memory(|m| m.focused()), Some(inner_editor));
}

#[test]
fn closing_after_editor_layout_does_not_publish_a_stale_ime_caret() {
    for animated in [false, true] {
        for back in [false, true] {
            let ctx = Context::default();
            if !animated {
                ctx.style_mut(|style| style.animation_time = 0.);
            }
            let editor = Id::new("closing editor");
            let mut text = String::from("draft");
            let mut open = true;
            let mut frame = |time, closing| {
                let mut requested = false;
                let out = ctx.run(
                    RawInput {
                        time: Some(time),
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                        events: if closing && back {
                            key(Key::BrowserBack)
                        } else {
                            vec![]
                        },
                        ..Default::default()
                    },
                    |ctx| {
                        let response = Dialog::new("Edit").show_open(ctx, &mut open, |ui| {
                            let hit = ui.add(egui::TextEdit::singleline(&mut text).id(editor));
                            if time == 0. {
                                hit.request_focus();
                            }
                            if closing {
                                assert!(hit.has_focus() && ctx.output(|o| o.ime.is_some()));
                                if !back {
                                    ui.close();
                                }
                            }
                        });
                        requested |= response.dismiss_requested;
                    },
                );
                (requested, out.platform_output.ime.is_some())
            };
            frame(0., false);
            assert_eq!(frame(1., false), (false, true));
            assert_eq!(frame(2., true), (true, false));
            assert_eq!(ctx.memory(|m| m.focused()), None);
        }
    }
}

#[test]
fn closing_a_stacked_dialog_that_owns_focus_hides_the_ime() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let outer_editor = Id::new("outer dialog editor");
    let inner_editor = Id::new("inner dialog editor");
    let mut outer_text = String::new();
    let mut inner_text = String::new();
    let mut frame = |time: f64, mut open_outer: bool, mut open_inner: bool, focus_inner: bool| {
        ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                ..Default::default()
            },
            |ctx| {
                let _ = Dialog::new("Outer")
                    .id(Id::new("outer"))
                    .window(true)
                    .show_open(ctx, &mut open_outer, |ui| {
                        let _ = ui.add(
                            crate::TextField::new(&mut outer_text)
                                .id(outer_editor)
                                .single_line(true),
                        );
                        let _ = Dialog::new("Inner")
                            .id(Id::new("inner"))
                            .window(true)
                            .show_open(ctx, &mut open_inner, |ui| {
                                let response = ui.add(
                                    crate::TextField::new(&mut inner_text)
                                        .id(inner_editor)
                                        .single_line(true),
                                );
                                if focus_inner {
                                    response.request_focus();
                                }
                            });
                    });
            },
        )
        .platform_output
        .ime
        .is_some()
    };

    let _ = frame(0., true, true, true);
    assert!(frame(0.5, true, true, false));
    assert_eq!(ctx.memory(|m| m.focused()), Some(inner_editor));

    assert!(!frame(1., true, false, false));
    assert_eq!(ctx.memory(|m| m.focused()), None);
}

#[test]
fn themed_glass_and_solid_panels_share_insets_and_text_measurement() {
    use crate::typography::TextStyle;
    let render = |glass| {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        TextStyles {
            title4: TextStyle::new(26.),
            body1: TextStyle::new(21.),
            button: TextStyle::new(19.),
            ..TextStyles::default()
        }
        .apply(&ctx);
        let mut colors = Colors::fixed(false);
        colors.on_surface_secondary = Color32::GREEN;
        colors.apply(&ctx);
        let mut open = true;
        let mut rect = Rect::NOTHING;
        let mut labels = Vec::new();
        for _ in 0..3 {
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                    ..Default::default()
                },
                |ctx| {
                    let content = |ui: &mut Ui| {
                        ui.add(crate::GlassDialogButton::new("Action"));
                    };
                    let result = if glass {
                        Dialog::glass("Heading")
                            .summary("Details")
                            .window_insets(24., 60.)
                            .horizontal_insets(30., 10.)
                            .show(ctx, &mut open, content)
                    } else {
                        Dialog::new("Heading")
                            .summary("Details")
                            .window_insets(24., 60.)
                            .horizontal_insets(30., 10.)
                            .show_open(ctx, &mut open, content)
                    };
                    rect = result.rect.unwrap();
                },
            );
            labels = out
                .shapes
                .into_iter()
                .filter_map(|entry| {
                    let Shape::Text(t) = entry.shape else {
                        return None;
                    };
                    let format = &t.galley.job.sections[0].format;
                    Some((format.font_id.size, format.color, t.pos))
                })
                .collect::<Vec<_>>();
        }
        (rect, labels)
    };
    let (rect, labels) = render(true);
    assert!(rect.center().distance(pos2(490., 296.)) <= 0.5);
    assert_eq!(
        labels.iter().map(|l| l.0).collect::<Vec<_>>(),
        [26., 21., 19.]
    );
    assert_eq!(labels[1].1, Color32::GREEN);
    assert_eq!((rect, labels), render(false));
}

#[test]
fn a_settled_panel_reuses_recording_storage_and_exit_rebinds_default_text() {
    for glass in [false, true] {
        let ctx = Context::default();
        let id = Id::new("frozen text");
        let frame = |time, mut open| {
            ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                    ..Default::default()
                },
                |ctx| {
                    let content = |ui: &mut Ui| {
                        ui.add(crate::GlassDialogButton::new("Action"));
                    };
                    if glass {
                        Dialog::glass("Heading")
                            .id(id)
                            .large_screen(true)
                            .show(ctx, &mut open, content);
                    } else {
                        Dialog::new("Heading")
                            .id(id)
                            .large_screen(true)
                            .show_open(ctx, &mut open, content);
                    }
                },
            )
        };
        let buffer = || {
            ctx.data(|data| {
                data.get_temp::<State>(id.with("miuix.dialog"))
                    .and_then(|s| s.picture)
                    .map(|p| p.content.as_ptr())
            })
        };
        for time in [0., 0.1, 0.8, 1.] {
            let _ = frame(time, true);
        }
        let live = buffer().unwrap();
        let _ = frame(1.1, true);
        assert_eq!(buffer(), Some(live));
        assert!(!ctx.has_requested_repaint());
        let _ = frame(1.2, false);
        ctx.set_pixels_per_point(1.5);
        let exit = frame(1.25, false);
        let labels = exit
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                Shape::Text(t) => Some((t.galley.text(), t.galley.pixels_per_point)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(labels, [("Heading", 1.5), ("Action", 1.5)]);
        let _ = frame(1.5, false);
        assert!(buffer().is_none());
    }
}

#[cfg(windows)]
fn misans_context() -> Option<Context> {
    use crate::typography::{FontWeight, set_platform_metrics};
    let bytes = std::fs::read("C:/Windows/Fonts/MiSans-Medium.ttf").ok()?;
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("MiSans".into(), egui::FontData::from_owned(bytes).into());
    for weight in [FontWeight::Normal, FontWeight::Medium] {
        fonts
            .families
            .insert(weight.family(), vec!["MiSans".into()]);
    }
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, true);
    Some(ctx)
}

#[cfg(windows)]
#[test]
fn centered_header_masks_use_the_panel_axis_even_when_galley_bounds_are_asymmetric() {
    use crate::typography::{MeshLabels, paint_galley};
    let Some(ctx) = misans_context() else {
        return;
    };
    let title = "Dialog";
    let summary = "Blurred background with the dialog's own three-layer material.";
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720., 1563.) / 1.75)),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&input.viewport_id)
        .unwrap()
        .native_pixels_per_point = Some(1.75);
    let frame = || {
        ctx.run(input.clone(), |ctx| {
            Dialog::new(title).summary(summary).show(ctx, |ui| {
                // Reference ink anchored to the physical screen axis. A second
                // correction for the galley bounds changes the atlas UV phase.
                let painter = ctx.debug_painter();
                let styles = TextStyles::of(ui);
                let c = Colors::of(ui);
                for (text, style, ink) in [
                    (title, styles.title4.medium(), c.on_background),
                    (summary, styles.body1, c.on_surface_secondary),
                ] {
                    let mut job = style.layout_job(ui, text, ink, ui.available_width());
                    job.halign = Align::Center;
                    let line = painter.layout_job(job);
                    let axis = pos2(ctx.screen_rect().center().x, 32.);
                    paint_galley(&painter, axis, line, ink);
                }
            });
        })
    };
    let _ = frame();
    let _ = frame();
    let (output, labels) = MeshLabels::capture(frame);
    for text in [title, summary] {
        let profiles = output
            .shapes
            .iter()
            .filter_map(|entry| {
                let Shape::Mesh(mesh) = &entry.shape else {
                    return None;
                };
                let line = labels.get(mesh)?;
                (line.text() == text).then(|| {
                    assert_eq!(line.rows.len(), if text == title { 1 } else { 2 });
                    mesh.vertices
                        .iter()
                        .map(|v| (v.pos.x, v.uv))
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(profiles.len(), 2, "{text}");
        assert_eq!(profiles[0], profiles[1], "{text}");
    }
}

#[cfg(windows)]
#[test]
fn misans_and_icon_pages_survive_cache_eviction_until_glass_exit_finishes() {
    use crate::typography::MeshLabels;
    let Some(ctx) = misans_context() else {
        return;
    };
    let frame = |time, mut open| {
        ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                ..Default::default()
            },
            |ctx| {
                Dialog::glass("Heading")
                    .summary("Details")
                    .show(ctx, &mut open, |ui| {
                        ui.add(crate::Symbol::Next.widget());
                        ui.add(crate::GlassDialogButton::new("Action"));
                    });
            },
        )
    };
    for time in [0., 0.1, 0.8, 1.] {
        let _ = frame(time, true);
    }
    let (live, labels) = MeshLabels::capture(|| frame(1.1, true));
    let text = live
        .shapes
        .iter()
        .filter_map(|entry| match &entry.shape {
            Shape::Mesh(mesh) => labels.get(mesh).map(|g| g.text()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(text, ["Heading", "Details", "Action"]);
    let pages = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .map(|entry| entry.shape.texture_id())
            .filter(|id| matches!(id, egui::TextureId::Managed(n) if *n != 0))
            .collect::<std::collections::BTreeSet<_>>()
    };
    let ids = pages(&live);
    assert!(ids.len() >= 2);
    ctx.memory_mut(|memory| memory.caches = Default::default());
    for time in [1.2, 1.24, 1.28] {
        let exit = frame(time, false);
        assert_eq!(pages(&exit), ids);
        for &id in &ids {
            assert!(!exit.textures_delta.free.contains(&id));
            assert_eq!(ctx.tex_manager().read().meta(id).unwrap().retain_count, 1);
        }
    }
    let gone = frame(1.5, false);
    for id in ids {
        assert!(gone.textures_delta.free.contains(&id));
        assert!(ctx.tex_manager().read().meta(id).is_none());
    }
}

#[test]
fn glass_dialog_fades_one_opaque_group_and_honors_explicit_surface_alpha() {
    let ctx = Context::default();
    let texture = egui::TextureId::User(921);
    crate::glass_popup::set_glass_popup_filter(&ctx, |painter, _, _, alpha, radius| {
        assert_eq!(painter.opacity(), 1.);
        assert_eq!(radius, 0.);
        painter.ctx().data_mut(|d| {
            let prior = d.get_temp::<f32>(Id::new("dialog group"));
            assert!(prior.is_none(), "only one opacity group per pass");
            d.insert_temp(Id::new("dialog group"), alpha);
        });
    });
    let frame = |time, mut open, opacity: Option<f32>| {
        let output = ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESKTOP)),
                ..Default::default()
            },
            |ctx| {
                ctx.data_mut(|d| d.remove::<f32>(Id::new("dialog group")));
                ctx.data_mut(|d| d.remove::<Color32>(Id::new("dialog input scrim")));
                let mut dialog = Dialog::glass("Test")
                    .backdrop_texture(texture)
                    .capture_backdrop(|painter, scrim| {
                        painter.ctx().data_mut(|d| {
                            d.insert_temp(Id::new("dialog input scrim"), scrim);
                        });
                    });
                if let Some(value) = opacity {
                    dialog = dialog.surface_alpha(value);
                }
                dialog.show(ctx, &mut open, |ui| {
                    ui.label("Sharp foreground");
                });
            },
        );
        let group = ctx.data_mut(|d| d.remove_temp::<f32>(Id::new("dialog group")));
        let scrim = ctx.data_mut(|d| d.remove_temp::<Color32>(Id::new("dialog input scrim")));
        if time == 0.05 || time == 1.15 {
            assert_eq!(scrim, Some(Color32::from_black_alpha(26)));
        }
        if time == 1. {
            assert_eq!(scrim, Some(crate::GlassDialogDefaults::SCRIM_COLOR));
        }
        let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
        let alpha = jobs.iter().find_map(|job| match &job.primitive {
            egui::epaint::Primitive::Mesh(m) if m.texture_id == texture => {
                m.vertices.iter().map(|v| v.color.a()).max()
            }
            _ => None,
        });
        (group, alpha)
    };
    frame(0., true, None);
    let (group, surface) = frame(0.05, true, None);
    assert!(group.is_some_and(|a| a > 0. && a < 1.));
    assert_eq!(surface, Some(255));
    assert_eq!(frame(1., true, None), (None, Some(255)));
    assert_eq!(frame(1.01, true, Some(0.5)), (None, Some(128)));
    frame(1.02, true, None);
    frame(1.1, false, None);
    frame(1.15, false, None);
    let (group, surface) = frame(1.2, false, None);
    near(group.unwrap(), 0.125);
    assert_eq!(surface, Some(255));
    assert_eq!(frame(1.5, false, None), (None, None));
}

#[test]
fn recorded_exit_reads_current_scrim_for_both_the_window_and_glass_capture() {
    for glass in [false, true] {
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, DESKTOP);
        let frame = |time, mut open, enabled, color| {
            let output = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    ctx.data_mut(|d| d.remove::<Color32>(Id::new("exit scrim")));
                    let body = |ui: &mut Ui| ui.add_space(80.);
                    if glass {
                        Dialog::glass("Confirm")
                            .backdrop_texture(egui::TextureId::User(187))
                            .capture_backdrop(|painter, scrim| {
                                painter
                                    .ctx()
                                    .data_mut(|d| d.insert_temp(Id::new("exit scrim"), scrim));
                            })
                            .dim_color(color)
                            .enable_window_dim(enabled)
                            .show(ctx, &mut open, body);
                    } else {
                        Dialog::new("Confirm")
                            .dim_color(color)
                            .enable_window_dim(enabled)
                            .show_open(ctx, &mut open, body);
                    }
                },
            );
            let drawn = output
                .shapes
                .iter()
                .filter_map(|entry| match &entry.shape {
                    Shape::Rect(rect) if rect.rect == screen => Some(rect.fill),
                    _ => None,
                })
                .max_by_key(|color| color.a())
                .unwrap_or(Color32::TRANSPARENT);
            if glass && time >= 1. {
                assert_eq!(
                    ctx.data(|d| d.get_temp::<Color32>(Id::new("exit scrim"))),
                    Some(drawn)
                );
            }
            drawn
        };
        frame(0., true, true, Color32::RED);
        assert_eq!(frame(1., true, true, Color32::RED), Color32::RED);
        assert_eq!(frame(1.1, false, true, Color32::BLUE), Color32::BLUE);
        assert_eq!(
            frame(1.125, false, false, Color32::BLUE),
            Color32::TRANSPARENT
        );
        let dim = if glass { 0.5 } else { (6_f32 / 7.).powi(3) };
        assert_eq!(
            frame(1.15, false, true, Color32::BLUE),
            Color32::BLUE.gamma_multiply(dim)
        );
    }
}

#[test]
fn the_host_mask_applies_the_solid_dialog_corner_coverage_only_once() {
    for size in [PHONE, DESKTOP] {
        let ctx = Context::default();
        let fill = Color32::from_rgba_unmultiplied(24, 101, 235, 187);
        let frame = |time, mut open| {
            let mut panel = None;
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(8., 17.), size)),
                time: Some(time),
                ..Default::default()
            };
            input
                .viewports
                .entry(input.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(1.75);
            let out = ctx.run(input, |ctx| {
                panel = Dialog::new("Confirm")
                    .background_color(fill)
                    .corner_radius(31.5)
                    .show_open(ctx, &mut open, |ui| {
                        let (_, rect) = ui.allocate_space(vec2(240., 96.));
                        ui.painter().add(squircle_shape(rect, 8., Color32::GREEN));
                    })
                    .rect;
            });
            (panel.unwrap(), out.shapes)
        };
        frame(0., true);
        let (_, standalone) = frame(1., true);
        assert!(standalone.iter().any(|entry| matches!(&entry.shape,
            Shape::Path(p) if p.fill == fill && p.points.len() > 4)));
        crate::menus::set_popup_filter(&ctx, |painter, _, path, alpha| {
            assert!(path.len() > 4);
            painter.ctx().data_mut(|data| {
                data.insert_temp(Id::new("dialog clip"), (Rect::from_points(path), alpha));
            });
        });
        for (time, open) in [(1.05, true), (1.1, false), (1.14, false)] {
            let (panel, shapes) = frame(time, open);
            let (clip, alpha) = ctx.data_mut(|data| {
                let key = Id::new("dialog clip");
                let value = data.get_temp::<(Rect, f32)>(key).unwrap();
                data.remove::<(Rect, f32)>(key);
                value
            });
            assert!(clip.min.distance(panel.min) < 0.001 && clip.max.distance(panel.max) < 0.001);
            assert_eq!(alpha < 1., size == DESKTOP && time == 1.14);
            assert!(
                shapes.iter().any(|entry| matches!(&entry.shape,
                Shape::Rect(r) if r.fill == fill && r.rect.contains_rect(clip.expand(0.5 / 1.75))))
            );
            assert!(
                !shapes
                    .iter()
                    .any(|entry| matches!(&entry.shape, Shape::Path(p) if p.fill == fill))
            );
            assert!(
                shapes.iter().any(
                    |entry| matches!(&entry.shape, Shape::Path(p) if p.fill == Color32::GREEN)
                )
            );
        }
    }
}

#[test]
fn surface_observes_the_drawn_scale_and_scrim_even_during_recorded_exit() {
    let ctx = Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, DESKTOP);
    let seen = Arc::new(std::sync::Mutex::new(None));
    let frame = |time, mut open, back| {
        let mut panel = None;
        let out = ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                *seen.lock().unwrap() = None;
                let mut dialog = Dialog::new("")
                    .corner_radius(18.)
                    .dim_color(Color32::from_black_alpha(200))
                    .back_progress(back);
                if open {
                    let seen = seen.clone();
                    dialog = dialog.surface(move |scope| {
                        *seen.lock().unwrap() = Some(scope);
                        Shape::rect_filled(scope.rect, 0., Color32::GREEN)
                    });
                }
                let response = dialog.show_open(ctx, &mut open, |ui| {
                    ui.allocate_space(vec2(240., 120.));
                });
                assert_eq!(response.inner.is_some(), open);
                panel = response.rect;
            },
        );
        let scope = seen.lock().unwrap().take();
        if let Some(s) = scope {
            assert_eq!(Some(s.rect), panel);
            assert_eq!(s.corner_radius, 18.);
            assert!(out.shapes.iter().any(|e| matches!(&e.shape,
                Shape::Rect(r) if r.rect == screen && r.fill == s.scrim_color)));
            assert!(out.shapes.iter().any(|e| matches!(&e.shape,
                Shape::Rect(r) if r.rect == s.rect && r.fill.g() > 0 && r.fill.r() == 0)));
        }
        scope
    };
    frame(0., true, 0.);
    let entering = frame(0.05, true, 0.).unwrap();
    assert!((0.8..1.).contains(&entering.scale));
    let shown = frame(1., true, 0.).unwrap();
    near(shown.scale, 1.);
    assert_eq!(shown.scrim_color.a(), 200);
    let back = frame(1.05, true, 0.5).unwrap();
    near(back.scale, 0.9);
    assert_eq!(back.scrim_color.a(), 100);
    // The caller omits the callback and the body is no longer live.
    frame(1.1, false, 0.);
    let exiting = frame(1.15, false, 0.).unwrap();
    assert!(exiting.scale < back.scale);
    assert!((1..100).contains(&exiting.scrim_color.a()));
    assert!(frame(1.6, false, 0.).is_none());
    assert_eq!(Arc::strong_count(&seen), 1);
}

#[test]
fn synchronous_surface_replaces_the_default_fill_behind_live_content() {
    let ctx = Context::default();
    for pass in 0..2 {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
                ..Default::default()
            },
            |ctx| {
                Dialog::new("")
                    .enable_window_dim(false)
                    .surface(|s| {
                        assert_eq!(s.scrim_color, Color32::TRANSPARENT);
                        assert_eq!(s.scale, 1.);
                        Shape::rect_filled(s.rect, 0., Color32::GREEN)
                    })
                    .show(ctx, |ui| {
                        let (_, rect) = ui.allocate_space(vec2(160., 60.));
                        ui.painter().rect_filled(rect, 0., Color32::RED);
                    });
            },
        );
        if pass == 1 {
            let fills = out
                .shapes
                .iter()
                .filter_map(|entry| match &entry.shape {
                    Shape::Rect(r) if r.fill == Color32::GREEN || r.fill == Color32::RED => {
                        Some(r.fill)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(fills, [Color32::GREEN, Color32::RED]);
        }
    }
}

#[test]
fn glass_capture_precedes_the_scrim_and_stays_in_screen_space_through_exit() {
    fn capture(ui: &Ui) {
        ui.painter()
            .rect_filled(ui.ctx().screen_rect(), 0., Color32::GREEN);
    }
    let ctx = Context::default();
    let screen = Rect::from_min_size(pos2(16., 32.), DESKTOP);
    let frame = |time, mut open, texture| {
        let mut live = false;
        let out = ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let mut host = Dialog::glass("Test").before_scrim(capture);
                if texture {
                    host = host.backdrop_texture(egui::TextureId::User(123));
                }
                host.show(ctx, &mut open, |ui| {
                    live = true;
                    ui.add_space(48.);
                });
            },
        );
        let layers = out
            .shapes
            .into_iter()
            .filter_map(|entry| {
                let Shape::Rect(r) = entry.shape else {
                    return None;
                };
                (r.fill.a() > 0 && r.rect == screen).then_some(r.fill)
            })
            .collect::<Vec<_>>();
        (live, layers)
    };
    frame(0., true, false);
    let (_, fallback) = frame(1., true, false);
    assert_eq!(fallback, [crate::GlassDialogDefaults::SCRIM_COLOR]);
    let (live, glass) = frame(1.1, true, true);
    assert!(live);
    assert_eq!(
        glass,
        [Color32::GREEN, crate::GlassDialogDefaults::SCRIM_COLOR]
    );
    frame(1.2, false, true);
    let (live, exiting) = frame(1.25, false, true);
    assert!(!live);
    assert_eq!(exiting[0], Color32::GREEN);
    assert_eq!(exiting.len(), 2);
    assert!(exiting[1].a() < glass[1].a());
    assert_eq!(frame(1.5, false, true), (false, vec![]));
}

#[test]
fn a_narrow_titleless_body_and_its_live_hit_target_share_the_panel_center() {
    for glass in [false, true] {
        for viewport in [PHONE, DESKTOP] {
            let ctx = Context::default();
            ctx.style_mut(|style| style.animation_time = 0.);
            let mut open = true;
            let mut frame = |width, events| {
                let mut result = None;
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, viewport)),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        let action =
                            |ui: &mut Ui| ui.allocate_exact_size(vec2(width, 44.), Sense::click());
                        let output = if glass {
                            Dialog::glass("")
                                .scrollable(false)
                                .max_width(320.)
                                .horizontal_insets(36., 12.)
                                .show(ctx, &mut open, action)
                        } else {
                            Dialog::new("")
                                .scrollable(false)
                                .max_width(320.)
                                .horizontal_insets(36., 12.)
                                .show_open(ctx, &mut open, action)
                        };
                        assert!(!output.dismiss_requested);
                        let (button, hit) = output.inner.unwrap();
                        result = Some((output.rect.unwrap(), button, hit.clicked()));
                    },
                );
                result.unwrap()
            };
            frame(96., vec![]);
            for width in [96., 150., 68.] {
                let (panel, button, _) = frame(width, vec![]);
                near(panel.width(), width + 48.);
                near(panel.center().x, viewport.x * 0.5 + 12.);
                assert_eq!(panel.center(), button.center());
                let pos = panel.center();
                let press = |pressed| Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                };
                assert!(!frame(width, vec![Event::PointerMoved(pos), press(true)]).2);
                assert!(frame(width, vec![press(false)]).2);
            }
        }
    }
}
