// SPDX-License-Identifier: GPL-3.0-only
// DialogMotion.kt, DialogContentLayout.kt and DialogPredictiveBackTest.kt.

use super::*;
use egui::{Event, PointerButton, Pos2, RawInput, Sense, pos2};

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
    assert_eq!(desktop.margin, Margin::same(24));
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
    assert_eq!(
        (tiny.width, tiny.height, tiny.margin),
        (1., 1., Margin::ZERO)
    );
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
        assert!(ctx.data(|data| data.get_temp::<Vec<BackLayer>>(key).is_none()));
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
#[test]
fn misans_and_icon_pages_survive_cache_eviction_until_glass_exit_finishes() {
    use crate::typography::{FontWeight, MeshLabels, set_platform_metrics};
    let Ok(bytes) = std::fs::read("C:/Windows/Fonts/MiSans-Medium.ttf") else {
        return;
    };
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
