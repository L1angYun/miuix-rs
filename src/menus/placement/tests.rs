// SPDX-License-Identifier: GPL-3.0-only
// Includes cases from WindowComponentHostTest.kt (Apache-2.0).

use super::*;
use egui::{Context, Id, RawInput, Sense, Ui, UiBuilder};

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
    Rect::from_min_max(pos2(left, top), pos2(right, bottom))
}

#[test]
fn response_uses_the_clipped_global_anchor_and_intersects_nested_hosts() {
    let ctx = Context::default();
    let _ = ctx.run(RawInput::default(), |ctx| {
        let mut ui = Ui::new(ctx.clone(), Id::new("panel"), UiBuilder::new());
        ui.set_clip_rect(rect(0., 50., 260., 300.));
        ctx.set_transform_layer(ui.layer_id(), TSTransform::new(vec2(20., 30.), 2.));
        let hit = ui.interact(rect(40., 25., 220., 85.), Id::new("row"), Sense::click());
        let placement = MenuPlacement::from_response(&hit)
            .bounds(rect(18., 90., 480., 660.))
            .bounds(rect(70., 20., 560., 520.));
        assert_eq!(placement.anchor(), rect(100., 130., 460., 200.));
        assert_eq!(placement.visible(), rect(70., 90., 480., 520.));
        let menu = placement.primary(vec2(200., 240.));
        assert_eq!(menu.rect.min, pos2(260., 208.));
        assert_eq!(menu.pivot, menu.rect.right_top());
    });
}

#[test]
fn compact_viewports_take_priority_over_width_and_height_preferences() {
    let viewport = rect(30., 50., 180., 110.);
    let window = MenuPlacement::new(viewport, viewport).constrain_height_to_viewport(true);
    assert_eq!(window.constraints().max, vec2(150., 44.));
    let large = window.max_height(200.).min_width(360.);
    assert_eq!(large.constraints().min, vec2(150., 44.));
    assert_eq!(large.constraints().max, vec2(150., 44.));
    assert_eq!(
        large.primary(Vec2::splat(900.)).rect,
        rect(30., 58., 180., 102.)
    );
    let overlay = large.constrain_height_to_viewport(false);
    assert_eq!(overlay.primary(Vec2::splat(900.)).rect, viewport);
    assert_eq!(overlay.max_height(10.).constraints().max.y, 50.);
    assert_eq!(overlay.cascading(true).constraints().min.y, 0.);
    let tiny = window.bounds(rect(30., 50., 160., 62.));
    assert_eq!(tiny.constraints().max.y, 0.);
    let outside = window.bounds(rect(200., 220., 360., 460.));
    let empty = outside.primary(Vec2::INFINITY);
    assert_eq!(empty.rect.size(), Vec2::ZERO);
    assert!(empty.pivot_fraction.is_finite());
}

#[test]
fn dropdown_flips_or_centers_after_measuring_and_mirrors_in_rtl() {
    let window = rect(10., 20., 490., 700.);
    let at = |y| MenuPlacement::new(rect(280., y, 360., y + 40.), window);
    let size = vec2(200., 240.);
    let below = at(80.).primary(size);
    assert_eq!(below.rect.min, pos2(160., 128.));
    assert!(below.show_below && below.right_aligned && !below.show_above);
    assert_eq!(below.pivot_fraction, vec2(1., 0.));
    let above = at(480.).primary(size);
    assert_eq!(above.rect.min, pos2(160., 232.));
    assert!(above.show_above && !above.show_below);
    assert_eq!(above.pivot_fraction, vec2(1., 1.));
    let centered = at(300.).primary(vec2(200., 490.));
    assert_eq!(centered.rect.center().y, 320.);
    assert_eq!(centered.pivot_fraction.y, 0.5);
    assert!(!centered.show_above && !centered.show_below);
    assert_eq!(at(80.).rtl(true).primary(size).rect.min, pos2(280., 128.));
    let context = at(300.).align(ListPopupAlign::BottomStart);
    assert_eq!(context.primary(size).rect.min, pos2(280., 60.));
    assert_eq!(context.rtl(true).primary(size).rect.min, pos2(160., 60.));
    assert_eq!(at(80.).constraints().max.x, 288.);
    assert_eq!(at(80.).min_width(330.).constraints().max.x, 330.);
}

#[test]
fn actual_overlap_controls_the_continuous_pivot_and_reveal() {
    let popup = rect(160., 40., 360., 440.);
    for (top, pivot) in [(120., 0.25), (340., 0.8)] {
        let layout = MenuLayout::resolve(rect(280., top, 360., top + 40.), popup);
        assert_eq!(layout.pivot_fraction, vec2(1., pivot));
        assert_eq!(layout.pivot, pos2(360., top + 20.));
        let (_, collapsed) = layout.reveal(0.);
        assert_eq!(collapsed.height(), 0.);
        assert_eq!(layout.reveal(1.).1, popup);
        let (scale, expanded) = layout.reveal(1.03);
        assert!(scale.scaling > 1.);
        assert_eq!(expanded, scale * popup);
    }
    let centered = MenuLayout::resolve(rect(160., 120., 200., 160.), rect(100., 40., 300., 440.));
    assert_eq!(centered.pivot_fraction, vec2(0.4, 0.25));
    assert_eq!(centered.pivot, pos2(180., 140.));
}

