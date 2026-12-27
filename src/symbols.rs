// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of miuix-icons-symbol's VariableSymbol.kt and
// internal/SymbolOutline.kt. The converted outlines retain Apache-2.0.

//! Miuix variable symbols with continuous weights from 150 to 700.

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use egui::{
    Color32, ColorImage, Context, Id, Painter, Pos2, Rect, TextureHandle, TextureId,
    TextureOptions, Vec2, emath::GuiRounding, pos2,
};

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

const OUTLINES: &[u8] = include_bytes!("symbols/outlines.bin");
const REGULAR: f32 = 330.0;
const EM_HEIGHT: f32 = 1330.0;
const ASCENT: f32 = 1040.0;

fn short(bytes: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn midpoint(a: Point, b: Point) -> Point {
    point((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

type Masks = Vec<([usize; 2], f32, TextureHandle)>;

impl Symbol {
    /// Intrinsic width divided by height at the regular weight. The painter's
    /// layout remains stable as the outline weight changes.
    pub fn width_ratio(self) -> f32 {
        f32::from(short(OUTLINES, self.offset())) / EM_HEIGHT
    }

    /// Center the Regular (330) symbol in `rect`, preserving native padding.
    pub fn paint(self, painter: &Painter, rect: Rect, tint: Color32) {
        self.paint_weighted(painter, rect, tint, REGULAR);
    }

    /// Draw with a continuous weight clamped to the range 150–700.
    pub fn paint_weighted(self, painter: &Painter, rect: Rect, tint: Color32, weight: f32) {
        if !painter.is_visible()
            || !rect.is_finite()
            || !rect.is_positive()
            || !rect.size().is_finite()
            || !painter.clip_rect().intersects(rect)
        {
            return;
        }
        let ppp = painter.pixels_per_point();

        let weight = if weight.is_nan() {
            REGULAR
        } else {
            weight.clamp(150.0, 700.0)
        };
        let ctx = painter.ctx();
        let max = ctx.input(|i| i.max_texture_side);
        let pixels = (rect.size() * ppp).round().max(Vec2::splat(1.0));
        let size = pixels / ppp;
        let origin = (rect.center() - size * 0.5).round_to_pixels(ppp);
        let ratio = (max as f32 / pixels.max_elem()).min(1.0);
        let dims = [pixels.x, pixels.y].map(|v| ((v * ratio).round() as usize).clamp(1, max));
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        painter.image(
            self.mask(ctx, dims, weight),
            Rect::from_min_size(origin, size),
            uv,
            tint,
        );
    }

    fn mask(self, ctx: &Context, dims: [usize; 2], weight: f32) -> TextureId {
        let key = Id::new(("miuix::symbol", self));
        let cached = ctx.data_mut(|data| {
            let masks = data.get_temp_mut_or_default::<Masks>(key);
            let index = masks
                .iter()
                .position(|(size, w, _)| *size == dims && *w == weight)?;
            masks[..=index].rotate_right(1);
            Some(masks[0].2.id())
        });
        if let Some(id) = cached {
            return id;
        }

        // load_texture needs the context lock, so upload outside data_mut.
        let mask = ctx.load_texture(
            format!("miuix::{self:?}@{dims:?}/{weight}"),
            self.rasterize(dims, weight),
            TextureOptions::LINEAR,
        );
        let id = mask.id();
        ctx.data_mut(|data| {
            let masks = data.get_temp_mut_or_default::<Masks>(key);
            masks.insert(0, (dims, weight, mask));
            // Limit retained textures while resizing or changing monitor DPI.
            masks.truncate(4);
        });
        id
    }

    fn rasterize(self, dims: [usize; 2], weight: f32) -> ColorImage {
        // Header: advance and its two master deltas, then exclusive contour ends.
        let bytes = &OUTLINES[self.offset()..];
        let (delta, factor) = if weight < REGULAR {
            (2, (REGULAR - weight) / (REGULAR - 150.0))
        } else {
            (4, (weight - REGULAR) / (700.0 - REGULAR))
        };
        let advance =
            (f32::from(short(bytes, 0)) + f32::from(short(bytes, delta)) * factor).max(1.0);
        let [width, height] = dims.map(|v| v as f32);
        let scale = (width / advance).min(height / EM_HEIGHT);
        let ox = (width - advance * scale) * 0.5;
        let oy = (height - EM_HEIGHT * scale) * 0.5;
        let count = short(bytes, 6) as usize;
        let points = &bytes[8 + count * 2..];
        // Records hold an on-curve bit, x/y, and two pairs of variation deltas.
        let at = |i: usize| {
            let p = &points[13 * i..];
            let coord = |j| f32::from(short(p, j)) + f32::from(short(p, j + 2 * delta)) * factor;
            (
                point(ox + coord(1) * scale, oy + (ASCENT - coord(3)) * scale),
                p[0] != 0,
            )
        };
        let mut raster = Rasterizer::new(dims[0], dims[1]);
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
                        raster.draw_quad(pen, ctrl, p);
                    } else {
                        raster.draw_line(pen, p);
                    }
                    pen = p;
                } else if let Some(ctrl) = control.replace(p) {
                    // TrueType inserts an implied midpoint between two controls.
                    let mid = midpoint(ctrl, p);
                    raster.draw_quad(pen, ctrl, mid);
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
        image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intrinsic_width_tracks_the_regular_advance() {
        assert!(Symbol::Next.width_ratio() < 1.0);
        assert!(Symbol::SpeedPlayback0Point5x.width_ratio() > 1.0);
        assert!(Symbol::ALL.iter().all(|s| s.width_ratio() > 0.0));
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
    fn masks_share_sizes_and_evict_old_entries() {
        let ctx = Context::default();
        let symbol = Symbol::Settings;
        let first = symbol.mask(&ctx, [24; 2], REGULAR);
        assert_ne!(first, symbol.mask(&ctx, [36; 2], REGULAR));
        assert_ne!(first, Symbol::Search.mask(&ctx, [24; 2], REGULAR));
        assert_eq!(first, symbol.mask(&ctx, [24; 2], REGULAR));
        assert_ne!(first, symbol.mask(&ctx, [24; 2], 430.0));
        for side in 40..44 {
            symbol.mask(&ctx, [side; 2], REGULAR);
        }
        assert_ne!(first, symbol.mask(&ctx, [24; 2], REGULAR));
    }
}
