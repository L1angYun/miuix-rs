// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Adapted from the Apache-2.0 SquircleBorder.kt, SquircleInnerStroke.skiko.kt
// and EdgeStrokeDrawing.kt.

use super::{DEFAULT_EXTENSION, append_squircle_points, corner_span, sanitize_extension};
use egui::{
    Color32, Mesh, Painter, Pos2, Rect, Shape,
    cache::ComputerMut,
    epaint::{ColorMode, PathStroke},
    pos2,
};
use std::{collections::VecDeque, hash::Hash, sync::Arc};

/// Paint a border inside a Miuix continuous corner. Dimensions are in points.
///
/// The stroke can be a `(width, color)` pair, an [`egui::Stroke`], or a
/// [`PathStroke::new_uv`] brush. Placement is always inside. A nonpositive
/// width hides the border, including at the end of a width animation.
///
/// ```
/// # fn example(painter: &egui::Painter, rect: egui::Rect) {
/// miuix::geometry::squircle_border(painter, rect, 16., (1.5, egui::Color32::WHITE));
/// # }
/// ```
pub fn squircle_border(painter: &Painter, rect: Rect, radius: f32, stroke: impl Into<PathStroke>) {
    squircle_border_with_extension(painter, rect, radius, DEFAULT_EXTENSION, stroke);
}

/// Like [`squircle_border`], with a corner span from 1 (circular) to 2.
///
/// The brush receives the original rectangle and vertex positions in painter
/// coordinates. It is sampled on each paint, so it can reflect live state.
/// Widths at least as large as the shorter side are ignored, as in Miuix.
pub fn squircle_border_with_extension(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    extension: f32,
    stroke: impl Into<PathStroke>,
) {
    let clip = rect.intersect(painter.clip_rect());
    if !painter.is_visible() || !rect.is_finite() || !rect.size().is_finite() || !clip.is_positive()
    {
        return;
    }
    let PathStroke { width, color, .. } = stroke.into();
    let side = rect.size().min_elem();
    if !(width > 0. && width < side) {
        return;
    }
    let ink = match &color {
        ColorMode::Solid(c) if c.a() == 0 => return,
        ColorMode::Solid(c) => *c,
        ColorMode::UV(_) => Color32::WHITE,
    };
    let extension = sanitize_extension(extension);
    // SquirclePath.kt caps infinite radii before converting to pixels. For
    // a circular stroke the centre path becomes square at radius <= width/2.
    let radius = if radius > 0. {
        radius.min(1_048_576.).min(0.5 * side)
    } else {
        0.
    };
    let radius = if extension == 1. && radius <= width * 0.5 {
        0.
    } else {
        radius
    };
    // Square corners and full circles have no extendable axis. Normalize
    // only after resolving the circular stroke's width-dependent collapse.
    let extension = if radius == 0. || (rect.width() == rect.height() && radius == side * 0.5) {
        1.
    } else {
        extension
    };
    let feather = painter.ctx().tessellation_options(|options| {
        if options.feathering {
            options.feathering_size_in_pixels
        } else {
            0.
        }
    }) / painter.pixels_per_point();
    // The mesh already covers just the perimeter. Skip even its lookup
    // when a scrolling viewport sees only the empty interior. Each pair
    // of parallel straight edges bounds an inscribed rectangle. Inset it
    // by the full stroke and AA reach, never discarding a corner tile.
    let inner = rect.shrink(width + feather);
    if inner.contains_rect(clip) {
        let span = corner_span(radius, rect.size() * 0.5, extension);
        if (clip.left() >= inner.left() + span.x && clip.right() <= inner.right() - span.x)
            || (clip.top() >= inner.top() + span.y && clip.bottom() <= inner.bottom() - span.y)
        {
            return;
        }
    }
    let key = Key {
        rect,
        radius,
        extension,
        width,
        feather,
        ink,
    };
    let mut mesh = crate::presented::get::<_, Builder, _>(painter.ctx(), key);
    if mesh.indices.is_empty() {
        return;
    }
    // Never store user callbacks in the cache or invoke them under the
    // context lock. Solid borders reuse the same allocation across frames.
    if let ColorMode::UV(brush) = color {
        for vertex in &mut Arc::make_mut(&mut mesh).vertices {
            let coverage = vertex.color.a();
            if coverage != 0 {
                vertex.color = brush(rect, vertex.pos).gamma_multiply_u8(coverage);
            }
        }
    }
    painter.add(Shape::Mesh(mesh));
}

#[derive(Clone, Copy)]
struct Key {
    rect: Rect,
    radius: f32,
    extension: f32,
    width: f32,
    feather: f32,
    ink: Color32,
}

