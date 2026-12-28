// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavOutlineMorph.kt and NavSourceOutline.kt in compose-miuix-ui
// (Apache-2.0).

//! Source-preserving outlines for a shared-element navigation transition.

use super::{NavExpandFrame, nav_expand_fraction};
use crate::geometry::{DEFAULT_EXTENSION, squircle_points_with_extension};
use egui::{Pos2, Rect, Vec2, lerp, vec2};
use std::{f64::consts::TAU, sync::LazyLock};

mod concave;
#[cfg(test)]
mod projection_tests;
#[cfg(test)]
mod tests;

const PLANES: usize = 64;
type Supports = [f32; PLANES];

static NORMALS: LazyLock<[Vec2; PLANES]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let (y, x) = (TAU * i as f64 / PLANES as f64).sin_cos();
        let snap = |v: f64| if v.abs() < 1e-12 { 0. } else { v as f32 };
        vec2(snap(x), snap(y))
    })
});

/// The source's physical outline, independent of text direction.
#[derive(Clone, Debug, PartialEq)]
pub enum NavSourceShape {
    /// Top left, top right, bottom right, bottom left in logical points.
    Corners([f32; 4]),
    /// Compose CircleShape, a capsule when applied to a non-square box.
    Circle,
    /// A single ordered contour in the unit square, in either winding.
    /// A concave contour must have a point from which all edges are visible.
    Polygon(Vec<Pos2>),
}

// One expansion is normally visible per host. Keep at most one source per
// context and let egui discard it after one unused pass. Larger user paths
// still use the exact same geometry, without retaining a copy of their points.
const MAX_CACHED_POINTS: usize = PLANES * 2;

#[derive(Default)]
struct ProjectionCache {
    entry: Option<Box<CachedSource>>,
    used: bool,
}

impl egui::cache::CacheTrait for ProjectionCache {
    fn update(&mut self) {
        if !std::mem::take(&mut self.used) {
            self.entry = None;
        }
    }

