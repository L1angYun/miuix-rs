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

    pub(crate) fn strength(self, normal: Vec2, z: f32, peak: EdgePeak, sign: f32) -> f32 {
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

    fn at(self, profile: &StrokeProfile, coord: Vec2, normal: Vec2, d: f32) -> [f32; 3] {
        // GlassShaderCore rejects the stroke's interior independently of
        // the wider rim. The unrounded half-size defines this cutoff.
        let delta = coord - profile.half;
        let bevel = profile.radii[StrokeProfile::corner(delta)].max(self.bevel);
        if delta.x.abs() < profile.half.x - bevel && delta.y.abs() < profile.half.y - bevel {
            return [0.0; 3];
        }
        let band = smooth(d + self.width).powi(2);
        let (n, z) = profile.rim_normal(coord, normal, d, self.bevel);
        let a = self.primary.strength(n, z, self.peak, -1.0);
        let b = self.secondary.strength(n, z, self.peak, 1.0);
        std::array::from_fn(|i| {
            self.color[i] as f32 * band
                + self.primary.color[i] as f32 * a
                + self.secondary.color[i] as f32 * b
        })
    }
}

/// Local pixel coordinates for EdgeStrokeShader.kt. Only the normal folds
/// about a pixel boundary. The silhouette and its corner references use the
/// actual half size, including a possible half pixel on either axis.
struct StrokeProfile {
    half: Vec2,
    fold: Vec2,
    radii: [f32; 4],
    smoothing: bool,
}

impl StrokeProfile {
    fn corner(delta: Vec2) -> usize {
        usize::from(delta.x >= 0.0) + 2 * usize::from(delta.y >= 0.0)
    }

    fn new(points: &[Pos2], rect: Rect, density: f32) -> Self {
        let half = rect.size() * (0.5 * density);
        // Undo roundoff from converting pixel-aligned layout to points and
        // back before flooring. Keep fractional extents for animated shapes.
        let tolerance = (rect.min.to_vec2().abs().max(rect.max.to_vec2().abs())
            * (density * 2.0 * f32::EPSILON))
            .min(Vec2::splat(0.001));
        let fold = (half + tolerance).floor();

        // GlassShape's contour always samples the circular diagonal, even
        // for extended corners. The minimum of max(inset.x, inset.y) is
        // exactly that anchor. Reading the four physical quadrants here
        // also accounts for radius clamping and right-to-left mirroring.
        let mut radii = [half.min_elem(); 4];
        let mut spans = [0.0_f32; 4];
        let diagonal = 1.0 - std::f32::consts::FRAC_1_SQRT_2;
        for &pt in points {
            let delta = (pt - rect.min) * density - half;
            let corner = Self::corner(delta);
            let inset = (pt - rect.min).min(rect.max - pt) * density;
            let span = inset.max_elem();
            radii[corner] = radii[corner].min(span / diagonal);
            // A tangent on the centre line may belong to either neighbour.
            if delta.x.abs() > tolerance.x && delta.y.abs() > tolerance.y {
                spans[corner] = spans[corner].max(span);
            }
        }
        let smoothing = (0..4).any(|i| spans[i] > radii[i] + tolerance.max_elem() / diagonal);
        Self {
            half,
            fold,
            radii,
            smoothing,
        }
    }

