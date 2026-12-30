// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from MaterialAgsl.kt, GlassOverlays.kt and SquircleGeometry.kt (Apache-2.0).

use super::super::GlassShape;
use egui::{Vec2, vec2};
use std::f32::consts::{FRAC_1_SQRT_2, LN_2};

#[derive(Clone, Copy, Debug)]
struct Corner {
    radius: f32,
    span: Vec2,
    half_excess: Vec2,
}

impl Corner {
    fn new(radius: f32, half: Vec2, extension: f32) -> Self {
        // Each axis may independently run out of room at a capsule tip.
        let span = crate::geometry::corner_span(radius, half, extension);
        let exponent = |length: f32| {
            if radius <= 0.0 || length <= radius {
                return 0.0;
            }
            let scale = length / radius;
            let diagonal = (1.0 - FRAC_1_SQRT_2) / scale;
            (-0.5 * LN_2 / (-diagonal).ln_1p() - 1.0).max(0.0)
        };
        Self {
            radius,
            span,
            half_excess: vec2(exponent(span.x), exponent(span.y)),
        }
    }

    fn distance(self, edge: Vec2) -> f32 {
        let mut outline = -edge.min_elem();
        if edge.x >= self.span.x || edge.y >= self.span.y {
            return outline;
        }
        if edge.max_elem() < 0.0 {
            outline = edge.length();
        }
        if self.span.x <= 0.0 {
            return outline;
        }
        // The linear continuation beyond a side preserves both the value
        // and the slope of each term before radial normalization.
        let q = Vec2::splat(1.0) - edge.max(Vec2::ZERO) / self.span;
        let power = vec2(
            q.x.max(1e-10).powf(self.half_excess.x),
            q.y.max(1e-10).powf(self.half_excess.y),
        );
        let slope = (Vec2::splat(1.0) + self.half_excess) * power / self.span;
        let terms = q * power + (-edge).max(Vec2::ZERO) * slope;
        let radial = terms.length();
        if radial == 0.0 {
            return outline;
        }
        let distance = (radial - 1.0) / ((terms / radial) * slope).length();
        distance.max(outline)
    }
}

/// Resolved glass silhouette shared with the software refraction pass.
/// Coordinates are measured in layer pixels from the panel's top-left.
/// Create once per panel with [GlassShape::silhouette].
#[derive(Clone, Debug)]
pub struct GlassSilhouette {
    pub(super) size: Vec2,
    corners: [Corner; 4],
    smooth: bool,
}

impl GlassShape {
    /// Resolve this shape for a custom material renderer or hit test.
    /// Pass the panel size in points and the layer's texels per point.
    /// Returns `None` for a nonpositive or nonfinite size or scale.
    ///
    /// ```
    /// use egui::vec2;
    /// use miuix::GlassShape;
    /// let field = GlassShape::CAPSULE.silhouette(vec2(80., 32.), false, 1.5).unwrap();
    /// assert!(field.distance(vec2(60., 24.)) < 0.);
    /// assert!(field.distance(vec2(0., 0.)) > 0.);
    /// ```
    pub fn silhouette(
        self,
        size: Vec2,
        rtl: bool,
        pixels_per_point: f32,
    ) -> Option<GlassSilhouette> {
        let pixels = size * pixels_per_point;
        if !pixels.is_finite() || pixels.min_elem() <= 0.0 || pixels_per_point <= 0.0 {
            return None;
        }
        Some(GlassSilhouette::new(self, size, rtl, pixels_per_point))
    }
}

impl GlassSilhouette {
    pub(super) fn new(shape: GlassShape, size: Vec2, rtl: bool, density: f32) -> Self {
        let radii = shape.radii(size, rtl);
        let smooth =
            shape.extension > 1.0 && radii.iter().any(|&r| r > 0.0 && r < size.max_elem() * 0.5);
        let size = size * density;
        Self {
            size,
            corners: radii.map(|r| Corner::new(r * density, size * 0.5, shape.extension)),
            smooth,
        }
    }

    /// The panel size in layer pixels.
    pub fn size(&self) -> Vec2 {
        self.size
    }

    /// Uniforms for the glass profile in `MaterialAgsl.GlassSilhouetteSdf`.
    /// Row 0 packs `in_size.xy`, `in_smoothing` and zero. Row 1 holds
    /// `in_radii` in clockwise order from the physical top left.
    /// Rows 2–5 use that same order, each with the corner's width, height
    /// and two exponent excesses. The shader halves those excesses.
    /// Circular profiles ignore the last four rows, which are zeroed.
    pub fn shader_uniforms(&self) -> [[f32; 4]; 6] {
        let mut rows = [[0.0; 4]; 6];
        rows[0] = [
            self.size.x,
            self.size.y,
            if self.smooth { 1.0 } else { 0.0 },
            0.0,
        ];
        rows[1] = self.corners.map(|corner| corner.radius);
        if self.smooth {
            for (row, corner) in rows[2..].iter_mut().zip(self.corners) {
                let excess = corner.half_excess * 2.0;
                *row = [corner.span.x, corner.span.y, excess.x, excess.y];
            }
        }
        rows
    }

    /// Signed distance in layer pixels. Negative inside, positive outside.
    /// Smoothed corners use the same approximation as the refraction pass.
    pub fn distance(&self, local: Vec2) -> f32 {
        let edge = local.min(self.size - local);
        let right = local.x >= self.size.x * 0.5;
        let index = if local.y < self.size.y * 0.5 {
            usize::from(right)
        } else {
            3 - usize::from(right)
        };
        let corner = self.corners[index];
        if self.smooth {
            return corner.distance(edge);
        }
        let q = Vec2::splat(corner.radius) - edge;
        q.max_elem().min(0.0) + q.max(Vec2::ZERO).length() - corner.radius
    }

    /// Outward normal using samples half a pixel on either side of each
    /// axis. Returns the zero vector where the gradient vanishes.
    pub fn gradient(&self, local: Vec2) -> Vec2 {
        let diff = |axis| self.distance(local + axis) - self.distance(local - axis);
        let gradient = vec2(diff(vec2(0.5, 0.0)), diff(vec2(0.0, 0.5)));
        if gradient.length_sq() < 1e-8 {
            Vec2::ZERO
        } else {
            gradient.normalized()
        }
    }
}

fn smooth5(x: f32) -> f32 {
    let t = 0.5 + 0.5 * x;
    let value = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    (value - 0.5) * 2.0
}

// The caller supplies a normalized, nonnegative depth.
pub(super) fn edge_curve(depth: f32, power: f32) -> f32 {
    if depth >= 0.85 {
        return 1.0;
    }
    1.0 - (1.0 - smooth5(depth.sqrt())).max(0.0).powf(power)
}

pub(super) fn edge_slope(depth: f32, power: f32) -> f32 {
    if depth >= 0.85 {
        return 0.0;
    }
    let t = depth.max(1e-6).sqrt();
    let u = 0.5 + t * 0.5;
    let slope = 15.0 * u * u * (u - 1.0) * (u - 1.0) / t;
    power * (1.0 - smooth5(t)).max(0.0).powf(power - 1.0) * slope
}
