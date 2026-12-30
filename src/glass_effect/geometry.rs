// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassShape.kt, GlassShadow.kt, GlassOverlays.kt and GlassShaderCore.kt (Apache-2.0).

use super::{EdgeBlendMode, brush::Brushes};
use crate::geometry::{DEFAULT_EXTENSION, squircle_points_with_corners};
use egui::{Color32, Mesh, Pos2, Rect, Ui, Vec2, vec2};

/// The corners are ordered top-start, top-end, bottom-end, bottom-start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassShape {
    corners: [f32; 4],
    pub(crate) extension: f32,
    absolute: bool,
}

impl Default for GlassShape {
    fn default() -> Self {
        Self::new(24.0)
    }
}

impl GlassShape {
    pub const CAPSULE: Self = Self::new(f32::INFINITY);
    pub const RECTANGLE: Self = Self::new(0.0);

    pub const fn new(radius: f32) -> Self {
        Self::corners(radius, radius, radius, radius)
    }

    pub const fn corners(top_start: f32, top_end: f32, bottom_end: f32, bottom_start: f32) -> Self {
        Self {
            corners: [top_start, top_end, bottom_end, bottom_start],
            extension: DEFAULT_EXTENSION,
            absolute: false,
        }
    }

    /// Use physical left and right corners even in a right-to-left layout.
    pub fn absolute(mut self) -> Self {
        self.absolute = true;
        self
    }

    /// Set the corner span from 1 (circular arcs) to 2. The default is 1.1.
    pub fn extension(mut self, extension: f32) -> Self {
        self.extension = crate::geometry::sanitize_extension(extension);
        self
    }

    pub(crate) fn radii(self, size: Vec2, rtl: bool) -> [f32; 4] {
        let span = size.min_elem();
        let half = span * 0.5;
        // CornerBasedShape scales vertical pairs before GlassShape caps
        // individual radii. Handle infinite capsule sizes without inf / inf.
        let pair = |a: f32, b: f32| {
            let radii = [a.max(0.0), b.max(0.0)];
            if radii.iter().any(|v| v.is_infinite()) {
                return radii.map(|r| if r.is_infinite() { half } else { 0.0 });
            }
            let sum = radii[0] as f64 + radii[1] as f64;
            let scale = (span as f64 / sum).min(1.0);
            radii.map(|r| ((r as f64 * scale) as f32).min(half))
        };
        let [a, b, c, d] = self.corners;
        let [a, d] = pair(a, d);
        let [b, c] = pair(b, c);
        if rtl && !self.absolute {
            [b, a, d, c]
        } else {
            [a, b, c, d]
        }
    }

    /// Whether a rounded rectangle alone would miss an extended corner.
    ///
    /// Pass the panel size in logical points, just like the radii. Mirroring
    /// and layer density do not affect the answer. Empty or nonfinite sizes
    /// return false. This check does not create a path or a distance field.
    ///
    /// ```
    /// use egui::vec2;
    /// use miuix::GlassShape;
    /// assert!(!GlassShape::CAPSULE.requires_continuous_mask(vec2(40., 40.)));
    /// assert!(GlassShape::CAPSULE.requires_continuous_mask(vec2(120., 40.)));
    /// ```
    pub fn requires_continuous_mask(self, size: Vec2) -> bool {
        self.mask_radii(size, false).1
    }

    pub(super) fn mask_radii(self, size: Vec2, rtl: bool) -> ([f32; 4], bool) {
        if !size.is_finite() || size.min_elem() <= 0. {
            return ([0.; 4], false);
        }
        let radii = self.radii(size, rtl);
        // A capsule can still extend along its longer axis.
        let half_max = size.max_elem() * 0.5;
        let continuous = self.extension > 1. && radii.iter().any(|&r| r > 0. && r < half_max);
        (radii, continuous)
    }

    /// The clockwise path shared by the material, lighting and shadow.
    pub fn contour(self, rect: Rect, rtl: bool) -> Vec<Pos2> {
        squircle_points_with_corners(rect, self.radii(rect.size(), rtl), self.extension)
    }
}

/// Shadow offsets and reach use the upstream 3-pixels-per-point design units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassShadow {
    pub color: Color32,
    pub offset: Vec2,
    pub radius: f32,
    pub dispersion: f32,
}

const STEPS: usize = 8;

impl GlassShadow {
    pub const LOW: Self = Self::preset(0.0, 44.0);
    pub const REGULAR: Self = Self::preset(2.0, 64.0);
    pub const HIGH: Self = Self::preset(4.0, 80.0);
    pub const EXTRA_HIGH: Self = Self::preset(70.0, 96.0);
    pub const FLOAT: Self = Self::preset(0.0, 24.0);

    const fn preset(y: f32, radius: f32) -> Self {
        Self {
            color: Color32::from_black_alpha(13),
            offset: vec2(0.0, y),
            radius,
            dispersion: 0.5,
        }
    }

