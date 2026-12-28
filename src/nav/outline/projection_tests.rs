// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Context, pos2};
use std::cell::Cell;

thread_local! {
    static FULL: Cell<usize> = const { Cell::new(0) };
    static CLIPPED: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn record_full() {
    FULL.set(FULL.get() + 1);
}

pub(super) fn record_clip() {
    CLIPPED.set(CLIPPED.get() + 1);
}

fn frame(source: Rect, inset: f32, progress: f32, host_size: Vec2) -> NavExpandFrame {
    let host = Rect::from_min_size(pos2(40., 80.), host_size);
    let visible = source.with_min_y(source.top() + inset);
    NavExpandFrame::resolve(host, source, visible, progress, 16., 28.).unwrap()
}

fn has_entry(ctx: &Context) -> bool {
    ctx.memory_mut(|m| m.caches.cache::<ProjectionCache>().entry.is_some())
}

#[test]
fn moving_capsule_reuses_both_projections_and_releases_them_after_an_idle_pass() {
    let ctx = Context::default();
    let shape = NavSourceShape::Corners([24.; 4]);
    let draw = |i: usize, inset, width, squircle| {
        let i = i as f32;
        let source = Rect::from_min_size(pos2(80., 156. + i), vec2(width, 48.));
        let f = frame(source, inset, i / 24., vec2(420. + i, 760.));
        let _ = ctx.run(Default::default(), |ctx| {
            let path = shape.morph_cached(ctx, &f, squircle, 1. + i * 0.25);
            assert!(!path.is_empty());
        });
    };
    FULL.set(0);
    CLIPPED.set(0);
    for i in 1..=16 {
        draw(i, 8., 256., true);
    }
    assert_eq!((FULL.get(), CLIPPED.get()), (1, 1));
    draw(17, 12., 256., true);
    assert_eq!((FULL.get(), CLIPPED.get()), (1, 2));
    draw(18, 12., 280., true);
    draw(19, 12., 280., false);
    assert_eq!((FULL.get(), CLIPPED.get()), (3, 4));
    assert!(has_entry(&ctx));
    let _ = ctx.run(Default::default(), |_| {});
    assert!(!has_entry(&ctx));
}

#[test]
fn cached_and_fresh_vertices_match_across_shapes_clips_resizes_and_densities() {
    let ctx = Context::default();
    let mut notch = vec![
        pos2(0., 0.),
        pos2(1., 0.),
        pos2(1., 1.),
        pos2(0.5, 0.6),
        pos2(0., 1.),
    ];
    let forward = NavSourceShape::Polygon(notch.clone());
    notch.reverse();
    let shapes = [
        NavSourceShape::Corners([0., 16., 0., 24.]),
        NavSourceShape::Corners([24.; 4]),
        NavSourceShape::Circle,
        forward,
        NavSourceShape::Polygon(notch),
        NavSourceShape::Polygon(vec![Pos2::ZERO, pos2(1., 0.)]),
    ];
    for squircle in [false, true] {
        for shape in &shapes {
            for (i, progress) in [0., 0.03, 0.11, 0.23, 0.48, 0.51, 0.92, 1.]
                .into_iter()
                .enumerate()
            {
                let source = Rect::from_min_size(pos2(80., 156.), vec2(256., 48.));
                let inset = [0., 0., 8., 8., 10., 10., 0., 0.][i];
                let f = frame(source, inset, progress, vec2(420. + i as f32 * 80., 760.));
                let density = [1., 1.25, 1.75, 4.][i % 4];
                assert_eq!(
                    shape.morph_cached(&ctx, &f, squircle, density),
                    shape.morph(&f, squircle, density),
                    "{shape:?}, squircle={squircle}, progress={progress}"
                );
            }
        }
    }
    let source = Rect::from_min_size(pos2(41., 81.), Vec2::splat(64.));
    let f = frame(source, 0., 1., vec2(420., 760.));
    let shape = NavSourceShape::Corners([0.; 4]);
    let first = shape.morph_cached(&ctx, &f, false, 1.);
    let dense = shape.morph_cached(&ctx, &f, false, 4.);
    assert_ne!(first, dense);
    assert_eq!(dense, shape.morph(&f, false, 4.));
}

#[test]
fn oversized_paths_are_neither_truncated_nor_retained() {
    let ctx = Context::default();
    let points = (0..=MAX_CACHED_POINTS)
        .map(|i| {
            let angle = TAU * i as f64 / (MAX_CACHED_POINTS + 1) as f64;
            pos2(
                0.5 + 0.5 * angle.cos() as f32,
                0.5 + 0.5 * angle.sin() as f32,
            )
        })
        .collect();
    let shape = NavSourceShape::Polygon(points);
    let source = Rect::from_min_size(pos2(80., 156.), vec2(256., 48.));
    let f = frame(source, 0., 0.12, vec2(420., 760.));
    assert_eq!(shape.outline(source, true).len(), MAX_CACHED_POINTS + 1);
    assert_eq!(
        shape.morph_cached(&ctx, &f, true, 4.),
        shape.morph(&f, true, 4.)
    );
    assert!(!has_entry(&ctx));
}
