// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the contour in:
// miuix-material/src/commonMain/kotlin/top/yukonga/miuix/kmp/material/internal/SquircleGeometry.kt
// miuix-squircle/src/commonMain/kotlin/top/yukonga/miuix/kmp/squircle/SquirclePath.kt

//! Miuix continuous corners, sampled directly for egui's convex polygon renderer.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, LN_2};

/// The default corner spans up to 110% of the requested circular radius.
pub const DEFAULT_EXTENSION: f32 = 1.1;

/// Paint a solid Miuix surface. The radius is in egui points.
pub fn fill_squircle(painter: &Painter, rect: Rect, radius: f32, color: Color32) {
    if painter.is_visible() && painter.clip_rect().intersects(rect) {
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

    // Limit the x/y spans separately so a long capsule can still have smooth
    // tips. A circle with no spare room on either axis remains a circle.
    let axis = |half_extent: f32| {
        let span = (r * extension).min(r + 0.5 * (half_extent - r)) as f64;
        let diagonal = (1.0 - FRAC_1_SQRT_2) * r as f64;
        let exponent = -LN_2 / (-diagonal / span).ln_1p();
        (span, 2.0 / exponent)
    };
    let (sx, power_x) = axis(half.x);
    let (sy, power_y) = axis(half.y);

    // qx^ex + qy^ey = 1. Sampling with sine and cosine avoids a derivative
    // singularity at the tangents. Always include the 45° anchor. The number
    // of segments grows with sqrt(radius) to keep chord error nearly constant.
    let steps = 2 * ((r * extension).sqrt() * 1.5).ceil().clamp(3.0, 96.0) as usize;
    let stride = steps + 1;
    let mut path = vec![Pos2::ZERO; 4 * stride];
    for i in 0..=steps {
        let (x, y) = match i {
            0 => (sx as f32, 0.0),
            n if n == steps => (0.0, sy as f32),
            _ => {
                let (sin, cos) = (FRAC_PI_2 * i as f64 / steps as f64).sin_cos();
                (
                    (sx * (1.0 - sin.powf(power_x))) as f32,
                    (sy * (1.0 - cos.powf(power_y))) as f32,
                )
            }
        };
        path[i] = pos2(rect.right() - x, rect.top() + y);
        path[2 * stride - 1 - i] = pos2(rect.right() - x, rect.bottom() - y);
        path[2 * stride + i] = pos2(rect.left() + x, rect.bottom() - y);
        path[4 * stride - 1 - i] = pos2(rect.left() + x, rect.top() + y);
    }
    trim_rounded_vertices(&mut path);
    path
}

// On a capsule two tangents coincide. On a deeply scrolled UI, f32 rounding
// may also collapse tiny segments or reverse their winding. Keep the clockwise
// hull in-place, beginning at the leftmost point of the top edge.
fn trim_rounded_vertices(path: &mut Vec<Pos2>) {
    let top = path[0].y;
    let start = path
        .iter()
        .rposition(|p| p.y != top)
        .map_or(0, |i| (i + 1) % path.len());
    path.rotate_left(start);
    let mut used = 0;
    for i in 0..=path.len() {
        let point = path[i % path.len()];
        if used > 0 && point == path[used - 1] {
            continue;
        }
        while used >= 2 {
            let ab = path[used - 1] - path[used - 2];
            let bc = point - path[used - 1];
            if ab.x * bc.y > ab.y * bc.x {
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
    use egui::vec2;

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
