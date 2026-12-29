// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop A8 masks for uniformly scaled TrueType runs with a v1 gasp table.
//! Skiko 0.156.1 uses JetBrains/skia m156-6416302ae5. See SkMaskGamma.cpp
//! for the contrast transfer, SkScalerContext.h for parameter precision and
//! SkScalerContext_win_dw.cpp for the choice of symmetric smoothing. The
//! Windows reference's paired light/dark coverage levels match gamma 1.8,
//! contrast 0.5. The two sampling grids approximate its 9/17 distinct levels.
//! Snap the local outline to 1/64 px before finding analytic intersections
//! with the sample rows. The same shape is reusable at integer translations.
//! MiSans stems in the Windows reference include samples exactly on both
//! sides of a straight stroke, including its lower and left boundaries.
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
pub(super) static COVERAGE: LazyLock<[[u8; 17]; 8]> = LazyLock::new(|| {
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
    // Whether the first edge owns its start and the last owns its end.
    // None until a contour has extended in both dimensions.
    first_inclusive: Option<bool>,
    last_inclusive: bool,
    stride: usize,
    height: usize,
    deltas: Vec<i32>,
    remaining: usize,
}

impl Scan {
    // Bound segment and crossing work even for overlapping contours.
    const WORK_LIMIT: usize = 4 * 1024 * 1024;

    fn new(grid: Grid, scale: f32) -> Self {
        Self {
            grid,
            scale,
            origin: Vec2::ZERO,
            first: Vec2::ZERO,
            pen: Vec2::ZERO,
            first_inclusive: None,
            last_inclusive: false,
            stride: 0,
            height: 0,
            deltas: Vec::new(),
            remaining: Self::WORK_LIMIT,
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
        // Round in glyph space so the same fractional placement gives the
        // same answer even far from the origin of a long run.
        let snap = |v: f32| (v * (self.scale * 64.) + 0.5).floor() / 64.;
        self.origin + vec2(snap(x), snap(-y))
    }

    fn edge(&mut self, to: Vec2) {
        let from = std::mem::replace(&mut self.pen, to);
        self.segment(from, None, to);
    }

    /// A line or a quadratic monotone in y. Reversing a quadratic exchanges
    /// the endpoints but leaves its control point unchanged.
    fn segment(&mut self, from: Vec2, control: Option<Vec2>, to: Vec2) {
        self.remaining = self.remaining.saturating_sub(1);
        if self.remaining == 0 {
            return;
        }
        // Delay the initial straight run until a turn. An entire contour
        // may have collapsed onto a sample line when snapped to 1/64 px.
        if self.first_inclusive.is_none() {
            let p = self.first;
            if (p.x == from.x && p.x == to.x && control.is_none_or(|b| b.x == p.x))
                || (p.y == from.y && p.y == to.y && control.is_none_or(|b| b.y == p.y))
            {
                return;
            }
            if p != from {
                self.draw(p, None, from);
            }
        }
        self.draw(from, control, to);
    }

    fn draw(&mut self, from: Vec2, control: Option<Vec2>, to: Vec2) {
        if from == to {
            return;
        }
        // TrueType's clockwise exterior has ink on its right in screen
        // coordinates. The normal half-open scan already owns the top and
        // right sides. Also include leftward bottoms and upward left sides.
        let horizontal = from.y == to.y;
        let vertical = from.x == to.x && control.is_none_or(|b| b.x == from.x);
        let bottom = horizontal && from.x > to.x;
        let starts = bottom || from.y < to.y;
        if self.first_inclusive.is_none() {
            self.first_inclusive = Some(starts);
        } else if self.last_inclusive && starts {
            self.shared_sample(from);
        }
        self.last_inclusive = bottom || (vertical && from.y > to.y);
        if horizontal && !bottom {
            return;
        }
        if bottom || vertical {
            match self.grid {
                Grid::Symmetric => self.axis::<4, 4>(from, to),
                Grid::Horizontal => self.axis::<8, 1>(from, to),
            }
            return;
        }
        let (a, c, sign) = if from.y < to.y {
            (from, to, 1)
        } else {
            (to, from, -1)
        };
        if let Some(b) = control {
            // P(t) = a + 2ut + vt². The rationalized root avoids subtracting
            // near-equal numbers and remains valid when the y term is linear.
            let u = b - a;
            let v = (c - b) - u;
            self.span(a.y, c.y, sign, |y| {
                let h = y - a.y;
                let denom = u.y + (u.y * u.y + v.y * h).max(0.).sqrt();
                // A horizontal tangent can coincide with the first sample.
                let t = if denom > 0. {
                    (h / denom).clamp(0., 1.)
                } else {
                    0.
                };
                a.x + t * (2. * u.x + t * v.x)
            });
        } else {
            let slope = (c.x - a.x) / (c.y - a.y);
            self.span(a.y, c.y, sign, |y| a.x + (y - a.y) * slope);
        }
    }

    fn axis<const NX: usize, const NY: usize>(&mut self, from: Vec2, to: Vec2) {
        let left = |x: f32| (x * NX as f32 - 0.5).ceil() as usize;
        let right = |x: f32| (x * NX as f32 + 0.5) as usize;
        if from.y == to.y {
            // Only an exact tie needs an extra interval on this subrow.
            let sample = from.y * NY as f32 - 0.5;
            let i = sample as usize;
            if i < self.height * NY && sample == i as f32 {
                self.delta::<NX>(i / NY, left(to.x), -1);
                self.delta::<NX>(i / NY, right(from.x), 1);
            }
            return;
        }
        let (top, bottom, sign, q) = if from.y < to.y {
            (from.y, to.y, 1, right(from.x))
        } else {
            (to.y, from.y, -1, left(from.x))
        };
        // A vertical stem crosses at the same x on every subrow. Add its
        // contribution once per pixel row, including partial end rows.
        let samples = self.rows::<NY>(top, bottom);
        let mut start = samples.start;
        while start < samples.end {
            let row = start / NY;
            let end = ((row + 1) * NY).min(samples.end);
            self.delta::<NX>(row, q, sign * (end - start) as i32);
            start = end;
        }
    }

    // If both adjacent intervals include the same endpoint, their signed
    // crossings differ by one sample there. Cancel that duplicate only.
    fn shared_sample(&mut self, p: Vec2) {
        let (nx, ny) = match self.grid {
            Grid::Symmetric => (4, 4),
            Grid::Horizontal => (8, 1),
        };
        let x = p.x * nx as f32 - 0.5;
        let y = p.y * ny as f32 - 0.5;
        let (i, j) = (x as usize, y as usize);
        if x == i as f32 && y == j as f32 && i / nx < self.stride - 1 && j / ny < self.height {
            let at = (j / ny) * self.stride + i / nx;
            self.deltas[at] += 1;
            self.deltas[at + 1] -= 1;
        }
    }

    fn span(&mut self, top: f32, bottom: f32, sign: i32, x_at: impl Fn(f32) -> f32) {
        // Specialize both the grid and the intersection outside the inner loop.
        match self.grid {
            Grid::Symmetric => self.crossings::<4, 4>(top, bottom, sign, x_at),
            Grid::Horizontal => self.crossings::<8, 1>(top, bottom, sign, x_at),
        }
    }

    fn rows<const NY: usize>(&mut self, top: f32, bottom: f32) -> std::ops::Range<usize> {
        // Half-open intervals include a shared vertex once. At a minimum the
        // two equal crossings cancel, and at a maximum both are excluded.
        let row = |y: f32| ((y * NY as f32 - 0.5).ceil() as usize).min(self.height * NY);
        let start = row(top);
        let end = row(bottom);
        if start >= end {
            return 0..0;
        }
        self.remaining = self.remaining.saturating_sub(end - start);
        if self.remaining == 0 {
            return 0..0;
        }
        start..end
    }

    fn crossings<const NX: usize, const NY: usize>(
        &mut self,
        top: f32,
        bottom: f32,
        sign: i32,
        x_at: impl Fn(f32) -> f32,
    ) {
        for sample in self.rows::<NY>(top, bottom) {
            let y = (sample as f32 + 0.5) / NY as f32;
            let q = (x_at(y) * NX as f32 + 0.5) as usize;
            self.delta::<NX>(sample / NY, q, sign);
        }
    }

    fn delta<const NX: usize>(&mut self, row: usize, q: usize, sign: i32) {
        let column = q / NX;
        if column >= self.stride - 1 {
            return;
        }
        // One crossing covers part of this pixel and all subsequent
        // pixels until a crossing of the opposite winding cancels it.
        let at = row * self.stride + column;
        self.deltas[at] += sign * (NX - q % NX) as i32;
        self.deltas[at + 1] += sign * (q % NX) as i32;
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
        self.first_inclusive = None;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.edge(self.map(x, y));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let c = self.map(x, y);
        let a = std::mem::replace(&mut self.pen, c);
        let b = self.map(cx, cy);
        if b.y >= a.y.min(c.y) && b.y <= a.y.max(c.y) {
            self.segment(a, Some(b), c);
            return;
        }
        // Split once at the interior y extremum. The derivative there is
        // horizontal, so both new controls share the exact same y. Rounding
        // this point again could flip which side owns a sample on a tangent.
        let t = (a.y - b.y) / ((a.y - b.y) + (c.y - b.y));
        let left = a + (b - a) * t;
        let right = b + (c - b) * t;
        let mid = left + (right - left) * t;
        self.segment(a, Some(vec2(left.x, mid.y)), mid);
        self.segment(mid, Some(vec2(right.x, mid.y)), c);
    }

    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        // Cubic outlines use the general rasterizer.
        self.remaining = 0;
    }

    fn close(&mut self) {
        self.edge(self.first);
        if self.last_inclusive && self.first_inclusive == Some(true) {
            self.shared_sample(self.first);
        }
    }
}

pub(super) fn rasterize(
    face: &FontData,
    outlines: &[OutlinedGlyph],
    bounds: Rect,
    em: f32,
    ink: u8,
) -> Option<(ColorImage, Vec2)> {
    Rasterizer::new(face, em)?.rasterize(outlines, bounds, ink)
}

// Multiple atlas misses in one run share the parsed font, smoothing
// settings and scratch buffer. Nothing borrows the font across frames.
pub(super) struct Rasterizer<'a> {
    pub(super) font: Face<'a>,
    expected: f32,
    scan: Scan,
}

