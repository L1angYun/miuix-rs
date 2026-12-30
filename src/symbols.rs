// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of miuix-icons-symbol's VariableSymbol.kt and
// internal/SymbolOutline.kt. The converted outlines retain Apache-2.0.

//! Miuix variable symbols with continuous weights from 150 to 700.

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use egui::{Color32, ColorImage, Painter, Pos2, Rect, Vec2, emath::GuiRounding, pos2, vec2};

mod cache;
mod variable;
pub use variable::{SymbolCategory, SymbolError, SymbolMetrics, VariableSymbol};
pub mod painter;
pub mod vector;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Coverage {
    Area,
    Vector,
}

const VECTOR_MAX_SIDE: usize = 128;

fn desktop_coverage_key() -> egui::Id {
    egui::Id::new("miuix::desktop_symbol_coverage")
}

/// Use desktop vector coverage for small symbols in this context, including
/// variable weights and icon buttons. Defaults to full area coverage.
/// Explicit [`Symbol::paint_vector`] calls always request vector coverage.
pub fn set_desktop_coverage(ctx: &egui::Context, enabled: bool) {
    ctx.data_mut(|data| data.insert_temp(desktop_coverage_key(), enabled));
}

macro_rules! catalog {
    ($(($name:ident, $offset:literal, $category:literal, $argb:literal),)*) => {
        /// A built-in Miuix symbol. No system font or font registration is required.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub enum Symbol { $($name,)* }

        impl Symbol {
            pub const ALL: &'static [Self] = &[$(Self::$name,)*];
            pub const fn name(self) -> &'static str {
                match self { $(Self::$name => stringify!($name),)* }
            }
            pub const fn category(self) -> &'static str {
                match self { $(Self::$name => $category,)* }
            }
            fn offset(self) -> usize {
                match self { $(Self::$name => $offset,)* }
            }
            /// Native color for symbols with a color table entry.
            pub fn default_color(self) -> Option<Color32> {
                let argb: u32 = match self { $(Self::$name => $argb,)* };
                let [a,r,g,b] = argb.to_be_bytes();
                (argb != 0).then(|| Color32::from_rgba_unmultiplied(r,g,b,a))
            }
        }
    }
}
include!("symbols/outlines.rs");

/// Named positions on the continuous Miuix symbol weight axis.
pub struct SymbolWeights;

impl SymbolWeights {
    pub const MIN: f32 = 150.0;
    pub const LIGHT: f32 = 250.0;
    pub const NORMAL: f32 = 305.0;
    pub const REGULAR: f32 = 330.0;
    pub const MEDIUM: f32 = 430.0;
    pub const DEMIBOLD: f32 = 500.0;
    pub const MAX: f32 = 700.0;
}

const OUTLINES: &[u8] = include_bytes!("symbols/outlines.bin");
const REGULAR: f32 = SymbolWeights::REGULAR;
const EM_HEIGHT: f32 = 1330.0;
const ASCENT: f32 = 1040.0;

