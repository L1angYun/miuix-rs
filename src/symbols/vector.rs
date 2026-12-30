// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Static vector snapshots of variable symbols, with unflattened quadratic curves.
//! Adapted from Miuix Symbol.kt and SymbolOutline.kt (Apache-2.0).

use super::{Point, Rasterizer, Symbol, SymbolRef, point, short};
use egui::{Color32, Pos2, Vec2, pos2, vec2};
use std::fmt::Write as _;

/// Absolute coordinates in the symbol's native, Y-down viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathNode {
    MoveTo(Pos2),
    LineTo(Pos2),
    /// Quadratic control point followed by the endpoint.
    QuadTo(Pos2, Pos2),
    Close,
}

/// A single nonzero-filled path. Keep all contours together to preserve holes.
/// Coordinates can extend beyond the viewport. No automatic RTL mirroring is applied.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageVector {
    /// Upstream display name, with the weight truncated to a signed 32-bit integer.
    /// Distinct fractional weights can share a name.
    pub name: String,
    /// Exact clamped weight used to compute the outline and advance.
    pub weight: f32,
    /// Intrinsic dimensions in logical points.
    pub default_size: Vec2,
    /// Weighted advance and em height in design units.
    pub viewport: Vec2,
    pub fill: Color32,
    pub nodes: Vec<PathNode>,
}

impl Symbol {
    /// Export inline SVG as in the upstream icon explorer. CSS controls the
    /// size and monochrome fill. Symbols with a native color keep that color.
    /// For a self-contained image with fixed dimensions use [ImageVector::to_svg].
    pub fn to_inline_svg(self, weight: f32) -> String {
        self.to_image_vector(weight).svg(None, self.default_color())
    }

    /// Export a static outline at a continuous weight, with a default height of 24.
    /// Values are clamped to 150–700 and NaN selects Regular. No painter is required.
    ///
    /// ```
    /// use miuix::{Symbol, symbols::SymbolWeights};
    /// let image = Symbol::Font.to_image_vector(SymbolWeights::MEDIUM).with_default_size(56.);
    /// assert_eq!(image.name, "Font@430");
    /// assert!(image.to_svg().contains("viewBox=\"0 0 1330 1330\""));
    /// ```
    #[must_use]
    pub fn to_image_vector(self, weight: f32) -> ImageVector {
        SymbolRef::Catalog(self).to_image_vector(weight)
    }
}

impl SymbolRef<'_> {
    pub(super) fn to_image_vector(self, weight: f32) -> ImageVector {
        let m = self.metrics();
        let weight = m.clamp_weight(weight);
        let (delta, factor) = m.variation(weight);
        let bytes = self.bytes();
        let count = short(bytes, 6) as usize;
        let points = &bytes[8 + 2 * count..];
        let at = |i: usize| {
            let p = &points[13 * i..];
            let coord = |j| f32::from(short(p, j)) + f32::from(short(p, j + 2 * delta)) * factor;
            (pos2(coord(1), f32::from(m.ascent) - coord(3)), p[0] != 0)
        };
        let total = short(bytes, 6 + 2 * count) as usize;
        let mut nodes = Vec::with_capacity(total + 2 * count);
        let mut first = 0;
        for c in 0..count {
            let end = short(bytes, 8 + 2 * c) as usize;
            if end - first >= 2 {
                append_contour(&mut nodes, first, end, at);
            }
            first = end;
        }
        let viewport = vec2(m.advance_width_at(weight).max(1.0), m.em_height());
        ImageVector {
            name: format!("{}@{}", self.name(), weight as i32),
            weight,
            default_size: vec2(24.0 * (viewport.x / viewport.y), 24.0),
            viewport,
            fill: self.default_color().unwrap_or(Color32::BLACK),
            nodes,
        }
    }
}

fn append_contour(
    nodes: &mut Vec<PathNode>,
    first: usize,
    end: usize,
    at: impl Fn(usize) -> (Pos2, bool),
) {
    use PathNode::*;
    let midpoint = |a: Pos2, b: Pos2| pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
    let (a, on_a) = at(first);
    let (b, on_b) = at(end - 1);
    let (start, range) = if on_a {
        (a, first + 1..end)
    } else if on_b {
        (b, first..end - 1)
    } else {
        (midpoint(a, b), first..end)
    };
    nodes.push(MoveTo(start));
    let mut control = None;
    for (p, on) in range.map(at) {
        if on {
            nodes.push(match control.take() {
                Some(ctrl) => QuadTo(ctrl, p),
                None => LineTo(p),
            });
        } else if let Some(ctrl) = control.replace(p) {
            nodes.push(QuadTo(ctrl, midpoint(ctrl, p)));
        }
    }
    if let Some(ctrl) = control {
        nodes.push(QuadTo(ctrl, start));
    }
    nodes.push(Close);
}

