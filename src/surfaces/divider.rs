// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/Divider.kt (Apache-2.0).

use crate::{Palette, typography::platform_dp};
use egui::{Color32, Mesh, Painter, Rect, Response, Sense, Ui, Widget, vec2};

/// A horizontal 0.75-point divider. Use `ui.add(Divider)` between rows.
/// For a line between columns, use `ui.add(Divider::vertical())`.
#[derive(Clone, Copy, Default)]
pub struct Divider;

impl Divider {
    pub const THICKNESS: f32 = 0.75;

    pub const fn horizontal() -> HorizontalDivider {
        HorizontalDivider::new()
    }

    pub const fn vertical() -> VerticalDivider {
        VerticalDivider::new()
    }
}

impl Widget for Divider {
    fn ui(self, ui: &mut Ui) -> Response {
        Self::horizontal().ui(ui)
    }
}

/// A divider filling the available width.
pub type HorizontalDivider = DividerLine<false>;
/// A divider filling the available height.
pub type VerticalDivider = DividerLine<true>;

#[derive(Clone, Copy)]
#[must_use = "add this divider with ui.add(...)"]
pub struct DividerLine<const VERTICAL: bool> {
    thickness: f32,
    color: Option<Color32>,
}

impl<const V: bool> Default for DividerLine<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const V: bool> DividerLine<V> {
    pub const fn new() -> Self {
        Self {
            thickness: Divider::THICKNESS,
            color: None,
        }
    }

