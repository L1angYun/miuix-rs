// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Synthetic Black coverage for the Apache-2.0 BlurSection.kt example.

use super::{atlas, desktop, plain_run};
use crate::typography::{advances, face_metrics, platform_enabled};
use ab_glyph::{Font, FontRef, GlyphId, OutlineCurve, Point};
use ab_glyph_rasterizer::{Rasterizer, point};
use egui::{Align, Color32, ColorImage, Context, Galley, Vec2, epaint::text::FontData, vec2};
use std::sync::Arc;

const MITER_LIMIT: f32 = 4.;

/// White coverage and physical-pixel offset for a centered synthetic bold
/// run. Paint from the pixel-aligned galley origin, applying the original
/// ink alpha once. Returns None outside the supported desktop MiSans path.
pub fn synthetic_bold_mask(
    ctx: &Context,
    line: &Galley,
    ink: Color32,
) -> Option<(ColorImage, Vec2)> {
    synthetic_bold_mask_with_phase(ctx, line, ink, 0.)
}

/// As [synthetic_bold_mask], with a fractional horizontal origin measured
/// in physical pixels relative to the integer placement of the texture.
/// A centered, odd-width paragraph uses 0.5 at a floor-aligned origin.
pub fn synthetic_bold_mask_with_phase(
    ctx: &Context,
    line: &Galley,
    ink: Color32,
    phase_x: f32,
) -> Option<(ColorImage, Vec2)> {
    if !(0.0..1.0).contains(&phase_x)
        || !platform_enabled(ctx)
        || !plain_run(line)
        || line.job.halign != Align::Center
        || line.elided
        || line.job.justify
    {
        return None;
    }
    let font = &line.job.sections.first()?.format.font_id;
    let info = face_metrics(ctx, font)?;
    if !info.subpixel_masks {
        return None;
    }
    let face = info.data.upgrade()?;
    build(ctx, line, &face, ink, phase_x)
}

fn build(
    ctx: &Context,
    line: &Galley,
    data: &Arc<FontData>,
    ink: Color32,
    phase_x: f32,
) -> Option<(ColorImage, Vec2)> {
    let density = line.pixels_per_point;
    let em = line.job.sections.first()?.format.font_id.size * density;
    if !(8.0..=96.).contains(&em)
        || !line.mesh_bounds.is_finite()
        || !line.mesh_bounds.is_positive()
    {
        return None;
    }
    // Expand the font outline before rasterization. Expanding the atlas
    // instead would blur both sides of every fractional-width stroke.
    let radius = em / 64.;
    let pad = Vec2::splat((radius * MITER_LIMIT).ceil() + 1.);
    let min = (line.mesh_bounds.min.to_vec2() * density).floor() - pad;
    let max = (line.mesh_bounds.max.to_vec2() * density).ceil() + pad;
    let size = max - min;
    if size.x > 2048. || size.y > 256. || size.max_elem() > ctx.input(|i| i.max_texture_side) as f32
    {
        return None;
    }
    let font = FontRef::try_from_slice_and_index(&data.font, data.index).ok()?;
    let scale = em / font.units_per_em()?;
    let shaped = advances::cached(ctx, data, line.text())?;
    let mut positions = shaped.positions.iter();
    let mut raster = Rasterizer::new(size.x as usize, size.y as usize);
    let mut path = Vec::new();
    for row in &line.rows {
        if let Some(first) = row.glyphs.first() {
            let start = positions.as_slice().first()?.em;
            let shift =
                atlas::row_shift(Align::Center, row, positions.as_slice(), em, &shaped)? - phase_x;
            let y = ((row.pos.y + first.pos.y) * density).round();
            for glyph in &row.glyphs {
                let pos = positions.next()?;
                if glyph.chr.is_whitespace() {
                    continue;
                }
                if pos.id == 0 {
                    return None;
                }
                // Same quarter-pixel pen as the desktop glyph atlas.
                let x = (((pos.em - start) * em - shift) * 4. + 0.5).floor() * 0.25;
                let origin = vec2(x, y) - min;
                let outline = font.outline(GlyphId(pos.id))?;
                let at = |p: Point| origin + vec2(p.x, -p.y) * scale;
                for curve in outline.curves {
                    match curve {
                        OutlineCurve::Line(a, b) => {
                            if a == b {
                                continue;
                            }
                            if path.is_empty() {
                                path.push(at(a));
                            }
                            path.push(at(b));
                        }
                        OutlineCurve::Quad(a, b, c) => {
                            let (a, b, c) = (at(a), at(b), at(c));
                            if path.is_empty() {
                                path.push(a);
                            }
                            // Maximum quadratic chord error is |a-2b+c|/(4*n*n).
                            // Keep it below the desktop outline grid of 1/64 px.
                            let n = ((a - 2. * b + c).length() * 16.).sqrt().ceil() as usize;
                            for i in 1..n {
                                let t = i as f32 / n as f32;
                                let u = 1. - t;
                                path.push(a * (u * u) + b * (2. * u * t) + c * (t * t));
                            }
                            path.push(c);
                        }
                        OutlineCurve::Cubic(..) => return None,
                    }
                    if path.first() == path.last() {
                        path.pop();
                        path.dedup();
                        trace(&mut raster, &path, radius)?;
                        path.clear();
                    }
                }
                if !path.is_empty() {
                    return None;
                }
            }
        }
        if row.ends_with_newline {
            positions.next()?;
        }
    }
    if positions.next().is_some() {
        return None;
    }
    let lut = &desktop::COVERAGE[usize::from(desktop::ink(ink))];
    let mut image = ColorImage::filled([size.x as usize, size.y as usize], Color32::TRANSPARENT);
    raster.for_each_pixel(|i, coverage| {
        let k = (coverage.min(1.) * 16.).round() as usize;
        image.pixels[i] = Color32::from_white_alpha(lut[k]);
    });
    Some((image, min))
}

