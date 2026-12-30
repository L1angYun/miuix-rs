// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 contour and fill in:
// miuix-material/src/commonMain/kotlin/top/yukonga/miuix/kmp/material/internal/SquircleGeometry.kt
// miuix-squircle/src/commonMain/kotlin/top/yukonga/miuix/kmp/squircle/SquirclePath.kt
// miuix-squircle/src/commonMain/kotlin/top/yukonga/miuix/kmp/squircle/SquircleBackground.kt

//! Miuix continuous corners, sampled directly for egui's convex polygon renderer.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};

mod border;
mod corner;
pub use border::{squircle_border, squircle_border_with_extension};
pub(crate) use corner::{contains_uniform, refine_glass_capsule};

/// The default corner spans up to 110% of the requested circular radius.
pub const DEFAULT_EXTENSION: f32 = 1.1;
/// Lower corner-span limit. This gives circular corners.
pub const MIN_EXTENSION: f32 = 1.;
/// Upper corner-span limit before the available edge length is applied.
pub const MAX_EXTENSION: f32 = 2.;

/// Clamp a corner extension to 1–2, replacing NaN with [DEFAULT_EXTENSION].
pub fn sanitize_extension(extension: f32) -> f32 {
    if extension.is_nan() {
        DEFAULT_EXTENSION
    } else {
        extension.clamp(MIN_EXTENSION, MAX_EXTENSION)
    }
}

// SquircleGeometry.kt keeps half the gap between each circular tangent
// and the centre of its edge. Capsules can constrain just the short axis.
pub(crate) fn corner_span(radius: f32, half: Vec2, extension: f32) -> Vec2 {
    let radius = Vec2::splat(radius.max(0.));
    if extension > 1. {
        (radius * extension).min(radius + (half - radius) * 0.5)
    } else {
        radius
    }
}

/// Paint a solid Miuix surface. The radius is in egui points.
pub fn fill_squircle(painter: &Painter, rect: Rect, radius: f32, color: Color32) {
    fill_squircle_with_corners(painter, rect, [radius; 4], DEFAULT_EXTENSION, color);
}

/// Paint a solid surface with physical radii in clockwise order from top left.
/// Use zero for a square joining corner and 1.0 for a circular extension.
pub fn fill_squircle_with_corners(
    painter: &Painter,
    rect: Rect,
    radii: [f32; 4],
    extension: f32,
    color: Color32,
) {
    if color != Color32::TRANSPARENT
        && painter.is_visible()
        && painter.clip_rect().intersect(rect).is_positive()
    {
        let path = squircle_points_with_corners(rect, radii, extension);
        if path.len() >= 3 {
            painter.add(Shape::convex_polygon(path, color, Stroke::NONE));
        }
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
    squircle_points_with_corners(rect, [radius; 4], extension)
}

/// Clockwise contour for independent physical corners, ordered top left,
/// top right, bottom right, bottom left. Each radius is capped at half the
/// shorter side. Use [`DEFAULT_EXTENSION`] for the default continuous corner.
pub fn squircle_points_with_corners(rect: Rect, radii: [f32; 4], extension: f32) -> Vec<Pos2> {
    let mut path = Vec::new();
    let _ = append_squircle_points(&mut path, rect, radii, extension);
    path
}

/// Append an independent clockwise contour and return its range in the buffer.
///
/// The first vertex is not repeated. Treat each returned range as its own
/// closed path. Invalid or empty bounds append nothing. The buffer can be
/// cleared between frames while retaining its capacity.
///
/// Supply radii clockwise from the top left, or use `[radius; 4]` for a
/// uniform contour. Use [`MIN_EXTENSION`] for circular corners or pass the
/// current [`crate::Squircle::extension`] to follow the enclosing theme.
pub fn append_squircle_points(
    out: &mut Vec<Pos2>,
    rect: Rect,
    radii: [f32; 4],
    extension: f32,
) -> std::ops::Range<usize> {
    let first = out.len();
    let Some((half, radii)) = resolve_radii(rect.size(), radii) else {
        return first..first;
    };
    if radii == [0.; 4] {
        out.extend([
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ]);
    } else {
        corner::append_contour(out, rect, half, radii, sanitize_extension(extension));
        trim_rounded_vertices(out, first);
    }
    first..out.len()
}

fn resolve_radii(size: Vec2, radii: [f32; 4]) -> Option<(Vec2, [f32; 4])> {
    if !size.is_finite() || size.min_elem() <= 0. {
        return None;
    }
    let half = size * 0.5;
    let limit = half.min_elem();
    Some((half, radii.map(|r| if r > 0. { r.min(limit) } else { 0. })))
}

/// One resolved physical corner, in the same units as the supplied dimensions.
/// A square join has zero radius, span and smoothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SquircleCorner {
    /// Circular radius after limiting it to half the shorter side.
    pub radius: f32,
    /// Distance from the vertex to the tangent along each adjacent edge.
    pub span: Vec2,
    /// Add these values to 2 to obtain the horizontal and vertical exponents.
    pub smoothing: Vec2,
}

