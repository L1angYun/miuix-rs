// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Event, PointerButton, Pos2, RawInput, pos2};

struct Scene {
    ctx: Context,
    open: bool,
    body: f32,
    keyboard: f32,
    allow: bool,
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Default::default(),
    }
}

impl Scene {
    fn new(body: f32) -> Self {
        let mut scene = Self {
            ctx: Context::default(),
            open: true,
            body,
            keyboard: 0.,
            allow: true,
        };
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        scene.frame(vec![]);
        scene.frame(vec![]);
        scene
    }

    fn frame(&mut self, events: Vec<Event>) -> BottomSheetResponse<()> {
        let mut result = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 800.))),
            events,
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| {
            result = Some(
                BottomSheet::new("probe")
                    .allow_dismiss(self.allow)
                    .outside_margin(vec2(12., 20.))
                    .window_insets(40., self.keyboard)
                    .show(ctx, &mut self.open, |ui| ui.add_space(self.body)),
            );
        });
        result.unwrap()
    }

    fn state(&self) -> State {
        let key = BottomSheet::new("probe").id.with("motion");
        self.ctx.data(|d| d.get_temp(key)).unwrap()
    }
}

#[test]
fn window_is_requested_on_painted_passes_only_including_exit() {
    for window in [false, true] {
        let ctx = Context::default();
        let frame = |open: &mut bool| {
            let mut response = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 800.))),
                    ..Default::default()
                },
                |ctx| {
                    response = Some(BottomSheet::new("window-sheet").window(window).show(
                        ctx,
                        open,
                        |ui| ui.add_space(360.),
                    ));
                },
            );
            let response = response.unwrap();
            assert_eq!(
                crate::take_window_popup(&ctx),
                window && response.rect.is_some()
            );
            assert!(!crate::take_window_popup(&ctx));
            response
        };
        let mut open = false;
        assert!(frame(&mut open).rect.is_none());
        open = true;
        for _ in 0..60 {
            assert!(frame(&mut open).rect.is_some());
        }
        open = false;
        assert!(frame(&mut open).rect.is_some());
        assert!((0..120).any(|_| frame(&mut open).finished));
        assert!(frame(&mut open).rect.is_none());
    }
}

#[test]
fn keyboard_and_safe_area_bound_height_independently_and_keep_natural_size() {
    let mut s = Scene::new(1200.);
    for (keyboard, height) in [(0., 760.), (300., 500.), (10., 760.), (0., 760.)] {
        s.keyboard = keyboard;
        s.frame(vec![]);
        let panel = s.frame(vec![]).rect.unwrap();
        assert_eq!(panel.size(), vec2(396., height));
        assert_eq!(panel.bottom(), 800. - keyboard);
        assert_eq!(s.state().height(), 760.);
    }
}

#[test]
fn first_layout_above_the_keyboard_uses_measured_height_without_caching_it() {
    let mut s = Scene {
        ctx: Context::default(),
        open: true,
        body: 216.,
        keyboard: 300.,
        allow: true,
    };
    s.ctx.style_mut(|style| style.animation_time = 0.);
    s.frame(vec![]);
    let height = s.frame(vec![]).rect.unwrap().height();
    assert_eq!(s.state().natural_height, None);
    assert_eq!(s.state().height(), height);
    s.keyboard = 0.;
    s.frame(vec![]);
    assert_eq!(s.state().natural_height, Some(height));
}