impl<'a> Rasterizer<'a> {
    pub(super) fn new(face: &'a FontData, em: f32) -> Option<Self> {
        Self::from_face(Face::parse(&face.font, face.index).ok()?, em)
    }

    pub(super) fn from_face(font: Face<'a>, em: f32) -> Option<Self> {
        if !(8.0..=192.).contains(&em) {
            return None;
        }
        let raw = font.raw_face();
        raw.table(Tag::from_bytes(b"glyf"))?;
        let grid = Grid::from_gasp(raw.table(Tag::from_bytes(b"gasp"))?, em)?;
        let scale = em / f32::from(font.units_per_em());
        let expected = (f32::from(font.ascender()) - f32::from(font.descender())) * scale;
        Some(Self {
            font,
            expected,
            scan: Scan::new(grid, scale),
        })
    }

    pub(super) fn rasterize(
        &mut self,
        outlines: &[OutlinedGlyph],
        bounds: Rect,
        ink: u8,
    ) -> Option<(ColorImage, Vec2)> {
        self.draw(
            outlines.iter().map(|o| (o.glyph(), o.px_bounds())),
            bounds,
            ink,
        )
    }

    pub(super) fn draw<'g>(
        &mut self,
        glyphs: impl ExactSizeIterator<Item = (&'g ab_glyph::Glyph, ab_glyph::Rect)>,
        bounds: Rect,
        ink: u8,
    ) -> Option<(ColorImage, Vec2)> {
        if !(1..=512).contains(&glyphs.len())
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
        let scan = &mut self.scan;
        scan.remaining = Scan::WORK_LIMIT;
        let size = [bounds.width() as usize, bounds.height() as usize];
        let mut image = ColorImage::filled(size, Color32::TRANSPARENT);
        let mut budget = 2 * size[0] * size[1];
        for (glyph, bb) in glyphs {
            let width = bb.width() as usize;
            let height = bb.height() as usize;
            if glyph.id.0 == 0
                || glyph.scale.x != glyph.scale.y
                || (glyph.scale.x - self.expected).abs() > 0.001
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
            // Stream the curves directly into the scanner.
            self.font.outline_glyph(GlyphId(glyph.id.0), scan)?;
            if scan.remaining == 0 {
                return None;
            }
            scan.paint(&mut image, left, top, lut);
        }
        Some((image, bounds.min.to_vec2()))
    }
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

