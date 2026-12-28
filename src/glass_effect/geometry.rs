// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassShape.kt, GlassShadow.kt and GlassShaderCore.kt (Apache-2.0).

use crate::geometry::{DEFAULT_EXTENSION, squircle_points_with_extension};
use egui::{Color32, Mesh, Pos2, Rect, Ui, Vec2, vec2};

/// The corners are ordered top-start, top-end, bottom-end, bottom-start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassShape {
    corners: [f32; 4],
    pub(super) extension: f32,
    absolute: bool,
}

impl Default for GlassShape {
    fn default() -> Self {
        Self::new(24.0)
    }
}

impl GlassShape {
    pub const CAPSULE: Self = Self::new(f32::INFINITY);
    pub const RECTANGLE: Self = Self::new(0.0);

    pub const fn new(radius: f32) -> Self {
        Self::corners(radius, radius, radius, radius)
    }

    pub const fn corners(top_start: f32, top_end: f32, bottom_end: f32, bottom_start: f32) -> Self {
        Self {
            corners: [top_start, top_end, bottom_end, bottom_start],
            extension: DEFAULT_EXTENSION,
            absolute: false,
        }
    }

    /// Use physical left and right corners even in a right-to-left layout.
    pub fn absolute(mut self) -> Self {
        self.absolute = true;
        self
    }

    /// Set the corner span from 1 (circular arcs) to 2. The default is 1.1.
    pub fn extension(mut self, extension: f32) -> Self {
        self.extension = if extension.is_nan() {
            DEFAULT_EXTENSION
        } else {
            extension.clamp(1.0, 2.0)
        };
        self
    }

    pub(super) fn radii(self, size: Vec2, rtl: bool) -> [f32; 4] {
        let span = size.min_elem();
        let half = span * 0.5;
        // CornerBasedShape scales vertical pairs before GlassShape caps
        // individual radii. Handle infinite capsule sizes without inf / inf.
        let pair = |a: f32, b: f32| {
            let radii = [a.max(0.0), b.max(0.0)];
            if radii.iter().any(|v| v.is_infinite()) {
                return radii.map(|r| if r.is_infinite() { half } else { 0.0 });
            }
            let sum = radii[0] as f64 + radii[1] as f64;
            let scale = (span as f64 / sum).min(1.0);
            radii.map(|r| ((r as f64 * scale) as f32).min(half))
        };
        let [a, b, c, d] = self.corners;
        let [a, d] = pair(a, d);
        let [b, c] = pair(b, c);
        if rtl && !self.absolute {
            [b, a, d, c]
        } else {
            [a, b, c, d]
        }
    }

    /// The clockwise path shared by the material, lighting and shadow.
    pub fn contour(self, rect: Rect, rtl: bool) -> Vec<Pos2> {
        if !rect.is_positive() || !rect.is_finite() || !rect.size().is_finite() {
            return vec![];
        }
        let [tl, tr, br, bl] = self.radii(rect.size(), rtl);
        if tl == tr && tl == br && tl == bl {
            return squircle_points_with_extension(rect, tl, self.extension);
        }
        // Reflect one quadrant of the shared squircle geometry per corner.
        // Each quadrant keeps the same independent X/Y span limits.
        let center = rect.center();
        let mut path = Vec::new();
        for (corner, radius) in [tr, br, bl, tl].into_iter().enumerate() {
            let mut arc = squircle_points_with_extension(rect, radius, self.extension);
            arc.retain(|p| p.x >= center.x && p.y <= center.y);
            if corner == 1 || corner == 3 {
                arc.reverse();
            }
            for mut p in arc {
                if corner >= 2 {
                    p.x = rect.left() + (rect.right() - p.x);
                }
                if corner == 1 || corner == 2 {
                    p.y = rect.bottom() - (p.y - rect.top());
                }
                path.push(p);
            }
        }
        path.dedup();
        if path.first() == path.last() {
            path.pop();
        }
        path
    }
}

/// Shadow offsets and reach use the upstream 3-pixels-per-point design units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassShadow {
    pub color: Color32,
    pub offset: Vec2,
    pub radius: f32,
    pub dispersion: f32,
}

