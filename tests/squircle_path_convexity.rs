// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from SquirclePathConvexityTest.kt at 40b062d (Apache-2.0).

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use miuix::geometry::{
    DEFAULT_EXTENSION, squircle_points_with_corners, squircle_points_with_extension,
};

// Every other vertex must lie inside every directed edge, including the
// closing edge. Checking only successive turns can miss a self-intersection.
fn assert_convex(points: &[Pos2], rect: Rect) {
    assert!(points.len() >= 4);
    assert_eq!(Rect::from_points(points), rect);
    for (i, a) in points.iter().enumerate() {
        let next = (i + 1) % points.len();
        let b = points[next];
        // Subtract in f64 as well: opposite corners may be 65,536 px apart
        // while two neighboring vertices differ by less than 0.001 px.
        let dx = |p: Pos2| f64::from(p.x) - f64::from(a.x);
        let dy = |p: Pos2| f64::from(p.y) - f64::from(a.y);
        for (j, &p) in points.iter().enumerate() {
            if j != i && j != next {
                assert!(
                    dx(b) * dy(p) > dy(b) * dx(p),
                    "edge {i} ({a:?} to {b:?}), vertex {j} ({p:?}), bounds {rect:?}"
                );
            }
        }
    }
}

// The circular 45-degree anchor is independent of the extension, even
// when one axis of a capsule has no remaining room for smoothing.
fn assert_anchors(points: &[Pos2], size: Vec2, radii: [f32; 4]) {
    for (i, radius) in radii.into_iter().enumerate() {
        let r = radius.min(size.min_elem() * 0.5);
        let inset = r * (1. - std::f32::consts::FRAC_1_SQRT_2);
        let anchor = pos2(
            if i == 0 || i == 3 {
                inset
            } else {
                size.x - inset
            },
            if i < 2 { inset } else { size.y - inset },
        );
        if r == 0. {
            assert!(points.contains(&anchor), "lost square corner {i}");
        } else {
            let tolerance = 2. * f32::EPSILON * size.max_elem();
            assert!(
                points.iter().any(|p| p.distance(anchor) <= tolerance),
                "corner {i} lost its diagonal at {anchor:?}, size {size:?}, radii {radii:?}"
            );
        }
    }
}

#[test]
fn canonical_unit_corner_cache_matches_alternating_cards_and_capsules() {
    let specs = [
        (360., 200., 24., DEFAULT_EXTENSION),
        (300., 64., 32., DEFAULT_EXTENSION),
        (64., 300., 32., DEFAULT_EXTENSION),
        (360., 200., 24., 1.5),
        (300., 64., 32., 1.5),
    ];
    let outline = |(w, h, r, extension)| {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
        let points = squircle_points_with_extension(rect, r, extension);
        assert_convex(&points, rect);
        assert_anchors(&points, rect.size(), [r; 4]);
        points
    };
    // Rust exposes the sampled polygon, so compare every vertex in order.
    let baseline = specs.map(outline);
    assert_ne!(baseline[0], baseline[3]);
    assert_ne!(baseline[1], baseline[4]);
    // The horizontal and vertical caps must exchange their constrained axes.
    assert_eq!(baseline[1].len(), baseline[2].len());
    for p in &baseline[1] {
        let transposed = pos2(p.y, p.x);
        assert!(baseline[2].iter().any(|q| q.distance(transposed) < 1e-4));
    }
    for _ in 0..4 {
        for (spec, expected) in specs.into_iter().zip(&baseline) {
            assert_eq!(
                &outline(spec),
                expected,
                "cached contour drifted for {spec:?}"
            );
        }
    }
}

#[test]
fn asymmetric_corners_keep_their_own_anchors_on_extreme_aspect_ratios() {
    for size in [vec2(200., 140.), vec2(32768., 128.), vec2(128., 32768.)] {
        let rect = Rect::from_min_size(Pos2::ZERO, size);
        for radii in [
            [16., 16., 0., 0.],
            [0., 0., 16., 16.],
            [24., 8., 32., 4.],
            [40., 0., 40., 0.],
            [96., 13., 0., 7.5],
        ] {
            for extension in [DEFAULT_EXTENSION, 1.5, 2.] {
                let points = squircle_points_with_corners(rect, radii, extension);
                assert_convex(&points, rect);
                assert_anchors(&points, size, radii);
            }
        }
    }
}

#[test]
fn nearly_tangent_capsules_keep_all_four_diagonals() {
    for (w, h, r) in [
        (300., 40.001, 20.),
        (300., 40.02, 20.),
        (300., 40.5, 20.),
        (40.005, 2400., 20.),
        (80.01, 80.02, 40.),
    ] {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
        for extension in [1.001, 1.01, 1.05, DEFAULT_EXTENSION, 1.5, 2.] {
            let points = squircle_points_with_extension(rect, r, extension);
            assert_convex(&points, rect);
            assert_anchors(&points, rect.size(), [r; 4]);
        }
    }
}

#[test]
fn quantized_endpoints_do_not_fold_or_erase_neighboring_corners() {
    for (w, h) in [
        (65536., 65536.),
        (65536., 4096.),
        (4096., 65536.),
        (32768., 128.),
        (128., 32768.),
    ] {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
        for r in [0.003, 0.005, 0.0065, 0.007, 0.01, 0.015, 0.025, 0.05] {
            for extension in [DEFAULT_EXTENSION, 1.5, 2.] {
                let points = squircle_points_with_extension(rect, r, extension);
                assert_convex(&points, rect);
                // The far corner may collapse to one float. The near corner
                // still has room for a diagonal between its two tangents.
                assert!(
                    points
                        .iter()
                        .any(|p| p.x > 0. && p.x < r && p.y > 0. && p.y < r)
                );
            }
        }
    }
}