    /// Width in points. Zero requests a single physical pixel (Dp.Hairline).
    pub fn thickness(mut self, points: f32) -> Self {
        if points.is_finite() && points >= 0.0 {
            self.thickness = points;
        }
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    pub(crate) fn paint(self, painter: &Painter, rect: Rect, default: Color32) {
        let color = self.color.unwrap_or(default);
        if color == Color32::TRANSPARENT || !rect.is_finite() {
            return;
        }
        let density = painter.pixels_per_point();
        let width = if self.thickness == 0.0 {
            1.0
        } else {
            self.thickness * density
        };
        let mesh = line_mesh::<V>(rect, density, width, color);
        if !mesh.vertices.is_empty() {
            painter.add(mesh);
        }
    }
}

impl<const V: bool> Widget for DividerLine<V> {
    fn ui(self, ui: &mut Ui) -> Response {
        let thickness = if self.thickness == 0.0 {
            1.0 / ui.pixels_per_point()
        } else {
            platform_dp(ui, self.thickness)
        };
        let available = ui.available_size();
        let mut size = if V {
            vec2(thickness, available.y)
        } else {
            vec2(available.x, thickness)
        };
        // A fill constraint has no extent on an unbounded scroll axis.
        let long = usize::from(V);
        if !size[long].is_finite() {
            size[long] = 0.0;
        }
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        if ui.is_rect_visible(rect) {
            self.paint(ui.painter(), rect, Palette::of(ui).divider);
        }
        response
    }
}

// Divider.kt places the centre at half the *unrounded* stroke width from
// the leading edge. epaint converts very thin filled rects to centred,
// pixel-snapped strokes, losing part of their coverage across a clip edge.
// Keep the two coverage strips in one mesh, including any leading fringe.
fn line_mesh<const V: bool>(rect: Rect, density: f32, width: f32, color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    if !width.is_finite() || width <= 0.0 {
        return mesh;
    }
    let full = width.floor();
    // Match four evenly spaced coverage samples on the trailing edge.
    let tail = (width.fract() * 4.0).round() * 0.25;
    let count = 1 + usize::from(full == 0.0 || tail > 0.0);
    mesh.reserve_vertices(count * 4);
    mesh.reserve_triangles(count * 2);
    let mut origin = rect.min;
    let axis = usize::from(!V);
    origin[axis] = (origin[axis] * density).round() / density;
    let mut strip = |offset: f32, pixels: f32, ink: Color32| {
        let mut start = origin;
        let mut end = rect.max;
        start[axis] += offset / density;
        end[axis] = origin[axis] + (offset + pixels) / density;
        let bounds = Rect::from_min_max(start, end);
        if bounds.is_positive() {
            mesh.add_colored_rect(bounds, ink);
        }
    };
    if full == 0.0 {
        // A subpixel stroke is a hairline of opacity 'width'. Its centre
        // lies (1 - width) / 2 pixels before the first pixel centre.
        let leading = width * (1.0 - width) * 0.5;
        for (offset, coverage) in [(-1.0, leading), (0.0, width - leading)] {
            // Truncate premultiplied channels and alpha in one step. Rounding
            // to the nearest byte overstates faint edges on dark surfaces.
            let [r, g, b, a] = color.to_array().map(|v| (v as f32 * coverage) as u8);
            let ink = Color32::from_rgba_premultiplied(r, g, b, a);
            if ink != Color32::TRANSPARENT {
                strip(offset, 1.0, ink);
            }
        }
    } else {
        strip(0.0, full, color);
        if tail > 0.0 {
            strip(full, 1.0, color.gamma_multiply(tail));
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Frame, RawInput, Shape, pos2};

    #[test]
    fn the_same_coverage_applies_to_rows_and_columns_at_each_density() {
        let ink = Color32::from_rgba_unmultiplied(255, 64, 16, 208);
        for (density, full, coverage) in [
            (1.5, 1., 0.25),
            (1.75, 1., 0.25),
            (2.0, 1., 0.5),
            (3.0, 2., 0.25),
            (4.0, 3., 0.0),
        ] {
            let rect = Rect::from_min_size(pos2(12., 8.), vec2(40., 24.));
            let width = Divider::THICKNESS * density;
            for (axis, mesh) in [
                (1, line_mesh::<false>(rect, density, width, ink)),
                (0, line_mesh::<true>(rect, density, width, ink)),
            ] {
                assert!(mesh.is_valid());
                let bounds = mesh.calc_bounds();
                assert_eq!(bounds.min, rect.min);
                assert_eq!(bounds.max[1 - axis], rect.max[1 - axis]);
                let pixels = full + if coverage > 0.0 { 1.0 } else { 0.0 };
                assert!((bounds.size()[axis] * density - pixels).abs() < 1e-4);
                if full > 0.0 {
                    assert!(mesh.vertices[..4].iter().all(|v| v.color == ink));
                }
                if coverage > 0.0 {
                    let fringe = &mesh.vertices[mesh.vertices.len() - 4..];
                    assert!(
                        fringe
                            .iter()
                            .all(|v| v.color == ink.gamma_multiply(coverage))
                    );
                    assert!(
                        fringe
                            .iter()
                            .all(|v| (v.pos[axis] - rect.min[axis]) * density >= full - 1e-4)
                    );
                }
            }
        }
    }

    #[test]
    fn thin_dividers_follow_the_unrounded_centre_on_both_axes() {
        let color = Color32::from_rgba_premultiplied(160, 96, 48, 240);
        let rect = Rect::from_min_size(pos2(12., 8.), vec2(40., 24.));
        for (density, before, main) in [
            (1.0, [15, 9, 4, 22], [105, 63, 31, 157]),
            (1.25, [4, 2, 1, 7], [145, 87, 43, 217]),
        ] {
            let width = Divider::THICKNESS * density;
            for (axis, mesh) in [
                (1, line_mesh::<false>(rect, density, width, color)),
                (0, line_mesh::<true>(rect, density, width, color)),
            ] {
                assert!(mesh.is_valid());
                assert_eq!(mesh.vertices.len(), 8);
                let bounds = mesh.calc_bounds();
                assert!(((rect.min[axis] - bounds.min[axis]) * density - 1.).abs() < 1e-4);
                assert!(((bounds.max[axis] - rect.min[axis]) * density - 1.).abs() < 1e-4);
                assert_eq!(bounds.min[1 - axis], rect.min[1 - axis]);
                assert_eq!(bounds.max[1 - axis], rect.max[1 - axis]);
                for (vertices, rgba) in mesh.vertices.as_chunks::<4>().0.iter().zip([before, main])
                {
                    assert!(vertices.iter().all(|v| v.color.to_array() == rgba));
                }
            }
        }
    }

    #[test]
    fn vertical_hairline_fills_available_height_and_uses_one_physical_pixel() {
        for density in [1.0, 1.75, 3.0] {
            let ctx = Context::default();
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(96., 64.))),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.add(Divider::vertical().thickness(0.0).color(Color32::RED));
                });
            });
            let bounds = out
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::Mesh(mesh) if mesh.vertices.iter().all(|v| v.color == Color32::RED) => {
                        Some(mesh.calc_bounds())
                    }
                    _ => None,
                })
                .unwrap();
            assert!((bounds.width() * density - 1.0).abs() < 1e-4);
            assert_eq!(bounds.height(), 64.);
        }
    }
}
