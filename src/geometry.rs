// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the contour in:
// miuix-material/src/commonMain/kotlin/top/yukonga/miuix/kmp/material/internal/SquircleGeometry.kt
// miuix-squircle/src/commonMain/kotlin/top/yukonga/miuix/kmp/squircle/SquirclePath.kt

//! Miuix continuous corners, sampled directly for egui's convex polygon renderer.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

mod border;
mod corner;
pub use border::{squircle_border, squircle_border_with_extension};

/// The default corner spans up to 110% of the requested circular radius.
pub const DEFAULT_EXTENSION: f32 = 1.1;

/// Paint a solid Miuix surface. The radius is in egui points.
pub fn fill_squircle(painter: &Painter, rect: Rect, radius: f32, color: Color32) {
    if color != Color32::TRANSPARENT
        && rect.is_positive()
        && painter.is_visible()
        && painter.clip_rect().intersects(rect)
    {
        painter.add(squircle_shape(rect, radius, color));
    }
}

/// Build a shape for deferred painting, e.g. behind a measured child UI.
pub fn squircle_shape(rect: Rect, radius: f32, color: Color32) -> Shape {
    let path = squircle_points(rect, radius);
    if path.len() < 3 {
        Shape::Noop
    } else {
        Shape::convex_polygon(path, color, Stroke::NONE)
    }
}

/// Clockwise contour without a repeated closing vertex.
pub fn squircle_points(rect: Rect, radius: f32) -> Vec<Pos2> {
    squircle_points_with_extension(rect, radius, DEFAULT_EXTENSION)
}

/// As [`squircle_points`], with a selectable corner span. An extension of
/// 1.0 gives circular corners. The upper limit is 2.0, as in Miuix.
pub fn squircle_points_with_extension(rect: Rect, radius: f32, extension: f32) -> Vec<Pos2> {
    if !rect.is_finite() || !rect.is_positive() || !rect.size().is_finite() {
        return Vec::new();
    }
    let half = rect.size() * 0.5;
    let r = radius.max(0.0).min(half.x).min(half.y);
    if r == 0.0 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }
    let extension = if extension.is_nan() {
        DEFAULT_EXTENSION
    } else {
        extension.clamp(1.0, 2.0)
    };

    let mut path = corner::contour(rect, half, r, extension);
    trim_rounded_vertices(&mut path);
    path
}

// On a capsule two tangents coincide. On a deeply scrolled UI, f32 rounding
// may also collapse tiny segments or reverse their winding. Keep the clockwise
// hull in-place, beginning at the leftmost point of the top edge.
fn trim_rounded_vertices(path: &mut Vec<Pos2>) {
    let mut used = 0;
    for i in 0..=path.len() {
        let point = if i == path.len() { path[0] } else { path[i] };
        if used > 0 && point == path[used - 1] {
            continue;
        }
        while used >= 2 {
            let ab = path[used - 1] - path[used - 2];
            let bc = point - path[used - 1];
            let lhs = ab.x * bc.y;
            let rhs = ab.y * bc.x;
            // Tiny coordinates can underflow both products to zero. At the
            // other extreme both can overflow to infinity. Resolve these
            // ties before discarding a genuinely convex point.
            if lhs > rhs
                || (lhs == rhs
                    && !lhs.is_normal()
                    && f64::from(ab.x) * f64::from(bc.y) > f64::from(ab.y) * f64::from(bc.x))
            {
                break;
            }
            used -= 1;
        }
        if i < path.len() {
            path[used] = point;
            used += 1;
        }
    }
    path.truncate(used);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Vec2, pos2, vec2};
    use std::f64::consts::FRAC_1_SQRT_2;

    #[test]
    fn extended_tangent_and_circular_diagonal_are_preserved() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(120.0, 80.0));
        let points = squircle_points(rect, 20.0);
        assert_eq!(points[0], pos2(22.0, 0.0));
        assert_eq!(points[1], pos2(98.0, 0.0));
        let inset = 20.0 * (1.0 - FRAC_1_SQRT_2) as f32;
        assert!(points.iter().any(|p| p.distance(pos2(inset, inset)) < 1e-4));
        let round = squircle_points_with_extension(rect, 20.0, 1.0);
        assert_eq!(round[0], pos2(20.0, 0.0));
    }

    #[test]
    fn convex_winding_and_bounds_survive_capsules_and_scroll() {
        for size in [
            vec2(48.0, 26.0),
            vec2(25.7, 110.0),
            vec2(20.0, 20.0),
            vec2(0.5, 2.0),
        ] {
            for origin in [Pos2::ZERO, pos2(-223.2, 68000.5)] {
                let rect = Rect::from_min_size(origin, size);
                for r in [0.0, 0.01, 5.5, 20.0, f32::INFINITY] {
                    let path = squircle_points(rect, r);
                    let n = path.len();
                    assert!(n >= 3);
                    for i in 0..n {
                        assert!(rect.contains(path[i]));
                        let a = path[(i + 1) % n] - path[i];
                        let b = path[(i + 2) % n] - path[(i + 1) % n];
                        assert!(a.x * b.y > a.y * b.x, "{rect:?}, r={r}, vertex {i}");
                    }
                }
            }
        }
    }

    #[test]
    fn winding_survives_underflow_and_overflow_of_f32_cross_products() {
        for side in [1e-24_f32, 1e30] {
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(side));
            let points = squircle_points(rect, side * 0.25);
            let n = points.len();
            assert!(n >= 8);
            for i in 0..n {
                let a = points[(i + 1) % n] - points[i];
                let b = points[(i + 2) % n] - points[(i + 1) % n];
                assert!(f64::from(a.x) * f64::from(b.y) > f64::from(a.y) * f64::from(b.x));
            }
        }
    }

    #[test]
    fn degenerate_bounds_and_invalid_radii() {
        assert!(squircle_points(Rect::NOTHING, 1.0).is_empty());
        assert!(squircle_points(Rect::EVERYTHING, 1.0).is_empty());
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(32.0, 32.0));
        assert_eq!(squircle_points(rect, f32::NAN), squircle_points(rect, -2.0));
        for point in squircle_points(rect, 99.0) {
            assert!((point.distance(rect.center()) - 16.0).abs() < 1e-4);
        }
    }
}