impl Hash for Key {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.ink.hash(state);
        [
            self.rect.min.x,
            self.rect.min.y,
            self.rect.max.x,
            self.rect.max.y,
            self.radius,
            self.extension,
            self.width,
            self.feather,
        ]
        .map(f32::to_bits)
        .hash(state);
    }
}

// The frame cache already reuses finished meshes at rest. Keep just the
// most recent local contour and inset positions for scrolling, tint and
// width animations. They expire with the frame cache when no border is used.
#[derive(Default)]
struct Builder {
    last: Option<Key>,
    faces: Vec<Face>,
    active: VecDeque<usize>,
    offsets: Vec<Pos2>,
    solid: std::ops::Range<usize>,
    opacity: f32,
    core_coverage: f32,
}

impl ComputerMut<Key, Arc<Mesh>> for Builder {
    fn compute(&mut self, key: Key) -> Arc<Mesh> {
        let same_outline = self.last.is_some_and(|old| {
            old.rect.size() == key.rect.size()
                && old.radius == key.radius
                && old.extension == key.extension
        });
        if !same_outline {
            self.last = None;
            // A changed outline invalidates all offset rings. Reuse their
            // storage until prepare rebuilds them from the new faces.
            self.offsets.clear();
            let outline = append_squircle_points(
                &mut self.offsets,
                Rect::from_center_size(Pos2::ZERO, key.rect.size()),
                [key.radius; 4],
                key.extension,
            );
            let points = &self.offsets[outline];
            self.faces.clear();
            self.faces.extend(
                points
                    .iter()
                    .zip(points.iter().cycle().skip(1))
                    .map(|(&a, &b)| Face::new(a, b)),
            );
        }
        if self
            .last
            .is_none_or(|old| old.width != key.width || old.feather != key.feather)
        {
            if self.prepare(key).is_none() {
                self.last = None;
                return Arc::default();
            }
            self.last = Some(key);
        }
        Arc::new(self.paint(key))
    }
}

// Each face of the convex contour bounds a half-plane n·p <= distance.
// Insetting the stroke subtracts the same width from every distance. Work
// near the origin in f64 so nearly parallel tangents meet reliably.
#[derive(Clone, Copy)]
struct Face {
    x: f64,
    y: f64,
    distance: f64,
}

impl Face {
    fn new(a: Pos2, b: Pos2) -> Self {
        let x = f64::from(b.y) - f64::from(a.y);
        let y = f64::from(a.x) - f64::from(b.x);
        let length = (x * x + y * y).sqrt();
        let (x, y) = (x / length, y / length);
        Self {
            x,
            y,
            distance: x * f64::from(a.x) + y * f64::from(a.y),
        }
    }

    fn cross(self, other: Self) -> f64 {
        self.x * other.y - self.y * other.x
    }

    fn intersection(self, other: Self, depth: f64) -> Option<Pos2> {
        let det = self.cross(other);
        if det <= 0. {
            return None;
        }
        let a = self.distance - depth;
        let b = other.distance - depth;
        let p = pos2(
            ((a * other.y - b * self.y) / det) as f32,
            ((b * self.x - a * other.x) / det) as f32,
        );
        p.is_finite().then_some(p)
    }
}

// The inside of a double-width stroke is the outer shape minus its
// erosion. A simple miter at each vertex folds over when the stroke is wider
// than a local corner. Drop a face once its neighbours meet inside it.
// The faces are already in angular order, so each enters/leaves once.
fn inset(faces: &[Face], depth: f64, active: &mut VecDeque<usize>) {
    let redundant = |i: usize, j: usize, k: usize| {
        let (a, b, c) = (faces[i], faces[j], faces[k]);
        a.cross(b) * (c.distance - depth)
            + b.cross(c) * (a.distance - depth)
            + c.cross(a) * (b.distance - depth)
            <= 0.
    };
    active.clear();
    for i in 0..faces.len() {
        while active.len() >= 2 {
            let n = active.len();
            if !redundant(active[n - 2], active[n - 1], i) {
                break;
            }
            active.pop_back();
        }
        active.push_back(i);
    }
    while active.len() >= 3 {
        let n = active.len();
        if redundant(active[n - 1], active[0], active[1]) {
            active.pop_front();
        } else if redundant(active[n - 2], active[n - 1], active[0]) {
            active.pop_back();
        } else {
            break;
        }
    }
}