fn short(bytes: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn midpoint(a: Point, b: Point) -> Point {
    point((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

// Keep the native pixel grid and the rasterizer's area coverage. Its default
// curve tolerance can turn a small rounded corner into a single straight line.
// For n equal parameter intervals a quadratic deviates from each chord by
// at most |a - 2b + c| / (4 n²). Target 1/512 pixel without a larger bitmap.
fn area_quad(raster: &mut Rasterizer, a: Point, b: Point, c: Point) {
    let dx = a.x - 2.0 * b.x + c.x;
    let dy = a.y - 2.0 * b.y + c.y;
    let curvature = (dx * dx + dy * dy).sqrt();
    let segments = (128.0 * curvature).sqrt().ceil() as usize;
    let mut previous = a;
    for i in 1..segments {
        let t = i as f32 / segments as f32;
        let u = 1.0 - t;
        let next = point(
            u * u * a.x + 2.0 * u * t * b.x + t * t * c.x,
            u * u * a.y + 2.0 * u * t * b.y + t * t * c.y,
        );
        raster.draw_line(previous, next);
        previous = next;
    }
    raster.draw_line(previous, c);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    Frame,
    Fit,
    Mirror,
}

#[derive(Clone, Copy)]
pub(crate) enum SymbolRef<'a> {
    Catalog(Symbol),
    Custom(&'a VariableSymbol),
}

impl<'a> SymbolRef<'a> {
    fn bytes(self) -> &'a [u8] {
        match self {
            Self::Catalog(s) => &OUTLINES[s.offset()..],
            Self::Custom(s) => &s.bytes,
        }
    }

    fn name(self) -> &'a str {
        match self {
            Self::Catalog(s) => s.name(),
            Self::Custom(s) => &s.name,
        }
    }

    pub(crate) fn default_color(self) -> Option<Color32> {
        match self {
            Self::Catalog(s) => s.default_color(),
            Self::Custom(s) => s.default_color,
        }
    }

    pub(crate) fn metrics(self) -> SymbolMetrics {
        match self {
            Self::Custom(s) => s.metrics(),
            Self::Catalog(_) => {
                let b = self.bytes();
                SymbolMetrics {
                    advance_width: short(b, 0),
                    advance_width_delta_min: short(b, 2),
                    advance_width_delta_max: short(b, 4),
                    ..Default::default()
                }
            }
        }
    }

    pub(crate) fn width_ratio(self) -> f32 {
        let m = self.metrics();
        f32::from(m.advance_width) / m.em_height()
    }
}

impl Symbol {
    /// Intrinsic width divided by height at the regular weight. The painter's
    /// layout remains stable as the outline weight changes.
    pub fn width_ratio(self) -> f32 {
        SymbolRef::Catalog(self).width_ratio()
    }

    /// Interpolated horizontal advance in font design units (1330 per em).
    pub fn advance_width_at(self, weight: f32) -> f32 {
        SymbolRef::Catalog(self).metrics().advance_width_at(weight)
    }

    /// Center the Regular (330) symbol in `rect`, preserving native padding.
    pub fn paint(self, painter: &Painter, rect: Rect, tint: Color32) {
        self.paint_weighted(painter, rect, tint, REGULAR);
    }

    // BackNavigationIcon.kt mirrors the icon layer, preserving the original
    // hit area and material. Direct Symbol painting keeps the catalog outline.
    pub(crate) fn paint_button(self, ui: &egui::Ui, painter: &Painter, rect: Rect, tint: Color32) {
        if matches!(self, Self::Back | Self::ChevronBackward) && crate::controls::reading_rtl(ui) {
            SymbolRef::Catalog(self).paint_with_coverage(
                painter,
                rect,
                tint,
                REGULAR,
                Placement::Mirror,
                Coverage::Area,
            );
        } else {
            self.paint(painter, rect, tint);
        }
    }

    /// Paint a regular symbol with approximate desktop ImageVector coverage
    /// for small UI icons. Larger images retain normal area coverage.
    pub fn paint_vector(self, painter: &Painter, rect: Rect, tint: Color32) {
        SymbolRef::Catalog(self).paint_with_coverage(
            painter,
            rect,
            tint,
            REGULAR,
            Placement::Frame,
            Coverage::Vector,
        );
    }

    /// Draw with a continuous weight clamped to the range 150–700.
    pub fn paint_weighted(self, painter: &Painter, rect: Rect, tint: Color32, weight: f32) {
        self.paint_in_box(painter, rect, tint, weight, false);
    }

    pub(crate) fn paint_in_box(
        self,
        painter: &Painter,
        rect: Rect,
        tint: Color32,
        weight: f32,
        fit_painter: bool,
    ) {
        SymbolRef::Catalog(self).paint_in_box(painter, rect, tint, weight, fit_painter);
    }
}

impl SymbolRef<'_> {
    pub(crate) fn paint_in_box(
        self,
        painter: &Painter,
        rect: Rect,
        tint: Color32,
        weight: f32,
        fit_painter: bool,
    ) {
        let placement = if fit_painter {
            Placement::Fit
        } else {
            Placement::Frame
        };
        self.paint_with_coverage(painter, rect, tint, weight, placement, Coverage::Area);
    }

    fn paint_with_coverage(
        self,
        painter: &Painter,
        rect: Rect,
        tint: Color32,
        weight: f32,
        placement: Placement,
        coverage: Coverage,
    ) {
        if !painter.is_visible()
            || !rect.is_finite()
            || !rect.is_positive()
            || !rect.size().is_finite()
            || !painter.clip_rect().intersects(rect)
        {
            return;
        }
        let ppp = painter.pixels_per_point();
        let ctx = painter.ctx();
        let max = ctx.input(|i| i.max_texture_side);
        let frame = (rect.size() * ppp).round().max(Vec2::splat(1.0));
        if max == 0 || !frame.is_finite() || !ppp.is_finite() || ppp <= 0.0 {
            return;
        }
        let mut origin = (rect.center() - frame / ppp * 0.5).round_to_pixels(ppp);
        // Symbol draws into an integer layout box. Icon uses ContentScale.Fit
        // at the regular advance. Compose rounds only the alignment offset,
        // then passes the unrounded fitted dimensions to the painter.
        let bounds = if placement == Placement::Fit {
            let ratio = self.width_ratio();
            let fitted = vec2(frame.x.min(frame.y * ratio), frame.y.min(frame.x / ratio));
            origin += ((frame - fitted.round()) * 0.5).round() / ppp;
            fitted
        } else {
            frame
        };
        let pixels = bounds.ceil();
        let ratio = (max as f32 / pixels.max_elem()).min(1.0);
        let dims = [pixels.x, pixels.y].map(|v| ((v * ratio).round() as usize).clamp(1, max));
        let texels = vec2(dims[0] as f32, dims[1] as f32);
        let extent = bounds * (texels / pixels);
        let texel_scale = pixels / texels;
        let shape = self.with_mask(
            ctx,
            (dims, extent),
            weight,
            max,
            coverage,
            |id, footprint, quad| {
                let mut offset = footprint.min.to_vec2() * texel_scale;
                let mut uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                if placement == Placement::Mirror {
                    // Reflect ink overhang about the frame's center and keep
                    // using the same cached mask in both directions.
                    offset.x = frame.x - footprint.max.x * texel_scale.x;
                    std::mem::swap(&mut uv.min.x, &mut uv.max.x);
                }
                let origin = origin + offset / ppp;
                let rect = Rect::from_min_size(origin, footprint.size() * texel_scale / ppp);
                quad.image(id, rect, uv, tint)
            },
        );
        painter.add(shape);
    }
}

#[cfg(test)]
impl Symbol {
    fn rasterize(self, dims: [usize; 2], weight: f32) -> ColorImage {
        SymbolRef::Catalog(self)
            .rasterize_bounds(
                dims,
                vec2(dims[0] as f32, dims[1] as f32),
                weight,
                4096,
                Coverage::Area,
            )
            .0
    }
}

impl SymbolRef<'_> {
    fn rasterize_bounds(
        self,
        dims: [usize; 2],
        bounds: Vec2,
        weight: f32,
        max: usize,
        coverage: Coverage,
    ) -> (ColorImage, Rect) {
        // Header: advance and its two master deltas, then exclusive contour ends.
        let bytes = self.bytes();
        let m = self.metrics();
        let (delta, factor) = m.variation(weight);
        let advance = m.advance_width_at(weight).max(1.0);
        let Vec2 {
            x: width,
            y: height,
        } = bounds;
        let scale = (width / advance).min(height / m.em_height());
        let ox = (width - advance * scale) * 0.5;
        let oy = (height - m.em_height() * scale) * 0.5;
        let count = short(bytes, 6) as usize;
        let points = &bytes[8 + count * 2..];
        // Records hold an on-curve bit, x/y, and two pairs of variation deltas.
        let raw_point = |i: usize| {
            let p = &points[13 * i..];
            let coord = |j| f32::from(short(p, j)) + f32::from(short(p, j + 2 * delta)) * factor;
            (
                point(
                    ox + coord(1) * scale,
                    oy + (f32::from(m.ascent) - coord(3)) * scale,
                ),
                p[0] != 0,
            )
        };
        // DrawScope allows ink outside the em box (for example, the top of
        // CompressedFile at bold weights). All quadratic segments lie inside
        // their control hull. Extend the texture without moving the layout.
        let frame = vec2(dims[0] as f32, dims[1] as f32);
        let mut hull = Rect::from_min_size(Pos2::ZERO, frame);
        let point_count = short(bytes, 6 + count * 2) as usize;
        for i in 0..point_count {
            let (p, _) = raw_point(i);
            hull.extend_with(pos2(p.x, p.y));
        }
        // Custom points may extend well to the left of the frame. When the
        // texture is full, preserve their footprint and sample it at a lower
        // resolution. Negative scanline columns can overflow raster indices.
        let limit = Vec2::splat(max as f32);
        let spare = match self {
            Self::Catalog(_) => limit - frame,
            Self::Custom(_) => Vec2::INFINITY,
        };
        // A fitted edge can round a fraction of one ulp past the frame.
        // Avoid allocating a transparent extra row or column in that case.
        let pad = |overhang: Vec2| (overhang - frame * f32::EPSILON).max(Vec2::ZERO).ceil();
        let before = pad(-hull.min.to_vec2()).min(spare);
        let after = pad(hull.max.to_vec2() - frame).min(spare - before);
        let extent = frame + before + after;
        let footprint = Rect::from_min_size(Pos2::ZERO - before, extent);
        let size = extent.min(limit);
        let sampling = size / extent;
        let at = |i| {
            let (p, on) = raw_point(i);
            (
                point((p.x + before.x) * sampling.x, (p.y + before.y) * sampling.y),
                on,
            )
        };
        let dims = [size.x as usize, size.y as usize];
        let mut raster = Rasterizer::new(dims[0], dims[1]);
        // A 56dp preview at 3x is already 168px. Keep area coverage
        // equally precise on both sides of the desktop vector cutoff.
        let vector = coverage == Coverage::Vector && dims[0].max(dims[1]) <= VECTOR_MAX_SIDE;
        let line = if vector {
            vector::line
        } else {
            Rasterizer::draw_line
        };
        let quad = if vector { vector::quad } else { area_quad };
        let mut begin = 0;
        for c in 0..count {
            let end = short(bytes, 8 + c * 2) as usize;
            let first = begin;
            begin = end;
            if end - first < 2 {
                continue;
            }
            let (a, on_a) = at(first);
            let (b, on_b) = at(end - 1);
            let (start, range) = if on_a {
                (a, first + 1..end)
            } else if on_b {
                (b, first..end - 1)
            } else {
                (midpoint(a, b), first..end)
            };
            let mut pen = start;
            let mut control = None;
            for (p, on) in range.map(at).chain(std::iter::once((start, true))) {
                if on {
                    if let Some(ctrl) = control.take() {
                        quad(&mut raster, pen, ctrl, p);
                    } else {
                        line(&mut raster, pen, p);
                    }
                    pen = p;
                } else if let Some(ctrl) = control.replace(p) {
                    // TrueType inserts an implied midpoint between two controls.
                    let mid = midpoint(ctrl, p);
                    quad(&mut raster, pen, ctrl, mid);
                    pen = mid;
                }
            }
        }
        // Signed edge contributions cancel inside holes. Clamp the absolute
        // coverage only after accumulating all contours for nonzero fill.
        let mut image = ColorImage::filled(dims, Color32::TRANSPARENT);
        raster.for_each_pixel(|index, coverage| {
            let alpha = (255.0 * coverage.min(1.0)).round() as u8;
            image.pixels[index] = Color32::from_white_alpha(alpha);
        });
        (image, footprint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Context;

    #[test]
    fn navigation_masks_follow_quadratic_pixel_coverage_at_25px() {
        // Independent reference: split each native quadratic at intersections
        // with the pixel edges and integrate clamp(x - left, 0, 1) dy over
        // the pixel's Y interval, summing signed contours before rounding.
        // These samples lie on curves the default rasterizer approximates
        // too coarsely, including both outer corners and inner cutouts.
        for (symbol, samples) in [
            (Symbol::HomeFill, [(4, 9, 75), (3, 11, 30), (4, 10, 225)]),
            (Symbol::Photos, [(8, 8, 223), (8, 9, 234), (5, 20, 180)]),
            (
                Symbol::DecorationMaintenance,
                [(11, 22, 165), (3, 17, 137), (5, 16, 149)],
            ),
            (Symbol::Book, [(7, 20, 92), (3, 19, 220), (3, 4, 64)]),
            (
                Symbol::SettingsFill,
                [(4, 7, 142), (20, 17, 142), (10, 10, 87)],
            ),
        ] {
            let mask = symbol.rasterize([25; 2], REGULAR);
            assert_eq!(mask.size, [25; 2]);
            for (x, y, expected) in samples {
                let alpha = mask[(x, y)].a();
                assert!(
                    alpha.abs_diff(expected) <= 1,
                    "{symbol:?} ({x}, {y}): alpha {alpha}, expected {expected}"
                );
            }
        }
    }

    #[test]
    fn font_preview_keeps_quadratic_edges_at_triple_density() {
        // 56dp at 3x. Integrate the original Font.kt quadratics over
        // each pixel as in navigation_masks_follow_quadratic_pixel_coverage_at_25px.
        for (weight, x, y, expected) in [
            (SymbolWeights::MIN, 111, 123, 168),
            (SymbolWeights::LIGHT, 130, 72, 79),
            (SymbolWeights::NORMAL, 143, 69, 149),
            (SymbolWeights::REGULAR, 131, 74, 161),
            (SymbolWeights::MEDIUM, 116, 106, 46),
            (SymbolWeights::DEMIBOLD, 102, 104, 170),
            (SymbolWeights::MAX, 111, 93, 193),
        ] {
            let image = Symbol::Font.rasterize([168; 2], weight);
            let alpha = image[(x, y)].a();
            assert!(alpha.abs_diff(expected) <= 2, "Font at {weight}: {alpha}");
        }
    }

    #[test]
    fn intrinsic_width_tracks_the_regular_advance() {
        assert!(Symbol::Next.width_ratio() < 1.0);
        assert!(Symbol::SpeedPlayback0Point5x.width_ratio() > 1.0);
        assert!(Symbol::ALL.iter().all(|s| s.width_ratio() > 0.0));
    }

    #[test]
    fn advance_deltas_interpolate_and_clamp_on_both_sides_of_regular() {
        let wide = Symbol::SpeedPlayback0Point5x;
        assert_eq!(wide.advance_width_at(f32::NAN), 1900.0);
        assert_eq!(wide.advance_width_at(515.0), 1945.0);
        assert_eq!(wide.advance_width_at(1200.0), 1990.0);
        assert_eq!(Symbol::Selfie.advance_width_at(0.0), 1331.0);
        assert_eq!(Symbol::Selfie.advance_width_at(240.0), 1330.5);
        assert_eq!(Symbol::SecurityBolt.advance_width_at(240.0), 1330.5);
        assert_eq!(Symbol::ForestDisasters.advance_width_at(515.0), 1329.0);
        for &symbol in Symbol::ALL {
            assert_eq!(
                symbol.width_ratio(),
                symbol.advance_width_at(REGULAR) / EM_HEIGHT
            );
        }
    }

    #[test]
    fn the_entire_catalog_rasterizes_at_each_master() {
        assert_eq!(Symbol::ALL.len(), 920);
        for &symbol in Symbol::ALL {
            for weight in [150.0, REGULAR, 700.0] {
                let image = symbol.rasterize([32; 2], weight);
                assert!(
                    image.pixels.iter().any(|p| p.a() > 0),
                    "{symbol:?} at {weight}"
                );
            }
        }
    }

    #[test]
    fn hand_authored_font_is_a_variable_content_symbol() {
        let glyph = Symbol::Font;
        assert_eq!(glyph.name(), "Font");
        assert_eq!(glyph.category(), "Content");
        assert_eq!(glyph.default_color(), None);
        let coverage = [150., 240., REGULAR, 500., 700.].map(|weight| {
            glyph
                .rasterize([96; 2], weight)
                .pixels
                .iter()
                .map(|p| u32::from(p.a()))
                .sum::<u32>()
        });
        assert!(coverage.windows(2).all(|p| p[0] < p[1]), "{coverage:?}");
    }

    #[test]
    fn search_interpolates_on_both_sides_of_regular() {
        let ink = [150.0, 250.0, REGULAR, 430.0, 700.0].map(|weight| {
            Symbol::Search
                .rasterize([64; 2], weight)
                .pixels
                .iter()
                .map(|pixel| u32::from(pixel.a()))
                .sum::<u32>()
        });
        assert!(ink.windows(2).all(|pair| pair[0] < pair[1]), "{ink:?}");
    }

    #[test]
    fn search_preserves_the_lens_hole_and_handle() {
        let image = Symbol::Search.rasterize([100; 2], REGULAR);
        assert_eq!(image[(42, 42)], Color32::TRANSPARENT);
        assert_eq!(image[(42, 15)], Color32::WHITE);
        assert_eq!(image[(80, 80)], Color32::WHITE);
        assert!(image.pixels.iter().any(|p| (1..255).contains(&p.a())));
    }

    #[test]
    fn overhang_respects_the_texture_limit_without_rescaling_the_glyph() {
        let glyph = Symbol::CompressedFile;
        let size = Vec2::splat(56.0);
        let (full, _) = SymbolRef::Catalog(glyph).rasterize_bounds(
            [56; 2],
            size,
            SymbolWeights::MAX,
            57,
            Coverage::Area,
        );
        let (limited, frame) = SymbolRef::Catalog(glyph).rasterize_bounds(
            [56; 2],
            size,
            SymbolWeights::MAX,
            56,
            Coverage::Area,
        );
        assert_eq!(full.size, [56, 57]);
        assert_eq!(limited.size, [56, 56]);
        assert_eq!(frame, Rect::from_min_size(Pos2::ZERO, size));
        for (pixel, reference) in limited.pixels.iter().zip(&full.pixels[56..]) {
            assert!(pixel.a().abs_diff(reference.a()) <= 1);
        }
    }

    #[test]
    fn more_has_three_vertical_dots_at_multiple_scales() {
        for side in [24, 30, 48] {
            let image = Symbol::More.rasterize([side; 2], REGULAR);
            let mut runs = 0;
            let mut inside = false;
            for y in 0..side {
                let filled = image[(side / 2, y)].a() > 127;
                if filled && !inside {
                    runs += 1;
                }
                inside = filled;
            }
            assert_eq!(runs, 3);
        }
    }

    #[test]
    fn measuring_pass_does_not_evict_presented_masks() {
        let ctx = Context::default();
        let mask = |ctx: &Context| {
            Symbol::Settings
                .mask(
                    ctx,
                    [24; 2],
                    Vec2::splat(24.0),
                    REGULAR,
                    4096,
                    Coverage::Area,
                )
                .0
        };
        let mut first = None;
        let _ = ctx.run(Default::default(), |ctx| first = Some(mask(ctx)));
        let mut presented = None;
        let output = ctx.run(Default::default(), |ctx| {
            if ctx.current_pass_index() == 0 {
                ctx.request_discard("a child consumed part of the wheel delta");
            } else {
                presented = Some(mask(ctx));
            }
        });
        assert_eq!(output.platform_output.num_completed_passes, 2);
        assert_eq!(first, presented);
        assert!(output.textures_delta.set.is_empty());
        assert!(output.textures_delta.free.is_empty());

        let hidden = ctx.run(Default::default(), |_| {});
        assert!(hidden.textures_delta.free.contains(&first.unwrap()));
    }

    #[test]
    fn masks_share_sizes_and_evict_old_entries() {
        let ctx = Context::default();
        let mask = |symbol: Symbol, side: usize, weight| {
            symbol
                .mask(
                    &ctx,
                    [side; 2],
                    Vec2::splat(side as f32),
                    weight,
                    4096,
                    Coverage::Area,
                )
                .0
        };
        let symbol = Symbol::Settings;
        let first = mask(symbol, 24, REGULAR);
        assert_ne!(first, mask(symbol, 36, REGULAR));
        assert_ne!(first, mask(Symbol::Search, 24, REGULAR));
        assert_eq!(first, mask(symbol, 24, REGULAR));
        assert_ne!(first, mask(symbol, 24, 430.0));
        assert_eq!(first, mask(symbol, 24, f32::NAN));
        assert_eq!(mask(symbol, 24, 0.0), mask(symbol, 24, 150.0));
        assert_eq!(mask(symbol, 24, 1200.0), mask(symbol, 24, 700.0));
        let _ = ctx.run(Default::default(), |_| {});
        let next = ctx.run(Default::default(), |_| {
            for side in 40..44 {
                mask(symbol, side, REGULAR);
            }
        });
        assert!(next.textures_delta.free.contains(&first));
        assert_ne!(first, mask(symbol, 24, REGULAR));
    }

    #[test]
    fn visible_presets_stay_cached_during_preview_animation() {
        let ctx = Context::default();
        let mut ids = Vec::new();
        let mut draw = |preview| {
            ctx.run(Default::default(), |ctx| {
                ids.clear();
                for weight in [250.0, 305.0, 330.0, 430.0, 500.0] {
                    ids.push(Symbol::Next.mask(
                        ctx,
                        [28; 2],
                        Vec2::splat(28.0),
                        weight,
                        4096,
                        Coverage::Area,
                    ));
                }
                let id = Symbol::Next.mask(
                    ctx,
                    [56; 2],
                    Vec2::splat(56.0),
                    preview,
                    4096,
                    Coverage::Area,
                );
                assert!(!ids.contains(&id));
            })
        };
        let _ = draw(345.0);
        let same = draw(345.0);
        assert!(same.textures_delta.set.is_empty());
        assert!(same.textures_delta.free.is_empty());
        let changed = draw(345.5);
        assert_eq!(changed.textures_delta.set.len(), 1);
        assert_eq!(changed.textures_delta.free.len(), 1);
    }
}
