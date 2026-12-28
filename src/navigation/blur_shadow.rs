// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! NavigationBar.kt's static 10 dp dropShadow. A textured capsule paints
//! only the exterior after capture. A solid one draws the full shadow first.

use crate::{GlassShadow, GlassShape};
use egui::{Color32, Mesh, Rect, Shape, Ui, cache::ComputerMut};
use std::{hash::Hash, sync::Arc};

const ELEVATION: f32 = 10.;

#[derive(Clone, Copy)]
struct Shadow {
    rect: Rect,
    radius: f32,
    density: f32,
    textured: bool,
}

impl Hash for Shadow {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let r = self.rect;
        [
            r.min.x,
            r.min.y,
            r.max.x,
            r.max.y,
            self.radius,
            self.density,
        ]
        .map(f32::to_bits)
        .hash(state);
        self.textured.hash(state);
    }
}

impl Shadow {
    fn sigma(self) -> f32 {
        // Skia converts a mask blur radius to sigma = radius / sqrt(3) + 0.5px.
        ELEVATION / 3_f32.sqrt() + 0.5 / self.density
    }
}

#[derive(Default)]
struct Shadows;

impl ComputerMut<Shadow, Arc<Mesh>> for Shadows {
    fn compute(&mut self, key: Shadow) -> Arc<Mesh> {
        let points = GlassShape::new(key.radius).contour(key.rect, false);
        Arc::new(if key.textured {
            exterior(&points, key.sigma())
        } else {
            // The shared renderer uses three design units per point.
            GlassShadow {
                radius: ELEVATION * 3.,
                color: Color32::from_black_alpha(51),
                ..GlassShadow::FLOAT
            }
            .mesh(&points, key.density, 1.)
        })
    }
}

pub(super) fn paint(ui: &Ui, rect: Rect, radius: f32, textured: bool) {
    let density = ui.pixels_per_point();
    let key = Shadow {
        rect,
        radius,
        density,
        textured,
    };
    let reach = if textured {
        key.sigma() * 3.
    } else {
        ELEVATION.max(1. / density)
    };
    if !ui.is_rect_visible(rect.expand(reach)) {
        return;
    }
    // The captured page can scroll under a stationary toolbar. Reuse just
    // its geometry across presented frames, never the backdrop or its tint.
    let mesh = crate::presented::get::<_, Shadows, _>(ui.ctx(), key);
    if !mesh.vertices.is_empty() {
        ui.painter().add(Shape::Mesh(mesh));
    }
}

fn exterior(points: &[egui::Pos2], sigma: f32) -> Mesh {
    if points.len() < 3 {
        return Mesh::default();
    }
    // Integrate the Gaussian across the opaque half-plane at each contour
    // normal. The tanh approximation is within 1/255 over the shadow profile.
    const STEPS: usize = 12;
    let profile = std::array::from_fn::<_, { STEPS + 1 }, _>(|i| {
        let x = i as f32 * 3. / STEPS as f32;
        let cdf = 0.5 * (1. - (0.7978846 * x * (1. + 0.044715 * x * x)).tanh());
        (
            x * sigma,
            Color32::from_black_alpha((0.2 * 255. * cdf).round() as u8),
        )
    });
    let mut mesh = Mesh::default();
    let count = points.len();
    let stride = (STEPS + 1) as u32;
    mesh.reserve_vertices(count * (STEPS + 1));
    mesh.reserve_triangles(count * STEPS * 2);
    for (i, &pt) in points.iter().enumerate() {
        let before = (pt - points[(i + count - 1) % count]).normalized();
        let after = (points[(i + 1) % count] - pt).normalized();
        let normal = (before + after).normalized().rot90();
        for (j, &(d, color)) in profile.iter().enumerate() {
            mesh.colored_vertex(pt + normal * d, color);
            if j != 0 {
                let a = i as u32 * stride + j as u32;
                let b = ((i + 1) % count) as u32 * stride + j as u32;
                mesh.add_triangle(a - 1, b - 1, b);
                mesh.add_triangle(a - 1, b, a);
            }
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Frame, pos2, vec2};

    #[test]
    fn stationary_shadows_share_their_mesh_and_expire_when_clipped() {
        for textured in [true, false] {
            let ctx = Context::default();
            let draw = |y, radius| {
                let rect = Rect::from_min_size(pos2(20., y), vec2(120., 52.));
                let out = ctx.run(Default::default(), |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ui.shrink_clip_rect(Rect::from_min_size(pos2(0., 0.), vec2(160., 140.)));
                        paint(ui, rect, radius, textured);
                    });
                });
                out.shapes.into_iter().find_map(|shape| match shape.shape {
                    Shape::Mesh(mesh) => Some(mesh),
                    _ => None,
                })
            };
            let first = draw(30., 24.).unwrap();
            let again = draw(30., 24.).unwrap();
            assert!(Arc::ptr_eq(&first, &again));
            let smaller = draw(30., 10.).unwrap();
            assert!(!Arc::ptr_eq(&first, &smaller));
            // The face has slid beyond the clip but the shadow still overlaps it.
            let edge = draw(142., 10.).unwrap();
            assert!(!Arc::ptr_eq(&smaller, &edge));
            let previous = Arc::downgrade(&edge);
            drop(edge);
            assert!(draw(200., 10.).is_none());
            assert!(previous.upgrade().is_none());
        }
    }
}
