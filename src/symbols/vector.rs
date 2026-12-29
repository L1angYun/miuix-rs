// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Quarter-pixel y quantization for small desktop ImageVector masks.
//! This is a coverage approximation, not an implementation of Skia.

use super::{Point, Rasterizer, point};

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
    // Chord deviation is at most half a quarter-pixel step before snapping.
    let dx = a.x - 2.0 * b.x + c.x;
    let dy = a.y - 2.0 * b.y + c.y;
    // |a - 2b + c| / (4 n²) <= 1/8 iff its squared norm <= n⁴ / 4.
    // Most small icons need only two chords, with no roots or rounding.
    let squared = dx * dx + dy * dy;
    let n = if squared <= 4.0 {
        2
    } else {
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
    use super::super::{Coverage, REGULAR, Symbol};
    use egui::{Context, Vec2};

    #[test]
    fn desktop_coverage_preserves_shared_edges_and_interior_y_extrema() {
        let vector = |symbol: Symbol| {
            symbol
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
        let (icon, _) = Symbol::PasteEditPoint.rasterize_bounds(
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
