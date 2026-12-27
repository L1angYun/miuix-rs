// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::pos2;

#[test]
fn toolbar_offsets_apply_after_alignment_even_in_rtl() {
    use ToolbarPosition::*;
    let bounds = Rect::from_min_max(pos2(20., 50.), pos2(380., 750.));
    let size = vec2(160., 60.);
    for (position, x, y) in [
        (TopStart, 20., 46.),
        (CenterStart, 20., 366.),
        (BottomStart, 20., 686.),
        (TopEnd, 220., 46.),
        (CenterEnd, 220., 366.),
        (BottomEnd, 220., 686.),
        (TopCenter, 120., 46.),
        (BottomCenter, 120., 686.),
    ] {
        assert_eq!(position.place(bounds, size, false).min, pos2(x, y));
        assert_eq!(position.place(bounds, size, true).min, pos2(240. - x, y));
    }
}

#[test]
fn fab_respects_bottom_bar_except_for_overlay_and_mirrors_only_endpoints() {
    let bounds = Rect::from_min_max(pos2(10., 30.), pos2(410., 795.));
    for side in [60., 56.] {
        for rtl in [false, true] {
            for (position, start, bottom) in [
                (FabPosition::Start, 22., 688.),
                (FabPosition::Center, 210. - side / 2., 688.),
                (FabPosition::End, 398. - side, 688.),
                (FabPosition::EndOverlay, 398. - side, 783.),
            ] {
                let rect = position.place(bounds, 700., side, rtl);
                assert_eq!(rect.size(), Vec2::splat(side));
                assert_eq!(rect.left(), if rtl { 420. - start - side } else { start });
                assert_eq!(rect.bottom(), bottom);
            }
        }
    }
}

#[test]
fn tiny_viewports_collapse_the_fab_without_flipping_its_rect() {
    for available in [0., 2., 12., 24., 28.] {
        let bounds = Rect::from_min_size(pos2(4., 6.), Vec2::splat(available));
        let rect = FabPosition::End.place(bounds, bounds.bottom(), 60., false);
        assert_eq!(rect.size(), Vec2::splat((available - 24.).max(0.)));
        assert!(bounds.contains_rect(rect));
    }
}
