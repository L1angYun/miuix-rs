// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassShader.kt, GlassUniforms.kt and MaterialAgsl.kt (Apache-2.0).

//! The GLASS_SHADER pass on the blurred and color-blended layer. egui clips
//! the reconstructed texture and draws the separate directional rim and stroke.

mod color;
mod contour;
mod sampling;
#[cfg(test)]
mod tests;

use super::{GlassMaterialRequest, dither};
use crate::backdrop::covered_texels;
use crate::glass_style::{GlassDefaults, GlassStyle};
use color::{Rgb, Sample};
pub use contour::GlassSilhouette;
use contour::{edge_curve, edge_slope};
use egui::{Color32, ColorImage, Rect, Vec2, pos2, vec2};

/// Grid step, in layer texels, for the wide tint field.
const TINT_GRID_STEP: f32 = 8.0;

struct Shader {
    shape: GlassSilhouette,
    origin: Vec2,
    last_texel: [usize; 2],
    style: GlassStyle,
    tint: Rgb,
    wide_radius: Vec2,
    collapse: f32,
    overspill: f32,
    noise: f32,
}

impl Shader {
    fn new(
        image: &ColorImage,
        request: &GlassMaterialRequest,
        mut style: GlassStyle,
        tint: Option<Color32>,
        extent: Vec2,
    ) -> Self {
        let density = request.pixels_per_point;
        let scale = density / GlassDefaults::SOURCE_DENSITY;
        let shape = GlassSilhouette::new(
            request.shape,
            request.rect.size(),
            request.right_to_left,
            density,
        );
        // Density is already in layer texels per point, so both distances
        // and the one-texel integration footprint use the same grid.
        let reach = style.blur.big * scale;
        let half = vec2(image.width() as f32, image.height() as f32) * 0.5;
        let collapse = (reach / (shape.size.max_elem() * 0.5).max(1.0)).clamp(0.0, 1.0);
        style.edge.width = (style.edge.width * scale).max(1.0);
        style.edge.thickness *= scale;
        style.edge.reflect_offset *= scale;
        style.edge.pow = style.edge.pow.max(0.01);
        style.inner.alpha = (style.inner.alpha * request.alpha).clamp(0.0, 1.0);
        style.background.un_shade = style.background.un_shade.clamp(0.0, 1.0);
        if let Some(color) = tint {
            style.inner.tint = color;
            style.inner.tint_strength = f32::from(color.a()) / 255.0;
        }
        let [r, g, b, _] = style.inner.tint.to_srgba_unmultiplied();
        Self {
            shape,
            origin: (request.rect.min - request.screen_rect.min) * density,
            // GlassUniforms keeps the allocated size for the wide radius
            // but in_maxCoord stops at the last fully covered texel. The
            // supplied extent is already in this layer's texels.
            last_texel: [
                covered_texels(extent.x, 1.0, image.width()) - 1,
                covered_texels(extent.y, 1.0, image.height()) - 1,
            ],
            style,
            tint: [r, g, b].map(|c| f32::from(c) / 255.0),
            wide_radius: Vec2::splat(reach).min(half),
            collapse,
            overspill: GlassDefaults::OVERSPILL * density,
            noise: if request.noise_coefficient.is_finite() {
                request.noise_coefficient.max(0.0)
            } else {
                0.0
            },
        }
    }

