// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Progressive header treatment from GlassBottomSheet.kt (Apache-2.0).

use super::{Decoration, GlassBottomSheetDefaults};
use crate::{Colors, glass_effect::GlassShape, material::backdrop, sheets::sheet_background};
use egui::{Color32, Mesh, Pos2, Rect, Shape, Ui, layers::ShapeIdx, pos2};

const SCRIM: [(f32, f32); 6] = [
    (0., 0.36),
    (0.25, 0.31),
    (0.5, 0.22),
    (0.75, 0.11),
    (0.9, 0.03),
    (1., 0.),
];

impl Decoration {
    pub(super) fn paint_band(
        &self,
        ui: &Ui,
        header: Rect,
        radius: f32,
        t: f32,
        [marker, texture, slot]: [ShapeIdx; 3],
    ) {
        if t <= 0.001 || !header.is_positive() {
            return;
        }
        let density = ui.pixels_per_point();
        let mut band = header;
        let overhang =
            (GlassBottomSheetDefaults::PROGRESSIVE_BLUR_OVERHANG * density).round() / density;
        band.max.y = (band.bottom() + overhang).min(ui.min_rect().bottom());
        if !ui.is_rect_visible(band) || !band.intersect(ui.clip_rect()).is_positive() {
            return;
        }
        let path = GlassShape::corners(radius, radius, 0., 0.).contour(band, false);
        if path.len() < 3 {
            return;
        }
        let p = Colors::of(ui);
        let texture_mesh = self
            .surface
            .texture
            .and(self.progressive)
            .and_then(|id| backdrop(ui.painter(), &path, id, t));
        let edge = right_edge(path, band);
        let gradient = if let Some(mesh) = texture_mesh {
            if let Some(capture) = self.capture {
                ui.painter()
                    .set(marker, Shape::Callback(capture(ui, mesh.texture_id)));
            }
            ui.painter().set(texture, Shape::mesh(mesh));
            // progressiveTextureBlurBand draws an untinted scene. The only
            // color on top is the theme scrim, independent of containerColor.
            fade(&edge, band, p.surface_container.to_opaque(), t, &SCRIM)
        } else {
            let color = self.surface.color.unwrap_or_else(|| sheet_background(p));
            let fraction = (header.height() / band.height()).min(0.9);
            let stops = [(0., 1.), (fraction * 0.75, 1.), (fraction, 0.85), (1., 0.)];
            fade(&edge, band, color.to_opaque(), t, &stops)
        };
        ui.painter().set(slot, Shape::mesh(gradient));
    }
}

fn right_edge(path: Vec<Pos2>, band: Rect) -> Vec<(f32, f32)> {
    // The texture no longer needs the contour. Consume it so collect can
    // reuse the allocation for the (normalized height, x) pairs.
    let mut right: Vec<_> = path
        .into_iter()
        .filter(|p| p.x >= band.center().x)
        .map(|p| ((p.y - band.top()) / band.height(), p.x))
        .collect();
    right.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    right
}

/// Merge the ordered contour and opacity stops into one triangle strip.
fn fade(
    right: &[(f32, f32)],
    band: Rect,
    color: Color32,
    alpha: f32,
    stops: &[(f32, f32)],
) -> Mesh {
    let mut mesh = Mesh::default();
    if right.is_empty() || stops.is_empty() {
        return mesh;
    }
    let rows = right.len() + stops.len();
    mesh.vertices.reserve_exact(rows * 2);
    mesh.indices.reserve_exact((rows - 1) * 6);
    let sample = |points: &[(f32, f32)], index: usize, t: f32| {
        let (start, a) = points[index.saturating_sub(1)];
        let (end, b) = points[index.min(points.len() - 1)];
        if t == end || start == end {
            // Preserve exact stop values, especially zero at the lower edge.
            b
        } else {
            a + (b - a) * ((t - start) / (end - start))
        }
    };
    let (mut r, mut s) = (0, 0);
    while r < right.len() || s < stops.len() {
        let t = right
            .get(r)
            .map_or(f32::INFINITY, |p| p.0)
            .min(stops.get(s).map_or(f32::INFINITY, |p| p.0));
        let x = sample(right, r, t);
        let y = band.top() + t * band.height();
        let ink = color.gamma_multiply(alpha * sample(stops, s, t));
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(2. * band.center().x - x, y), ink);
        mesh.colored_vertex(pos2(x, y), ink);
        if i > 0 {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i, i - 1, i + 1);
        }
        while r < right.len() && right[r].0 <= t {
            r += 1;
        }
        while s < stops.len() && stops[s].0 <= t {
            s += 1;
        }
    }
    mesh
}

#[cfg(test)]
#[test]
fn scrim_uses_one_strip_without_an_additional_blur_tint() {
    let band = Rect::from_min_max(pos2(5., 17.), pos2(365., 177.));
    let edge = right_edge(
        GlassShape::corners(28., 28., 0., 0.).contour(band, false),
        band,
    );
    for alpha in [0.5, 1.] {
        let mesh = fade(&edge, band, Color32::RED, alpha, &SCRIM);
        assert!(mesh.vertices.len() <= (edge.len() + SCRIM.len()) * 2);
        assert_eq!(mesh.indices.len(), (mesh.vertices.len() / 2 - 1) * 6);
        assert!(
            mesh.vertices
                .windows(3)
                .all(|row| row[0].pos.y < row[2].pos.y)
        );
        for (t, strength) in [
            (0., 0.36),
            (0.25, 0.31),
            (0.5, 0.22),
            (0.75, 0.11),
            (0.9, 0.03),
            (1., 0.),
        ] {
            let color = Color32::RED.gamma_multiply(alpha * strength);
            let y = band.top() + band.height() * t;
            assert!(
                mesh.vertices
                    .iter()
                    .any(|v| v.pos.y == y && v.color == color)
            );
        }
    }
}
