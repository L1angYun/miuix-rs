// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{Scaffold, nav::NavDisplayEffects};
use egui::{CentralPanel, Context, Frame, Margin, RawInput, Rect, ViewportId, pos2, vec2};

fn draw<R>(density: f32, mut content: impl FnMut(&mut Ui) -> R) -> R {
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(8., 10.), vec2(480., 800.))),
        ..Default::default()
    };
    raw.viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(density);
    let mut result = None;
    let _ = Context::default().run(raw, |ctx| {
        result = Some(
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, &mut content)
                .inner,
        );
    });
    result.unwrap()
}

#[test]
fn desktop_preserves_layout_and_navigation_rounding_is_opt_in() {
    draw(2., |ui| {
        assert!(WindowInsets::display_cutout_fix_enabled(ui));
        assert_eq!(WindowInsets::safe_insets(ui), SafeInsets::default());
        let defaults = NavDisplayEffects::DEFAULT;
        assert_eq!(defaults.with_system_corner_radius(ui), defaults);
        let host = WindowInsets {
            fallback_radius_px: 72,
            ..Default::default()
        };
        let primary = WindowInsets {
            bottom_left_radius_px: 48,
            ..host
        };
        host.scope(ui, |ui| {
            assert_eq!(
                defaults.with_system_corner_radius(ui).corner_clip_radius,
                36.
            );
            primary.scope(ui, |ui| {
                assert_eq!(
                    defaults.with_system_corner_radius(ui).corner_clip_radius,
                    24.
                );
                assert_eq!(defaults.corner_clip_radius, 0.);
            });
            assert_eq!(WindowInsets::nav_system_corner_radius(ui), 36.);
        });
        let page = ui.available_rect_before_wrap();
        assert_eq!(Scaffold::new().show(ui, |_| ()).content_rect, page);
    });
}

#[test]
fn animation_reuses_only_the_supplement_and_tracks_live_insets_and_density() {
    let mut window = WindowInsets {
        system_bars_px: [2, 12, 10, 22],
        ..Default::default()
    };
    window.progress_cutout(|| DisplayCutoutSource {
        dispatched_px: [0, 25, 0, 0],
        metrics_px: Some([15, 0, 5, 30]),
        matches_maximum_bounds: true,
    });
    for (density, live, expected) in [
        (2., [4, 15, 8, 6], [7.5, 7.5, 5., 15.]),
        (2., [0, 0, 0, 0], [7.5, 6., 5., 15.]),
        (1., [4, 0, 18, 40], [15., 12., 18., 40.]),
    ] {
        window.display_cutout_px = live;
        window.progress_cutout(|| panic!("redundant window metrics query"));
        draw(density, |ui| {
            let page = ui.available_rect_before_wrap();
            window.scope(ui, |ui| {
                let outer =
                    Scaffold::new().show(ui, |ui| Scaffold::new().show(ui, |_| ()).content_rect);
                let [left, top, right, bottom] = expected;
                assert_eq!(
                    outer.content_rect,
                    Rect::from_min_max(page.min + vec2(left, top), page.max - vec2(right, bottom))
                );
                assert_eq!(outer.inner, outer.content_rect);
            });
        });
    }
    window.apply_cutout(DisplayCutoutSource::default());
    window.progress_cutout(|| panic!("a resolved empty cutout is cacheable"));
    assert_eq!(
        draw(1., |ui| window
            .scope(ui, |ui| WindowInsets::safe_insets(ui).left)
            .inner),
        4.
    );
}

#[test]
fn nested_body_excludes_only_the_padding_already_consumed_by_its_parent() {
    let host = WindowInsets::new([0, 380, 0, 44], [27, 0, 16, 0]);
    draw(2., |ui| {
        let page = ui.available_rect_before_wrap();
        host.scope(ui, |ui| {
            let outer = Scaffold::new()
                .content_window_insets(Margin::same(4))
                .bottom_bar(56., |_| ())
                .show(ui, |ui| Scaffold::new().show(ui, |_| ()).content_rect);
            assert_eq!(outer.content_rect.top(), page.top() + 4.);
            assert_eq!(
                outer.inner,
                Rect::from_min_max(page.min + vec2(13.5, 190.), page.max - vec2(8., 56.))
            );
        });
    });
}

#[test]
fn split_window_uses_dispatched_edges_and_disable_preserves_native_insets() {
    let mut window = WindowInsets {
        system_bars_px: [0, 8, 0, 16],
        display_cutout_px: [3, 0, 5, 0],
        ..Default::default()
    };
    window.apply_cutout(DisplayCutoutSource {
        dispatched_px: [20, 0, 0, 30],
        metrics_px: Some([90; 4]),
        matches_maximum_bounds: false,
    });
    draw(1., |ui| {
        window.scope(ui, |ui| {
            assert_eq!(WindowInsets::display_cutout(ui).left, 20.);
            WindowInsets::with_display_cutout_fix(ui, false, |ui| {
                assert!(!WindowInsets::display_cutout_fix_enabled(ui));
                assert_eq!(
                    WindowInsets::safe_insets(ui),
                    SafeInsets {
                        left: 3.,
                        top: 8.,
                        right: 5.,
                        bottom: 16.
                    }
                );
                let page = ui.available_rect_before_wrap();
                let output = Scaffold::new()
                    .content_window_insets(Margin::ZERO)
                    .show(ui, |_| ());
                assert_eq!(output.content_rect, page);
            });
            assert_eq!(WindowInsets::safe_insets(ui).bottom, 30.);
        });
        assert_eq!(WindowInsets::safe_insets(ui), SafeInsets::default());
    });
}
