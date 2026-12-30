// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Context, Id, RawInput, UiBuilder, ViewportId};

fn frame(ctx: &Context, time: f64, mut draw: impl FnMut(&Ui)) -> Duration {
    let input = RawInput {
        time: Some(time),
        ..Default::default()
    };
    let out = ctx.run(input, |ctx| {
        let ui = Ui::new(ctx.clone(), Id::new("scroll-state"), UiBuilder::new());
        draw(&ui);
    });
    out.viewport_output[&ViewportId::ROOT].repaint_delay
}

#[test]
fn wheel_sleeps_then_follows_the_critical_spring_without_extra_layout_steps() {
    for (offset, target) in [(10., 0.), (20., 40.), (30., 40.)] {
        let ctx = Context::default();
        let mut state = TopAppBarState::new(40.);
        for _ in 0..4 {
            frame(&ctx, 0., |_| {});
        }
        let first = frame(&ctx, 0., |ui| {
            state.record(ui, offset, TopAppBarScroll::Wheel)
        });
        assert_eq!(first, Duration::from_millis(180));
        assert_eq!(
            frame(&ctx, 0.17, |ui| {
                assert_eq!(state.advance(ui), offset);
            }),
            Duration::from_millis(10)
        );
        for time in [0.18, 0.20, 0.22, 0.26] {
            frame(&ctx, time, |ui| {
                let t = (time - 0.18) as f32 * 50.;
                let expected = target + (offset - target) * (1. + t) * (-t).exp();
                assert!((state.advance(ui) - expected).abs() < 1e-5);
                let position = state.scroll_offset();
                assert!(state.is_snapping());
                assert_eq!(state.advance(ui), position);
                assert_eq!(state.content_offset(), 0.);
            });
        }
        frame(&ctx, 1., |ui| {
            assert_eq!(state.advance(ui), target);
            assert!(!state.is_snapping());
        });
        for _ in 0..3 {
            frame(&ctx, 2., |ui| {
                state.advance(ui);
            });
        }
        assert_eq!(
            frame(&ctx, 3., |ui| {
                state.advance(ui);
            }),
            Duration::MAX
        );
    }
}

#[test]
fn a_downward_fling_displays_its_final_padding_before_the_bar_reopens() {
    let ctx = Context::default();
    let mut state = TopAppBarState::new(74.);
    frame(&ctx, 35. / 60., |ui| {
        state.record(ui, 18.02, TopAppBarScroll::Active);
        let mut host = Ui::new(ui.ctx().clone(), Id::new("list"), UiBuilder::new());
        let mut area = crate::OverscrollArea::vertical().show(&mut host, |_| {});
        area.scroll.state.offset.y = 17.98;
        state.record_overscroll(ui, &area);
    });
    for i in [36, 37] {
        frame(&ctx, i as f64 / 60., |ui| {
            assert_eq!(state.advance(ui), 17.98);
            assert_eq!(state.advance(ui), 17.98);
        });
    }
    frame(&ctx, 38. / 60., |ui| {
        let px = state.advance(ui);
        assert_eq!(px.round(), 15.);
        state.record(ui, 24., TopAppBarScroll::Active);
        assert_eq!(state.advance(ui), 24.);
    });
}