impl Builder {
    fn prepare(&mut self, key: Key) -> Option<()> {
        let n = self.faces.len();
        if n < 3 {
            return None;
        }
        let faces = &self.faces;
        let limit = faces.iter().map(|f| f.distance).reduce(f64::min)?;
        if limit <= 0. {
            return None;
        }
        let active = &mut self.active;
        let offsets = &mut self.offsets;
        let width = f64::from(key.width);
        let feather = f64::from(key.feather).min(limit);
        let fill = width >= limit;
        let rings = 1
            + usize::from(!fill && width > feather)
            + usize::from(feather > 0.)
            + usize::from(!fill && feather > 0.);
        // As with Skiko's clipped double-width stroke, changing the width
        // leaves the outer contour fixed. The exception is a subpixel
        // stroke, whose coverage peak moves with its width.
        let keep_outer = self.last.is_some_and(|old| {
            old.feather == key.feather && f64::from(old.width).min(width) >= feather
        });
        let start = if feather > 0. { n } else { 0 };
        offsets.truncate(if keep_outer { start + n } else { 0 });
        offsets.reserve_exact(n * rings - offsets.len());
        let mut ring = |depth: f64| {
            let depth = depth.min(limit.next_down());
            if depth <= 0. {
                // Expanding a strictly convex contour cannot collapse a face.
                active.clear();
                active.extend(0..n);
            } else {
                inset(faces, depth, active);
            }
            let count = active.len();
            if count < 3 {
                return None;
            }
            let join = |i: usize| {
                faces[active[(i + count - 1) % count]].intersection(faces[active[i]], depth)
            };
            let mut k = 0;
            let mut p = join(k)?;
            let base = offsets.len();
            for i in 0..n {
                // A collapsed face's two vertices meet at a single join.
                offsets.push(p);
                if i == active[k] && i + 1 < n {
                    k = (k + 1) % count;
                    p = join(k)?;
                }
            }
            Some(base)
        };
        let half = feather.min(width) * 0.5;
        self.opacity = if width < feather {
            (width / feather) as f32
        } else {
            1.
        };
        if !keep_outer {
            if feather > 0. {
                ring(half - feather)?;
            }
            ring(half)?;
        }
        let end = if !fill && width > feather {
            ring(width - half)?
        } else {
            start
        };
        self.solid = start..end + n;
        self.core_coverage = if fill {
            1.
        } else if feather > 0. {
            // As the hole closes, the two inner AA ramps overlap. Their
            // sum is constant within the overlap. Stop at its near edge
            // and paint the core once, avoiding a transparent centre seam
            // or two overlapping translucent strokes.
            let tail = width - half + feather;
            let overlap = 2. * (tail - limit).max(0.);
            ring(tail - overlap)?;
            (overlap / feather).min(1.) as f32
        } else {
            0.
        };
        Some(())
    }

    fn paint(&self, key: Key) -> Mesh {
        let center = key.rect.min + key.rect.size() * 0.5;
        let ink = if self.opacity < 1. {
            key.ink.gamma_multiply(self.opacity)
        } else {
            key.ink
        };
        let mut mesh = Mesh::default();
        let n = self.faces.len();
        let core_start = self.offsets.len() - n;
        let fill = self.core_coverage > 0.;
        let core = if fill {
            ink.gamma_multiply(self.core_coverage)
        } else {
            Color32::TRANSPARENT
        };
        mesh.reserve_vertices(self.offsets.len());
        mesh.reserve_triangles(2 * core_start + n * usize::from(fill));
        for (i, p) in self.offsets.iter().enumerate() {
            // Always place from local coordinates, never by moving the prior frame.
            let color = if self.solid.contains(&i) {
                ink
            } else if i >= core_start {
                core
            } else {
                Color32::TRANSPARENT
            };
            mesh.colored_vertex(center + p.to_vec2(), color);
        }
        for base in (n..self.offsets.len()).step_by(n) {
            for i in 0..n {
                let a = base + i;
                let b = base + if i + 1 == n { 0 } else { i + 1 };
                // Wide strokes collapse whole runs of short corner segments.
                if self.offsets[a - n] != self.offsets[b - n] {
                    mesh.add_triangle((a - n) as u32, (b - n) as u32, b as u32);
                }
                if self.offsets[a] != self.offsets[b] {
                    mesh.add_triangle((a - n) as u32, b as u32, a as u32);
                }
            }
        }
        if fill {
            let start = core_start as u32;
            let ring = &self.offsets[core_start..];
            for i in 2..n {
                if ring[i - 1] != ring[i] && ring[i - 1] != ring[0] && ring[i] != ring[0] {
                    mesh.add_triangle(start, start + i as u32 - 1, start + i as u32);
                }
            }
        }
        mesh
    }
}

#[cfg(test)]
mod tests;
