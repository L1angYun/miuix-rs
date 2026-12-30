// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn settled(height: f32) -> State {
    let mut state = State::new(height);
    state.advance(1., 860., SheetMotion::Default, false);
    state
}

fn near(got: f32, expected: f32) {
    assert!((got - expected).abs() < 0.0001, "{got} != {expected}");
}

#[test]
fn the_actual_modal_paints_the_two_distinct_scrim_curves() {
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 860.));
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| {
            style.spacing.item_spacing.y = 0.;
            style.animation_time = 0.;
        });
        let mut open = true;
        for frame in 0..=4 {
            if frame == 4 {
                ctx.style_mut(|style| style.animation_time = 0.2);
                open = false;
            }
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(f64::from(frame) * 0.05),
                predicted_dt: 0.05,
                ..Default::default()
            };
            let out = ctx.run(raw, |ctx| {
                let body = |ui: &mut Ui| ui.add_space(406.);
                let response = if glass {
                    crate::GlassBottomSheet::new("scrim")
                        .dim_color(Color32::BLACK)
                        .show(ctx, &mut open, body)
                } else {
                    BottomSheet::new("scrim")
                        .dim_color(Color32::BLACK)
                        .show(ctx, &mut open, body)
                };
                if frame >= 3 {
                    near(response.rect.unwrap().height(), 430.);
                }
            });
            if frame == 4 {
                let alpha = out.shapes.iter().find_map(|entry| match &entry.shape {
                    Shape::Rect(r) if r.rect == screen => Some(r.fill.a()),
                    _ => None,
                });
                // At 50 ms the standard exit has 46 ms remaining. The
                // glass slide still has its own accelerated 250 ms fade.
                assert_eq!(alpha, Some(if glass { 253 } else { 28 }));
            }
        }
    }
}

#[test]
fn standard_scrim_uses_the_first_crossing_for_short_and_full_sheets() {
    // The 0.9 / 0.38 s slide with zero initial velocity passes 429 dp
    // during millisecond 96 and 859 dp during millisecond 359.
    for (height, ms) in [(430., 96.), (860., 359.)] {
        let mut s = settled(height);
        s.close(true);
        s.advance(0.050, 860., SheetMotion::Default, true);
        near(s.dim, (1.0_f32 - 50. / ms).powi(3));
        s.advance((ms - 51.) / 1000., 860., SheetMotion::Default, true);
        assert!(s.y < height - 1.);
        s.advance(0.001, 860., SheetMotion::Default, true);
        assert!(s.y >= height - 1.);
        near(s.dim, 0.);
    }
}

#[test]
fn glass_accelerates_to_the_cap_or_a_shorter_drag_interrupted_exit() {
    let mut s = settled(430.);
    s.close(true);
    s.advance(0.125, 860., SheetMotion::Glass, true);
    near(s.dim, 0.875);
    s.advance(0.125, 860., SheetMotion::Glass, true);
    near(s.dim, 0.);
    assert!(s.y < s.exit_limit(860.));

    let mut s = settled(430.);
    s.begin(Phase::Settling);
    s.y = 90.;
    s.velocity = -200.;
    let initial = s.opacity(true);
    s.close(true);
    // The frozen 90 dp drag leaves 339 dp of a 430 dp slide, 161 ms.
    s.advance(0.0805, 860., SheetMotion::Glass, true);
    near(s.opacity(true), initial * 0.875);
    let mut reopening = s;
    let slide = s.y - 90.;
    reopening.begin(Phase::Opening);
    near(reopening.opacity(true), 0.875);
    near(reopening.y, slide);
    // Only the slide scales if the reopened sheet is a different height.
    reopening.resize_entry(215.);
    near(reopening.y, slide * 0.5);
    near(reopening.opacity(true), 0.875);
    s.advance(0.0805, 860., SheetMotion::Glass, true);
    assert!(s.y >= s.exit_limit(860.));
    near(s.dim, 0.);
}

#[test]
fn reversing_entry_includes_its_velocity_and_reopening_preserves_alpha() {
    let mut s = State::new(860.);
    s.natural_height = Some(430.);
    s.advance(0.1, 860., SheetMotion::Default, true);
    let (y, v, dim) = (s.y, s.velocity, s.dim);
    assert!(y < 429. && v < 0.);
    s.close(true);
    assert_eq!((s.y, s.velocity, s.dim), (y, v, dim));
    // Reversing this entry takes 64 ms. Dropping its velocity would
    // dismiss the panel before the midpoint of this exit.
    s.advance(0.032, 860., SheetMotion::Default, true);
    assert!(s.y < 429.);
    near(s.dim, dim * 0.125);
    let (y, dim) = (s.y, s.dim);
    s.begin(Phase::Opening);
    s.advance(0., 860., SheetMotion::Default, true);
    near(s.y, y);
    near(s.dim, dim);
    s.advance(1., 860., SheetMotion::Default, true);
    near(s.dim, 1.);
    s.close(true);
    s.advance(0.048, 860., SheetMotion::Default, true);
    near(s.dim, 0.125);
}