    fn material(
        &self,
        image: &ColorImage,
        local: Vec2,
        distance: f32,
        gradient: Vec2,
        tint: Sample,
    ) -> Sample {
        let edge = self.style.edge;
        let depth = (-distance / edge.width).clamp(0.0, 1.0);
        let shaped = edge_curve(depth, edge.pow);
        let mut refracted = local;
        let mut reflected = Vec2::ZERO;
        if shaped < 1.0 {
            let slope = edge_slope(depth, edge.pow);
            let xy = gradient * slope;
            let z = (1.0 + xy.length_sq()).sqrt().recip();
            let normal = xy * z;
            // refract() and reflect() with an incident vector of (0, 0, -1).
            let eta = self.style.refract.ior.max(1.0).recip();
            let bent = normal * (eta * z - (1.0 - eta * eta * (1.0 - z * z)).max(0.0).sqrt());
            refracted += bent * (2.0 * (edge.thickness - edge.width * (1.0 - shaped)));
            reflected = normal * (2.0 * z);
        }

        let mut material = self.backdrop(image, refracted);
        // Reflection and its additive highlight occupy only the outer third.
        let rim = 1.0 - edge_curve(depth / 0.33, 1.0);
        let reflect = self.style.reflect;
        if rim > 1e-6 && (reflect.strength > 0.0 || reflect.lighten != 0.0) {
            let mirrored = self.backdrop(
                image,
                local + reflected * (edge.reflect_offset * (1.0 - shaped)),
            );
            material = material.mix(mirrored, (rim * reflect.strength).clamp(0.0, 1.0));
            material.add_light(mirrored.rgb, (1.0 - shaped) * reflect.lighten);
        }
        self.grade(material, tint, local.y)
    }

    fn pixel(&self, image: &ColorImage, coord: Vec2, constant_tint: Option<Sample>) -> Color32 {
        let local = coord - self.origin;
        let distance = self.shape.distance(local);
        if distance >= self.overspill {
            return Color32::TRANSPARENT;
        }
        let tint = constant_tint.unwrap_or_else(|| self.glass_tint(image, local));
        self.lit(image, coord, local, distance, tint)
    }

    fn lit(
        &self,
        image: &ColorImage,
        coord: Vec2,
        local: Vec2,
        distance: f32,
        tint: Sample,
    ) -> Color32 {
        let mut material = if -distance >= self.style.edge.width {
            // The flat interior needs no normal, depth profile or rays.
            self.grade(self.backdrop(image, local), tint, local.y)
        } else {
            let gradient = self.shape.gradient(local);
            let center = self.material(image, local, distance, gradient, tint);
            if gradient == Vec2::ZERO {
                center
            } else {
                // Integrate in the normal direction with one shared tint.
                let sample = |step: f32| {
                    self.material(
                        image,
                        local + gradient * step,
                        distance + step,
                        gradient,
                        tint,
                    )
                };
                center.mix(sample(-0.375).mix(sample(0.375), 0.5), 0.5)
            }
        };
        if self.noise > 0.0 && material.alpha * self.style.inner.alpha > 0.001 {
            material.rgb = dither(material.rgb, coord.x, coord.y, self.noise);
        }
        material.output(self.style.inner.alpha)
    }
}

