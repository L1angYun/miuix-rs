// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Exterior of NavigationBar.kt's 10 dp dropShadow below a textured capsule.
//! The backdrop is captured first, so its source never includes the bar itself.

use crate::GlassShape;
use egui::{Color32, Mesh, Rect, Ui};

pub(super) fn paint(ui: &Ui, rect: Rect, radius: f32) {
    let points = GlassShape::new(radius).contour(rect, false);
    if points.len() < 3 {
        return;
    }
    // Skia converts a mask blur radius to sigma = radius / sqrt(3) + 0.5px.
    // Integrate the Gaussian across the opaque half-plane at each contour
    // normal. The tanh approximation is within 1/255 over the shadow profile.
    let sigma = 10. / 3_f32.sqrt() + 0.5 / ui.pixels_per_point();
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
    ui.painter().add(mesh);
}