impl ImageVector {
    /// Set the intrinsic height, preserving the weighted aspect ratio.
    /// Invalid sizes leave the current dimensions unchanged.
    #[must_use]
    pub fn with_default_size(mut self, height: f32) -> Self {
        let size = vec2(height * (self.viewport.x / self.viewport.y), height);
        if size.is_finite() && size.min_elem() > 0.0 {
            self.default_size = size;
        }
        self
    }

    /// Serialize the snapshot as a standalone SVG with one compound path.
    pub fn to_svg(&self) -> String {
        self.svg(Some(self.default_size), Some(self.fill))
    }

    fn svg(&self, size: Option<Vec2>, fill: Option<Color32>) -> String {
        let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg""#);
        if let Some(size) = size {
            write!(svg, r#" width="{}" height="{}""#, size.x, size.y).expect("writing to a String");
        }
        write!(
            svg,
            r#" viewBox="0 0 {} {}"><path "#,
            self.viewport.x, self.viewport.y
        )
        .expect("writing to a String");
        if let Some(color) = fill {
            let [r, g, b, a] = color.to_srgba_unmultiplied();
            write!(
                svg,
                r##"fill="#{r:02x}{g:02x}{b:02x}" fill-opacity="{}""##,
                f32::from(a) / 255.0
            )
            .expect("writing to a String");
        } else {
            svg.push_str(r#"fill="currentColor""#);
        }
        svg.push_str(r#" fill-rule="nonzero" d=""#);
        for node in &self.nodes {
            match node {
                PathNode::MoveTo(p) => write!(svg, "M{} {}", p.x, p.y),
                PathNode::LineTo(p) => write!(svg, "L{} {}", p.x, p.y),
                PathNode::QuadTo(c, p) => write!(svg, "Q{} {} {} {}", c.x, c.y, p.x, p.y),
                PathNode::Close => svg.write_char('Z'),
            }
            .expect("writing to a String");
        }
        svg.push_str("\"/></svg>");
        svg
    }
}

// Small desktop masks use quarter-pixel y quantization. Exported paths retain
// the native coordinates before this coverage approximation.

fn snap(y: f32) -> f32 {
    (y * 4.0).round() * 0.25
}

fn quantize(p: Point) -> Point {
    point(p.x, snap(p.y))
}

pub(super) fn line(raster: &mut Rasterizer, a: Point, b: Point) {
    draw_snapped(raster, quantize(a), quantize(b));
}

fn draw_snapped(raster: &mut Rasterizer, a: Point, b: Point) {
    // Horizontal segments have no signed area. Skip the rasterizer dispatch.
    if a.y != b.y {
        raster.draw_line(a, b);
    }
}

pub(super) fn quad(raster: &mut Rasterizer, a: Point, b: Point, c: Point) {
    // Split at an interior y-extremum before advancing down the scan grid.
    if b.y < a.y.min(c.y) || b.y > a.y.max(c.y) {
        let t = (b.y - a.y) / ((b.y - a.y) + (b.y - c.y));
        let lerp = |p: Point, q: Point| point(p.x + t * (q.x - p.x), p.y + t * (q.y - p.y));
        let left = lerp(a, b);
        let right = lerp(b, c);
        let split = lerp(left, right);
        monotone(raster, a, left, split);
        monotone(raster, split, right, c);
    } else {
        monotone(raster, a, b, c);
    }
}

fn monotone(raster: &mut Rasterizer, a: Point, b: Point, c: Point) {
    let start = quantize(a);
    let end = quantize(c);
    if start.y == end.y {
        return;
    }
    let dx = a.x - 2.0 * b.x + c.x;
    let dy = a.y - 2.0 * b.y + c.y;
    // For two chords the maximum deviation before snapping is
    // |a - 2b + c| / 16. Allow one scan step (1/4 px) in total across
    // both axes. Further splitting these short arcs overfills round icons.
    let n = if dx.abs() + dy.abs() <= 4.0 {
        2
    } else {
        // Keep the tighter 1/8 px bound for larger curves.
        let squared = dx * dx + dy * dy;
        ((2.0 * squared.sqrt()).sqrt().ceil() as usize).next_power_of_two()
    };
    // Keep the contour direction for nonzero winding, but advance y from
    // the rounded upper vertex for either direction. Endpoints are shared.
    let top = start.y.min(end.y);
    let bottom = start.y.max(end.y);
    let bias = top - a.y.min(c.y);
    let mut prev = start;
    for i in 1..n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        let x = u * u * a.x + 2.0 * u * t * b.x + t * t * c.x;
        let y = u * u * a.y + 2.0 * u * t * b.y + t * t * c.y;
        // The upper and lower endpoints round independently. Advancing
        // from a rounded-up top must not overshoot a rounded-down bottom.
        let next = point(x, snap(y + bias).clamp(top, bottom));
        draw_snapped(raster, prev, next);
        prev = next;
    }
    draw_snapped(raster, prev, end);
}

#[cfg(test)]
mod tests {
    use super::super::{Coverage, REGULAR, Symbol, SymbolRef};
    use super::{PathNode::*, append_contour};
    use egui::{Color32, Context, Vec2, pos2, vec2};

    #[test]
    fn inline_svg_inherits_css_color_and_size_but_keeps_native_fill_and_holes() {
        let inline = Symbol::Font.to_inline_svg(430.25);
        let fixed = Symbol::Font.to_image_vector(430.25).to_svg();
        assert!(inline.contains("fill=\"currentColor\""));
        assert!(!inline.contains(" width=") && !inline.contains(" height="));
        assert!(fixed.contains("width=\"24\" height=\"24\""));
        assert!(fixed.contains("fill=\"#000000\""));
        assert_eq!(
            inline.split_once(" fill-rule=").unwrap().1,
            fixed.split_once(" fill-rule=").unwrap().1
        );
        assert_eq!(inline.matches('Z').count(), 4);
        let red = Symbol::FavoritesFill.to_inline_svg(REGULAR);
        assert!(red.contains("fill=\"#fa382e\""));
        assert!(!red.contains("currentColor"));
        let wide = Symbol::SpeedPlayback0Point5x.to_inline_svg(515.);
        assert!(wide.contains("viewBox=\"0 0 1945 1330\""));
        assert!(wide.contains("M1832 610.5Q1820 598 1807.75 598"));
    }

    #[test]
    fn search_exports_the_lens_and_its_counter_as_one_nonzero_path() {
        let image = Symbol::Search.to_image_vector(REGULAR);
        assert_eq!(image.default_size, Vec2::splat(24.0));
        assert_eq!(image.fill, Color32::BLACK);
        // Both contours start at the bottom. Opposite initial directions
        // preserve the hollow lens when the nonzero winding rule is used.
        let svg = image.to_svg();
        assert_eq!(svg.matches("<path ").count(), 1);
        assert!(svg.contains("fill-rule=\"nonzero\""));
        assert!(svg.contains("M564 967Q624 967 680.5 950"));
        assert!(svg.contains("ZM564 882Q478 882 405 839.5"));
        assert!(svg.ends_with("Z\"/></svg>"));
        assert_eq!(svg.matches('Z').count(), 2);
    }

    #[test]
    fn all_off_curve_contours_start_and_end_at_the_implied_midpoint() {
        let points = [
            pos2(0., 50.),
            pos2(50., 0.),
            pos2(100., 50.),
            pos2(50., 100.),
        ];
        let mut nodes = Vec::new();
        append_contour(&mut nodes, 0, points.len(), |i| (points[i], false));
        let start = pos2(25., 75.);
        assert_eq!(nodes.len(), 6);
        assert_eq!(nodes[0], MoveTo(start));
        assert_eq!(nodes[1], QuadTo(points[0], pos2(25., 25.)));
        assert_eq!(nodes[4], QuadTo(points[3], start));
        assert_eq!(nodes[5], Close);
    }

    #[test]
    fn names_do_not_coalesce_fractional_weights_or_identical_outlines() {
        let a = Symbol::Font.to_image_vector(330.25);
        let b = Symbol::Font.to_image_vector(330.75);
        assert_eq!(a.name, "Font@330");
        assert_eq!(a.name, b.name);
        assert_ne!(a.weight, b.weight);
        assert_ne!(a.nodes, b.nodes);
        let a = Symbol::Battery40Charging.to_image_vector(REGULAR);
        let b = Symbol::Battery50Charging.to_image_vector(REGULAR);
        assert_ne!(a.name, b.name);
        assert_eq!(a.nodes, b.nodes);
    }

    #[test]
    fn export_preserves_native_color_and_uses_the_weighted_advance() {
        let red = Symbol::FavoritesFill.to_image_vector(REGULAR);
        assert!(red.to_svg().contains("fill=\"#fa382e\""));
        let wide = Symbol::SpeedPlayback0Point5x;
        let image = wide.to_image_vector(515.).with_default_size(42.);
        assert_eq!(image.viewport, vec2(1945., 1330.));
        assert_eq!(image.default_size, vec2(42. * (1945. / 1330.), 42.));
        assert!(Symbol::Next.to_image_vector(REGULAR).default_size.x < 24.);
        assert_eq!(image.clone().with_default_size(f32::NAN), image);
        assert_eq!(
            wide.to_image_vector(f32::NAN),
            wide.to_image_vector(REGULAR)
        );
        assert_eq!(
            wide.to_image_vector(f32::INFINITY),
            wide.to_image_vector(700.)
        );
        assert_eq!(
            wide.to_image_vector(f32::NEG_INFINITY),
            wide.to_image_vector(150.)
        );
        assert_eq!(
            Symbol::Font.to_image_vector(150.).nodes[0],
            MoveTo(pos2(197., 998.))
        );
        assert_eq!(
            Symbol::Font.to_image_vector(700.).nodes[0],
            MoveTo(pos2(96., 1018.))
        );
    }

    #[test]
    fn catalog_exports_closed_contours_at_both_weight_extremes() {
        for &symbol in Symbol::ALL {
            let thin = symbol.to_image_vector(150.);
            let bold = symbol.to_image_vector(700.);
            assert_eq!(thin.nodes.len(), bold.nodes.len(), "{symbol:?}");
            for image in [thin, bold] {
                assert!(matches!(image.nodes.first(), Some(MoveTo(_))));
                assert!(matches!(image.nodes.last(), Some(Close)));
                for contour in image.nodes.split_inclusive(|node| *node == Close) {
                    assert!(matches!(contour, [MoveTo(_), .., Close]));
                }
            }
        }
    }

    #[test]
    fn desktop_coverage_preserves_shared_edges_and_interior_y_extrema() {
        let vector = |symbol: Symbol| {
            SymbolRef::Catalog(symbol)
                .rasterize_bounds([44; 2], Vec2::splat(44.0), REGULAR, 4096, Coverage::Vector)
                .0
        };
        let photos = vector(Symbol::Photos);
        // The upper edge lies at y ≈ 7.41. The small inner quadratic
        // reaches y ≈ 17.91 before returning to its starting height.
        assert!(photos[(22, 7)].a().abs_diff(128) <= 1);
        assert!(photos[(28, 17)].a() <= 1);
        assert!(photos[(15, 18)].a().abs_diff(36) <= 2);
        let tools = vector(Symbol::DecorationMaintenance);
        assert!(tools[(22, 3)].a() <= 1);
        assert!(tools[(16, 32)].a().abs_diff(64) <= 1);
    }

    #[test]
    fn desktop_coverage_keeps_round_symbols_and_their_counters_in_balance() {
        let vector = |symbol: Symbol| {
            SymbolRef::Catalog(symbol)
                .rasterize_bounds([49; 2], Vec2::splat(49.0), REGULAR, 4096, Coverage::Vector)
                .0
        };
        // Alpha sampled from Compose's 28 dp IconPage at 1.75x, regular weight.
        let disc = vector(Symbol::AiSearch);
        assert!(disc[(8, 12)].a().abs_diff(102) <= 8);
        assert!(disc[(40, 12)].a().abs_diff(98) <= 8);
        let ring = vector(Symbol::AddCircle);
        assert!(ring[(17, 7)].a().abs_diff(178) <= 8);
        assert!(ring[(38, 18)].a().abs_diff(56) <= 8);
    }

    #[test]
    fn shallow_quadratic_stays_between_its_snapped_ends_in_both_directions() {
        use super::{Rasterizer, line, point, quad};

        // The upper y snaps to 1.25 and the lower y to 2.0. Without
        // limiting the intermediate y, the third chord reaches 2.25.
        let a = point(1.0, 1.16);
        let b = point(3.0, 2.12);
        let c = point(10.0, 2.12);
        for (from, to) in [(a, c), (c, a)] {
            let mut raster = Rasterizer::new(12, 4);
            quad(&mut raster, from, b, to);
            line(&mut raster, to, from);
            let mut mask = [0_u8; 48];
            raster.for_each_pixel(|i, alpha| mask[i] = (alpha * 255.0).round() as u8);
            assert!(mask[12..24].iter().any(|&a| a > 0));
            assert!(mask[24..].iter().all(|&a| a == 0));
        }
    }

    #[test]
    fn paste_edit_point_has_no_stray_ink_under_its_flat_bottom() {
        let (icon, _) = SymbolRef::Catalog(Symbol::PasteEditPoint).rasterize_bounds(
            [64; 2],
            Vec2::splat(64.0),
            REGULAR,
            4096,
            Coverage::Vector,
        );
        for x in 27..=30 {
            assert_eq!(icon[(x, 56)].a(), 255);
            assert_eq!(icon[(x, 57)].a(), 0);
        }
    }

    #[test]
    fn coverage_modes_have_independent_masks() {
        let ctx = Context::default();
        let mask = |mode| {
            Symbol::Photos
                .mask(&ctx, [44; 2], Vec2::splat(44.0), REGULAR, 4096, mode)
                .0
        };
        let area = mask(Coverage::Area);
        let vector = mask(Coverage::Vector);
        assert_ne!(area, vector);
        assert_eq!(area, mask(Coverage::Area));
        assert_eq!(vector, mask(Coverage::Vector));
    }
}
