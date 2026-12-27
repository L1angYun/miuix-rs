// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Pos2, pos2};

fn host() -> Rect {
    Rect::from_min_size(pos2(100., 200.), vec2(400., 800.))
}

fn frame(progress: f32) -> NavExpandFrame {
    let card = Rect::from_min_max(pos2(120., 380.), pos2(440., 500.));
    NavExpandFrame::resolve(host(), card, card, progress, 16., 0.).unwrap()
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.0001, "{actual} vs {expected}");
}

#[test]
fn endpoint_holds_match_the_driver_and_do_not_shorten_the_linear_track() {
    for residual in [-0.2, 0., 0.0007, 0.0025, 0.005] {
        assert_eq!(frame(residual), frame(0.));
        assert_eq!(frame(1. - residual), frame(1.));
    }
    assert!(nav_expand_progress(0.009) > 0.);
    near(nav_expand_progress(0.045), 0.03224209);
    near(nav_expand_progress(0.955), 0.9677579);
    for p in [0.08, 0.25, 0.5, 0.75, 0.91] {
        assert_eq!(nav_expand_progress(p), p);
    }
    let start = frame(0.);
    assert_eq!(start.source_bounds, Some(start.bounds));
    assert_eq!(start.container_alpha, 0.);
    assert!(start.source_in_place());
    assert!(start.clips_entry(true, true, false));
    let end = frame(1.);
    assert_eq!(end.bounds, host());
    assert_eq!(end.page_transform(), TSTransform::IDENTITY);
    assert_eq!(end.corner_radius, 0.);
    assert!(!end.clips_entry(true, true, false));
    assert!(!end.clips_entry(false, false, false));
    assert!(!end.clips_entry(true, false, true));
    assert!(end.clips_entry(true, false, false));
}

#[test]
fn clipped_source_and_page_share_a_nonzero_window_origin() {
    let full = Rect::from_min_max(pos2(90., 220.), pos2(170., 380.));
    let visible = full.with_min_y(240.);
    let sample = |p| NavExpandFrame::resolve(host(), full, visible, p, 16., 0.).unwrap();
    let start = sample(0.);
    assert_eq!(start.origin, Rect::from_min_max(pos2(100., 240.), full.max));
    assert_eq!(start.source_bounds, Some(full));
    assert_eq!(start.source_transform(), Some(TSTransform::IDENTITY));
    for p in [0., 0.12, 0.25, 0.5, 1.] {
        let f = sample(p);
        let source = f.source_transform().unwrap();
        assert!(source.mul_pos(f.origin.min).distance(f.bounds.min) < 0.001);
        near(source.mul_rect(f.origin).width(), f.bounds.width());
        assert!(
            f.entry_transform()
                .mul_pos(host().min)
                .distance(f.bounds.min)
                < 0.001
        );
        let page = f.page_transform().mul_rect(host());
        assert!(page.center_top().distance(f.bounds.center_top()) < 0.001);
        assert!(page.expand(0.001).contains_rect(f.bounds));
        let recovered = f.page_transform().inverse().mul_pos(page.center());
        assert!(recovered.distance(host().center()) < 0.001);
    }
}

#[test]
fn width_leads_and_every_edge_expands_monotonically_for_wide_and_tall_sources() {
    let centered = host().shrink2(vec2(40., 80.));
    let mid = NavExpandFrame::resolve(host(), centered, centered, 0.5, 16., 0.).unwrap();
    assert_eq!(mid.bounds, host().shrink2(vec2(17.5, 40.)));
    near(mid.scale, 0.9125);
    for source in [
        Rect::from_min_size(pos2(112., 215.), vec2(340., 75.)),
        Rect::from_min_size(pos2(400., 240.), vec2(55., 740.)),
        Rect::from_min_size(pos2(90., 935.), vec2(300., 140.)),
    ] {
        let mut last = source.intersect(host());
        for step in 0..=100 {
            let p = step as f32 / 100.;
            let f = NavExpandFrame::resolve(host(), source, source, p, 8., 0.).unwrap();
            assert!(f.bounds.expand(0.001).contains_rect(last));
            assert!(host().contains_rect(f.bounds));
            assert!(f.local_clip_size().x <= host().width() + 0.001);
            assert!(f.local_clip_size().y <= host().height() + 0.001);
            last = f.bounds;
        }
    }
}