    /// Two rows for `miuix_glass_shadow` in [crate::MATERIAL_WGSL]. The first
    /// packs the offset and reach in layer pixels, followed by dispersion.
    /// The second contains straight sRGB and the effective opacity. Supply
    /// the same scale as [GlassShape::silhouette]. A nonpositive scale,
    /// nonfinite input or overflow returns `None`.
    pub fn shader_uniforms(self, pixels_per_point: f32, alpha: f32) -> Option<[[f32; 4]; 2]> {
        if !pixels_per_point.is_finite() || pixels_per_point <= 0.0 || !alpha.is_finite() {
            return None;
        }
        let scale = pixels_per_point / crate::GlassDefaults::SOURCE_DENSITY;
        let offset = self.offset * scale;
        let reach = self.radius * scale;
        if !offset.is_finite() || !reach.is_finite() || !self.dispersion.is_finite() {
            return None;
        }
        let [r, g, b, a] = self
            .color
            .to_srgba_unmultiplied()
            .map(|v| f32::from(v) / 255.);
        Some([
            [offset.x, offset.y, reach.max(1.0), self.dispersion],
            [r, g, b, a * alpha.clamp(0.0, 1.0)],
        ])
    }

    pub(crate) fn mesh(self, points: &[Pos2], density: f32, alpha: f32) -> Mesh {
        self.build_mesh(points, density, alpha, true)
    }

    /// Outside rings only. For a zero-offset shadow this can be painted
    /// after the backdrop has been sampled without darkening its interior.
    pub(crate) fn hollow_mesh(self, points: &[Pos2], density: f32, alpha: f32) -> Mesh {
        self.build_mesh(points, density, alpha, false)
    }

    fn samples(self, reach: f32, alpha: f32) -> [(f32, Color32); STEPS + 1] {
        let exponent = 1.0 / self.dispersion.max(0.05);
        std::array::from_fn(|i| {
            let t = i as f32 / STEPS as f32;
            let color = match i {
                0 => self.color.gamma_multiply(alpha),
                STEPS => Color32::TRANSPARENT,
                _ => self.color.gamma_multiply(alpha * (1.0 - t).powf(exponent)),
            };
            (reach * t, color)
        })
    }

    // Only the colors depend on opacity. Recompute from the original
    // shadow to avoid multiplying the rounded 8-bit stops a second time.
    pub(super) fn recolor(self, mesh: &mut Mesh, alpha: f32) {
        let samples = self.samples(0., alpha);
        for ring in mesh.vertices.chunks_exact_mut(samples.len()) {
            for (vertex, (_, color)) in ring.iter_mut().zip(samples) {
                vertex.color = color;
            }
        }
    }

    fn build_mesh(self, points: &[Pos2], density: f32, alpha: f32, fill: bool) -> Mesh {
        let mut mesh = Mesh::default();
        if points.len() < 3
            || !self.offset.is_finite()
            || !self.radius.is_finite()
            || self.color.a() == 0
        {
            return mesh;
        }
        let offset = self.offset / 3.0;
        let reach = (self.radius / 3.0).max(1.0 / density);
        let samples = self.samples(reach, alpha);
        // The offset silhouette is solid inside. Rounded joins outside sharp
        // vertices keep the distance field continuous around square corners.
        let count = points.len();
        mesh.reserve_vertices(count * (STEPS + 1));
        for (i, &point) in points.iter().enumerate() {
            let a = (point - points[(i + count - 1) % count])
                .normalized()
                .rot90();
            let b = (points[(i + 1) % count] - point).normalized().rot90();
            let angle = a.dot(b).clamp(-1.0, 1.0).acos();
            let steps = (angle / 0.2).floor() as usize;
            for j in 0..=steps {
                let t = if steps == 0 {
                    0.5
                } else {
                    j as f32 / steps as f32
                };
                let normal = (a * (1.0 - t) + b * t).normalized();
                for (distance, color) in samples {
                    mesh.colored_vertex(point + offset + normal * distance, color);
                }
            }
        }
        connect_rings(&mut mesh, STEPS + 1, fill);
        mesh
    }
}

// Join successive distance samples along the same contour, including its seam.
pub(super) fn connect_rings(mesh: &mut Mesh, stride: usize, fill: bool) {
    let n = mesh.vertices.len() / stride;
    mesh.reserve_triangles(n * stride * 2);
    for i in 0..n {
        let a = (i * stride) as u32;
        let b = (((i + 1) % n) * stride) as u32;
        if fill && i > 0 && i + 1 < n {
            mesh.add_triangle(0, a, b);
        }
        for j in 1..stride as u32 {
            mesh.add_triangle(a + j - 1, b + j - 1, b + j);
            mesh.add_triangle(a + j - 1, b + j, a + j);
        }
    }
}