impl GlassShadow {
    pub const LOW: Self = Self::preset(0.0, 44.0);
    pub const REGULAR: Self = Self::preset(2.0, 64.0);
    pub const HIGH: Self = Self::preset(4.0, 80.0);
    pub const EXTRA_HIGH: Self = Self::preset(70.0, 96.0);
    pub const FLOAT: Self = Self::preset(0.0, 24.0);

    const fn preset(y: f32, radius: f32) -> Self {
        Self {
            color: Color32::from_black_alpha(13),
            offset: vec2(0.0, y),
            radius,
            dispersion: 0.5,
        }
    }

    pub(crate) fn mesh(self, points: &[Pos2], density: f32, alpha: f32) -> Mesh {
        self.build_mesh(points, density, alpha, true)
    }

    /// Outside rings only. For a zero-offset shadow this can be painted
    /// after the backdrop has been sampled without darkening its interior.
    pub(crate) fn hollow_mesh(self, points: &[Pos2], density: f32, alpha: f32) -> Mesh {
        self.build_mesh(points, density, alpha, false)
    }

    fn build_mesh(self, points: &[Pos2], density: f32, alpha: f32, fill: bool) -> Mesh {
        let mut mesh = Mesh::default();
        if points.len() < 3
            || !self.offset.is_finite()
            || !self.radius.is_finite()
            || self.color.a() == 0
        {
            return mesh;
        }
        let offset = self.offset / 3.0;
        let reach = (self.radius / 3.0).max(1.0 / density);
        let exponent = 1.0 / self.dispersion.max(0.05);
        const STEPS: usize = 8;
        let samples = std::array::from_fn::<_, { STEPS + 1 }, _>(|i| {
            let t = i as f32 / STEPS as f32;
            (
                reach * t,
                self.color.gamma_multiply(alpha * (1.0 - t).powf(exponent)),
            )
        });
        // The offset silhouette is solid inside. Rounded joins outside sharp
        // vertices keep the distance field continuous around square corners.
        let count = points.len();
        for (i, &point) in points.iter().enumerate() {
            let a = (point - points[(i + count - 1) % count])
                .normalized()
                .rot90();
            let b = (points[(i + 1) % count] - point).normalized().rot90();
            let angle = a.dot(b).clamp(-1.0, 1.0).acos();
            let steps = (angle / 0.2).floor() as usize;
            for j in 0..=steps {
                let t = if steps == 0 {
                    0.5
                } else {
                    j as f32 / steps as f32
                };
                let normal = (a * (1.0 - t) + b * t).normalized();
                for (distance, color) in samples {
                    mesh.colored_vertex(point + offset + normal * distance, color);
                }
            }
        }
        connect_rings(&mut mesh, STEPS + 1, fill);
        mesh
    }
}

// Join successive distance samples along the same contour, including its seam.
pub(super) fn connect_rings(mesh: &mut Mesh, stride: usize, fill: bool) {
    let n = mesh.vertices.len() / stride;
    mesh.reserve_triangles(n * stride * 2);
    for i in 0..n {
        let a = (i * stride) as u32;
        let b = (((i + 1) % n) * stride) as u32;
        if fill && i > 0 && i + 1 < n {
            mesh.add_triangle(0, a, b);
        }
        for j in 1..stride as u32 {
            mesh.add_triangle(a + j - 1, b + j - 1, b + j);
            mesh.add_triangle(a + j - 1, b + j, a + j);
        }
    }
}

/// Cast a shadow behind an existing rectangle without allocating any space.
/// Pass `None` as the shadow to skip it.
pub fn glass_shadow(
    ui: &Ui,
    rect: Rect,
    shape: GlassShape,
    shadow: impl Into<Option<GlassShadow>>,
    alpha: f32,
) {
    let Some(shadow) = shadow.into() else { return };
    if !alpha.is_finite() || alpha <= 0.0 || !ui.is_visible() {
        return;
    }
    let bounds = rect
        .translate(shadow.offset / 3.0)
        .expand((shadow.radius / 3.0).max(1.0 / ui.pixels_per_point()));
    if !ui.is_rect_visible(bounds) {
        return;
    }
    let points = shape.contour(rect, ui.layout().prefer_right_to_left());
    let mesh = shadow.mesh(&points, ui.pixels_per_point(), alpha.min(1.0));
    if !mesh.vertices.is_empty() {
        ui.painter().add(mesh);
    }
}