#[test]
fn missing_and_offscreen_sources_use_the_centered_fallback() {
    let options = NavExpandOptions::default();
    let fallback = options.resolve(host(), None, 0.).unwrap();
    near(fallback.scale, 0.85);
    assert_eq!(fallback.origin.center(), host().center());
    assert_eq!(fallback.source_transform(), None);
    for rect in [
        Rect::ZERO,
        Rect::NOTHING,
        Rect::from_min_size(Pos2::ZERO, vec2(20., 50.)),
        Rect::from_min_max(pos2(f32::NAN, 220.), pos2(350., 300.)),
    ] {
        let source = NavExpandSourceBounds::new(rect, rect);
        assert_eq!(options.resolve(host(), Some(source), 0.), Some(fallback));
    }
    let f = options.resolve(host(), None, 0.125).unwrap();
    assert_eq!(f.container_alpha, 0.5);
    assert_eq!(f.source_cover, 1.);
    assert_eq!(f.color_fraction, 1.);
}

#[test]
fn temporary_source_loss_preserves_geometry_and_changes_group_opacity_only() {
    let live = frame(0.125);
    let cached = live.with_source_visible(false);
    assert_eq!(live.container_alpha, 1.);
    assert_eq!(cached.container_alpha, 0.5);
    assert!(cached.source_in_place());
    assert!(!live.source_in_place());
    assert_eq!(cached.with_source_visible(true), live);
    let bounds = NavExpandSourceBounds::new(live.origin, live.origin).with_live_visibility(false);
    let resolved = NavExpandOptions::default().resolve(host(), Some(bounds), 0.125);
    assert_eq!(resolved, Some(cached));
    assert_eq!(cached.source_transform(), live.source_transform());
}

#[test]
fn independent_reveal_and_corner_tracks_reverse_without_a_jump() {
    near(frame(0.12).source_cover, 0.5);
    near(frame(0.46).page_alpha, 0.5);
    near(frame(0.52).color_fraction, 0.5);
    assert_eq!(frame(0.24).source_cover, 1.);
    assert_eq!(frame(0.24).color_fraction, 0.);
    assert_eq!(frame(0.5).source_fraction, 1.);
    assert_eq!(frame(0.8).color_fraction, 1.);
    assert_eq!(frame(0.95).page_alpha, 1.);
    let forward: Vec<_> = (0..=100).map(|step| frame(step as f32 / 100.)).collect();
    for step in (0..=100).rev() {
        assert_eq!(frame(step as f32 / 100.), forward[step]);
    }
    let options = NavExpandOptions {
        source_corners: Some([8., 12., 44., 16.]),
        target_radius: 32.,
        ..Default::default()
    };
    let source = NavExpandSourceBounds::new(host(), host());
    let corner = |p| {
        options
            .resolve(host(), Some(source), p)
            .unwrap()
            .corner_radius
    };
    assert_eq!(corner(0.), 16.);
    assert_eq!(corner(0.5), 44.);
    near(corner(0.75), 38.);
    assert_eq!(corner(1.), 32.);
}

#[test]
fn invalid_options_never_create_a_degenerate_transform() {
    let options = NavExpandOptions::default();
    assert!(options.resolve(Rect::ZERO, None, 0.).is_none());
    assert!(options.resolve(host(), None, f32::NAN).is_none());
    for invalid in [
        NavExpandOptions {
            initial_scale: 0.,
            ..options
        },
        NavExpandOptions {
            initial_scale: 1.01,
            ..options
        },
        NavExpandOptions {
            source_radius: f32::NAN,
            ..options
        },
        NavExpandOptions {
            corner_radius: -1.,
            ..options
        },
        NavExpandOptions {
            target_radius: f32::INFINITY,
            ..options
        },
        NavExpandOptions {
            source_corners: Some([0., -1., 2., 4.]),
            ..options
        },
    ] {
        assert!(invalid.resolve(host(), None, 0.5).is_none());
    }
}

#[test]
fn opaque_surface_uses_preset_then_host_then_source() {
    let transparent = Some(Color32::from_white_alpha(254));
    let color = nav_expansion_container_color;
    assert_eq!(
        color(Some(Color32::RED), Some(Color32::BLUE)),
        Some(Color32::RED)
    );
    assert_eq!(color(transparent, Some(Color32::BLUE)), Some(Color32::BLUE));
    assert_eq!(
        color(color(None, transparent), Some(Color32::RED)),
        Some(Color32::RED)
    );
    assert_eq!(color(transparent, None), None);
}