/// Cast a shadow behind an existing rectangle without allocating any space.
/// Pass `None` as the shadow to skip it.
pub fn glass_shadow(
    ui: &Ui,
    rect: Rect,
    shape: GlassShape,
    shadow: impl Into<Option<GlassShadow>>,
    alpha: f32,
) {
    let Some(shadow) = shadow.into() else { return };
    if !alpha.is_finite() || alpha <= 0.0 || !ui.is_visible() {
        return;
    }
    let bounds = rect
        .translate(shadow.offset / 3.0)
        .expand((shadow.radius / 3.0).max(1.0 / ui.pixels_per_point()));
    if !ui.is_rect_visible(bounds) {
        return;
    }
    let brushes = Brushes::get(ui, rect, shape, crate::controls::reading_rtl(ui));
    if let Some(mesh) = brushes.shadow(shadow, alpha.min(1.)) {
        ui.painter().add(egui::Shape::Mesh(mesh));
    }
}

impl GlassShape {
    /// Draw just the additive light over an already painted surface.
    /// Pass `None` for a rim alone, or combine it with a bloom stroke in
    /// one mesh. A fully unshaded style suppresses the rim but keeps the
    /// stroke. The surface color controls rim lighting and is never filled.
    ///
    /// ```
    /// # fn finish(ui: &egui::Ui, rect: egui::Rect, color: egui::Color32) {
    /// use miuix::{EdgeStroke, GlassDefaults, GlassShape};
    /// let dark = ui.visuals().dark_mode;
    /// GlassShape::CAPSULE.draw_glass_edge(
    ///     ui, rect, EdgeStroke::middle(dark), GlassDefaults::style(dark), color, 1.,
    /// );
    /// # }
    /// ```
    pub fn draw_glass_edge(
        self,
        ui: &Ui,
        rect: Rect,
        stroke: impl Into<Option<super::EdgeStroke>>,
        style: crate::GlassStyle,
        surface: Color32,
        alpha: f32,
    ) {
        if !alpha.is_finite()
            || alpha <= 0.
            || !rect.is_finite()
            || !rect.is_positive()
            || !ui.is_rect_visible(rect)
        {
            return;
        }
        let stroke = stroke
            .into()
            .filter(|s| s.width.is_finite() && s.width > 0.);
        let rim = (style.background.un_shade < 0.999).then(|| (style.into(), surface));
        if stroke.is_none() && rim.is_none() {
            return;
        }
        let brushes = Brushes::get(ui, rect, self, crate::controls::reading_rtl(ui));
        if let Some(mesh) = brushes.edge(alpha.min(1.), stroke, rim, EdgeBlendMode::Plus) {
            ui.painter().add(egui::Shape::Mesh(mesh));
        }
    }
}

#[test]
fn standalone_glass_light_emits_only_the_requested_front_pass() {
    use egui::{CentralPanel, Context, Frame, Shape, UiBuilder, pos2};
    let shape = GlassShape::corners(5., 14., 10., 8.);
    let rect = Rect::from_min_size(pos2(10., 15.), vec2(96., 48.));
    let surface = Color32::from_rgb(155, 212, 242);
    let stroke = super::EdgeStroke::middle(true);
    let ctx = Context::default();
    for (edge, shaded, alpha) in [
        (None, true, 0.5),
        (Some(stroke), true, 0.75),
        (Some(stroke), false, 1.),
        (None, false, 1.),
        (Some(stroke), true, 0.),
    ] {
        let mut style = crate::GlassDefaults::style(true);
        style.background.un_shade = if shaded { 0. } else { 1. };
        let out = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let rtl = ui
                    .new_child(UiBuilder::new().ui_stack_info(crate::menus::direction_info(true)));
                shape.draw_glass_edge(&rtl, rect, edge, style, surface, alpha);
            });
        });
        let mut commands = out.shapes.iter().filter_map(|entry| match &entry.shape {
            Shape::Noop => None,
            Shape::Rect(rect) if rect.fill == Color32::TRANSPARENT => None,
            Shape::Mesh(mesh) => Some(mesh),
            _ => panic!("standalone lighting must not repaint the body"),
        });
        if alpha == 0. || (edge.is_none() && !shaded) {
            assert!(commands.next().is_none());
            continue;
        }
        let expected = super::lighting(
            &shape.contour(rect, true),
            rect,
            1.,
            alpha,
            edge,
            shaded.then(|| (style.into(), surface)),
        );
        let mesh = commands.next().unwrap();
        assert_eq!(**mesh, expected);
        assert!(mesh.vertices.iter().all(|v| v.color.a() == 0));
        assert!(
            mesh.vertices
                .iter()
                .any(|v| v.color != Color32::TRANSPARENT)
        );
        assert!(commands.next().is_none());
    }
}