#[test]
fn fling_notifies_once_after_leaving_the_screen() {
    let mut s = Scene::new(216.);
    let panel = s.frame(vec![]).rect.unwrap();
    let start = panel.center_top() + vec2(0., 12.);
    let end = start + vec2(0., 160.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    s.frame(vec![Event::PointerMoved(end)]);
    for _ in 0..12 {
        s.frame(vec![]);
    }
    assert_eq!(s.state().y, 160.);
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    let released = s.frame(vec![button(end, false)]);
    assert!(!released.dismiss_requested && !released.finished && s.open);
    assert_eq!(s.state().phase, Phase::Fling);
    for _ in 0..60 {
        let r = s.frame(vec![]);
        if r.finished {
            assert!(r.dismiss_requested && !s.open && r.rect.is_none());
            let hidden = s.frame(vec![]);
            assert!(!hidden.dismiss_requested && !hidden.finished);
            return;
        }
        assert!(s.open && !r.dismiss_requested);
        assert!(r.rect.unwrap().top() < 800.);
    }
    panic!("The fling never finished");
}

#[test]
fn a_new_vertical_drag_can_catch_a_released_sheet_before_it_clears_the_screen() {
    for body in [false, true] {
        let mut s = Scene::new(1200.);
        let panel = s.frame(vec![]).rect.unwrap();
        let start = panel.center_top() + vec2(0., 12.);
        let end = start + vec2(0., 160.);
        s.frame(vec![Event::PointerMoved(start), button(start, true)]);
        s.frame(vec![Event::PointerMoved(end)]);
        for _ in 0..12 {
            s.frame(vec![]);
        }
        s.ctx.style_mut(|style| style.animation_time = 0.2);
        let flight = s.frame(vec![button(end, false)]).rect.unwrap();
        assert_eq!(s.state().phase, Phase::Fling);
        let before = s.state().y;
        let grab = flight.center_top() + vec2(0., if body { 120. } else { 12. });
        s.frame(vec![Event::PointerMoved(grab), button(grab, true)]);
        // A press alone does not interrupt the animation.
        assert!(s.state().y > before);
        let lift = grab - vec2(0., s.state().y - 40.);
        let caught = s.frame(vec![Event::PointerMoved(lift)]);
        assert!(!caught.dismiss_requested && !caught.finished && s.open);
        assert_eq!(s.state().phase, Phase::Settling);
        assert!((s.state().y - 40.).abs() < 0.01);
        assert_eq!(s.state().scroll_y, 0.);
        for _ in 0..12 {
            s.frame(vec![]);
        }
        let released = s.frame(vec![button(lift, false)]);
        assert!(!released.dismiss_requested && !released.finished && s.open);
        for _ in 0..60 {
            let result = s.frame(vec![]);
            assert!(!result.dismiss_requested && !result.finished && s.open);
        }
        assert_eq!(s.frame(vec![]).rect, Some(panel));
    }
}

#[test]
fn scrolled_body_catches_a_released_sheet_before_consuming_the_first_delta() {
    for (distance, phase) in [(96., Phase::Settling), (160., Phase::Fling)] {
        let mut s = Scene::new(1200.);
        let id = s.state().scroll_area.unwrap();
        let mut list = egui::scroll_area::State::load(&s.ctx, id).unwrap();
        list.offset.y = 96.;
        list.store(&s.ctx, id);
        let panel = s.frame(vec![]).rect.unwrap();
        let start = panel.center_top() + vec2(0., 12.);
        let end = start + vec2(0., distance);
        s.frame(vec![Event::PointerMoved(start), button(start, true)]);
        s.frame(vec![Event::PointerMoved(end)]);
        for _ in 0..12 {
            s.frame(vec![]);
        }
        s.ctx.style_mut(|style| style.animation_time = 0.2);
        let flight = s.frame(vec![button(end, false)]).rect.unwrap();
        assert_eq!(s.state().phase, phase);
        let grab = flight.center_top() + vec2(0., 120.);
        s.frame(vec![Event::PointerMoved(grab), button(grab, true)]);
        let held = s.state().y;
        assert!(held > 40. && held != distance);
        assert_eq!(s.state().scroll_y, 96.);

        // The list consumes the whole downward move. The panel stays put.
        let pull = grab + vec2(0., 24.);
        s.frame(vec![Event::PointerMoved(pull)]);
        s.frame(vec![]);
        assert_eq!(s.state().y, held);
        assert_eq!(s.state().scroll_y, 72.);

        // Reversing in this same gesture restores the panel first.
        let lift = pull - vec2(0., held - 40.);
        s.frame(vec![Event::PointerMoved(lift)]);
        assert!((s.state().y - 40.).abs() < 0.01);
        assert_eq!(s.state().scroll_y, 72.);
        for _ in 0..12 {
            s.frame(vec![]);
        }
        s.frame(vec![button(lift, false)]);
        assert_eq!(s.state().phase, Phase::Settling);
        assert!(s.open);
    }
}

#[test]
fn a_scrim_click_requests_dismissal_before_the_exit_animation() {
    let mut s = Scene::new(216.);
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    let outside = pos2(20., 20.);
    s.frame(vec![Event::PointerMoved(outside), button(outside, true)]);
    let r = s.frame(vec![button(outside, false)]);
    assert!(r.dismiss_requested && !r.finished && !s.open);
}

#[test]
fn upward_body_drag_restores_an_interrupted_sheet_before_scrolling_the_remainder() {
    let mut s = Scene::new(1200.);
    let start = pos2(160., 350.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    let mut state = s.state();
    state.phase = Phase::Settling;
    state.y = 40.;
    let key = BottomSheet::new("probe").id.with("motion");
    s.ctx.data_mut(|d| d.insert_temp(key, state));
    s.frame(vec![Event::PointerMoved(start - vec2(0., 10.))]);
    assert_eq!(s.state().y, 30.);
    assert_eq!(s.state().scroll_y, 0.);
    s.frame(vec![Event::PointerMoved(start - vec2(0., 70.))]);
    assert_eq!(s.state().y, 0.);
    assert_eq!(s.state().scroll_y, 30.);
}

#[test]
fn first_post_scroll_locks_eligibility_using_a_half_physical_pixel() {
    let drag = || Drag {
        last: 0.,
        body: true,
        pending: true,
        can_pull: None,
    };
    let mut at_top = drag();
    assert_eq!(at_top.nested_delta(10., 0., 0.125, 2.), 9.875);
    assert_eq!(at_top.nested_delta(10., 0., 3., 2.), 7.);
    let mut in_list = drag();
    assert_eq!(in_list.nested_delta(10., 0., 0.25, 2.), 0.);
    assert_eq!(in_list.nested_delta(20., 0., 0., 2.), 0.);
    let mut upward = drag();
    assert_eq!(upward.nested_delta(-10., 0., 0., 1.), 0.);
    assert_eq!(upward.nested_delta(40., 0., 0., 1.), 0.);
}

#[test]
fn a_short_entering_sheet_measures_offscreen_without_painting() {
    let ctx = Context::default();
    let mut open = true;
    let mut hidden_passes = 0;
    let mut visible_passes = 0;
    for frame in 0..75 {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(420., 800.));
        let mut result = None;
        let out = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                time: Some(frame as f64 / 60.),
                ..Default::default()
            },
            |ctx| {
                result = Some(BottomSheet::new("short-enter").title("Title").show(
                    ctx,
                    &mut open,
                    |ui| {
                        ui.add_space(80.);
                        ui.is_visible()
                    },
                ));
            },
        );
        let result = result.unwrap();
        let rect = result.rect.unwrap();
        assert!(rect.height() >= 80.);
        if rect.top() > screen.bottom() {
            assert_eq!(result.inner, Some(false));
            hidden_passes += 1;
        } else if result.inner == Some(true) {
            visible_passes += 1;
        }
        if frame == 74 {
            assert!(
                !out.viewport_output[&egui::ViewportId::ROOT]
                    .repaint_delay
                    .is_zero()
            );
        }
    }
    assert!(hidden_passes > 0 && visible_passes > 0);
}