// TrueType outer contours wind clockwise after flipping Y. The same signed
// normal expands the outside and contracts the holes in a letter.
fn trace(raster: &mut Rasterizer, path: &[Vec2], radius: f32) -> Option<()> {
    let n = path.len();
    if n < 3 {
        return Some(());
    }
    let (w, h) = raster.dimensions();
    let normal = |v: Vec2| vec2(v.y, -v.x).normalized();
    let corner = |i: usize| {
        let p = path[i];
        let a = normal(p - path[(i + n - 1) % n]);
        let b = normal(path[(i + 1) % n] - p);
        let denom = (1. + a.dot(b)).max(2. / (MITER_LIMIT * MITER_LIMIT));
        let q = p + (a + b) * (radius / denom);
        ((0.0..w as f32).contains(&q.x) && (0.0..h as f32).contains(&q.y))
            .then_some(point(q.x, q.y))
    };
    let mut previous = corner(n - 1)?;
    for i in 0..n {
        let current = corner(i)?;
        raster.draw_line(previous, current);
        previous = current;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_stroke_expands_stems_and_contracts_holes_before_rasterization() {
        let mut raster = Rasterizer::new(16, 16);
        let rect = |lo, hi| [vec2(lo, lo), vec2(hi, lo), vec2(hi, hi), vec2(lo, hi)];
        trace(&mut raster, &rect(2.25, 13.75), 0.5).unwrap();
        let mut hole = rect(5.25, 10.75);
        hole.reverse();
        trace(&mut raster, &hole, 0.5).unwrap();
        let mut row = [0.; 16];
        raster.for_each_pixel_2d(|x, y, alpha| {
            if y == 8 {
                row[x as usize] = alpha;
            }
        });
        assert_eq!(
            row,
            [
                0., 0.25, 1., 1., 1., 0.75, 0., 0., 0., 0., 0.75, 1., 1., 1., 0.25, 0.
            ]
        );
    }

    #[test]
    fn two_lines_use_ink_gamma_and_leave_alpha_to_the_compositor() {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            let font = egui::FontId::proportional(32.);
            let face = face_metrics(ctx, &font).unwrap().data.upgrade().unwrap();
            let mut job =
                egui::text::LayoutJob::simple("Bold\nDemo".into(), font, Color32::WHITE, 320.);
            job.halign = Align::Center;
            let line = p.layout_job(job);
            let (black, offset) = build(ctx, &line, &face, Color32::BLACK, 0.).unwrap();
            let (half, base) = build(ctx, &line, &face, Color32::BLACK, 0.5).unwrap();
            assert_eq!(offset, base);
            let centroid = |image: &ColorImage| {
                let mut sum = 0.;
                let mut mass = 0.;
                for (i, pixel) in image.pixels.iter().enumerate() {
                    let alpha = f64::from(pixel.a());
                    sum += (i % image.width()) as f64 * alpha;
                    mass += alpha;
                }
                sum / mass
            };
            assert!((centroid(&half) - centroid(&black) - 0.5).abs() < 0.1);
            let (white, other) =
                build(ctx, &line, &face, Color32::from_white_alpha(120), 0.).unwrap();
            assert_eq!(offset, other);
            assert_eq!(black.size, white.size);
            let mut different = false;
            for (a, b) in black.pixels.iter().zip(&white.pixels) {
                assert!(a.a() <= b.a());
                different |= a.a() != b.a();
            }
            assert!(different);
            let h = white.height() / 2;
            for rows in white.pixels.chunks(h * white.width()).take(2) {
                assert!(rows.iter().any(|p| p.a() == 255));
            }
        });
    }
}