    fn row(scan: &Scan) -> Vec<u8> {
        let mut image = ColorImage::filled([scan.stride - 1, 1], Color32::TRANSPARENT);
        scan.paint(&mut image, 0, 0, &COVERAGE[0]);
        image.pixels.iter().map(|p| p.a()).collect()
    }

    #[test]
    fn straight_boundaries_include_samples_once_even_at_corners_and_counters() {
        fn trace(scan: &mut Scan, points: &[(f32, f32)]) {
            scan.move_to(points[0].0, -points[0].1);
            for &(x, y) in &points[1..] {
                scan.line_to(x, -y);
            }
            scan.close();
        }
        for (grid, nx, ny) in [(Grid::Symmetric, 4, 4), (Grid::Horizontal, 8, 1)] {
            let mut scan = Scan::new(grid, 1.);
            let dx = 0.5 / nx as f32;
            let dy = 0.5 / ny as f32;
            for offset in [-1. / 64., 0., 1. / 64.] {
                let l = dx + offset;
                let r = 1. - l;
                let b = 1. - dy - offset;
                for t in [0., dy + offset] {
                    if t >= b {
                        continue;
                    }
                    // Count actual sample centres independently of the
                    // winding buffer. A counter removes its strict interior.
                    let mut solid = 0;
                    let mut hole = 0;
                    for j in 0..ny {
                        let y = (j as f32 + 0.5) / ny as f32;
                        for i in 0..nx {
                            let x = (i as f32 + 0.5) / nx as f32;
                            solid += usize::from(l <= x && x <= r && t <= y && y <= b);
                            hole += usize::from(l < x && x < r && t < y && y < b);
                        }
                    }
                    let mut rect = [(l, t), (r, t), (r, b), (l, b)];
                    let factor = 16 / (nx * ny);
                    // A font may start a contour on any corner.
                    for _ in 0..4 {
                        scan.begin(Vec2::ZERO, 1, 1);
                        trace(&mut scan, &rect);
                        assert_eq!(row(&scan), [COVERAGE[0][solid * factor]]);

                        scan.begin(Vec2::ZERO, 1, 1);
                        trace(&mut scan, &[(0., 0.), (1., 0.), (1., 1.), (0., 1.)]);
                        let mut counter = rect;
                        counter.reverse();
                        trace(&mut scan, &counter);
                        assert_eq!(row(&scan), [COVERAGE[0][16 - hole * factor]]);
                        rect.rotate_left(1);
                    }
                }
            }
        }
    }