    fn rim_normal(&self, coord: Vec2, normal: Vec2, d: f32, inner: f32) -> (Vec2, f32) {
        let radius = self.radii[Self::corner(coord - self.half)];
        let bevel = radius.max(inner);
        let offset = coord - self.fold;
        let folded = offset.abs();
        let mut reference = (self.half - Vec2::splat(bevel)).min(folded);
        let to_point = folded - reference;
        let length = to_point.length();
        let direction = if length > 0.0001 {
            to_point / length
        } else {
            vec2(0.0, 1.0)
        };
        reference += direction * (bevel - inner);
        let xy = folded - reference;
        if xy.min_elem() < 0.0 {
            return (Vec2::ZERO, -1.0);
        }
        // Depth, band and coverage all use the original contour distance.
        let depth = smooth(1.0 + d / inner);
        let z = -(inner * inner - depth * depth).max(0.0).sqrt();
        let length = (xy.length_sq() + z * z).sqrt().max(1e-6);
        // AGSL's sign(0) is zero, including a sample on a fold axis.
        let signed = |v: f32, axis: f32| if axis == 0.0 { 0.0 } else { v.copysign(axis) };
        let mut n = vec2(signed(xy.x, offset.x), signed(xy.y, offset.y)) / length;
        if self.smoothing && normal != Vec2::ZERO {
            // alignRimNormal uses the silhouette gradient. The contour
            // supplies its unit direction already.
            n = normal * n.length();
        }
        (n, z / length)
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
        (s, StrokeProfile::new(points, rect, density))
    });
    let edge = rim.map_or(0.0, |(r, _)| {
        ((r.width * density / 3.0).min(limit) * 0.33).max(1.0)
    });
    let surface = rim.map(|(_, c)| c.to_opaque().to_array().map(|v| v as f32 / 255.0));
    let extent = stroke
        .as_ref()
        .map_or(0.0, |(s, _)| s.width.max(s.bevel))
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
            // Avoid inward folds at corners smaller than the bevel.
            let inset = (d / density).max(-rect.size().min_elem() * 0.5);
            let bounds = rect.expand(inset);
            let pos = (pt + normal * inset).max(bounds.min).min(bounds.max);
            if coverage <= 0.0 {
                mesh.colored_vertex(pos, Color32::TRANSPARENT);
                continue;
            }
            let a = stroke.as_ref().map_or([0.0; 3], |(s, profile)| {
                s.at(profile, (pos - rect.min) * density, normal, d)
            });
            let b = match (rim, surface) {
                (Some((r, _)), Some([x, y, z, _])) => r.at(normal, -d / edge, [x, y, z]),
                _ => [0.0; 3],
            };
            let [r, g, b] = std::array::from_fn(|k| ((a[k] + b[k]) * coverage).round() as u8);
            mesh.colored_vertex(pos, Color32::from_rgb_additive(r, g, b));
        }
    }
    connect_rings(&mut mesh, stride, false);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GlassShape;
    use egui::pos2;

    fn check_normal((n, z): (Vec2, f32), xy: Vec2) {
        // All samples below have inner = 4, sdf = -2, hence depth = 0.5.
        let height = -(16.0_f32 - 0.25).sqrt();
        let len = xy.length().hypot(height);
        assert!(
            (n - xy / len).length() < 1e-5,
            "{n:?}, expected {:?}",
            xy / len
        );
        assert!((z - height / len).abs() < 1e-5);
    }

    #[test]
    fn a_wide_stroke_stops_inside_the_bevel_even_when_the_rim_extends_farther() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(81., 41.));
        let points = GlassShape::RECTANGLE.contour(rect, false);
        let profile = StrokeProfile::new(&points, rect, 1.);
        let stroke = EdgeStroke {
            width: 6.,
            bevel: 2.,
            color: Color32::RED,
            ..EdgeStroke::middle(false)
        };
        let at = |y| stroke.at(&profile, vec2(40.5, y), -Vec2::Y, -y);
        assert!(at(2.)[0] > 0.);
        assert_eq!(at(2.25), [0.; 3]);
    }

    #[test]
    fn each_odd_dimension_biases_only_the_corresponding_pair_of_edges() {
        for w in [80.0, 81.0] {
            for h in [40.0, 41.0] {
                let size = vec2(w, h);
                let rect = Rect::from_min_size(pos2(33.25, -6.75), size);
                let points = GlassShape::new(10.0).contour(rect, false);
                let profile = StrokeProfile::new(&points, rect, 1.0);
                let half = size * 0.5;
                assert_eq!(profile.half, half);
                assert_eq!(profile.fold, vec2(40.0, 20.0));
                for axis in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
                    let coord = half + axis * (half - Vec2::splat(2.0));
                    let bias = axis.dot(half - half.floor());
                    check_normal(
                        profile.rim_normal(coord, axis, -2.0, 4.0),
                        axis * (2.0 + bias),
                    );
                }
            }
        }
    }

    #[test]
    fn mesh_keeps_the_stroke_band_and_contour_when_the_highlight_shifts() {
        // A symmetric blue light isolates the normal from the red stroke.
        let mut stroke = EdgeStroke::middle(true);
        stroke.bevel = 3.5;
        stroke.peak = EdgePeak::Dual;
        stroke.color = Color32::RED;
        stroke.primary = EdgeLightSource::new(0.5, 0.2, 0.0, 1.0);
        stroke.primary.color = Color32::BLUE;
        stroke.secondary.intensity = 0.0;
        for height in [40.0, 41.0] {
            let rect = Rect::from_min_size(pos2(2.5, 4.25), vec2(81.0, height));
            let points = GlassShape::CAPSULE.contour(rect, false);
            let mesh = lighting(&points, rect, 1.0, 1.0, Some(stroke), None);
            let stride = mesh.vertices.len() / points.len();
            let sample = |y| {
                let i = points.iter().position(|p| p.y == y).unwrap();
                assert_eq!(mesh.vertices[i * stride + 1].pos, points[i]);
                // First inward sample at a half pixel from the silhouette.
                mesh.vertices[i * stride + 2].color
            };
            let top = sample(rect.top());
            let bottom = sample(rect.bottom());
            assert!(top.r() > 0 && top.r() == bottom.r());
            if height == 40.0 {
                assert_eq!(top.b(), bottom.b());
            } else {
                assert!(top.b() < bottom.b());
            }
        }
    }

    #[test]
    fn corner_normal_folds_both_axes_before_aligning_to_the_smooth_contour() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(81.0, 41.0));
        for extension in [1.0, 1.1] {
            let path = GlassShape::new(10.0)
                .extension(extension)
                .contour(rect, false);
            let profile = StrokeProfile::new(&path, rect, 1.0);
            assert_eq!(profile.smoothing, extension > 1.0);
            for x in [-1.0, 1.0] {
                for y in [-1.0, 1.0] {
                    let axis = vec2(0.6 * x, 0.8 * y);
                    let centre = vec2(40.5 + x * 30.5, 20.5 + y * 10.5);
                    let coord = centre + axis * 8.0;
                    // The reference circle is six pixels from the corner
                    // centre. The fold shifts the sampled point on both axes.
                    let radial = axis * 8.0 + Vec2::splat(0.5);
                    let direction = if extension > 1.0 {
                        axis
                    } else {
                        radial.normalized()
                    };
                    check_normal(
                        profile.rim_normal(coord, axis, -2.0, 4.0),
                        direction * (radial.length() - 6.0),
                    );
                    assert_eq!(
                        profile.rim_normal(centre + axis * 4.0, axis, -6.0, 4.0),
                        (Vec2::ZERO, -1.0),
                    );
                }
            }
        }
    }

    #[test]
    fn profile_uses_physical_corner_radii_and_tolerates_layout_roundoff() {
        let density = 1.75;
        let rect = Rect::from_min_size(pos2(149.5, 821.25), vec2(180.0, 90.0) / density);
        let shape = GlassShape::corners(0.0, 6.0, 14.0, 10.0);
        for rtl in [false, true] {
            let points = shape.contour(rect, rtl);
            let profile = StrokeProfile::new(&points, rect, density);
            assert_eq!(profile.fold, vec2(90.0, 45.0));
            let expected = if rtl {
                [6.0, 0.0, 14.0, 10.0]
            } else {
                [0.0, 6.0, 10.0, 14.0]
            };
            for (actual, radius) in profile.radii.into_iter().zip(expected) {
                assert!((actual - radius * density).abs() < 0.001);
            }
        }
        let points = GlassShape::CAPSULE.contour(rect, false);
        let profile = StrokeProfile::new(&points, rect, density);
        assert!(profile.smoothing);
        assert!(profile.radii.iter().all(|r| (r - 45.0).abs() < 0.001));
    }
}
