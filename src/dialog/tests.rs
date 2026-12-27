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
