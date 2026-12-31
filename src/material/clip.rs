// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Clip child draws crossing a convex surface in the same paint layer.
//! Keep interior commands, especially text, in their native egui form.

use egui::{
    Mesh, Pos2, Rect, Shape, Ui,
    epaint::{Primitive, Vertex},
    layers::ShapeIdx,
};

/// A host callback explicitly opting into the same convex clips as child meshes.
/// Ordinary egui callbacks retain their original payload and scissor semantics.
pub struct SurfacePaintCallback {
    pub callback: egui::PaintCallback,
    pub outline: Vec<Pos2>,
    pub opacity: f32,
}

impl SurfacePaintCallback {
    /// egui transforms the outer callback rectangle, leaving its payload alone.
    pub fn outline_at(&self, rect: Rect) -> std::borrow::Cow<'_, [Pos2]> {
        if rect == self.callback.rect {
            return std::borrow::Cow::Borrowed(&self.outline);
        }
        let transform = egui::emath::RectTransform::from_to(self.callback.rect, rect);
        std::borrow::Cow::Owned(self.outline.iter().map(|&p| transform * p).collect())
    }
}

fn clip_callback(mut callback: egui::PaintCallback, edges: &[Edge]) -> Option<Shape> {
    if let Some(mask) = callback.callback.downcast_ref::<SurfacePaintCallback>() {
        let rect = callback.rect;
        let mut points: Vec<_> = mask
            .outline_at(rect)
            .iter()
            .map(|&pos| Vertex {
                pos,
                ..Default::default()
            })
            .collect();
        clip_polygon(&mut points, &mut Vec::new(), edges);
        if points.len() < 3 {
            return None;
        }
        // Rebase at this layer. Further parents see the intersection, while
        // any other occurrence of the original Arc keeps its own contour.
        callback.callback = std::sync::Arc::new(SurfacePaintCallback {
            callback: egui::PaintCallback {
                rect,
                callback: mask.callback.callback.clone(),
            },
            outline: points.into_iter().map(|v| v.pos).collect(),
            opacity: mask.opacity,
        });
    }
    Some(Shape::Callback(callback))
}

pub(super) fn convex_path(path: Vec<Pos2>, rect: Rect) -> Option<Vec<Pos2>> {
    if path.iter().any(|p| !rect.contains(*p)) {
        return None;
    }
    convex_outline(path)
}

fn convex_outline(mut path: Vec<Pos2>) -> Option<Vec<Pos2>> {
    path.dedup();
    if path.first() == path.last() {
        path.pop();
    }
    if path.len() < 3 {
        return None;
    }
    let origin = path[0];
    let area = path
        .windows(2)
        .map(|e| Edge::new(origin, e[1]).side(e[0]))
        .sum::<f64>();
    if !area.is_finite() || area == 0.0 {
        return None;
    }
    if area < 0.0 {
        path.reverse();
    }
    let edges = edges(&path);
    path.iter()
        .all(|p| edges.iter().all(|e| e.inside(*p)))
        .then_some(path)
}

struct Edge {
    a: Pos2,
    nx: f64,
    ny: f64,
}

impl Edge {
    // Only the sign and the ratio of signed distances matter. The unscaled
    // normal keeps both endpoints on the boundary, even for long diagonals.
    fn new(a: Pos2, b: Pos2) -> Self {
        Self {
            a,
            nx: f64::from(b.y) - f64::from(a.y),
            ny: f64::from(a.x) - f64::from(b.x),
        }
    }

    fn side(&self, p: Pos2) -> f64 {
        (f64::from(p.x) - f64::from(self.a.x)) * self.nx
            + (f64::from(p.y) - f64::from(self.a.y)) * self.ny
    }

    fn inside(&self, p: Pos2) -> bool {
        self.side(p) <= 0.0
    }

    fn contains(&self, rect: Rect) -> bool {
        let p = egui::pos2(
            if self.nx > 0.0 {
                rect.right()
            } else {
                rect.left()
            },
            if self.ny > 0.0 {
                rect.bottom()
            } else {
                rect.top()
            },
        );
        self.inside(p)
    }
}

fn edges(path: &[Pos2]) -> Vec<Edge> {
    path.iter()
        .zip(path.iter().cycle().skip(1))
        .map(|(&a, &b)| Edge::new(a, b))
        .collect()
}

pub(crate) fn children(ui: &Ui, bg: ShapeIdx, rect: Rect, path: &[Pos2], hidden: bool) {
    clip_range(
        ui,
        ShapeIdx(bg.0 + 1),
        rect,
        &edges(path),
        hidden,
        false,
        false,
    );
}

/// A plain surface can move during a press. Preserve the stationary viewport
/// of interior commands so the press transform can reuse it directly.
pub(crate) fn surface(ui: &Ui, bg: ShapeIdx, rect: Rect, path: &[Pos2]) {
    clip_range(
        ui,
        ShapeIdx(bg.0 + 1),
        rect,
        &edges(path),
        false,
        true,
        false,
    );
}

