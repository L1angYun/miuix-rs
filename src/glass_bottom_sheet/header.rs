// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Progressive header treatment from GlassBottomSheet.kt (Apache-2.0).

use super::{Decoration, GlassBottomSheetDefaults};
use crate::{Palette, glass_effect::GlassShape, material::backdrop, sheets::sheet_background};
use egui::{Color32, Mesh, Pos2, Rect, Shape, Ui, layers::ShapeIdx, pos2};

impl Decoration {
    pub(super) fn paint_band(
        &self,
        ui: &Ui,
        header: Rect,
        radius: f32,
        offset: f32,
        slot: ShapeIdx,
    ) {
        let duration = if ui.style().animation_time > 0. {
            0.1
        } else {
            0.
        };
        let t =
            ui.ctx()
                .animate_bool_with_time(ui.id().with("sheet-header"), offset > 0.5, duration);
        if t <= 0.001 || !header.is_positive() {
            return;
        }
        let mut band = header;
        band.max.y = (band.bottom() + GlassBottomSheetDefaults::PROGRESSIVE_BLUR_OVERHANG)
            .min(ui.min_rect().bottom());
        let path = GlassShape::corners(radius, radius, 0., 0.).contour(band, false);
        let p = Palette::of(ui);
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
        let mut layers = Vec::new();
        let gradient = if let Some(mesh) = self
            .progressive
            .filter(|_| active)
            .and_then(|id| backdrop(ui.painter(), &path, id, t))
        {
            layers.push(Shape::mesh(mesh));
            layers.push(Shape::convex_polygon(
                path.clone(),
                color.gamma_multiply(0.2 * t),
                egui::Stroke::NONE,
            ));
            fade(
                &path,
                band,
                color,
                t,
                &[
                    (0., 0.5),
                    (0.25, 0.44),
                    (0.5, 0.32),
                    (0.75, 0.16),
                    (0.9, 0.05),
                    (1., 0.),
                ],
            )
        } else {
            let fraction = (header.height() / band.height()).min(0.9);
            fade(
                &path,
                band,
                color,
                t,
                &[(0., 1.), (fraction * 0.75, 1.), (fraction, 0.85), (1., 0.)],
            )
        };
        layers.push(Shape::mesh(gradient));
        ui.painter().set(slot, Shape::Vec(layers));
    }
}

/// Sample both the color stops and the symmetric panel silhouette. This
/// keeps the moving header's corners transparent outside the material.
fn fade(path: &[Pos2], band: Rect, color: Color32, alpha: f32, stops: &[(f32, f32)]) -> Mesh {
    let mut right: Vec<_> = path
        .iter()
        .filter(|p| p.x >= band.center().x)
        .map(|p| ((p.y - band.top()) / band.height(), p.x))
        .collect();
    right.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut rows: Vec<_> = right.iter().chain(stops).map(|(y, _)| *y).collect();
    rows.sort_by(f32::total_cmp);
    rows.dedup();
    let sample = |points: &[(f32, f32)], t: f32| {
        let index = points.partition_point(|(y, _)| *y < t);
        let (start, a) = points[index.saturating_sub(1)];
        let (end, b) = points[index.min(points.len() - 1)];
        if start < end {
            a + (b - a) * (t - start) / (end - start)
        } else {
            a
        }
    };
    let mut mesh = Mesh::default();
    if right.is_empty() {
        return mesh;
    }
    for t in rows {
        let x = sample(&right, t);
        let y = band.top() + t * band.height();
        let ink = color.gamma_multiply(alpha * sample(stops, t));
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(2. * band.center().x - x, y), ink);
        mesh.colored_vertex(pos2(x, y), ink);
        if i > 0 {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i, i - 1, i + 1);
        }
    }
    mesh
}