/// Resolve the corners used by a custom layout or material without building a path.
///
/// Supply radii clockwise from the physical top left. Nonpositive and NaN radii
/// form square joins. Positive infinity selects half the shorter side. Each axis
/// can constrain the extension independently. Returns `None` for nonfinite or
/// nonpositive dimensions. If every radius resolves to zero, the valid result
/// contains four square joins. Use [append_squircle_points] for the sampled outline.
///
/// ```
/// use egui::vec2;
/// use miuix::geometry::squircle_corners;
/// let [left, right, ..] = squircle_corners(vec2(80., 32.), [16., 0., 4., 8.], 1.5).unwrap();
/// assert_eq!(left.span, vec2(24., 16.));
/// assert_eq!(left.smoothing.y, 0.);
/// assert_eq!(right.radius, 0.);
/// ```
pub fn squircle_corners(
    size: Vec2,
    radii: [f32; 4],
    extension: f32,
) -> Option<[SquircleCorner; 4]> {
    let (half, radii) = resolve_radii(size, radii)?;
    if radii == [0.; 4] {
        return Some([SquircleCorner::default(); 4]);
    }
    let extension = sanitize_extension(extension);
    static DEFAULT_SMOOTHING: std::sync::LazyLock<f32> =
        std::sync::LazyLock::new(|| smoothing_for_scale(DEFAULT_EXTENSION));
    let smoothing = if extension == DEFAULT_EXTENSION {
        *DEFAULT_SMOOTHING
    } else {
        smoothing_for_scale(extension)
    };
    let resolve = |radius| {
        if radius == 0. {
            return SquircleCorner::default();
        }
        let span = corner_span(radius, half, extension);
        let desired = radius * extension;
        // An unconstrained axis keeps the exact requested exponent. Dividing
        // its rounded span back by the radius can lose an ulp of extension.
        let fit = |length| {
            if length == desired {
                smoothing
            } else {
                smoothing_for_scale(length / radius)
            }
        };
        let x = fit(span.x);
        let y = if span.y == span.x { x } else { fit(span.y) };
        SquircleCorner {
            radius,
            span,
            smoothing: Vec2::new(x, y),
        }
    };
    let first = resolve(radii[0]);
    Some(radii.map(|r| if r == radii[0] { first } else { resolve(r) }))
}

// Each term of the implicit contour contributes 1/2 at the circular 45° inset.
fn smoothing_for_scale(scale: f32) -> f32 {
    use std::f32::consts::{FRAC_1_SQRT_2, LN_2};
    if scale > 1. {
        let inset = (1. - FRAC_1_SQRT_2) / scale;
        (-LN_2 / (-inset).ln_1p() - 2.).max(0.)
    } else {
        0.
    }
}

