// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop A8 masks for uniformly scaled TrueType runs with a v1 gasp table.
//! Skiko 0.156.1 uses JetBrains/skia m156-6416302ae5. See SkMaskGamma.cpp
//! for the contrast transfer, SkScalerContext.h for parameter precision and
//! SkScalerContext_win_dw.cpp for the choice of symmetric smoothing. The
//! Windows reference's paired light/dark coverage levels match gamma 1.8,
//! contrast 0.5. The two sampling grids approximate its 9/17 distinct levels.
//! Layout, fractional pen positions and the baseline come from the caller.

use ab_glyph::OutlinedGlyph;
use egui::{Color32, ColorImage, Rect, Vec2, epaint::text::FontData, vec2};
use rustybuzz::ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};
use std::sync::LazyLock;

// Repeat the three most significant bits to fill an eight-bit channel.
fn expand(i: u16) -> u16 {
    (i << 5) | (i << 2) | (i >> 1)
}

/// Alpha is applied by the painter. Translucent white still uses white ink.
pub(super) fn ink(color: Color32) -> u8 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    let channel = |v: u8| expand(u16::from(v >> 5));
    ((54 * channel(r) + 183 * channel(g) + 19 * channel(b)) >> 13) as u8
}

// The contrast and gamma are stored as unsigned 0.8 and 2.6 values in
// Skia's scaler context. The blender estimates the backdrop as 1 - source.
static COVERAGE: LazyLock<[[u8; 17]; 8]> = LazyLock::new(|| {
    const GAMMA: f32 = 115. / 64.;
    const CONTRAST: f32 = 128. / 255.;
    std::array::from_fn(|index| {
        let src = f32::from(expand(index as u16)) / 255.;
        let dst = 1. - src;
        let light = src.powf(GAMMA);
        let background = dst.powf(GAMMA);
        std::array::from_fn(|k| {
            let a = ((k * 255 + 8) / 16) as f32 / 255.;
            let a = a + a * (1. - a) * CONTRAST * background;
            let out = (a * light + (1. - a) * background).powf(1. / GAMMA);
            (255. * (out - dst) / (src - dst)).round() as u8
        })
    })
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grid {
    Symmetric,
    Horizontal,
}

impl Grid {
    fn from_gasp(data: &[u8], em: f32) -> Option<Self> {
        let [0, 1, hi, lo, ranges @ ..] = data else {
            return None;
        };
        let len = usize::from(u16::from_be_bytes([*hi, *lo])) * 4;
        let ppem = ((em * 64.).round() / 64.).round() as u16;
        for range in ranges.get(..len)?.as_chunks::<4>().0 {
            if ppem <= u16::from_be_bytes([range[0], range[1]]) {
                return Some(if range[3] & 8 != 0 {
                    Self::Symmetric
                } else {
                    Self::Horizontal
                });
            }
        }
        None
    }
}

// One reusable glyph-sized signed difference buffer. All subrows contribute
// to the same row, so a 4x4 sampling grid needs no enlarged bitmap.
struct Scan {
    grid: Grid,
    scale: f32,
    origin: Vec2,
    first: Vec2,
    pen: Vec2,
    stride: usize,
    height: usize,
    deltas: Vec<i32>,
    remaining: usize,
}

impl Scan {
    fn new(grid: Grid, scale: f32) -> Self {
        Self {
            grid,
            scale,
            origin: Vec2::ZERO,
            first: Vec2::ZERO,
            pen: Vec2::ZERO,
            stride: 0,
            height: 0,
            deltas: Vec::new(),
            // Bound segment and crossing work even for overlapping contours.
            remaining: 4 * 1024 * 1024,
        }
    }

    fn begin(&mut self, origin: Vec2, width: usize, height: usize) {
        self.origin = origin;
        self.stride = width + 1;
        self.height = height;
        self.deltas.clear();
        self.deltas.resize(self.stride * height, 0);
    }

    fn map(&self, x: f32, y: f32) -> Vec2 {
        self.origin + vec2(x, -y) * self.scale
    }

    fn edge(&mut self, to: Vec2) {
        let from = self.pen;
        self.pen = to;
        self.remaining = self.remaining.saturating_sub(1);
        if self.remaining == 0 || from.y == to.y {
            return;
        }
        // Half-open vertical intervals count shared vertices only once.
        let (a, b, sign) = if from.y < to.y {
            (from, to, 1)
        } else {
            (to, from, -1)
        };
        // Constant sample counts let the inner loop use shifts and masks.
        match self.grid {
            Grid::Symmetric => self.crossings::<4, 4>(a, b, sign),
            Grid::Horizontal => self.crossings::<8, 1>(a, b, sign),
        }
    }

    fn crossings<const NX: usize, const NY: usize>(&mut self, a: Vec2, b: Vec2, sign: i32) {
        let row = |y: f32| ((y * NY as f32 - 0.5).ceil() as usize).min(self.height * NY);
        let start = row(a.y);
        let end = row(b.y);
        if start >= end {
            return;
        }
        self.remaining = self.remaining.saturating_sub(end - start);
        if self.remaining == 0 {
            return;
        }
        let slope = (b.x - a.x) / (b.y - a.y);
        for sample in start..end {
            let y = (sample as f32 + 0.5) / NY as f32;
            let x = a.x + (y - a.y) * slope;
            let q = (x * NX as f32 + 0.5).floor() as usize;
            let column = q / NX;
            if column >= self.stride - 1 {
                continue;
            }
            // One crossing covers part of this pixel and all subsequent
            // pixels until a crossing of the opposite winding cancels it.
            let at = (sample / NY) * self.stride + column;
            self.deltas[at] += sign * (NX - q % NX) as i32;
            self.deltas[at + 1] += sign * (q % NX) as i32;
        }
    }

    fn paint(&self, image: &mut ColorImage, left: usize, top: usize, lut: &[u8; 17]) {
        let factor = match self.grid {
            Grid::Symmetric => 1,
            Grid::Horizontal => 2,
        };
        for (row, deltas) in self.deltas.chunks_exact(self.stride).enumerate() {
            let start = (top + row) * image.size[0] + left;
            let pixels = &mut image.pixels[start..start + self.stride - 1];
            let mut level = 0_i32;
            for (pixel, delta) in pixels.iter_mut().zip(deltas) {
                level += *delta;
                if level == 0 {
                    continue;
                }
                let alpha = lut[(level.unsigned_abs() as usize * factor).min(16)];
                let prev = u16::from(pixel.a());
                let merged = prev + ((255 - prev) * u16::from(alpha) + 127) / 255;
                *pixel = Color32::from_white_alpha(merged as u8);
            }
        }
    }
}

impl OutlineBuilder for Scan {
    fn move_to(&mut self, x: f32, y: f32) {
        self.first = self.map(x, y);
        self.pen = self.first;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.edge(self.map(x, y));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let a = self.pen;
        let b = self.map(cx, cy);
        let c = self.map(x, y);
        // Bound the chord error in physical pixels before sampling the grid.
        let curvature = (a - b * 2. + c).length_sq();
        let steps = 1 + ((3. * curvature).sqrt().sqrt() as usize).min(63);
        for i in 1..steps {
            if self.remaining == 0 {
                return;
            }
            let t = i as f32 / steps as f32;
            let u = 1. - t;
            self.edge(a * (u * u) + b * (2. * t * u) + c * (t * t));
        }
        self.edge(c);
    }

    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        // Cubic outlines use the general rasterizer.
        self.remaining = 0;
    }

    fn close(&mut self) {
        self.edge(self.first);
    }
}

pub(super) fn rasterize(
    face: &FontData,
    outlines: &[OutlinedGlyph],
    bounds: Rect,
    em: f32,
    ink: u8,
) -> Option<(ColorImage, Vec2)> {
    if outlines.is_empty()
        || outlines.len() > 512
        || !(8.0..=192.).contains(&em)
        || !bounds.is_finite()
        || !bounds.is_positive()
        || bounds.width() > 2048.
        || bounds.height() > 256.
        || bounds.min != bounds.min.round()
        || bounds.max != bounds.max.round()
    {
        return None;
    }
    let lut = COVERAGE.get(usize::from(ink))?;
    let font = Face::parse(&face.font, face.index).ok()?;
    let raw = font.raw_face();
    raw.table(Tag::from_bytes(b"glyf"))?;
    let grid = Grid::from_gasp(raw.table(Tag::from_bytes(b"gasp"))?, em)?;
    let scale = em / f32::from(font.units_per_em());
    let expected = (f32::from(font.ascender()) - f32::from(font.descender())) * scale;
    let mut scan = Scan::new(grid, scale);
    let size = [bounds.width() as usize, bounds.height() as usize];
    let mut image = ColorImage::filled(size, Color32::TRANSPARENT);
    let mut budget = 2 * size[0] * size[1];
    for outline in outlines {
        let glyph = outline.glyph();
        let bb = outline.px_bounds();
        let width = bb.width() as usize;
        let height = bb.height() as usize;
        if glyph.id.0 == 0
            || glyph.scale.x != glyph.scale.y
            || (glyph.scale.x - expected).abs() > 0.001
            || width == 0
            || width > 512
            || height == 0
            || height > size[1]
            || bb.min.x < bounds.min.x
            || bb.min.y < bounds.min.y
        {
            return None;
        }
        let left = (bb.min.x - bounds.min.x) as usize;
        let top = (bb.min.y - bounds.min.y) as usize;
        if left > size[0].checked_sub(width)? || top > size[1] - height {
            return None;
        }
        budget = budget.checked_sub(width * height)?;
        let offset = glyph.position - bb.min;
        scan.begin(vec2(offset.x, offset.y), width, height);
        // OutlinedGlyph exposes the placed glyph, but keeps its curves
        // private. Stream the same font's curves directly into the scanner.
        font.outline_glyph(GlyphId(glyph.id.0), &mut scan)?;
        if scan.remaining == 0 {
            return None;
        }
        scan.paint(&mut image, left, top, lut);
    }
    Some((image, bounds.min.to_vec2()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::{Font, FontRef, point};
    use egui::{FontDefinitions, FontFamily, pos2};

    #[test]
    fn foreground_selects_the_curve_before_opacity_is_applied() {
        assert_eq!(ink(Color32::from_black_alpha(153)), 0);
        assert_eq!(ink(Color32::from_white_alpha(128)), 7);
        assert_eq!(ink(Color32::from_rgb(140, 147, 176)), 4);
        assert_eq!(ink(Color32::from_rgb(120, 126, 150)), 3);
        for row in COVERAGE.iter() {
            assert_eq!((row[0], row[16]), (0, 255));
            assert!(row.windows(2).all(|pair| pair[0] <= pair[1]));
        }
        assert_eq!((COVERAGE[0][8], COVERAGE[7][8]), (108, 174));
    }

    #[test]
    fn smoothing_uses_the_fonts_rounded_physical_size_ranges() {
        let table = [0, 1, 0, 2, 0, 16, 0, 7, 255, 255, 0, 15];
        assert_eq!(Grid::from_gasp(&table, 16.25), Some(Grid::Horizontal));
        assert_eq!(Grid::from_gasp(&table, 16.5), Some(Grid::Symmetric));
        assert!(Grid::from_gasp(&table[..11], 12.).is_none());
        assert!(Grid::from_gasp(&[0, 0, 0, 0], 12.).is_none());
    }

    #[test]
    fn opposite_winding_leaves_holes_and_fractional_sides_keep_their_coverage() {
        for grid in [Grid::Symmetric, Grid::Horizontal] {
            let mut scan = Scan::new(grid, 1.);
            scan.begin(vec2(0., 3.), 4, 3);
            scan.move_to(0.25, 0.);
            scan.line_to(3.75, 0.);
            scan.line_to(3.75, 3.);
            scan.line_to(0.25, 3.);
            scan.close();
            scan.move_to(1., 1.);
            scan.line_to(1., 2.);
            scan.line_to(3., 2.);
            scan.line_to(3., 1.);
            scan.close();
            let mut image = ColorImage::filled([4, 3], Color32::TRANSPARENT);
            scan.paint(&mut image, 0, 0, &COVERAGE[0]);
            let side = COVERAGE[0][12];
            let alpha: Vec<_> = image.pixels.iter().map(|p| p.a()).collect();
            assert_eq!(
                alpha,
                [side, 255, 255, side, side, 0, 0, side, side, 255, 255, side]
            );
        }
    }

    #[test]
    fn a_run_preserves_glyph_offsets_and_rejects_incompatible_inputs() {
        let defs = FontDefinitions::default();
        let face = &defs.font_data[&defs.families[&FontFamily::Monospace][0]];
        let font = FontRef::try_from_slice_and_index(&face.font, face.index).unwrap();
        let em = 24.;
        let scale = font.height_unscaled() * em / font.units_per_em().unwrap();
        let mut bounds = Rect::NOTHING;
        let outlines = [(-15.75, 'O'), (2.25, 'g')].map(|(x, ch)| {
            let glyph = font
                .glyph_id(ch)
                .with_scale_and_position(scale, point(x, 0.));
            let outline = font.outline_glyph(glyph).unwrap();
            let bb = outline.px_bounds();
            bounds |= Rect::from_min_max(pos2(bb.min.x, bb.min.y), pos2(bb.max.x, bb.max.y));
            outline
        });
        let (dark, offset) = rasterize(face, &outlines, bounds, em, 0).unwrap();
        let (light, _) = rasterize(face, &outlines, bounds, em, 7).unwrap();
        assert_eq!(offset, bounds.min.to_vec2());
        assert_eq!(
            dark.size,
            [bounds.width() as usize, bounds.height() as usize]
        );
        let mass = |im: &ColorImage| im.pixels.iter().map(|c| u32::from(c.a())).sum::<u32>();
        assert!(mass(&dark) > 0 && mass(&light) > mass(&dark));
        assert!(rasterize(face, &outlines, bounds, em, 8).is_none());
        assert!(rasterize(face, &outlines, bounds, em * 2., 0).is_none());
        assert!(rasterize(face, &outlines, bounds.shrink(1.), em, 0).is_none());
        assert!(rasterize(face, &outlines, Rect::EVERYTHING, em, 0).is_none());
        assert!(rasterize(face, &[], bounds, em, 0).is_none());
    }
}