    fn len(&self) -> usize {
        usize::from(self.entry.is_some())
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

struct CachedSource {
    shape: NavSourceShape,
    size: Vec2,
    squircle: bool,
    projection: Projection,
}

struct Projection {
    polygon: Vec<Pos2>,
    kernel: Option<Pos2>,
    full: Supports,
    coverage: Option<Coverage>,
}

struct Coverage {
    clip: Rect,
    points: Vec<Pos2>,
    supports: Supports,
}

impl ProjectionCache {
    fn get(
        &mut self,
        shape: &NavSourceShape,
        size: Vec2,
        squircle: bool,
    ) -> Option<&mut Projection> {
        if self
            .entry
            .as_ref()
            .is_none_or(|e| e.size != size || e.squircle != squircle || e.shape != *shape)
        {
            let projection = Projection::new(shape, size, squircle)?;
            self.entry = Some(Box::new(CachedSource {
                shape: shape.clone(),
                size,
                squircle,
                projection,
            }));
        }
        self.used = true;
        Some(&mut self.entry.as_mut()?.projection)
    }
}

impl Projection {
    fn new(shape: &NavSourceShape, size: Vec2, squircle: bool) -> Option<Self> {
        let mut polygon = Vec::new();
        let mut kernel = None;
        if let NavSourceShape::Polygon(_) = shape {
            polygon = shape.outline(Rect::from_min_size(Pos2::ZERO, size), false);
            if polygon.is_empty() {
                return None;
            }
            if !concave::convex(&polygon) {
                kernel = Some(concave::kernel(&polygon)?);
            }
        }
        #[cfg(test)]
        projection_tests::record_full();
        let full = NORMALS.map(|n| shape.source_support(&polygon, size, squircle, n));
        Some(Self {
            polygon,
            kernel,
            full,
            coverage: None,
        })
    }

    // Ancestor clipping can move independently of the source. Intersect the
    // enclosing planes and project the visible polygon only when it changes.
    fn update_clip(&mut self, clip: Option<Rect>) {
        if self.coverage.as_ref().map(|c| c.clip) == clip {
            return;
        }
        self.coverage = clip.map(|clip| {
            #[cfg(test)]
            projection_tests::record_clip();
            let points = clip_all(rectangle(clip), &self.full);
            let supports = NORMALS.map(|n| support(&points, n));
            Coverage {
                clip,
                points,
                supports,
            }
        });
    }
}

impl NavSourceShape {
    fn source_support(&self, polygon: &[Pos2], size: Vec2, squircle: bool, n: Vec2) -> f32 {
        match self {
            Self::Polygon(_) => support(polygon, n),
            Self::Circle => {
                let radius = size.min_elem() * 0.5;
                box_support(size, n) - corner_gap(size, n, radius, false)
            }
            Self::Corners(radii) => {
                let corner = match (n.x > 0., n.y > 0.) {
                    (false, false) => 0,
                    (true, false) => 1,
                    (true, true) => 2,
                    (false, true) => 3,
                };
                box_support(size, n) - corner_gap(size, n, radii[corner], squircle)
            }
        }
    }

    /// Resolve the source's outline in window coordinates, without a repeated
    /// closing vertex. Concave polygons require a concave-capable fill.
    pub fn outline(&self, rect: Rect, squircle: bool) -> Vec<Pos2> {
        if !valid(rect) {
            return Vec::new();
        }
        let half = rect.size().min_elem() * 0.5;
        match self {
            Self::Corners(corners) => {
                let [tl, tr, br, bl] = corners.map(|r| r.max(0.).min(half));
                crate::GlassShape::corners(tl, tr, br, bl)
                    .absolute()
                    .extension(extension(squircle))
                    .contour(rect, false)
            }
            Self::Circle => squircle_points_with_extension(rect, half, 1.),
            Self::Polygon(points) => {
                let mut path = Vec::with_capacity(points.len());
                for &p in points {
                    if !p.is_finite() || !(0.0..=1.0).contains(&p.x) || !(0.0..=1.0).contains(&p.y)
                    {
                        return Vec::new();
                    }
                    path.push(rect.min + p.to_vec2() * rect.size());
                }
                clean(&mut path);
                if path.len() < 3 || concave::area(&path) == 0. {
                    path.clear();
                }
                path
            }
        }
    }

    /// Window-space clip for this frame. The page transform already belongs
    /// to the content, so the returned vertices must not be scaled again.
    pub fn morph(
        &self,
        frame: &NavExpandFrame,
        squircle: bool,
        pixels_per_point: f32,
    ) -> Vec<Pos2> {
        self.morph_with(frame, squircle, pixels_per_point, None)
    }

    pub(super) fn morph_cached(
        &self,
        ctx: &egui::Context,
        frame: &NavExpandFrame,
        squircle: bool,
        pixels_per_point: f32,
    ) -> Vec<Pos2> {
        if matches!(self, Self::Polygon(points) if points.len() > MAX_CACHED_POINTS) {
            return self.morph(frame, squircle, pixels_per_point);
        }
        // Move the single slot out while doing geometry. No tessellation or
        // support computation runs under egui's context lock.
        let mut cache = ctx.memory_mut(|m| std::mem::take(m.caches.cache::<ProjectionCache>()));
        let path = self.morph_with(frame, squircle, pixels_per_point, Some(&mut cache));
        // A clipped rectangle normally has at most PLANES + 4 vertices.
        // Bound even anomalous allocations without truncating the drawn path.
        if cache
            .entry
            .as_ref()
            .and_then(|e| e.projection.coverage.as_ref())
            .is_some_and(|c| c.points.capacity() > MAX_CACHED_POINTS)
        {
            cache.entry = None;
        }
        ctx.memory_mut(|m| *m.caches.cache::<ProjectionCache>() = cache);
        path
    }

    fn morph_with(
        &self,
        frame: &NavExpandFrame,
        squircle: bool,
        pixels_per_point: f32,
        cache: Option<&mut ProjectionCache>,
    ) -> Vec<Pos2> {
        if !valid(frame.bounds) {
            return Vec::new();
        }
        let size = frame.bounds.size();
        let fraction = frame.source_fraction;
        let radius = if fraction < 1. {
            frame.moving_radius
        } else {
            frame.corner_radius
        };
        let extension = extension(squircle);
        let round = |r| squircle_points_with_extension(frame.bounds, r, extension);
        let Some(source) = frame.source_bounds.filter(|r| valid(*r)) else {
            return round(radius);
        };
        if !valid(frame.origin) {
            return round(radius);
        }
        if fraction <= 0. && !matches!(self, Self::Polygon(_)) {
            return self.outline(source, squircle);
        }
        let mut fresh;
        let projection = match cache {
            Some(cache) => cache.get(self, source.size(), squircle),
            None => {
                fresh = Projection::new(self, source.size(), squircle);
                fresh.as_mut()
            }
        };
        let Some(projection) = projection else {
            return round(radius);
        };
        if fraction <= 0. {
            return self.outline(source, squircle);
        }

        let clip = frame.origin.translate(-source.min.to_vec2());
        projection.update_clip((frame.origin != source).then_some(clip));
        let coverage = projection.coverage.as_ref();
        if coverage.is_some_and(|c| c.points.is_empty()) {
            return round(radius);
        }
        let support_limits = coverage.map_or(&projection.full, |c| &c.supports);

        // Translation, reveal scaling and pixel clearance remain frame-local.
        let offset = source.min - frame.bounds.min;
        let target = radius.min(size.min_elem() / (2. * extension));
        let pixel = if pixels_per_point.is_finite() && pixels_per_point > 0. {
            1. / pixels_per_point
        } else {
            1.
        };
        let mut corner_scale = 1_f32;
        let mut limits = [0.; PLANES];
        for (i, &n) in NORMALS.iter().enumerate() {
            let page = box_support(size, n);
            let source_gap = if fraction < 1. {
                let projected = match coverage {
                    Some(c) => {
                        let axis = n * (size / clip.size());
                        support(&c.points, axis) - clip.min.to_vec2().dot(axis)
                    }
                    None => self.source_support(
                        &projection.polygon,
                        source.size(),
                        squircle,
                        n * (size / source.size()),
                    ),
                };
                (page - projected).max(0.)
            } else {
                0.
            };
            let page_gap = if squircle {
                SQUIRCLE_GAPS[i]
            } else {
                (n.x.abs() + n.y.abs() - 1.).max(0.)
            };
            let gap = lerp(source_gap..=page_gap * target, fraction);
            limits[i] = gap;
            if gap > 0. {
                let source_limit = offset.dot(n) + support_limits[i];
                // Fit a single corner scale in every direction. Reserve up to
                // one physical pixel for the source's antialiased edge.
                let clearance = (page - source_limit - fraction * pixel).max(0.);
                corner_scale = corner_scale.min(clearance / gap);
            }
        }
        if fraction >= 1. {
            return round(target * corner_scale);
        }
        for (limit, &n) in limits.iter_mut().zip(NORMALS.iter()) {
            *limit = box_support(size, n) - *limit * corner_scale;
        }
        let fill = nav_expand_fraction(frame.progress, 0., 0.18);
        let seed = if let Some(center) = projection.kernel.filter(|_| fill < 1.) {
            concave::expand(&projection.polygon, center, offset, &limits, fill)
        } else {
            rectangle(Rect::from_min_size(Pos2::ZERO, size))
        };
        let mut path = clip_all(seed, &limits);
        for p in &mut path {
            *p += frame.bounds.min.to_vec2();
        }
        clean(&mut path);
        path
    }
}

fn extension(squircle: bool) -> f32 {
    if squircle { DEFAULT_EXTENSION } else { 1. }
}

fn valid(rect: Rect) -> bool {
    rect.is_finite() && rect.is_positive() && rect.size().is_finite()
}

fn rectangle(rect: Rect) -> Vec<Pos2> {
    vec![
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ]
}

fn support(points: &[Pos2], n: Vec2) -> f32 {
    points
        .iter()
        .map(|p| p.to_vec2().dot(n))
        .fold(f32::NEG_INFINITY, f32::max)
}

fn box_support(size: Vec2, n: Vec2) -> f32 {
    size.x * n.x.max(0.) + size.y * n.y.max(0.)
}

static SQUIRCLE_GAPS: LazyLock<Supports> =
    LazyLock::new(|| NORMALS.map(|n| corner_gap(Vec2::splat(2. * DEFAULT_EXTENSION), n, 1., true)));

/// Distance along the projected normal from the rectangular corner to the
/// actual curve. Use the same superellipse as geometry::squircle_points.
/// Evaluating its support directly avoids missing extrema between draw vertices.
fn corner_gap(size: Vec2, normal: Vec2, radius: f32, squircle: bool) -> f32 {
    let r = radius.max(0.).min(size.min_elem() * 0.5);
    let n = normal.abs();
    if r == 0. || n.x == 0. || n.y == 0. {
        return 0.;
    }
    if !squircle {
        return (n.x + n.y - n.length()).max(0.) * r;
    }
    let axis = |side: f32, weight: f32| {
        let span = (r * DEFAULT_EXTENSION).min(r + 0.5 * (side * 0.5 - r)) as f64;
        let diagonal = (1. - std::f64::consts::FRAC_1_SQRT_2) * r as f64;
        let inverse_exponent = -(-diagonal / span).ln_1p() / std::f64::consts::LN_2;
        (span * weight as f64, inverse_exponent)
    };
    let (x, a) = axis(size.x, n.x);
    let (y, b) = axis(size.y, n.y);
    let support = if a == b {
        // Dual norm of a symmetric superellipse.
        let q = 1. / (1. - a);
        (x.powf(q) + y.powf(q)).powf(1. / q)
    } else {
        // Capsules can have different tangent spans on the two axes.
        // Maximize x*t^a + y*(1-t)^b using its decreasing derivative.
        let (mut lo, mut hi) = (0_f64, 1_f64);
        for _ in 0..24 {
            let t = (lo + hi) * 0.5;
            if x * a * t.powf(a - 1.) > y * b * (1. - t).powf(b - 1.) {
                lo = t;
            } else {
                hi = t;
            }
        }
        let t = (lo + hi) * 0.5;
        x * t.powf(a) + y * (1. - t).powf(b)
    };
    (x + y - support).max(0.) as f32
}

fn clean(points: &mut Vec<Pos2>) {
    points.dedup();
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
}

fn clip_all(mut points: Vec<Pos2>, limits: &Supports) -> Vec<Pos2> {
    let mut scratch = Vec::with_capacity(points.len() + PLANES);
    for (&normal, &limit) in NORMALS.iter().zip(limits) {
        if points.is_empty() {
            break;
        }
        clip_plane(&points, &mut scratch, normal, limit);
        std::mem::swap(&mut points, &mut scratch);
    }
    clean(&mut points);
    points
}

/// Sutherland-Hodgman clipping against dot(point, normal) <= limit.
fn clip_plane(points: &[Pos2], out: &mut Vec<Pos2>, normal: Vec2, limit: f32) {
    out.clear();
    let Some(&last) = points.last() else {
        return;
    };
    let mut a = last;
    let mut da = a.to_vec2().dot(normal) - limit;
    for &b in points {
        let db = b.to_vec2().dot(normal) - limit;
        if (da < 0. && db > 0.) || (da > 0. && db < 0.) {
            out.push(a + (b - a) * (da / (da - db)));
        }
        if db <= 0. {
            out.push(b);
        }
        (a, da) = (b, db);
    }
}
