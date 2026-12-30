// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Adapted from the Apache-2.0 SquircleGeometry.kt and SquirclePath.kt.

use super::{DEFAULT_EXTENSION, corner_span};
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use std::{
    cell::RefCell,
    f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, LN_2},
};

// The point API has no egui context. Keep just the corner samples, never
// absolute screen coordinates or widget IDs. The eight local profiles share
// one normalized half-corner (at most 95 angles) per drawing thread.
const SLOTS: usize = 8;
const MAX_STEPS: usize = 192;
thread_local! {
    static CORNERS: RefCell<Vec<Corner>> = const { RefCell::new(Vec::new()) };
    static UNIT: RefCell<UnitCorner> = const { RefCell::new(UnitCorner {
        power: 0.,
        samples: Vec::new(),
    }) };
}

// Factor the three DefaultUnitCorners into a smooth axis and a circular
// axis. Horizontal and vertical caps reuse the same pair in opposite order.
struct UnitSample {
    angle: [f64; 2],
    smooth: [f64; 2],
}

struct UnitCorner {
    power: f64,
    samples: Vec<UnitSample>,
}

impl UnitCorner {
    fn prepare(&mut self, steps: usize, power: f64) -> &[UnitSample] {
        let mid = steps / 2;
        if self.samples.len() != mid - 1 {
            self.samples.clear();
            self.samples.reserve_exact(MAX_STEPS / 2 - 1);
            for i in 1..mid {
                let (sin, cos) = (FRAC_PI_2 * i as f64 / steps as f64).sin_cos();
                self.samples.push(UnitSample {
                    angle: [sin, cos],
                    smooth: [0.; 2],
                });
            }
            self.power = 0.;
        }
        // radius * extension rounds to f32 before the exponent is computed.
        // Equal extensions alone do not imply bit-identical normalized insets.
        if self.power != power {
            for sample in &mut self.samples {
                sample.smooth = sample.angle.map(|t| 1. - t.powf(power));
            }
            self.power = power;
        }
        &self.samples
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Profile {
    radius: f32,
    span: Vec2,
    steps: usize,
    unit: bool,
}

impl Profile {
    fn new(half: Vec2, radius: f32, extension: f32) -> Self {
        // SquircleGeometry.addPath keeps a full circle identical when the
        // squircle setting changes. Its sample count must stay fixed too.
        let desired = if half == Vec2::splat(radius) {
            radius
        } else {
            radius * extension
        };
        // Keep the 45° anchor and approximately constant chord error.
        let steps = 2
            * (desired.sqrt() * 1.5)
                .ceil()
                .clamp(3., (MAX_STEPS / 2) as f32) as usize;
        let span = corner_span(radius, half, extension);
        let unit = extension == DEFAULT_EXTENSION
            && desired > radius
            && span.max_elem() == desired
            && (span.x == span.y || span.min_elem() == radius);
        Self {
            radius,
            span,
            steps,
            unit,
        }
    }

    fn sample(self, points: &mut Vec<Vec2>) {
        let Self {
            radius,
            span,
            steps,
            unit,
        } = self;
        let diagonal = (1. - FRAC_1_SQRT_2) * f64::from(radius);
        let power = |s: f64| {
            if s == f64::from(radius) {
                return 1.;
            }
            let exponent = -LN_2 / (-diagonal / s).ln_1p();
            2. / exponent
        };
        let (sx, sy) = (f64::from(span.x), f64::from(span.y));
        let px = power(sx);
        let py = if sx == sy { px } else { power(sy) };
        let inset =
            |span: f64, t: f64, p: f64| (span * (1. - if p == 1. { t } else { t.powf(p) })) as f32;
        points.resize(steps + 1, Vec2::ZERO);
        points[0] = vec2(span.x, 0.);
        // As in ensureUnitCorner, symmetric corners only need the first
        // half. For a constrained capsule reuse its angles on both axes.
        let mid = steps / 2;
        points[mid] = Vec2::splat(diagonal as f32);
        points[steps] = vec2(0., span.y);
        if unit {
            return UNIT.with_borrow_mut(|cache| {
                let smooth = if px == 1. { py } else { px };
                for (index, sample) in cache.prepare(steps, smooth).iter().enumerate() {
                    let i = index + 1;
                    let axis = |p| {
                        if p == 1. {
                            sample.angle.map(|t| 1. - t)
                        } else {
                            sample.smooth
                        }
                    };
                    let [x, mx] = axis(px).map(|t| (sx * t) as f32);
                    let [my, y] = if sx == sy {
                        [x, mx]
                    } else {
                        axis(py).map(|t| (sy * t) as f32)
                    };
                    points[i] = vec2(x, y);
                    points[steps - i] = vec2(mx, my);
                }
            });
        }
        for i in 1..mid {
            let (sin, cos) = (FRAC_PI_2 * i as f64 / steps as f64).sin_cos();
            let p = vec2(inset(sx, sin, px), inset(sy, cos, py));
            points[i] = p;
            points[steps - i] = if sx == sy {
                vec2(p.y, p.x)
            } else {
                vec2(inset(sx, cos, px), inset(sy, sin, py))
            };
        }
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

/// Hit-test one quadrant using the same cached chords as the painted contour.
/// For a uniform capsule, a pointer down needs neither a new polygon nor a
/// retained set of clipping planes for all four corners.
pub(crate) fn contains_uniform(rect: Rect, point: Pos2, radius: f32, extension: f32) -> bool {
    if !rect.contains(point) || !rect.is_positive() || !rect.is_finite() || !rect.size().is_finite()
    {
        return false;
    }
    let half = rect.size() * 0.5;
    let radius = radius.max(0.).min(half.min_elem());
    let extension = super::sanitize_extension(extension);
    let span = corner_span(radius, half, extension);
    // Test the painted tangents directly to avoid rounding twice when
    // subtracting the screen origin. Both quadrants share a closed seam.
    let near = rect.min + span;
    let mut far = rect.max - span;
    if rect.width() - span.x <= span.x {
        far.x = near.x;
    }
    if rect.height() - span.y <= span.y {
        far.y = near.y;
    }
    let left = point.x < near.x;
    let top = point.y < near.y;
    if (!left && point.x <= far.x) || (!top && point.y <= far.y) {
        return true;
    }
    CORNERS.with_borrow_mut(|cache| {
        let profile = Profile::new(half, radius, extension);
        // Round each sample in screen coordinates just like assemble().
        // Subtracting the origin from a painted vertex cannot recover the
        // original f32 inset. Keep the side tests in f64 as in PreparedClip.
        let mut upper: Option<(f64, f64)> = None;
        let arc = samples(cache, profile);
        for (i, q) in arc.iter().enumerate() {
            let x = if left {
                f64::from(rect.left() + q.x) - f64::from(point.x)
            } else {
                let x = if i == 0 { far.x } else { rect.right() - q.x };
                f64::from(point.x) - f64::from(x)
            };
            let y = if top {
                f64::from(rect.top() + q.y) - f64::from(point.y)
            } else {
                let y = if i + 1 == arc.len() {
                    far.y
                } else {
                    rect.bottom() - q.y
                };
                f64::from(point.y) - f64::from(y)
            };
            if x <= 0. && y <= 0. {
                return true;
            }
            // The arc runs from the top tangent to the side tangent.
            // Screen rounding can put samples inside the convex hull.
            // Keep its steepest ray above the point. A ray below it
            // completes a containing chord iff the cross product is <= 0.
            if x > 0. && y < 0. && upper.is_none_or(|(u, v)| u * y < v * x) {
                upper = Some((x, y));
            } else if x < 0. && y > 0. && upper.is_some_and(|(u, v)| u * y <= v * x) {
                return true;
            }
        }
        false
    })
}

pub(super) fn append_contour(
    out: &mut Vec<Pos2>,
    rect: Rect,
    half: Vec2,
    radii: [f32; 4],
    extension: f32,
) {
    CORNERS.with_borrow_mut(|cache| {
        if radii == [radii[0]; 4] {
            let profile = Profile::new(half, radii[0], extension);
            return assemble(out, rect, [samples(cache, profile); 4]);
        }
        // Acquire at most four profiles in the eight-entry LRU before
        // borrowing their slices. A square join uses only its vertex.
        const { assert!(SLOTS >= 4) };
        const SQUARE: &[Vec2] = &[Vec2::ZERO];
        let profiles = radii.map(|r| {
            (r > 0.).then(|| {
                let profile = Profile::new(half, r, extension);
                samples(cache, profile);
                profile
            })
        });
        let arcs = profiles.map(|profile| match profile {
            None => SQUARE,
            Some(p) => cache
                .iter()
                .find(|c| c.profile == p)
                .unwrap()
                .points
                .as_slice(),
        });
        assemble(out, rect, arcs)
    })
}

// Only the texture mask of a full navigation capsule needs subpixel chords.
// Keep the ordinary profile as a floor and the same bounded corner cache.
pub(crate) fn refine_glass_capsule(out: &mut Vec<Pos2>, rect: Rect, extension: f32, density: f32) {
    let half = rect.size() * 0.5;
    let radius = half.min_elem();
    if !(radius > 0. && density > 0. && density.is_finite()) {
        return;
    }
    let mut profile = Profile::new(half, radius, super::sanitize_extension(extension));
    // At the extended tangent the first arc advances as angle^p along
    // the edge and radius * angle^2 / 2 across it. The peak normal gap
    // from its chord occurs near u=(p/2)^(1/(2-p)) of the angular step.
    // For a circle p=1, giving the usual radius * step^2 / 8 sagitta.
    const TOLERANCE_PX: f64 = 1. / 256.;
    let r = f64::from(radius);
    let inset = (1. - FRAC_1_SQRT_2) * r / f64::from(profile.span.max_elem());
    let p = -2. * (-inset).ln_1p() / LN_2;
    // max(u^p - u^2) on [0,1], evaluated with one power.
    let peak = (1. - 0.5 * p) * (0.5 * p).powf(p / (2. - p));
    let gap = 0.5 * r * f64::from(density) * peak;
    // Round up each half quadrant to preserve the diagonal anchor.
    let segments = (FRAC_PI_2 * 0.5 * (gap / TOLERANCE_PX).sqrt()).ceil() as usize;
    let steps = 2 * segments.min(MAX_STEPS / 2);
    if steps <= profile.steps {
        return;
    }
    profile.steps = steps;
    out.clear();
    CORNERS.with_borrow_mut(|cache| assemble(out, rect, [samples(cache, profile); 4]));
    super::trim_rounded_vertices(out, 0);
}

fn assemble(out: &mut Vec<Pos2>, rect: Rect, [tl, tr, br, bl]: [&[Vec2]; 4]) {
    // SquircleGeometry.addPath emits a straight edge only for a positive
    // local gap. Translating the two ends independently can otherwise open
    // a one-ulp seam. On each closed side keep the sample measured from
    // rect.min, so opposite capsule tips share the same screen coordinate.
    let top = usize::from(rect.width() - tr[0].x <= tl[0].x);
    let bottom = usize::from(rect.width() - br[0].x <= bl[0].x);
    let right = usize::from(rect.height() - br[br.len() - 1].y <= tr[tr.len() - 1].y);
    let left = usize::from(rect.height() - bl[bl.len() - 1].y <= tl[tl.len() - 1].y);
    let tr = &tr[top..];
    let br = &br[bottom..br.len() - right];
    let bl = &bl[..bl.len() - left];
    let first = out.len();
    out.reserve_exact(tl.len() + tr.len() + br.len() + bl.len());
    // Start at the leftmost top tangent. After a deep scroll several
    // samples can round to this y. Re-evaluate in screen coordinates
    // each time, exactly as for a fresh untranslated contour.
    let i = tl
        .iter()
        .take_while(|p| rect.top() + p.y == rect.top())
        .count();
    let top_left = |p: &Vec2| pos2(rect.left() + p.x, rect.top() + p.y);
    out.extend(tl[..i].iter().rev().map(top_left));
    out.extend(
        tr.iter()
            .map(|p| pos2(rect.right() - p.x, rect.top() + p.y)),
    );
    out.extend(
        br.iter()
            .rev()
            .map(|p| pos2(rect.right() - p.x, rect.bottom() - p.y)),
    );
    out.extend(
        bl.iter()
            .map(|p| pos2(rect.left() + p.x, rect.bottom() - p.y)),
    );
    out.extend(tl[i..].iter().rev().map(top_left));
    // When the height is only one floating-point step, the left
    // tangent of the lower corner may also round up to the top edge.
    let out = &mut out[first..];
    if i == tl.len()
        && out.last().is_some_and(|p| p.y == rect.top())
        && let Some(j) = out.iter().rposition(|p| p.y != rect.top())
    {
        out.rotate_left(j + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{squircle_points_with_extension, trim_rounded_vertices};

    #[test]
    fn glass_capsule_uses_physical_curvature_and_preserves_the_regular_profile() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(300., 54.));
        let original = squircle_points_with_extension(rect, 27., 1.);
        let mut previous = 0;
        for density in [0.75, 1., 1.75, 3.] {
            let mut path = original.clone();
            refine_glass_capsule(&mut path, rect, 1., density);
            let steps = (path.len() - 2) / 4;
            assert!(steps > previous && steps.is_multiple_of(2));
            let gap = |n| 27. * f64::from(density) * (1. - (0.5 * FRAC_PI_2 / n as f64).cos());
            assert!(gap(steps) <= 1. / 256. && gap(steps - 2) > 1. / 256.);
            previous = steps;
            assert_eq!(Rect::from_points(&path), rect);
            assert_eq!(squircle_points_with_extension(rect, 27., 1.), original);
        }
        let mut path = original.clone();
        refine_glass_capsule(&mut path, rect, 1., f32::MAX);
        assert_eq!(path.len(), 4 * MAX_STEPS + 2);
    }

    // Reference the original full angle sweep, four writes per sample and
    // post-translation rotation. Do not reuse the optimized sampler here.
    fn fresh(rect: Rect, key: Profile) -> Vec<Pos2> {
        let diagonal = (1. - FRAC_1_SQRT_2) * f64::from(key.radius);
        let inset = |s: f32, t: f64| {
            let s = f64::from(s);
            let exponent = -LN_2 / (-diagonal / s).ln_1p();
            (s * (1. - t.powf(2. / exponent))) as f32
        };
        let mut q = vec![vec2(key.span.x, 0.)];
        for i in 1..key.steps {
            let (s, c) = (FRAC_PI_2 * i as f64 / key.steps as f64).sin_cos();
            q.push(vec2(inset(key.span.x, s), inset(key.span.y, c)));
        }
        q.push(vec2(0., key.span.y));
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
        trim_rounded_vertices(&mut path, 0);
        path
    }

    #[test]
    fn default_axes_match_direct_chords_bit_for_bit_at_every_step_count() {
        let (mut cached, mut direct) = (Vec::new(), Vec::new());
        let mut compare = |radius: f32| {
            let long = 3. * radius;
            for half in [Vec2::splat(long), vec2(long, radius), vec2(radius, long)] {
                let key = Profile::new(half, radius, DEFAULT_EXTENSION);
                assert!(key.unit);
                key.sample(&mut cached);
                Profile { unit: false, ..key }.sample(&mut direct);
                assert_eq!(cached.len(), direct.len());
                for (a, b) in cached.iter().zip(&direct) {
                    assert_eq!(
                        [a.x.to_bits(), a.y.to_bits()],
                        [b.x.to_bits(), b.y.to_bits()],
                        "r={radius}, half={half:?}, steps={}",
                        key.steps
                    );
                }
            }
        };
        for mid in 3..=MAX_STEPS / 2 {
            let r = ((mid as f32 - 0.25) / 1.5).powi(2) / DEFAULT_EXTENSION;
            assert_eq!(
                Profile::new(Vec2::splat(3. * r), r, DEFAULT_EXTENSION).steps,
                2 * mid
            );
            compare(r);
        }
        // Same step count can still give distinct powers after span rounding.
        for i in 128..=768 {
            compare(i as f32 / 16.);
        }
        for radius in [1e-24, 1e30, 20., 21., 20.] {
            compare(radius);
        }
    }

    #[test]
    fn only_default_smooth_axes_and_full_caps_share_the_unit_corner() {
        for (half, extension) in [
            (vec2(20., 20.), 1.1),
            (vec2(80., 20.01), 1.1),
            (vec2(20.01, 80.), 1.1),
            (vec2(21., 21.), 1.1),
            (Vec2::splat(80.), 1.),
            (Vec2::splat(80.), 1.5),
            (vec2(80., 20.), 2.),
        ] {
            assert!(!Profile::new(half, 20., extension).unit);
        }
    }

    #[test]
    fn circle_clip_and_pointer_stay_fixed_while_capsules_change() {
        let circle = Rect::from_min_size(Pos2::ZERO, Vec2::splat(42.));
        let arc = squircle_points_with_extension(circle, 21., 1.);
        // At this pixel center the 14- and 16-chord quadrants disagree.
        let point = pos2(0.5, 16.5);
        assert!(crate::material::clip::PreparedClip::new(&arc).contains(point));
        for extension in [1., 1.1, 1.5, 2.] {
            let actual = squircle_points_with_extension(circle, f32::INFINITY, extension);
            assert_eq!(actual, arc);
            assert!(contains_uniform(circle, point, 21., extension));
        }
        for size in [vec2(126., 42.), vec2(42., 126.)] {
            let bounds = Rect::from_min_size(Pos2::ZERO, size);
            assert_ne!(
                squircle_points_with_extension(bounds, 21., 1.),
                squircle_points_with_extension(bounds, 21., 1.1)
            );
        }
    }

    #[test]
    fn hit_testing_uses_the_translated_hull_even_at_subpixel_sizes() {
        use crate::material::clip::PreparedClip;
        for rect in [
            Rect::from_min_size(pos2(32., 28.), vec2(252., 54.)),
            Rect::from_min_size(pos2(-223.2, 68000.5), vec2(48., 26.)),
            Rect::from_min_size(pos2(-223., 68000.5), vec2(0.5, 2.)),
            Rect::from_min_size(Pos2::ZERO, Vec2::splat(1e-24)),
        ] {
            for radius in [0.01, rect.size().min_elem() * 0.5] {
                for extension in [1., 1.1, 2.] {
                    let path = squircle_points_with_extension(rect, radius, extension);
                    let clip = PreparedClip::new(&path);
                    let check = |p| {
                        assert_eq!(
                            contains_uniform(rect, p, radius, extension),
                            clip.contains(p),
                            "{rect:?}, radius={radius}, extension={extension}, p={p:?}"
                        )
                    };
                    for p in path {
                        check(p);
                    }
                    for i in 0..=8 {
                        for j in 0..=8 {
                            check(rect.min + rect.size() * vec2(i as f32 / 8., j as f32 / 8.));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn shared_tangents_are_translated_once_for_capsules_and_circles() {
        use crate::material::clip::PreparedClip;
        for origin in [pos2(0.1, 0.1), pos2(-0.1, -0.1)] {
            for size in [vec2(12., 40.), vec2(40., 12.), Vec2::splat(12.)] {
                let rect = Rect::from_min_size(origin, size);
                let near = rect.min + Vec2::splat(6.);
                let far = rect.max - Vec2::splat(6.);
                for extension in [1., 1.1, 2.] {
                    let path = squircle_points_with_extension(rect, 6., extension);
                    let clip = PreparedClip::new(&path);
                    let check = |p: Pos2, other: Pos2| {
                        assert_ne!(p, other);
                        assert!(path.contains(&p) && !path.contains(&other));
                        assert!(contains_uniform(rect, p, 6., extension) && clip.contains(p));
                        assert!(
                            !contains_uniform(rect, other, 6., extension) && !clip.contains(other)
                        );
                    };
                    if size.x == 12. {
                        for y in [rect.top(), rect.bottom()] {
                            check(pos2(near.x, y), pos2(far.x, y));
                        }
                    }
                    if size.y == 12. {
                        for x in [rect.left(), rect.right()] {
                            check(pos2(x, near.y), pos2(x, far.y));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn touching_corners_leave_real_short_edges_and_flat_contours_intact() {
        use crate::geometry::squircle_points_with_corners;
        // Maximum-resolution top arcs meet while the lower corners differ.
        let dense = Rect::from_min_size(pos2(0.4, 0.), vec2(8192., 12288.));
        let path = squircle_points_with_corners(dense, [4096., 4096., 0., 3.], 1.1);
        assert_eq!(path[0], pos2(dense.left() + 4096., 0.));
        assert!(path[1].y > 0. && path.contains(&dense.right_bottom()));

        let rect = Rect::from_min_size(Pos2::ZERO, vec2(12_f32.next_up(), 40.));
        let path = squircle_points_with_corners(rect, [6., 6., 0., 0.], 1.1);
        assert_eq!(path[0], pos2(6., 0.));
        assert_eq!(path[1], pos2(rect.width() - 6., 0.));
        assert!(path[0].x < path[1].x);

        let z = 68_000.5_f32;
        for rect in [
            Rect::from_min_max(pos2(0.1, z), pos2(73., z.next_up())),
            Rect::from_min_max(pos2(z, 0.1), pos2(z.next_up(), 73.)),
        ] {
            let path = squircle_points_with_extension(rect, f32::INFINITY, 1.1);
            assert_eq!(path.len(), 4);
            assert_eq!(Rect::from_points(&path), rect);
            for i in 0..4 {
                let a = path[(i + 1) % 4] - path[i];
                let b = path[(i + 2) % 4] - path[(i + 1) % 4];
                assert!(a.x * b.y > a.y * b.x);
            }
        }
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