    #[test]
    fn contours_collapsed_onto_a_sample_line_leave_no_ink() {
        for (grid, x, y) in [
            (Grid::Symmetric, 0.125, 0.375),
            (Grid::Horizontal, 0.0625, 0.5),
        ] {
            let mut scan = Scan::new(grid, 1.);
            scan.begin(Vec2::ZERO, 2, 1);
            scan.move_to(x, 0.);
            scan.line_to(x, -1.);
            scan.quad_to(x, -0.75, x, -0.25);
            scan.close();
            scan.move_to(0., -y);
            scan.line_to(2., -y);
            scan.line_to(0.25, -y);
            scan.close();
            assert_eq!(row(&scan), [0, 0]);
        }
    }

    #[test]
    fn a_stem_groups_subrows_without_filling_its_partial_ends() {
        let mut scan = Scan::new(Grid::Symmetric, 1.);
        scan.begin(Vec2::ZERO, 2, 3);
        scan.move_to(0.125, -0.5);
        scan.line_to(1.875, -0.5);
        scan.line_to(1.875, -2.25);
        scan.line_to(0.125, -2.25);
        scan.close();
        let mut image = ColorImage::filled([2, 3], Color32::TRANSPARENT);
        scan.paint(&mut image, 0, 0, &COVERAGE[0]);
        for (row, level) in [8, 16, 4].into_iter().enumerate() {
            for col in 0..2 {
                assert_eq!(image[(col, row)].a(), COVERAGE[0][level]);
            }
        }
    }

    #[test]
    fn quadratic_with_linear_y_has_the_same_coverage_in_both_directions() {
        // x = 4y² at y = 1/8, 3/8, 5/8, 7/8 covers 0, 2, 6, 12 subpixels.
        let mut scan = Scan::new(Grid::Symmetric, 1.);
        scan.begin(Vec2::ZERO, 4, 1);
        scan.move_to(0., 0.);
        scan.quad_to(0., -0.5, 4., -1.);
        scan.line_to(0., -1.);
        scan.close();
        let lut = &COVERAGE[0];
        let expected = [lut[10], lut[6], lut[4], 0];
        assert_eq!(row(&scan), expected);

        scan.begin(Vec2::ZERO, 4, 1);
        scan.move_to(0., 0.);
        scan.line_to(0., -1.);
        scan.line_to(4., -1.);
        scan.quad_to(0., -0.5, 0., 0.);
        scan.close();
        assert_eq!(row(&scan), expected);
    }