/// Reusable half planes for a stationary convex surface.
pub(crate) struct PreparedClip {
    edges: Vec<Edge>,
}

impl PreparedClip {
    pub(crate) fn new(path: &[Pos2]) -> Self {
        Self { edges: edges(path) }
    }

    pub(crate) fn contains(&self, point: Pos2) -> bool {
        self.edges.len() >= 3 && self.edges.iter().all(|edge| edge.inside(point))
    }

    /// Clip commands starting with `first`, leaving earlier shadow and face draws intact.
    pub(crate) fn children(&self, ui: &Ui, first: ShapeIdx, rect: Rect) {
        clip_range(ui, first, rect, &self.edges, false, false, false);
    }

    /// Like [`Self::children`], but keeps closed convex fills as vector paths:
    /// contained paths are untouched and partially clipped ones are re-outlined.
    pub(crate) fn children_preserving_contained(&self, ui: &Ui, first: ShapeIdx, rect: Rect) {
        clip_range(ui, first, rect, &self.edges, false, false, true);
    }
}

fn clip_range(
    ui: &Ui,
    first: ShapeIdx,
    rect: Rect,
    edges: &[Edge],
    hidden: bool,
    keep_interior: bool,
    preserve_contained: bool,
) {
    let layer = ui.layer_id();
    let mut overflow = Vec::new();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for i in first.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |entry| {
                if keep_interior && edges.len() >= 3 {
                    let bounds = entry.shape.visual_bounding_rect().intersect(entry.clip_rect);
                    if bounds.is_positive() && edges.iter().all(|e| e.contains(bounds)) {
                        return;
                    }
                }
                entry.clip_rect = entry.clip_rect.intersect(rect);
                if hidden || edges.len() < 3 || !entry.clip_rect.is_positive() {
                    entry.shape = Shape::Noop;
                    return;
                }
                if preserve_contained
                    && let Shape::Path(path) = &entry.shape
                    && path.closed
                    && path.fill != egui::Color32::TRANSPARENT
                    && path.stroke.width == 0.0
                {
                    if path
                        .points
                        .iter()
                        .all(|&p| edges.iter().all(|edge| edge.inside(p)))
                    {
                        return;
                    }
                    if let Some(outline) = convex_outline(path.points.clone()) {
                        let fill = path.fill;
                        let mut polygon = outline
                            .into_iter()
                            .map(|pos| Vertex {
                                pos,
                                ..Default::default()
                            })
                            .collect::<Vec<_>>();
                        clip_polygon(&mut polygon, &mut Vec::new(), edges);
                        entry.shape = if polygon.len() >= 3 {
                            Shape::convex_polygon(
                                polygon.into_iter().map(|vertex| vertex.pos).collect(),
                                fill,
                                egui::Stroke::NONE,
                            )
                        } else {
                            Shape::Noop
                        };
                        return;
                    }
                }
                // Empty frame backgrounds have the full bounds of the
                // surface but need no extra tessellation or clipping.
                if matches!(&entry.shape, Shape::Rect(r)
                    if r.fill == egui::Color32::TRANSPARENT && r.stroke.is_empty() && r.brush.is_none())
                {
                    return;
                }
                let bounds = entry
                    .shape
                    .visual_bounding_rect()
                    .intersect(entry.clip_rect);
                if bounds.is_positive() && !edges.iter().all(|e| e.contains(bounds)) {
                    overflow.push((ShapeIdx(i), entry.clone()));
                }
            });
        }
    });
    if overflow.is_empty() {
        return;
    }
    // Tessellation reads the font atlas. Never run it under a graphics lock.
    for (_, entry) in &mut overflow {
        let jobs = ui
            .ctx()
            .tessellate(vec![entry.clone()], ui.pixels_per_point());
        entry.shape = Shape::Vec(
            jobs.into_iter()
                .filter_map(|job| match job.primitive {
                    Primitive::Callback(callback) => clip_callback(callback, edges),
                    Primitive::Mesh(mesh) => {
                        let mesh = clip_mesh(&mesh, edges);
                        (!mesh.indices.is_empty()).then(|| Shape::mesh(mesh))
                    }
                })
                .collect(),
        );
    }
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for (index, entry) in overflow {
            list.set(index, entry.clip_rect, entry.shape);
        }
    });
}

// Sutherland–Hodgman, retaining interpolated UVs and premultiplied colors.
fn clip_polygon(polygon: &mut Vec<Vertex>, next: &mut Vec<Vertex>, edges: &[Edge]) {
    for edge in edges {
        if polygon.len() < 3 {
            break;
        }
        if polygon.iter().all(|v| edge.inside(v.pos)) {
            continue;
        }
        next.clear();
        let mut a = polygon[polygon.len() - 1];
        let mut da = edge.side(a.pos);
        for &b in polygon.iter() {
            let db = edge.side(b.pos);
            // Crossing and inclusion share the exact same zero plane.
            // An endpoint on the plane is emitted once by the db test.
            if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
                let ratio = da / (da - db);
                let interpolate =
                    |a: f32, b: f32| (f64::from(a) * (1.0 - ratio) + f64::from(b) * ratio) as f32;
                let t = ratio as f32;
                next.push(Vertex {
                    pos: egui::pos2(interpolate(a.pos.x, b.pos.x), interpolate(a.pos.y, b.pos.y)),
                    uv: a.uv.lerp(b.uv, t),
                    color: a.color.lerp_to_gamma(b.color, t),
                });
            }
            if db <= 0.0 {
                next.push(b);
            }
            a = b;
            da = db;
        }
        std::mem::swap(polygon, next);
    }
}