#[test]
fn an_inertial_drag_interrupts_a_snap_and_settles_only_after_release() {
    use TopAppBarScroll::*;
    let ctx = Context::default();
    let mut state = TopAppBarState::new(40.);
    frame(&ctx, 0., |ui| state.record(ui, 30., Wheel));
    frame(&ctx, 0.18, |ui| {
        state.advance(ui);
    });
    frame(&ctx, 0.22, |ui| {
        let moving = state.advance(ui);
        assert!(moving > 30. && moving < 40.);
        state.record(ui, moving - 25., Active);
        assert!(!state.is_snapping());
        assert_eq!(state.advance(ui), moving - 25.);
    });
    frame(&ctx, 0.50, |ui| {
        state.record(ui, 8., Active);
        assert_eq!(state.advance(ui), 8.);
        assert!(state.is_scrolling());
        assert_eq!(state.settle_deadline(), None);
    });
    frame(&ctx, 1., |ui| {
        assert_eq!(state.advance(ui), 8.);
        state.record(ui, 8., Idle);
        assert_eq!(state.advance(ui), 8.);
        assert!(state.is_snapping());
    });
    frame(&ctx, 1.04, |ui| {
        assert!(state.advance(ui) < 8.);
        state.record(ui, 26., Wheel);
        assert!(!state.is_snapping());
    });
    frame(&ctx, 1.2, |ui| {
        assert_eq!(state.advance(ui), 26.);
        state.jump_to(0.);
    });
    frame(&ctx, 2., |ui| assert_eq!(state.advance(ui), 0.));
}

#[test]
fn nested_scroll_consumes_title_then_body_and_reopens_only_on_a_remainder() {
    use TopAppBarScroll::Active;
    let ctx = Context::default();
    let mut state = TopAppBarState::new(40.);
    frame(&ctx, 0., |ui| {
        assert_eq!(state.on_pre_scroll(ui, -50., Active), -50.);
        assert_eq!(state.height_offset(), -40.);
        assert_eq!(state.content_offset(), 0.);
        assert_eq!(state.on_pre_scroll(ui, -12., Active), 0.);
        assert_eq!(state.on_post_scroll(ui, -12., 0., Active), 0.);
        assert_eq!(state.overlapped_fraction(), 0.3);
        assert_eq!(state.scroll_offset(), 52.);
        assert_eq!(state.on_pre_scroll(ui, 22., Active), 0.);
        assert_eq!(state.on_post_scroll(ui, 12., 10., Active), 10.);
        assert_eq!(state.collapsed_fraction(), 0.75);
        assert_eq!(state.content_offset(), 0.);
        state.set_overscroll_offset(-4.);
        assert_eq!(state.visual_content_offset(), -4.);
        assert_eq!(state.scroll_offset(), 30.);
        state.finish_scroll(ui, 2.);
        assert_eq!(state.advance(ui), 30.);
    });
    frame(&ctx, 1., |ui| assert_eq!(state.advance(ui), 40.));
}

#[test]
fn a_pinned_bar_restores_only_list_travel_and_preserves_exact_host_offsets() {
    for (initial, pinned, restored) in [(10., 0., 0.), (40., 0., 0.), (54., 14., 62.)] {
        let mut state = TopAppBarState::from_scroll_offset(40., initial);
        state.set_travel(0.);
        assert_eq!(state.scroll_offset(), pinned);
        assert_eq!(state.collapsed_fraction(), 0.);
        assert_eq!(state.overlapped_fraction(), 0.);
        state.set_travel(48.);
        assert_eq!(state.scroll_offset(), restored);
    }
    let mut state = TopAppBarState::from_scroll_offset(74. / 1.75, 27.3);
    state.set_travel(94.);
    assert_eq!(state.height_offset(), -27.3);
    state.set_travel(74. / 1.75);
    for n in 1..500 {
        let offset = n as f32 / 1.75;
        state.jump_to(offset);
        assert_eq!(state.scroll_offset(), offset);
    }
}

#[test]
fn wheel_end_margins_and_reduced_motion_respect_an_explicit_drag_release() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut state = TopAppBarState::new(100.);
    frame(&ctx, 0., |ui| {
        for end in [0.5, 99.5] {
            state.record(ui, end, TopAppBarScroll::Wheel);
            assert_eq!(state.settle_deadline(), None);
            assert_eq!(state.advance(ui), end);
        }
        state.finish_scroll(ui, 0.);
        assert_eq!(state.advance(ui), 100.);
        assert!(!state.is_snapping());
    });
}
