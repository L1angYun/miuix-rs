// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Adapted from the Apache-2.0 SquircleGeometry.kt and SquirclePath.kt.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use std::{
    cell::RefCell,
    f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, LN_2},
};

// The point API has no egui context. Keep just the corner samples, never
// absolute screen coordinates or widget IDs. At most 8 × 193 pairs of f32
// per drawing thread, even if every animation frame has a new radius.
const SLOTS: usize = 8;
const MAX_STEPS: usize = 192;
thread_local! {
    static CORNERS: RefCell<Vec<Corner>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, PartialEq)]
struct Profile {
    radius: f32,
    span: Vec2,
    steps: usize,
}

impl Profile {
    fn new(half: Vec2, radius: f32, extension: f32) -> Self {
        // Independent axis limits let long capsules retain smooth tips.
        let desired = radius * extension;
        let span = |extent: f32| desired.min(radius + 0.5 * (extent - radius));
        // Keep the 45° anchor and approximately constant chord error.
        let steps = 2
            * (desired.sqrt() * 1.5)
                .ceil()
                .clamp(3., (MAX_STEPS / 2) as f32) as usize;
        Self {
            radius,
            span: vec2(span(half.x), span(half.y)),
            steps,
        }
    }

    fn sample(self, points: &mut Vec<Vec2>) {
        let Self {
            radius,
            span,
            steps,
        } = self;
        let diagonal = (1. - FRAC_1_SQRT_2) * f64::from(radius);
        let power = |s: f64| {
            let exponent = -LN_2 / (-diagonal / s).ln_1p();
            2. / exponent
        };
        let (sx, sy) = (f64::from(span.x), f64::from(span.y));
        let (px, py) = (power(sx), power(sy));
        points.clear();
        points.push(vec2(span.x, 0.));
        for i in 1..steps {
            let (sin, cos) = (FRAC_PI_2 * i as f64 / steps as f64).sin_cos();
            points.push(vec2(
                (sx * (1. - sin.powf(px))) as f32,
                (sy * (1. - cos.powf(py))) as f32,
            ));
        }
        points.push(vec2(0., span.y));
    }
}

struct Corner {
    profile: Profile,
    points: Vec<Vec2>,
}

fn samples(cache: &mut Vec<Corner>, profile: Profile) -> &[Vec2] {
    if let Some(index) = cache.iter().position(|c| c.profile == profile) {
        cache[..=index].rotate_right(1);
    } else {
        if cache.len() < SLOTS {
            cache.push(Corner {
                profile,
                points: Vec::with_capacity(MAX_STEPS + 1),
            });
        }
        cache.rotate_right(1);
        let slot = &mut cache[0];
        slot.profile = profile;
        profile.sample(&mut slot.points);
    }
    &cache[0].points
}

pub(super) fn contour(rect: Rect, half: Vec2, radius: f32, extension: f32) -> Vec<Pos2> {
    let profile = Profile::new(half, radius, extension);
    CORNERS.with_borrow_mut(|cache| {
        let q = samples(cache, profile);
        let mut out = Vec::with_capacity(4 * q.len());
        // Start at the leftmost top tangent. After a deep scroll several
        // samples can round to this y. Re-evaluate in screen coordinates
        // each time, exactly as for a fresh untranslated contour.
        let i = q
            .iter()
            .take_while(|p| rect.top() + p.y == rect.top())
            .count();
        let top_left = |p: &Vec2| pos2(rect.left() + p.x, rect.top() + p.y);
        out.extend(q[..i].iter().rev().map(top_left));
        out.extend(q.iter().map(|p| pos2(rect.right() - p.x, rect.top() + p.y)));
        out.extend(
            q.iter()
                .rev()
                .map(|p| pos2(rect.right() - p.x, rect.bottom() - p.y)),
        );
        out.extend(
            q.iter()
                .map(|p| pos2(rect.left() + p.x, rect.bottom() - p.y)),
        );
        out.extend(q[i..].iter().rev().map(top_left));
        // When the height is only one floating-point step, the left
        // tangent of the lower corner may also round up to the top edge.
        if i == q.len()
            && let Some(j) = out.iter().rposition(|p| p.y != rect.top())
        {
            out.rotate_left(j + 1);
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{squircle_points_with_extension, trim_rounded_vertices};

    // Reference the original four writes per sample and post-translation
    // rotation. In particular, do not translate a previously trimmed path.
    fn fresh(rect: Rect, key: Profile) -> Vec<Pos2> {
        let mut q = Vec::new();
        key.sample(&mut q);
        let n = q.len();
        let mut path = vec![Pos2::ZERO; 4 * n];
        for (i, p) in q.iter().enumerate() {
            path[i] = pos2(rect.right() - p.x, rect.top() + p.y);
            path[2 * n - 1 - i] = pos2(rect.right() - p.x, rect.bottom() - p.y);
            path[2 * n + i] = pos2(rect.left() + p.x, rect.bottom() - p.y);
            path[4 * n - 1 - i] = pos2(rect.left() + p.x, rect.top() + p.y);
        }
        let top = path[0].y;
        let start = path.iter().rposition(|p| p.y != top).unwrap() + 1;
        path.rotate_left(start);
        trim_rounded_vertices(&mut path);
        path
    }

    #[test]
    fn translations_and_resizes_match_fresh_vertices_exactly() {
        for y in [0., 0.125, -5.375, 68_000.5, 0.125] {
            for size in [
                vec2(248., 36.),
                vec2(48., 36.),
                vec2(36., 36.),
                vec2(73., 0.0078125),
            ] {
                let rect = Rect::from_min_size(pos2(-13.25, y), size);
                let half = rect.size() * 0.5;
                for scale in [1., 1.25, 1.75, 2.5] {
                    for extend in [1., 1.1, 1.5, 2.] {
                        let r = (21_f32 / scale).min(half.min_elem());
                        let profile = Profile::new(half, r, extend);
                        let expected = fresh(rect, profile);
                        let actual = squircle_points_with_extension(rect, r, extend);
                        assert_eq!(actual, expected, "{rect:?}, r={r}, extension={extend}");
                    }
                }
            }
        }
    }

    #[test]
    fn long_slider_tracks_share_samples_but_constrained_caps_are_distinct() {
        let mut cache = Vec::new();
        let track = |width| Profile::new(vec2(width / 2., 10.), 10., 1.1);
        let first = samples(&mut cache, track(40.)).as_ptr();
        for w in 41..500 {
            assert_eq!(samples(&mut cache, track(w as f32)).as_ptr(), first);
        }
        assert_eq!(cache.len(), 1);
        assert_ne!(samples(&mut cache, track(20.)).as_ptr(), first);
        assert_eq!(samples(&mut cache, track(40.)).as_ptr(), first);
    }

    #[test]
    fn animated_radii_recycle_bounded_storage() {
        let mut cache = Vec::new();
        let key = |r| Profile::new(vec2(200_000., 100_000.), r, 2.);
        for i in 1..=SLOTS {
            samples(&mut cache, key(i as f32));
        }
        let buffers: Vec<_> = cache.iter().map(|c| c.points.as_ptr()).collect();
        for i in 1..=128 {
            let q = samples(&mut cache, key(i as f32 * 64.));
            assert!(buffers.contains(&q.as_ptr()));
            assert!(q.len() <= MAX_STEPS + 1);
        }
        assert_eq!(cache.len(), SLOTS);
    }
}
