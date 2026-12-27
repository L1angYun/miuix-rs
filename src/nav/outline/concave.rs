// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of NavConcavePolygon.kt in compose-miuix-ui (Apache-2.0).

use super::{NORMALS, Supports, TAU, clip_plane, rectangle};
use egui::{Pos2, Rect, Vec2, lerp, pos2, vec2};

const RAYS: usize = 128;

fn edges(points: &[Pos2]) -> impl Iterator<Item = (Pos2, Pos2)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
}

fn cross(a: Vec2, b: Vec2) -> f64 {
    a.x as f64 * b.y as f64 - a.y as f64 * b.x as f64
}

pub(super) fn area(points: &[Pos2]) -> f64 {
    edges(points)
        .map(|(a, b)| cross(a - points[0], b - points[0]))
        .sum::<f64>()
        * 0.5
}

pub(super) fn convex(points: &[Pos2]) -> bool {
    let sign = area(points).signum();
    let mut reversals = 0;
    for (i, (a, b)) in edges(points).enumerate() {
        let first = b - a;
        let second = points[(i + 2) % points.len()] - b;
        if cross(first, second) * sign < 0. {
            return false;
        }
        if (first.y < 0.) != (second.y < 0.) {
            reversals += 1;
        }
    }
    reversals == 2
}

/// Intersect every inward half-plane to find a point that sees every edge.
/// A disconnected or self-crossing outline cannot be filled as one radial fan.
pub(super) fn kernel(points: &[Pos2]) -> Option<Pos2> {
    let sign = area(points).signum();
    let mut kernel = rectangle(Rect::from_points(points));
    let mut buffer = Vec::new();
    for (a, b) in edges(points) {
        let edge = b - a;
        let n = vec2(edge.y, -edge.x) * sign as f32;
        clip_plane(&kernel, &mut buffer, n, a.to_vec2().dot(n));
        std::mem::swap(&mut buffer, &mut kernel);
        if kernel.len() < 3 {
            return None;
        }
    }
    let center = pos2(
        (kernel.iter().map(|p| p.x as f64).sum::<f64>() / kernel.len() as f64) as f32,
        (kernel.iter().map(|p| p.y as f64).sum::<f64>() / kernel.len() as f64) as f32,
    );
    let mut crossings = 0;
    for (a, b) in edges(points) {
        let side = cross(b - a, center - a);
        if side * sign <= 0. {
            return None;
        }
        if a.y <= center.y && b.y > center.y && side > 0. {
            crossings += 1;
        }
        if a.y > center.y && b.y <= center.y && side < 0. {
            crossings -= 1;
        }
    }
    (crossings == 1 || crossings == -1).then_some(center)
}

/// Intersect a ray with the source contour. Keep double precision at sharp
/// vertices where the adjacent edges give nearly identical distances.
fn ray(points: &[Pos2], center: Pos2, angle: f64) -> Option<Vec2> {
    let (dy, dx) = angle.sin_cos();
    let mut reach = f64::INFINITY;
    for (a, b) in edges(points) {
        let v = a - center;
        let edge = b - a;
        let determinant = dx * edge.y as f64 - dy * edge.x as f64;
        if determinant.abs() <= 1e-12 {
            continue;
        }
        let distance = cross(v, edge) / determinant;
        let u = (v.x as f64 * dy - v.y as f64 * dx) / determinant;
        if distance > 0. && (-1e-6..=1. + 1e-6).contains(&u) {
            reach = reach.min(distance);
        }
    }
    reach
        .is_finite()
        .then(|| vec2((dx * reach) as f32, (dy * reach) as f32))
}

/// Expand the source's radial profile toward the convex envelope. Samples
/// move only outward, so the fan continues to cover the original polygon.
pub(super) fn expand(
    points: &[Pos2],
    center: Pos2,
    offset: Vec2,
    limits: &Supports,
    fill: f32,
) -> Vec<Pos2> {
    let mut samples = Vec::with_capacity(RAYS + points.len());
    for i in 0..RAYS {
        let angle = i as f64 * TAU / RAYS as f64;
        if let Some(direction) = ray(points, center, angle) {
            samples.push((angle, direction));
        }
    }
    // Every tip and notch is also a sample, independent of angular resolution.
    for &point in points {
        let d = point - center;
        let angle = (d.y as f64).atan2(d.x as f64).rem_euclid(TAU);
        samples.push((angle, d));
    }
    samples.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    samples.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-10);
    let origin = center + offset;
    samples
        .into_iter()
        .map(|(_, d)| {
            let mut reach = f32::INFINITY;
            for (&n, &limit) in NORMALS.iter().zip(limits) {
                let direction = d.dot(n);
                if direction > 0. {
                    reach = reach.min((limit - origin.to_vec2().dot(n)) / direction);
                }
            }
            origin + d * lerp(1.0..=reach.max(1.), fill)
        })
        .collect()
}