fn clip_mesh(mesh: &Mesh, edges: &[Edge]) -> Mesh {
    let mut out = Mesh::with_texture(mesh.texture_id);
    let mut polygon = Vec::with_capacity(8);
    let mut next = Vec::with_capacity(8);
    for tri in mesh.triangles() {
        polygon.clear();
        polygon.extend(tri.map(|i| mesh.vertices[i as usize]));
        clip_polygon(&mut polygon, &mut next, edges);
        if polygon.len() >= 3 {
            let first = out.vertices.len() as u32;
            out.vertices.extend_from_slice(&polygon);
            for i in 2..polygon.len() as u32 {
                out.add_triangle(first, first + i - 1, first + i);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Vec2, pos2, vec2};

    #[test]
    fn only_opted_in_contours_follow_multiple_parent_clips() {
        use egui::PaintCallback;
        use std::sync::Arc;
        let rect = Rect::from_min_max(Pos2::ZERO, pos2(8., 8.));
        let raw = PaintCallback {
            rect,
            callback: Arc::new(()),
        };
        let marker = Arc::new(SurfacePaintCallback {
            callback: raw.clone(),
            outline: vec![
                rect.left_top(),
                rect.right_top(),
                rect.right_bottom(),
                rect.left_bottom(),
            ],
            opacity: 0.5,
        });
        let moved = Rect::from_min_max(pos2(4., 4.), pos2(20., 20.));
        let child = PaintCallback {
            rect: moved,
            callback: marker.clone(),
        };
        let diagonal = edges(&[moved.left_top(), moved.right_top(), moved.left_bottom()]);
        let left = edges(&[pos2(8., 4.), pos2(20., 4.), pos2(20., 20.), pos2(8., 20.)]);
        let Some(Shape::Callback(first)) = clip_callback(child, &diagonal) else {
            panic!()
        };
        let Some(Shape::Callback(second)) = clip_callback(first, &left) else {
            panic!()
        };
        let clipped = second
            .callback
            .downcast_ref::<SurfacePaintCallback>()
            .unwrap();
        let crop = PreparedClip::new(&clipped.outline);
        assert!(crop.contains(pos2(9., 6.)));
        assert!(!crop.contains(pos2(6., 6.)));
        assert!(!crop.contains(pos2(18., 18.)));
        assert_eq!(clipped.callback.rect, moved);
        assert_eq!(clipped.opacity, 0.5);
        assert_eq!(marker.callback.rect, rect);
        assert_eq!(marker.outline.len(), 4);
        let Some(Shape::Callback(unchanged)) = clip_callback(raw.clone(), &diagonal) else {
            panic!()
        };
        assert!(Arc::ptr_eq(&unchanged.callback, &raw.callback));
    }

    #[test]
    fn large_triangle_contains_its_own_diagonal_endpoints() {
        for min in [Pos2::ZERO, pos2(-5000., 7000.)] {
            let rect = Rect::from_min_size(min, vec2(6000., 4500.));
            let triangle = vec![rect.left_top(), rect.right_bottom(), rect.left_bottom()];
            assert_eq!(convex_path(triangle.clone(), rect), Some(triangle));
        }
    }

    #[test]
    fn points_on_the_same_side_do_not_create_false_intersections() {
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::splat(8.));
        let planes = edges(&[
            bounds.left_top(),
            bounds.right_top(),
            bounds.right_bottom(),
            bounds.left_bottom(),
        ]);
        let clipped = |ys: [f32; 3]| {
            let mut mesh = Mesh::default();
            for (i, y) in ys.into_iter().enumerate() {
                mesh.colored_vertex(pos2(1. + i as f32, y), Color32::WHITE);
            }
            mesh.add_triangle(0, 1, 2);
            clip_mesh(&mesh, &planes)
        };
        assert!(clipped([-0.00005, -0.00015, -0.00005]).indices.is_empty());
        let crossing = clipped([0.00005, -0.00015, 0.00005]);
        assert_eq!(crossing.triangles().count(), 2);
        for x in [1.25, 2.75] {
            assert!(
                crossing
                    .vertices
                    .iter()
                    .any(|v| v.pos.distance(pos2(x, 0.)) < 1e-6)
            );
        }
        let touching = clipped([0., -0.2, 0.2]);
        assert_eq!(touching.triangles().count(), 1);
    }
}