#[test]
fn secondary_keeps_margins_and_uses_direction_specific_overflow_rules() {
    let window = rect(10., 20., 310., 220.);
    let popup = MenuPlacement::new(Rect::ZERO, window).margin(vec2(12., 8.));
    let primary = rect(60., 30., 160., 200.);
    let lower = popup.secondary(primary, rect(250., 190., 305., 218.), vec2(100., 100.));
    assert_eq!(lower.secondary, rect(198., 112., 298., 212.));
    let upper = popup.secondary(primary, rect(12., 22., 60., 50.), vec2(100., 80.));
    assert_eq!(upper.secondary, rect(22., 28., 122., 108.));
    let middle = rect(140., 90., 190., 130.);
    let wide = vec2(240., 140.);
    let rtl = popup.rtl(true);
    assert_eq!(
        popup.secondary(primary, middle, wide).secondary.min,
        pos2(22., 72.)
    );
    assert_eq!(
        rtl.secondary(primary, middle, wide).secondary.min,
        pos2(58., 72.)
    );
    let row = rect(60., 60., 160., 110.);
    assert_eq!(
        rtl.secondary(primary, row, vec2(160., 80.))
            .secondary
            .left(),
        60.
    );
    assert_eq!(popup.arrow_rotation_degrees(1.), -90.);
    assert_eq!(rtl.arrow_rotation_degrees(1.), 90.);
}

#[test]
fn secondary_slides_at_final_width_while_row_corners_and_header_morph() {
    let primary = rect(90., 70., 290., 350.);
    let anchor = rect(90., 280., 290., 340.);
    let placement = MenuPlacement::new(Rect::ZERO, rect(10., 20., 450., 400.));
    let layout = placement.secondary(primary, anchor, vec2(250., 220.));
    assert_eq!(layout.secondary, rect(90., 120., 340., 340.));
    assert_eq!(layout.union, rect(90., 70., 340., 350.));
    let first = layout.morph(0., true, false);
    assert_eq!(first.rect, anchor);
    assert_eq!((first.top_radius, first.bottom_radius), (16., 0.));
    assert_eq!(first.header_height(20.), 60.);
    let middle = layout.morph(0.5, false, true);
    assert_eq!(middle.rect, rect(90., 200., 315., 340.));
    assert_eq!(middle.content.size(), layout.secondary.size());
    assert_eq!(middle.content.min, middle.rect.min);
    assert_eq!((middle.top_radius, middle.bottom_radius), (8., 16.));
    assert_eq!(middle.header_height(20.), 56.);
    assert_eq!(middle.header_padding_top, 16.);
    let expanded = layout.morph(1., false, false);
    assert_eq!(expanded.rect, layout.secondary);
    assert_eq!((expanded.top_radius, expanded.bottom_radius), (16., 16.));
    assert_eq!(expanded.header_height(20.), 52.);
    assert_eq!(expanded.primary_scale, 0.95);
    let narrow = placement.secondary(primary, anchor, vec2(120., 180.));
    assert_eq!(narrow.secondary.width(), primary.width());
}

#[test]
fn custom_positions_keep_asymmetric_margins_constraints_and_the_real_pivot() {
    let margins = MarginF32 {
        left: 13.,
        top: 4.,
        right: 27.,
        bottom: 16.,
    };
    let bounds = rect(20., 30., 320., 230.);
    let anchor = rect(142., 50., 182., 80.);
    let popup = MenuPlacement::new(anchor, bounds)
        .margin_sides(margins)
        .rtl(true);
    let size = vec2(200., 80.);
    let centered = popup.primary_with(size, &|p| {
        assert_eq!(
            (p.anchor, p.bounds, p.margins, p.size),
            (anchor, bounds, margins, size)
        );
        assert!(p.rtl);
        assert_eq!(p.align, ListPopupAlign::End);
        assert_eq!(p.default_position(), pos2(93., 96.));
        pos2(p.anchor.center().x - p.size.x / 2., p.default_position().y)
    });
    assert_eq!(centered.rect, rect(62., 96., 262., 176.));
    assert_eq!(centered.pivot, pos2(162., 96.));
    assert_eq!(centered.reveal(0.5).0 * centered.pivot, centered.pivot);
    assert_eq!(
        popup.primary_with(size, &|_| pos2(f32::NAN, 20.)),
        popup.primary(size)
    );
    assert_eq!(
        popup.primary_with(size, &|_| pos2(900., -5.)).rect.min,
        pos2(93., 34.)
    );
    assert_eq!(
        popup
            .primary_with(Vec2::INFINITY, &|p| {
                assert_eq!(p.size, vec2(260., 180.));
                p.bounds.max
            })
            .rect,
        rect(33., 34., 293., 214.)
    );
    let overlay = popup.max_height(200.);
    assert_eq!(
        overlay.primary_with(Vec2::INFINITY, &|p| p.bounds.max).rect,
        rect(33., 30., 293., 230.)
    );
    let empty = popup.bounds(Rect::ZERO);
    assert_eq!(
        empty
            .primary_with(size, &|_| panic!("empty host"))
            .rect
            .size(),
        Vec2::ZERO
    );
}
