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
    extension: f32,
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
            self.extension,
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
        let points = GlassShape::new(key.radius)
            .extension(key.extension)
            .contour(key.rect, false);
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

pub(super) fn paint(ui: &Ui, rect: Rect, radius: f32, extension: f32, textured: bool) {
    let density = ui.pixels_per_point();
    let key = Shadow {
        rect,
        radius,
        extension,
        density,
        textured,
    };
    // SquircleShadow.kt bounds the offscreen mask by the blur radius on
    // each side. Round out to retain partially covered physical pixels.
    let reach = if textured {
        (ELEVATION * density).ceil() / density
    } else {
        ELEVATION.max(1. / density)
    };
    let bounds = rect.expand(reach);
    if !ui.is_rect_visible(bounds) {
        return;
    }
    // The captured page can scroll under a stationary toolbar. Reuse just
    // its geometry across presented frames, never the backdrop or its tint.
    let mesh = crate::presented::get::<_, Shadows, _>(ui.ctx(), key);
    if !mesh.vertices.is_empty() {
        if textured {
            ui.painter_at(bounds).add(Shape::Mesh(mesh));
        } else {
            ui.painter().add(Shape::Mesh(mesh));
        }
    }
}

fn exterior(points: &[egui::Pos2], sigma: f32) -> Mesh {
    if points.len() < 3 {
        return Mesh::default();
    }
    // Compose blurs the entire outline. At a convex edge with curvature k,
    // the boundary recedes k*t²/2 from its tangent. Integrating over the
    // tangential Gaussian gives a first-order loss of k*sigma*pdf(x)/2.
    const STEPS: usize = 12;
    let tail = |x: f32| 0.5 * (1. - (0.7978846 * x * (1. + 0.044715 * x * x)).tanh());
    let profile = std::array::from_fn::<_, { STEPS + 1 }, _>(|i| {
        let x = i as f32 * 3. / STEPS as f32;
        let pdf = (-0.5 * x * x).exp() / std::f32::consts::TAU.sqrt();
        // At tight corners bound the expansion by the Gaussian coverage
        // along the bisector of an unrounded right angle.
        let corner = tail(x * std::f32::consts::FRAC_1_SQRT_2);
        (x * sigma, tail(x), 0.5 * sigma * pdf, corner * corner)
    });
    let mut mesh = Mesh::default();
    let count = points.len();
    let stride = (STEPS + 1) as u32;
    mesh.reserve_vertices(count * (STEPS + 1));
    mesh.reserve_triangles(count * STEPS * 2);
    for (i, &pt) in points.iter().enumerate() {
        let prev = points[(i + count - 1) % count];
        let next = points[(i + 1) % count];
        let before = (pt - prev).normalized();
        let after = (next - pt).normalized();
        let normal = (before + after).normalized().rot90();
        // Inverse radius of the circle through these three contour points.
        // Preserve both endpoints of the long, flat strips between corners.
        let k = if before.x == 0. || before.y == 0. || after.x == 0. || after.y == 0. {
            0.
        } else {
            2. * before.rot90().dot(after).abs() / next.distance(prev)
        };
        for (j, &(d, flat, loss, corner)) in profile.iter().enumerate() {
            let coverage = (flat - k * loss).max(corner);
            let color = Color32::from_black_alpha((0.2 * 255. * coverage).round() as u8);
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
    use crate::geometry::DEFAULT_EXTENSION;
    use egui::{CentralPanel, Context, Frame, pos2, vec2};

    #[test]
    fn textured_capsule_matches_a_blurred_disk_at_its_tip_and_a_half_plane_along_the_top() {
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(300., 52.));
        let radius = rect.height() * 0.5;
        let sigma = ELEVATION / 3_f32.sqrt() + 0.5 / 1.75;
        let points = GlassShape::new(radius).extension(1.).contour(rect, false);
        let mesh = exterior(&points, sigma);
        let mut flat = 0;
        let mut samples = 0;
        for v in &mesh.vertices {
            if v.pos.y == rect.top() && v.pos.x > rect.left() && v.pos.x < rect.right() {
                assert_eq!(v.color.a(), 26);
                flat += 1;
            }
            if v.pos.x > rect.left() || (v.pos.y - rect.center().y).abs() > 0.001 {
                continue;
            }
            // Independently integrate the fraction of each Gaussian ring
            // inside the disk. Its far half lies more than four sigma away.
            let d = radius + rect.left() - v.pos.x;
            let step = 6. / 256.;
            let mut mass = 0.;
            for i in 0..256 {
                let z = (i as f32 + 0.5) * step;
                let r = z * sigma;
                let cos = (d * d + r * r - radius * radius) / (2. * d * r);
                let fraction = cos.clamp(-1., 1.).acos() / std::f32::consts::PI;
                mass += fraction * z * (-0.5 * z * z).exp() * step;
            }
            assert!((f32::from(v.color.a()) - 51. * mass).abs() < 1.);
            samples += 1;
        }
        assert!(flat >= 2 && samples > 1);
    }

    #[test]
    fn textured_shadow_stops_at_the_mask_edge_and_preserves_the_parent_clip() {
        let ctx = Context::default();
        ctx.set_pixels_per_point(1.75);
        let rect = Rect::from_min_size(pos2(20., 40.), vec2(120., 52.));
        let clip = Rect::from_min_max(pos2(0., 0.), pos2(130., 200.));
        let out = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.shrink_clip_rect(clip);
                paint(ui, rect, 26., DEFAULT_EXTENSION, true);
            });
        });
        let shadow = out
            .shapes
            .iter()
            .find(|s| matches!(&s.shape, Shape::Mesh(_)))
            .unwrap();
        assert_eq!(shadow.clip_rect, rect.expand(18. / 1.75).intersect(clip));
    }

    #[test]
    fn stationary_shadows_share_their_mesh_and_expire_when_clipped() {
        for textured in [true, false] {
            let ctx = Context::default();
            let draw = |y, radius| {
                let rect = Rect::from_min_size(pos2(20., y), vec2(120., 52.));
                let out = ctx.run(Default::default(), |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ui.shrink_clip_rect(Rect::from_min_size(pos2(0., 0.), vec2(160., 140.)));
                        paint(ui, rect, radius, DEFAULT_EXTENSION, textured);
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
