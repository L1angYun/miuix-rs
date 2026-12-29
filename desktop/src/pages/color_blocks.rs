// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ColorPage.kt and SquircleBorder.kt (Apache-2.0).

use super::{C, Shape, Stroke, SwatchGrid};
use egui::{Painter, Pos2, Rect, epaint::PathStroke, vec2};
use miuix::geometry::squircle_points_with_extension;
use std::ops::Range;

/// Restrict work to the rows reached by the scroll clip. Individual blocks
/// still check the horizontal clip and any space between consecutive rows.
pub(super) fn visible(grid: SwatchGrid, card: Rect, clip: Rect, count: usize) -> Range<usize> {
    let viewport = card.intersect(clip);
    if !viewport.is_positive() {
        return 0..0;
    }
    let row = |y: f32| (y - card.top() - grid.padding) / (grid.block + grid.padding);
    let first = row(viewport.top()).floor() as usize;
    let end = row(viewport.bottom()).ceil() as usize;
    (first * 2).min(count)..(end * 2).min(count)
}

/// Compose centers the measured paragraph's integer box, then centers each
/// line inside it. The latter anchor can lie between physical pixels.
pub(super) fn text_origin(bounds: Rect, density: f32, width: f32, height_px: f32) -> Pos2 {
    let size = (bounds.size() * density).round();
    let paragraph = vec2((width * density).round(), height_px).min(size);
    let offset = ((size - paragraph) * 0.5).round();
    bounds.min + (offset + vec2(paragraph.x * 0.5, 0.)) / density
}

// All rows in one card have the same pair of weighted column widths.
// Sample each contour at most once and release it after painting the card.
pub(super) struct Contours {
    columns: [Option<Vec<Pos2>>; 2],
    extension: f32,
    width: f32,
}

impl Contours {
    pub(super) fn new(extension: f32, density: f32) -> Self {
        // SquircleBorder.kt delegates circular corners to Foundation's
        // border, which rounds a non-hairline width up to physical pixels.
        let width = if extension == 1. {
            density.ceil() / density
        } else {
            1.
        };
        Self {
            columns: [None, None],
            extension,
            width,
        }
    }

    pub(super) fn paint(&mut self, painter: &Painter, index: usize, rect: Rect, bg: C, fg: C) {
        let local = self.columns[index % 2].get_or_insert_with(|| {
            squircle_points_with_extension(
                Rect::from_min_size(Pos2::ZERO, rect.size()),
                12.,
                self.extension,
            )
        });
        let offset = rect.min.to_vec2();
        let path: Vec<_> = local.iter().map(|p| *p + offset).collect();
        // The border overlays the full background, including for translucent
        // partner colors. Its outer edge follows exactly the same contour.
        if fg.a() > 0 && self.extension == 1. && self.width * 2. >= rect.size().min_elem() {
            painter.extend([
                Shape::convex_polygon(path.clone(), bg, Stroke::NONE),
                Shape::convex_polygon(path, fg, Stroke::NONE),
            ]);
        } else if rect.width() > self.width && rect.height() > self.width && fg.a() > 0 {
            painter.extend([
                Shape::convex_polygon(path.clone(), bg, Stroke::NONE),
                Shape::closed_line(path, PathStroke::new(self.width, fg).inside()),
            ]);
        } else {
            painter.add(Shape::convex_polygon(path, bg, Stroke::NONE));
        }
    }
}

#[cfg(test)]
mod tests;