// On a capsule two tangents coincide. On a deeply scrolled UI, f32 rounding
// may also collapse tiny segments or reverse their winding. Keep the clockwise
// hull in-place, beginning at the leftmost point of the top edge.
fn trim_rounded_vertices(path: &mut Vec<Pos2>, first: usize) {
    let mut used = first;
    for i in first..=path.len() {
        let point = if i == path.len() {
            path[first]
        } else {
            path[i]
        };
        if used > first && point == path[used - 1] {
            continue;
        }
        while used >= first + 2 {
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
    use egui::{pos2, vec2};
    use std::f64::consts::FRAC_1_SQRT_2;

    #[test]
    fn corner_metrics_match_path_tangents_and_handle_invalid_dimensions() {
        for size in [
            Vec2::ZERO,
            vec2(0., 10.),
            vec2(5., -1.),
            vec2(f32::NAN, 10.),
            vec2(10., f32::INFINITY),
        ] {
            assert!(squircle_corners(size, [4.; 4], 1.5).is_none());
        }
        assert_eq!(sanitize_extension(f32::NAN), DEFAULT_EXTENSION);
        assert_eq!(sanitize_extension(f32::NEG_INFINITY), MIN_EXTENSION);
        assert_eq!(sanitize_extension(f32::INFINITY), MAX_EXTENSION);
        let size = vec2(160., 64.);
        let radii = [f32::NAN, 8., f32::INFINITY, -3.];
        assert_eq!(
            squircle_corners(size, radii, f32::NAN),
            squircle_corners(size, radii, DEFAULT_EXTENSION)
        );
        let corners = squircle_corners(size, radii, 1.5).unwrap();
        let [tl, tr, br, bl] = corners;
        assert_eq!(tl, SquircleCorner::default());
        assert_eq!(bl, tl);
        assert_eq!(tr.span, Vec2::splat(12.));
        assert_eq!(br.radius, 32.);
        assert_eq!(br.span, vec2(48., 32.));
        assert_eq!(br.smoothing, vec2(tr.smoothing.x, 0.));
        let rect = Rect::from_min_size(pos2(-3.25, 12.5), size);
        let path = squircle_points_with_corners(rect, radii, 1.5);
        assert!(path.contains(&pos2(rect.right() - tr.span.x, rect.top())));
        assert!(path.contains(&pos2(rect.right(), rect.bottom() - br.span.y)));
        assert!(path.contains(&pos2(rect.right() - br.span.x, rect.bottom())));
        let round = squircle_corners(size, [8.; 4], 1.).unwrap();
        assert!(round.iter().all(|c| c.smoothing == Vec2::ZERO));
        assert_eq!(squircle_corners(size, [0.; 4], 2.), Some([tl; 4]));
        // Halving the smallest positive dimension underflows to zero.
        let tiny = vec2(f32::from_bits(1), 2.);
        assert_eq!(squircle_corners(tiny, [1.; 4], 2.), Some([tl; 4]));
        let mut out = vec![Pos2::ZERO];
        let overflow = Rect::from_min_max(pos2(-f32::MAX, 0.), pos2(f32::MAX, 1.));
        assert_eq!(append_squircle_points(&mut out, overflow, radii, 1.5), 1..1);
        assert_eq!(out, [Pos2::ZERO]);
    }

    #[test]
    fn near_capsule_keeps_its_constrained_axis_across_layer_scales() {
        // Near-capsule dimensions from SquirclePathConvexityTest.kt. At 1.5x,
        // scaling the height first would shift the fitted span by one ulp.
        let shape = crate::GlassShape::corners(20., 8., 12., 0.);
        for size in [vec2(300., 40.02), vec2(40.02, 300.)] {
            let corners = squircle_corners(size, [8., 20., 0., 12.], DEFAULT_EXTENSION).unwrap();
            let [_, large, square, _] = corners;
            assert_eq!(square, SquircleCorner::default());
            assert!(large.smoothing.min_elem() > 0.);
            assert_eq!(large.smoothing.x > large.smoothing.y, size.x > size.y);
            for density in [0.375, 1.25, 1.5, 3.] {
                let rows = shape
                    .silhouette(size, true, density)
                    .unwrap()
                    .shader_uniforms();
                assert_eq!(rows[1], corners.map(|c| c.radius * density));
                for (corner, row) in corners.into_iter().zip(&rows[2..]) {
                    let span = corner.span * density;
                    assert_eq!(
                        *row,
                        [span.x, span.y, corner.smoothing.x, corner.smoothing.y]
                    );
                }
            }
        }
    }

    #[test]
    fn glass_and_geometry_share_unconstrained_smoothing_and_constrained_axes() {
        // Float32 rounds (13.25 * 1.3) / 13.25 down by one ulp.
        let size = vec2(160., 64.);
        let radii = [13.25, 8., 32., 12.];
        let corners = squircle_corners(size, radii, 1.3).unwrap();
        assert_ne!(corners[0].span.x / corners[0].radius, 1.3);
        assert_eq!(corners[0].smoothing, corners[1].smoothing);
        assert_eq!(corners[2].smoothing.y, 0.);
        let shape = crate::GlassShape::corners(13.25, 8., 32., 12.).extension(1.3);
        let uniforms = shape.silhouette(size, false, 1.).unwrap().shader_uniforms();
        for (corner, row) in corners.into_iter().zip(&uniforms[2..]) {
            let SquircleCorner {
                radius,
                span,
                smoothing,
            } = corner;
            assert_eq!(*row, [span.x, span.y, smoothing.x, smoothing.y]);
            let diagonal = radius * (1. - std::f32::consts::FRAC_1_SQRT_2);
            for (length, excess) in [(span.x, smoothing.x), (span.y, smoothing.y)] {
                let term = (1. - diagonal / length).powf(2. + excess);
                assert!((term - 0.5).abs() < 1e-6);
            }
        }
    }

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
    fn physical_corners_have_independent_spans_and_square_joins() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(160., 64.));
        let radii = [f32::NAN, 8., f32::INFINITY, 12.];
        let path = squircle_points_with_corners(rect, radii, 1.5);
        let tangents: Vec<_> = path
            .into_iter()
            .filter(|p| p.x == 0. || p.y == 0. || p.x == 160. || p.y == 64.)
            .collect();
        assert_eq!(
            tangents,
            [
                pos2(0., 0.),
                pos2(148., 0.),
                pos2(160., 12.),
                pos2(160., 32.),
                pos2(112., 64.),
                pos2(18., 64.),
                pos2(0., 46.),
            ]
        );
        let wide = Rect::from_min_size(pos2(-13.25, 0.), vec2(16_000., 64.));
        let mixed = squircle_points_with_corners(wide, radii, DEFAULT_EXTENSION);
        // Reflecting the right arc across the full width loses precision here.
        assert!(mixed.contains(&pos2(wide.left() + 12. * DEFAULT_EXTENSION, wide.bottom())));
    }

    #[test]
    fn grouped_fill_uses_the_same_convex_path_as_the_clip() {
        let rect = Rect::from_min_size(pos2(20., 30.), vec2(160., 64.));
        let radii = [16., 16., 0., 0.];
        let output = egui::Context::default().run(egui::RawInput::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            fill_squircle_with_corners(&p, rect, radii, 1.5, Color32::BLUE);
            fill_squircle_with_corners(&p, rect, radii, 1.5, Color32::TRANSPARENT);
            let outside = p.with_clip_rect(Rect::from_min_max(Pos2::ZERO, rect.min));
            fill_squircle_with_corners(&outside, rect, radii, 1.5, Color32::RED);
        });
        assert_eq!(output.shapes.len(), 1);
        let Shape::Path(path) = &output.shapes[0].shape else {
            panic!("expected a convex fill");
        };
        assert_eq!(path.fill, Color32::BLUE);
        assert_eq!(path.points, squircle_points_with_corners(rect, radii, 1.5));
    }

    #[test]
    fn mixed_corners_keep_their_winding_as_the_cache_turns_over() {
        let rect = Rect::from_min_size(pos2(25.25, 68_000.5), vec2(160., 64.));
        let initial = || squircle_points_with_corners(rect, [24., 8., 32., 4.], 1.5);
        let before = initial();
        for i in 1..=32 {
            let radii = [i as f32, 32., (32 - i) as f32, 0.01];
            let path = squircle_points_with_corners(rect, radii, 2.);
            assert!(path.len() >= 4);
            for i in 0..path.len() {
                assert!(rect.contains(path[i]));
                let a = path[(i + 1) % path.len()] - path[i];
                let b = path[(i + 2) % path.len()] - path[(i + 1) % path.len()];
                assert!(a.x * b.y > a.y * b.x, "{radii:?} at {i}");
            }
        }
        assert_eq!(initial(), before);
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
    fn appended_contours_keep_prior_vertices_and_reuse_capacity() {
        let mut out = Vec::with_capacity(512);
        let storage = out.as_ptr();
        // The first point of the next contour may coincide with the prefix.
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(120., 40.));
        out.push(pos2(20., 0.));
        let a = append_squircle_points(&mut out, rect, [20.; 4], MIN_EXTENSION);
        assert_eq!(a.start, 1);
        assert_eq!(out[0], out[a.start]);
        let first = out.clone();
        let bounds = Rect::from_min_size(pos2(12., 68000.5), vec2(73., 0.0078125));
        let b = append_squircle_points(&mut out, bounds, [22.; 4], DEFAULT_EXTENSION);
        assert_eq!(&out[b.clone()], squircle_points(bounds, 22.).as_slice());
        assert_eq!(&out[..b.start], first.as_slice());
        let radii = [0., 11., 3., f32::INFINITY];
        let c = append_squircle_points(&mut out, rect, radii, 2.5);
        assert_eq!(b.end, c.start);
        assert_eq!(
            &out[c.clone()],
            squircle_points_with_corners(rect, radii, MAX_EXTENSION).as_slice()
        );
        let empty = append_squircle_points(&mut out, Rect::NOTHING, radii, 1.);
        assert_eq!(empty, c.end..c.end);
        assert_eq!(out.len(), c.end);
        out.clear();
        let square = append_squircle_points(&mut out, rect, [f32::NAN; 4], DEFAULT_EXTENSION);
        assert_eq!(square, 0..4);
        assert_eq!(out.as_ptr(), storage);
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