/// Shade the visible patch and return its bounds in layer texels.
pub(super) fn shade(
    image: &mut ColorImage,
    request: &GlassMaterialRequest,
    style: GlassStyle,
    tint: Option<Color32>,
    extent: Vec2,
) -> Option<Rect> {
    if !request.shading
        || !request.rect.is_positive()
        || !request.rect.is_finite()
        || !request.screen_rect.is_finite()
        || !request.pixels_per_point.is_finite()
        || request.pixels_per_point <= 0.0
        || image.pixels.is_empty()
        || image.width().checked_mul(image.height()) != Some(image.pixels.len())
    {
        return None;
    }
    let shader = Shader::new(image, request, style, tint, extent);
    if !shader.origin.is_finite() || !shader.shape.size.is_finite() || !shader.overspill.is_finite()
    {
        return None;
    }
    let lo = shader.origin - Vec2::splat(shader.overspill);
    let hi = shader.origin + shader.shape.size + Vec2::splat(shader.overspill);
    let x = (lo.x.floor() as usize)..(hi.x.ceil() as usize).min(image.width());
    let y = (lo.y.floor() as usize)..(hi.y.ceil() as usize).min(image.height());
    if x.is_empty() || y.is_empty() {
        return None;
    }
    let area = Rect::from_min_max(
        pos2(x.start as f32, y.start as f32),
        pos2(x.end as f32, y.end as f32),
    );
    let width = image.width();
    // At reduced density a partial output cell's center may lie beyond
    // even the overspill of a full-width panel. Evaluate it at the input
    // boundary so bilinear reconstruction cannot fade to transparent.
    let last_center = vec2(width as f32, image.height() as f32) - Vec2::splat(0.5);
    let excess = (last_center - extent).max(Vec2::ZERO);
    let limit = if excess.length_sq() >= shader.overspill * shader.overspill {
        extent
    } else {
        last_center
    };
    let coord = |x: usize, y: usize| vec2(x as f32 + 0.5, y as f32 + 0.5).min(limit);
    let alpha = shader.style.inner.alpha;
    let unshaded = 1.0 - shader.style.background.un_shade <= 1e-6;
    if unshaded || alpha <= 0.0 || !alpha.is_finite() {
        let flat = Sample::opaque(shader.tint).output(alpha);
        for row in y {
            let slice = &mut image.pixels[row * width + x.start..row * width + x.end];
            if flat.a() == 0 {
                slice.fill(Color32::TRANSPARENT);
            } else {
                for (col, pixel) in x.clone().zip(slice) {
                    let local = coord(col, row) - shader.origin;
                    *pixel = if shader.shape.distance(local) >= shader.overspill {
                        Color32::TRANSPARENT
                    } else {
                        flat
                    };
                }
            }
        }
        return (flat.a() != 0).then_some(area);
    }

    // Rays may cross the entire source. Leave it untouched while computing
    // only the visible output patch, with no full-screen copy or retained cache.
    let constant_tint = shader.constant_tint(image);
    // `glass_tint` averages a 25-tap disc with a radius of about a hundred
    // texels, so it varies slowly across a panel. Build it once per grid node
    // and interpolate between nodes instead of resampling the disc for every
    // texel; this keeps the wide tint and removes the bulk of the cost on
    // wide surfaces such as a dock.
    let tint_map = (constant_tint.is_none() && shader.uses_wide_disc())
        .then(|| shader.tint_map(image, x.clone(), y.clone(), TINT_GRID_STEP));
    let cols = x.len();
    let rows = y.len();
    let y_start = y.start;
    let mut patch = vec![Color32::TRANSPARENT; cols * rows];
    // Every row only reads the blurred source, so the visible patch can be
    // shaded in parallel. A wide dock spans tens of thousands of pixels and
    // would otherwise block the UI thread for tens of milliseconds per frame.
    let workers = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .min((cols * rows / 2048).max(1))
        .min(rows)
        .min(16);
    let lit = |at: Vec2| {
        if let Some(tint) = constant_tint {
            return shader.pixel(image, at, Some(tint));
        }
        if let Some(map) = &tint_map {
            let local = at - shader.origin;
            let distance = shader.shape.distance(local);
            if distance >= shader.overspill {
                return Color32::TRANSPARENT;
            }
            return shader.lit(image, at, local, distance, map.sample(at));
        }
        shader.pixel(image, at, None)
    };
    let compute = |first_row: usize, out: &mut [Color32]| {
        for (offset, line) in out.chunks_exact_mut(cols).enumerate() {
            let row = y_start + first_row + offset;
            for (col, pixel) in x.clone().zip(line) {
                *pixel = lit(coord(col, row));
            }
        }
    };
    if workers <= 1 {
        compute(0, &mut patch);
    } else {
        let per_job = rows.div_ceil(workers);
        std::thread::scope(|scope| {
            let mut first_row = 0;
            for chunk in patch.chunks_mut(per_job * cols) {
                let start_row = first_row;
                first_row += chunk.len() / cols;
                scope.spawn(move || compute(start_row, chunk));
            }
        });
    }
    for (row, pixels) in y.zip(patch.chunks_exact(cols)) {
        image.pixels[row * width + x.start..row * width + x.end].copy_from_slice(pixels);
    }
    Some(area)
}
