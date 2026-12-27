// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from EdgeStroke.kt, EdgeStrokeShader.kt, MaterialAgsl.kt and
// GlassShaderCore.kt (Apache-2.0). Sample the shader profiles on contour rings.

use super::geometry::connect_rings;
use egui::{Color32, Mesh, Pos2, Rect, Vec2, vec2};

/// Directional light relative to the material's reference point (0.5, 0.7).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeLightSource {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub intensity: f32,
    pub color: Color32,
}

impl EdgeLightSource {
    pub const fn new(x: f32, y: f32, z: f32, intensity: f32) -> Self {
        Self {
            x,
            y,
            z,
            intensity,
            color: Color32::WHITE,
        }
    }

    fn strength(self, normal: Vec2, z: f32, peak: EdgePeak, sign: f32) -> f32 {
        let axis = vec2(self.x - 0.5, self.y - 0.7);
        let length = (axis.length_sq() + self.z * self.z).sqrt().max(1e-6);
        let projected = normal.dot(axis) / length;
        let gate = match peak {
            EdgePeak::Dual => return projected.powi(2) * self.intensity.max(0.0),
            EdgePeak::Vertical => sign * normal.y,
            EdgePeak::Axial => {
                let dir = if axis.length() > 0.001 {
                    axis.normalized()
                } else {
                    vec2(0.0, sign)
                };
                normal.dot(dir).max(0.0)
            }
        };
        let lit = ((projected + z * self.z / length) * gate).clamp(0.0, 1.0);
        lit * lit * self.intensity.max(0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgePeak {
    /// Primary light above, secondary below.
    Vertical,
    /// Each lit arc follows the corresponding light.
    Axial,
    /// Two opposite peaks for each light.
    Dual,
}

/// Additive illuminated stroke. Width and bevel are in logical points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeStroke {
    pub width: f32,
    pub bevel: f32,
    pub color: Color32,
    pub primary: EdgeLightSource,
    pub secondary: EdgeLightSource,
    pub peak: EdgePeak,
}

impl EdgeStroke {
    pub fn middle(dark: bool) -> Self {
        Self {
            width: 0.8,
            bevel: 1.2,
            color: Color32::from_white_alpha(26),
            primary: EdgeLightSource::new(0.2, 0.5, 0.0, if dark { 0.4 } else { 0.5 }),
            secondary: EdgeLightSource::new(0.7, 0.8, 0.0, if dark { 0.2 } else { 0.3 }),
            peak: EdgePeak::Vertical,
        }
    }

    pub fn small(dark: bool) -> Self {
        let (z, intensity) = if dark { (-0.36, 0.25) } else { (-0.5, 0.35) };
        Self {
            color: Color32::from_white_alpha(13),
            primary: EdgeLightSource::new(0.2, 0.5, 0.0, 0.6),
            secondary: EdgeLightSource::new(0.5, 0.95, z, intensity),
            ..Self::middle(dark)
        }
    }

    pub fn big(dark: bool) -> Self {
        Self {
            primary: EdgeLightSource::new(0.2, 0.5, 0.0, if dark { 0.4 } else { 0.6 }),
            secondary: EdgeLightSource::new(0.5, 0.9, -0.5, if dark { 0.01 } else { 0.05 }),
            ..Self::middle(dark)
        }
    }

    fn at(self, normal: Vec2, d: f32) -> [f32; 3] {
        let band = smooth(d + self.width).powi(2);
        let depth = smooth(1.0 + d / self.bevel);
        let xy = (self.bevel + d).max(0.0);
        let z = -(self.bevel.powi(2) - depth.powi(2)).max(0.0).sqrt();
        let len = xy.hypot(z).max(1e-6);
        let n = normal * (xy / len);
        let a = self.primary.strength(n, z / len, self.peak, -1.0);
        let b = self.secondary.strength(n, z / len, self.peak, 1.0);
        std::array::from_fn(|i| {
            self.color[i] as f32 * band
                + self.primary.color[i] as f32 * a
                + self.secondary.color[i] as f32 * b
        })
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Direction and profile of the shaded glass rim. Width is measured in
/// source pixels at the design density of 3.0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassRim {
    pub width: f32,
    pub power: f32,
    pub direction: [f32; 3],
    pub intensity: f32,
    pub opposite_intensity: f32,
    pub angle_range: f32,
}

impl GlassRim {
    /// CommonMediumRegularLowLight and CommonMediumRegularDark.
    pub fn for_theme(dark: bool) -> Self {
        Self {
            width: 60.0,
            power: 4.0,
            direction: [-0.4, 0.6, -0.8],
            intensity: if dark { 2.4 } else { 1.4 },
            opposite_intensity: if dark { 1.6 } else { 0.8 },
            angle_range: 1.4,
        }
    }

    fn at(self, normal: Vec2, depth: f32, surface: [f32; 3]) -> [f32; 3] {
        if depth >= 0.85 {
            return [0.0; 3];
        }
        let t = depth.max(1e-6).sqrt();
        let u = 0.5 + 0.5 * t;
        let c = 2.0 * u.powi(3) * (u * (u * 6.0 - 15.0) + 10.0) - 1.0;
        let p = self.power.max(0.01);
        let slope =
            (p * (1.0 - c).max(0.0).powf(p - 1.0) * 15.0 * (u * (u - 1.0)).powi(2) / t).min(1.7);
        let z = 1.0 / slope.hypot(1.0);
        let xy = slope * z;
        let [x, y, dz] = self.direction;
        let axis = normal.dot(vec2(x, -y)) * xy;
        let light = |dot: f32, intensity: f32| {
            let u = 1.0 - dot.clamp(0.0, 1.0);
            let angle = u.sqrt() * (u * (u * 0.04587603 + 0.10884186) + 1.415026);
            dot.max(0.0)
                * (intensity * (1.0 - angle / (self.angle_range * std::f32::consts::PI).max(1e-4)))
                    .max(0.0)
        };
        let energy = light(axis + z * dz, self.intensity)
            + light(-axis + z * dz, self.opposite_intensity)
            + 0.24 * xy;
        let [r, g, b] = surface;
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let white = ((1.0 - r).powi(2) + (1.0 - g).powi(2) + (1.0 - b).powi(2)).sqrt();
        let dynamic = 0.8 + luma * (0.8 * smooth((white - 0.2) / 0.8) - 0.6);
        let raw = (energy.clamp(0.0, 1.0) * dynamic).powf(0.85);
        let w = smooth(luma * 2.0);
        let lift = smooth(raw / (raw + 1.0 - 0.3 * w)) * (0.75 - 0.35 * w);
        let pivot = 1.0 - luma + w * (2.0 * luma - 1.0);
        surface.map(|channel| (channel + pivot) * lift * 255.0)
    }
}

pub(crate) fn lighting(
    points: &[Pos2],
    rect: Rect,
    density: f32,
    alpha: f32,
    stroke: Option<EdgeStroke>,
    rim: Option<(GlassRim, Color32)>,
) -> Mesh {
    let limit = rect.size().min_elem() * density * 0.5;
    let stroke = stroke.filter(|s| s.width > 0.0).map(|mut s| {
        s.width = (s.width * density + 0.5).min(limit).max(0.75);
        s.bevel = (s.bevel * density + 0.5).max(0.5).min(limit.max(0.5));
        s
    });
    let edge = rim.map_or(0.0, |(r, _)| {
        ((r.width * density / 3.0).min(limit) * 0.33).max(1.0)
    });
    let surface = rim.map(|(_, c)| c.to_opaque().to_array().map(|v| v as f32 / 255.0));
    let extent = stroke
        .map_or(0.0, |s| s.width.max(s.bevel))
        .max(edge * 0.85)
        .min(limit);
    let mut mesh = Mesh::default();
    if extent <= 0.0 {
        return mesh;
    }
    let steps = (extent * 2.0).ceil().clamp(6.0, 32.0) as usize;
    let stride = steps + 2;
    mesh.reserve_vertices(points.len() * stride);
    for (i, &pt) in points.iter().enumerate() {
        let before = (pt - points[(i + points.len() - 1) % points.len()]).normalized();
        let after = (points[(i + 1) % points.len()] - pt).normalized();
        let normal = (before + after).normalized().rot90();
        for j in 0..stride {
            let d = if j == 0 {
                0.5
            } else {
                -extent * (j - 1) as f32 / steps as f32
            };
            let coverage = (0.5 - d).clamp(0.0, 1.0) * alpha;
            let a = stroke.map_or([0.0; 3], |s| s.at(normal, d));
            let b = match (rim, surface) {
                (Some((r, _)), Some([x, y, z, _])) => r.at(normal, -d / edge, [x, y, z]),
                _ => [0.0; 3],
            };
            let [r, g, b] = std::array::from_fn(|k| ((a[k] + b[k]) * coverage).round() as u8);
            // Avoid inward folds at corners smaller than the bevel.
            let inset = (d / density).max(-rect.size().min_elem() * 0.5);
            let bounds = rect.expand(inset);
            let pos = (pt + normal * inset).max(bounds.min).min(bounds.max);
            mesh.colored_vertex(pos, Color32::from_rgb_additive(r, g, b));
        }
    }
    connect_rings(&mut mesh, stride, false);
    mesh
}