#[test]
fn resizing_retimes_only_the_remaining_fade_without_restarting_the_glass_cap() {
    let mut s = settled(430.);
    s.close(true);
    s.advance(0.05, 860., SheetMotion::Default, true);
    let (y, dim) = (s.y, s.dim);
    s.advance(0., 600., SheetMotion::Default, true);
    near(s.y, y);
    near(s.dim, dim);
    // With the current position and velocity, 62 ms now remain.
    s.advance(0.031, 600., SheetMotion::Default, true);
    near(s.dim, dim * 0.125);
    s.advance(0.031, 600., SheetMotion::Default, true);
    assert!(s.y >= s.exit_limit(600.));
    near(s.dim, 0.);

    let mut glass = settled(430.);
    glass.close(true);
    glass.advance(0.05, 860., SheetMotion::Glass, true);
    glass.natural_height = Some(900.);
    glass.advance(0.075, 900., SheetMotion::Glass, true);
    near(glass.dim, 0.875);
    glass.advance(0.125, 900., SheetMotion::Glass, true);
    near(glass.dim, 0.);
    assert!(glass.y < glass.exit_limit(900.));
}

#[test]
fn fling_uses_drag_opacity_and_reduced_motion_finishes_immediately() {
    for motion in [SheetMotion::Default, SheetMotion::Glass] {
        let mut s = settled(430.);
        s.begin(Phase::Fling);
        s.advance(0.05, 860., motion, true);
        assert_eq!(s.exit_limit(860.), 430.);
        near(s.opacity(true), 1. - s.y / 430.);
        let mut s = settled(430.);
        s.close(true);
        s.advance(0., 860., motion, false);
        near(s.dim, 0.);
        assert!(s.y >= s.exit_limit(860.));
    }
}

#[test]
fn slides_and_scrims_share_the_first_animation_frame_and_absolute_clock() {
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 860.));
    for motion in [SheetMotion::Default, SheetMotion::Glass] {
        let ctx = Context::default();
        ctx.style_mut(|style| {
            style.spacing.item_spacing.y = 0.;
            style.animation_time = 0.2;
        });
        let key = BottomSheet::new("clock").id.with("motion");
        let mut open = true;
        let mut draw = |time, events| {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                BottomSheet::new("clock")
                    .motion(motion)
                    .show(ctx, &mut open, |ui| ui.add_space(406.));
            });
            ctx.data(|d| d.get_temp::<State>(key)).unwrap()
        };
        // Uneven intervals include discarded fractional milliseconds.
        // The initial measurement pass must not advance the spring twice.
        let distance = if motion == SheetMotion::Glass {
            430.
        } else {
            860.
        };
        for (time, play) in [
            (1., 0.),
            (1.012, 0.),
            (1.0288, 0.016),
            (1.0456, 0.033),
            (1.1457, 0.133),
        ] {
            let s = draw(time, vec![]);
            near(s.elapsed, play);
            near(s.dim, 1. - (1. - play / 0.3).powi(3));
            let (y, _) = Spring::slide().step(distance, 0., 0., play);
            assert!((s.y - y).abs() < 0.001);
        }
        let outside = egui::pos2(20., 20.);
        let press = |pressed| egui::Event::PointerButton {
            pos: outside,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        let s = draw(2., vec![egui::Event::PointerMoved(outside)]);
        assert_eq!((s.y, s.dim), (0., 1.));
        draw(2.02, vec![press(true)]);
        let s = draw(2.04, vec![press(false)]);
        assert_eq!(s.phase, Phase::Closing);
        for (time, play) in [(2.052, 0.), (2.1357, 0.083)] {
            let s = draw(time, vec![]);
            near(s.elapsed, play);
            let (y, _) = Spring::slide().step(0., 0., distance, play);
            assert!((s.y - y).abs() < 0.001);
            let alpha = if motion == SheetMotion::Glass {
                1. - (play / 0.25).powi(3)
            } else {
                (1. - play / 0.096).powi(3)
            };
            near(s.dim, alpha);
        }
    }
}
