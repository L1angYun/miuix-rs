// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::os::OperatingSystem;

fn scene(os: OperatingSystem, size: Vec2, density: f32) -> Scene {
    let mut s = Scene::new();
    s.ctx.set_os(os);
    s.ctx.set_pixels_per_point(density);
    s.viewport = Rect::from_min_size(Pos2::ZERO, size);
    s.frame(0., vec![]);
    assert_eq!(s.ctx.pixels_per_point(), density);
    s
}

#[test]
fn windows_chooses_the_axis_in_measured_pixels_before_consuming_the_event() {
    for (size, delta) in [
        // 30 by 40 points after projection, despite the larger x line count.
        (vec2(400., 800.), vec2(-1.5, -1.)),
        // A tie stays with the vertical child.
        (vec2(800., 400.), vec2(-0.5, -1.)),
    ] {
        let mut s = scene(OperatingSystem::Windows, size, 1.5);
        s.frame(0.01, wheel(delta, MouseWheelUnit::Line, Modifiers::NONE));
        assert!(!s.pager.is_dragging());
        assert_eq!(s.pager.position(), 1.);
        assert!(
            s.ctx
                .input(|i| i.raw_scroll_delta.y < 0. && i.smooth_scroll_delta.y < 0.)
        );
    }

    // Now only 0.75 horizontal lines, but 30 by 20 points after projection.
    let mut s = scene(OperatingSystem::Windows, vec2(800., 400.), 1.5);
    s.frame(
        0.01,
        wheel(vec2(-0.75, -1.), MouseWheelUnit::Line, Modifiers::NONE),
    );
    let travel = s.pager.wheel.as_ref().unwrap();
    assert_eq!(travel.to, 1. + 30. / 800.);
    assert_eq!(travel.single_velocity, 300.);
    assert_eq!(s.ctx.input(|i| i.raw_scroll_delta), Vec2::ZERO);
    for tick in 2..=15 {
        s.frame(f64::from(tick) * 0.01, vec![]);
        assert_eq!(s.ctx.input(|i| i.smooth_scroll_delta), Vec2::ZERO);
    }
}

#[test]
fn one_shifted_line_uses_the_pager_width_and_can_settle_without_flipping() {
    for (rtl, reverse) in [(false, false), (true, false), (true, true)] {
        let mut s = scene(OperatingSystem::Windows, vec2(400., 800.), 1.5);
        s.pager.set_layout_direction(rtl, reverse);
        let sign = if rtl ^ reverse { 1. } else { -1. };
        s.frame(
            0.01,
            wheel(vec2(0., 1.), MouseWheelUnit::Line, Modifiers::SHIFT),
        );
        let travel = s.pager.wheel.as_ref().unwrap();
        assert_eq!(travel.to, 1. + sign * 0.05);
        assert_eq!(travel.single_velocity, sign * 200.);
        assert_eq!(s.frame(0.11, vec![]), 1);
        assert!(!s.pager.is_dragging());
    }
}

#[test]
fn three_lines_use_platform_units_and_density_before_velocity_fallback() {
    for (os, density, travel, target) in [
        (OperatingSystem::Windows, 1.5, 60., 2),
        (OperatingSystem::Nix, 1., 60., 2),
        (OperatingSystem::Nix, 4., 30., 1),
        (OperatingSystem::Mac, 1.5, 30., 1),
    ] {
        let mut s = scene(os, vec2(400., 800.), density);
        s.frame(
            0.01,
            wheel(vec2(-3., 0.), MouseWheelUnit::Line, Modifiers::NONE),
        );
        let motion = s.pager.wheel.as_ref().unwrap();
        assert_eq!(motion.to, 1. + travel / 400.);
        assert_eq!(motion.single_velocity, travel * 10.);
        assert_eq!(s.frame(0.15, vec![]), target);
    }
}

#[test]
fn a_page_uses_the_fractional_pager_bounds_not_the_window_height() {
    let mut s = scene(OperatingSystem::Windows, vec2(399.9, 360.), 1.5);
    let mut sibling = PagerState::new(1);
    let _ = s.ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 900.))),
            time: Some(0.01),
            events: wheel(vec2(0., -1.), MouseWheelUnit::Page, Modifiers::SHIFT),
            ..Default::default()
        },
        |ctx| {
            for pager in [&mut s.pager, &mut sibling] {
                pager.update(ctx, 1, 5, s.viewport, Some(PagerGesture::CrossAxis), false);
            }
        },
    );
    let motion = s.pager.wheel.as_ref().unwrap();
    assert_eq!(motion.to, 2.);
    assert_eq!(motion.single_velocity, 1000.);
    assert!(!sibling.is_dragging());
    assert_eq!(s.frame(0.2, vec![]), 2);
}

#[test]
fn mixed_units_are_projected_independently_and_leave_an_unrelated_vertical_event() {
    let mut s = scene(OperatingSystem::Windows, vec2(400., 800.), 1.);
    let mut events = wheel(vec2(-3., 0.), MouseWheelUnit::Line, Modifiers::NONE);
    events.extend(wheel(
        vec2(-12., 0.),
        MouseWheelUnit::Point,
        Modifiers::NONE,
    ));
    events.extend(wheel(vec2(0., -2.), MouseWheelUnit::Point, Modifiers::NONE));
    s.frame(0.01, events);
    let motion = s.pager.wheel.as_ref().unwrap();
    assert_eq!(motion.to, 1. + 72. / 400.);
    assert_eq!(motion.single_velocity, 720.);
    assert_eq!(s.ctx.input(|i| i.raw_scroll_delta), vec2(0., -2.));
    assert_eq!(s.ctx.input(|i| i.smooth_scroll_delta), vec2(0., -2.));
}

#[test]
fn a_custom_horizontal_modifier_projects_before_scaling_and_respects_zoom() {
    let mut s = scene(OperatingSystem::Windows, vec2(400., 800.), 1.);
    s.ctx.options_mut(|o| {
        o.input_options.horizontal_scroll_modifier = Modifiers::ALT;
        o.input_options.vertical_scroll_modifier = Modifiers::SHIFT;
        o.input_options.zoom_modifier = Modifiers::ALT;
    });
    let event = || wheel(vec2(0., -3.), MouseWheelUnit::Line, Modifiers::ALT);
    s.frame(0.01, event());
    assert!(!s.pager.is_dragging());
    assert!(s.ctx.input(|i| i.raw_scroll_delta.x < 0.));
    s.ctx
        .options_mut(|o| o.input_options.zoom_modifier = Modifiers::COMMAND);
    s.frame(0.02, event());
    assert_eq!(s.pager.wheel.as_ref().unwrap().to, 1.15);
}