#[test]
fn overscroll_shields_the_extended_strip_without_growing_the_body_or_ticking_at_rest() {
    let mut s = Scene::new(160.);
    let panel = s.frame(vec![]).rect.unwrap();
    let elapsed = s.state().elapsed;
    s.frame(vec![]);
    assert_eq!(s.state().elapsed, elapsed);
    let start = panel.center_top() + vec2(0., 12.);
    let end = start - vec2(0., 160.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    let raised = s.frame(vec![Event::PointerMoved(end)]).rect.unwrap();
    let state = s.state();
    assert!(!state.moving());
    assert_eq!(raised.height(), panel.height());
    assert_eq!(state.height(), panel.height());
    assert!(raised.bottom() < panel.bottom());
    let tail_id = BottomSheet::new("probe").id.with("overscroll");
    let tail = s.ctx.read_response(tail_id).unwrap();
    assert!(tail.sense.senses_click());
    assert_eq!(tail.rect.top(), raised.bottom());
    assert_eq!(tail.rect.bottom(), panel.bottom());
    s.frame(vec![]);
    assert_eq!(s.state().elapsed, state.elapsed);
    assert_eq!(s.state().y, state.y);
    s.frame(vec![button(end, false)]);
    assert_eq!(s.state().y, 0.);
}

#[test]
fn default_body_releases_its_scroll_state_after_both_immediate_and_animated_exits() {
    for duration in [0., 0.2] {
        let mut s = Scene::new(1200.);
        let scroll = s.state().scroll_area.unwrap();
        let mut saved = egui::scroll_area::State::load(&s.ctx, scroll).unwrap();
        saved.offset.y = 120.;
        saved.store(&s.ctx, scroll);
        s.frame(vec![]);
        assert!(s.state().scroll_y > 0.);
        s.ctx.style_mut(|style| style.animation_time = duration);
        s.open = false;
        assert!((0..80).any(|_| s.frame(vec![]).finished));
        assert!(egui::scroll_area::State::load(&s.ctx, scroll).is_none());
        s.open = true;
        s.frame(vec![]);
        assert_eq!(s.state().scroll_y, 0.);
    }
}

#[test]
fn nested_pre_scroll_can_restore_a_locked_sheet_but_cannot_pull_it_down() {
    let mut s = Scene::new(1200.);
    s.allow = false;
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    let mut state = s.state();
    state.phase = Phase::Settling;
    state.y = 40.;
    let key = BottomSheet::new("probe").id.with("motion");
    s.ctx.data_mut(|d| d.insert_temp(key, state));
    let start = pos2(160., 350.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    let remaining = s.state().y;
    assert!(remaining > 0.);
    s.frame(vec![Event::PointerMoved(start - vec2(0., 80.))]);
    assert_eq!(s.state().y, 0.);
    assert!((s.state().scroll_y - (80. - remaining)).abs() < 1.);
    let end = start + vec2(0., 200.);
    s.frame(vec![Event::PointerMoved(end)]);
    s.frame(vec![button(end, false)]);
    assert!(s.open);
    assert_eq!(s.state().y, 0.);
}

#[test]
fn horizontal_drag_does_not_pull_the_sheet_on_the_first_diagonal_move() {
    let mut s = Scene::new(1200.);
    let start = pos2(260., 320.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    for delta in [vec2(-2., 1.), vec2(-90., 28.), vec2(-170., 42.)] {
        s.frame(vec![Event::PointerMoved(start + delta)]);
        assert_eq!(s.state().y, 0.);
    }
    s.frame(vec![button(start + vec2(-170., 42.), false)]);
    assert!(s.open);
}

#[test]
fn nested_pull_past_the_window_dismisses_without_waiting_for_release() {
    let mut s = Scene::new(1200.);
    let start = pos2(160., 300.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    let end = start + vec2(0., 820.);
    let dismissed = s.frame(vec![Event::PointerMoved(end)]);
    assert!(dismissed.dismiss_requested && dismissed.finished && !s.open);
    let release = s.frame(vec![button(end, false)]);
    assert!(!release.dismiss_requested && !release.finished);
}
