// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Progressive header treatment from GlassBottomSheet.kt (Apache-2.0).

use super::{Decoration, GlassBottomSheetDefaults};
use crate::{
    Colors, ProgressiveBlur, glass_effect::GlassShape, material::backdrop, sheets::sheet_background,
};
use egui::{Color32, Mesh, Pos2, Rect, Shape, Ui, layers::ShapeIdx, pos2};

const SCRIM: [(f32, f32); 6] = [
    (0., 0.5),
    (0.25, 0.44),
    (0.5, 0.32),
    (0.75, 0.16),
    (0.9, 0.05),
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
        let active = self.surface.texture.is_some();
        let color = self
            .surface
            .color
            .unwrap_or_else(|| {
                if active {
                    p.background
                } else {
                    sheet_background(p)
                }
            })
            .to_opaque();
        let texture_mesh = self
            .progressive
            .filter(|_| active)
            .and_then(|id| backdrop(ui.painter(), &path, id, t));
        let edge = right_edge(&path, band);
        let mut gradient = Mesh::default();
        if let Some(mesh) = texture_mesh {
            if let Some(capture) = self.capture {
                ui.painter()
                    .set(marker, Shape::Callback(capture(ui, mesh.texture_id)));
            }
            ui.painter().set(texture, Shape::mesh(mesh));
            // The inline color follows the blur ramp. The separate scrim
            // below retains the launcher's six original opacity stops.
            let tint = tint_stops(band);
            reserve(&mut gradient, 2 * edge.len() + tint.len() + SCRIM.len());
            fade(&mut gradient, &edge, band, color, t * 0.2, &tint);
            fade(&mut gradient, &edge, band, color, t, &SCRIM);
        } else {
            let fraction = (header.height() / band.height()).min(0.9);
            let stops = [(0., 1.), (fraction * 0.75, 1.), (fraction, 0.85), (1., 0.)];
            reserve(&mut gradient, edge.len() + stops.len());
            fade(&mut gradient, &edge, band, color, t, &stops);
        }
        ui.painter().set(slot, Shape::mesh(gradient));
    }
}

fn reserve(mesh: &mut Mesh, rows: usize) {
    mesh.vertices.reserve_exact(rows * 2);
    mesh.indices.reserve_exact(rows * 6);
}

fn tint_stops(band: Rect) -> [(f32, f32); 17] {
    std::array::from_fn(|index| {
        let t = index as f32 / 16.;
        let point = band.center_top().lerp(band.center_bottom(), t);
        (t, ProgressiveBlur::TOP.strength(band, point))
    })
}

fn right_edge(path: &[Pos2], band: Rect) -> Vec<(f32, f32)> {
    let mut right = Vec::with_capacity(path.len() / 2 + 1);
    right.extend(
        path.iter()
            .filter(|p| p.x >= band.center().x)
            .map(|p| ((p.y - band.top()) / band.height(), p.x)),
    );
    right.sort_by(|a, b| a.0.total_cmp(&b.0));
    right
}

/// Merge the ordered contour and opacity stops directly into the output
/// mesh. Each strip keeps its own indices so only the intended layers blend.
fn fade(
    mesh: &mut Mesh,
    right: &[(f32, f32)],
    band: Rect,
    color: Color32,
    alpha: f32,
    stops: &[(f32, f32)],
) {
    if right.is_empty() || stops.is_empty() {
        return;
    }
    let sample = |points: &[(f32, f32)], index: usize, t: f32| {
        let (start, a) = points[index.saturating_sub(1)];
        let (end, b) = points[index.min(points.len() - 1)];
        if start < end {
            a + (b - a) * (t - start) / (end - start)
        } else {
            a
        }
    };
    let first = mesh.vertices.len() as u32;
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
        if i > first {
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
}

#[cfg(test)]
#[test]
fn tint_and_scrim_share_storage_without_joining_their_triangles() {
    let band = Rect::from_min_max(pos2(5., 17.), pos2(365., 177.));
    let edge = right_edge(
        &GlassShape::corners(28., 28., 0., 0.).contour(band, false),
        band,
    );
    let mut mesh = Mesh::default();
    let tint = tint_stops(band);
    reserve(&mut mesh, 2 * edge.len() + tint.len() + SCRIM.len());
    let capacity = (mesh.vertices.capacity(), mesh.indices.capacity());
    fade(&mut mesh, &edge, band, Color32::RED, 0.2, &tint);
    let split = mesh.vertices.len();
    let indices = mesh.indices.len();
    fade(&mut mesh, &edge, band, Color32::RED, 1., &SCRIM);
    assert_eq!(
        (mesh.vertices.capacity(), mesh.indices.capacity()),
        capacity
    );
    assert!(mesh.indices[indices..].iter().all(|i| *i as usize >= split));
    for (stop, alpha) in SCRIM {
        assert!(mesh.vertices[split..].iter().any(|vertex| {
            vertex.pos.y == band.top() + band.height() * stop
                && vertex.color == Color32::RED.gamma_multiply(alpha)
        }));
    }
}

#[cfg(test)]
#[test]
fn progressive_tint_uses_the_top_ramp_and_clears_the_bottom_edge() {
    let band = Rect::from_min_max(pos2(32., 50.), pos2(300., 210.));
    let path = GlassShape::corners(28., 28., 0., 0.).contour(band, false);
    for alpha in [0.5, 1.] {
        let mut mesh = Mesh::default();
        fade(
            &mut mesh,
            &right_edge(&path, band),
            band,
            Color32::RED,
            alpha * 0.2,
            &tint_stops(band),
        );
        for (t, strength) in [
            (0., 1.),
            (0.25, 0.84375),
            (0.5, 0.5),
            (0.75, 0.15625),
            (1., 0.),
        ] {
            let color = Color32::RED.gamma_multiply(0.2 * alpha * strength);
            let y = band.top() + band.height() * t;
            assert!(
                mesh.vertices
                    .iter()
                    .any(|v| v.pos.y == y && v.color == color)
            );
        }
    }
}