    #[test]
    fn interior_extremum_splits_the_arch_and_a_tangent_has_no_area() {
        // y = (x - 1)² intersects each sampled row at 1 ± sqrt(y).
        for (grid, level) in [(Grid::Symmetric, 10), (Grid::Horizontal, 12)] {
            let mut scan = Scan::new(grid, 1.);
            scan.begin(vec2(0., 1.), 2, 1);
            scan.move_to(0., 0.);
            scan.quad_to(1., 2., 2., 0.);
            scan.close();
            assert_eq!(row(&scan), [COVERAGE[0][level]; 2]);
        }
        let mut scan = Scan::new(Grid::Horizontal, 1.);
        scan.begin(vec2(0., 1.), 2, 1);
        scan.move_to(0., 0.);
        scan.quad_to(1., 1., 2., 0.);
        scan.close();
        assert_eq!(row(&scan), [0, 0]);
    }

    #[test]
    fn subpixel_flat_start_and_degenerate_contour_respect_the_local_grid() {
        let mut scan = Scan::new(Grid::Horizontal, 1.);
        scan.begin(vec2(0.25, 1.), 1, 1);
        assert_eq!(scan.map(0.12, 0.12), vec2(0.375, 0.875));
        for (depth, level) in [(1. / 64., 4), (1. / 256., 0)] {
            scan.begin(Vec2::ZERO, 1, 1);
            // The sample touches the start where dy/dt = 0. The smaller
            // excursion collapses to a horizontal edge after quantization.
            scan.move_to(0.25, -0.5);
            scan.quad_to(0.5, -0.5, 0.75, -0.5 - depth);
            scan.line_to(0., -0.5 - depth);
            scan.line_to(0., -0.5);
            scan.close();
            assert_eq!(row(&scan), [COVERAGE[0][level]]);
        }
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
    fn shared_rasterizer_preserves_every_phase_and_resets_the_work_budget() {
        let defs = FontDefinitions::default();
        let face = &defs.font_data["Hack"];
        let font = FontRef::try_from_slice_and_index(&face.font, face.index).unwrap();
        let em = 19.25;
        let scale = font.height_unscaled() * em / font.units_per_em().unwrap();
        let mut shared = Rasterizer::new(face, em).unwrap();
        for phase in 0..4 {
            for ch in ['W', 'i', 'g', 'A'] {
                let x = phase as f32 * 0.25;
                let glyph = font
                    .glyph_id(ch)
                    .with_scale_and_position(scale, point(x, 0.));
                let outline = font.outline_glyph(glyph).unwrap();
                let bb = outline.px_bounds();
                let bounds = Rect::from_min_max(pos2(bb.min.x, bb.min.y), pos2(bb.max.x, bb.max.y));
                let outlines = &[outline];
                let (expected, origin) = rasterize(face, outlines, bounds, em, 1).unwrap();
                shared.scan.remaining = 0;
                let (actual, offset) = shared.rasterize(outlines, bounds, 1).unwrap();
                assert_eq!(origin, offset);
                assert_eq!(actual.size, expected.size);
                assert_eq!(actual.pixels, expected.pixels, "{ch}, phase {phase}");
            }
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
        // Atlas entries keep only the subpixel phase. Restoring the integer
        // translation must reproduce the non-overlapping glyphs of a run.
        for outline in &outlines {
            let mut glyph = outline.glyph().clone();
            let shift = glyph.position.x.floor();
            glyph.position.x -= shift;
            let local = font.outline_glyph(glyph).unwrap();
            let bb = local.px_bounds();
            let rect = Rect::from_min_max(pos2(bb.min.x, bb.min.y), pos2(bb.max.x, bb.max.y));
            let (tile, origin) = rasterize(face, &[local], rect, em, 0).unwrap();
            let at = origin + vec2(shift, 0.) - offset;
            for y in 0..tile.size[1] {
                for x in 0..tile.size[0] {
                    assert_eq!(tile[(x, y)], dark[(at.x as usize + x, at.y as usize + y)]);
                }
            }
        }
        assert!(rasterize(face, &outlines, bounds, em, 8).is_none());
        assert!(rasterize(face, &outlines, bounds, em * 2., 0).is_none());
        assert!(rasterize(face, &outlines, bounds.shrink(1.), em, 0).is_none());
        assert!(rasterize(face, &outlines, Rect::EVERYTHING, em, 0).is_none());
        assert!(rasterize(face, &[], bounds, em, 0).is_none());
    }
}
