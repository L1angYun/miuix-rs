// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 SquircleBackground.kt.

use super::Squircle;
use crate::geometry::{DEFAULT_EXTENSION, squircle_points_with_corners};
use egui::{Color32, InnerResponse, Shape, Stroke, Ui};

/// A measured background and optional child clip with independent corners.
/// Preserves the surrounding text style, spacing and child interactions.
/// Same-layer meshes are clipped to the contour. Custom paint callbacks
/// receive a rectangular scissor and separate layers keep their own clips.
///
/// ```
/// # fn demo(ui: &mut egui::Ui) {
/// use miuix::SquircleSurface;
/// SquircleSurface::corners(20., 8., 0., 0.)
///     .color(egui::Color32::from_gray(90))
///     .show(ui, |ui| { ui.label("First row"); });
/// # }
/// ```
#[derive(Clone, Copy, Debug)]
#[must_use = "Call show to measure and paint the surface"]
pub struct SquircleSurface {
    radii: [f32; 4],
    absolute: bool,
    extension: f32,
    color: Color32,
    clip: bool,
}

impl SquircleSurface {
    /// Clip to a uniform radius in points. The default fill is transparent.
    pub const fn new(radius: f32) -> Self {
        Self::corners(radius, radius, radius, radius)
    }

    /// Logical clockwise corners. Start and end follow the reading direction.
    pub const fn corners(top_start: f32, top_end: f32, bottom_end: f32, bottom_start: f32) -> Self {
        Self {
            radii: [top_start, top_end, bottom_end, bottom_start],
            absolute: false,
            extension: DEFAULT_EXTENSION,
            color: Color32::TRANSPARENT,
            clip: true,
        }
    }

    /// Interpret the corners clockwise from physical top left, including in RTL.
    pub const fn absolute(mut self) -> Self {
        self.absolute = true;
        self
    }

    /// Select a span from 1 to 2. A disabled [Squircle] scope uses circular arcs.
    pub const fn extension(mut self, extension: f32) -> Self {
        self.extension = extension;
        self
    }

    /// Fill behind the measured children. A transparent color keeps just the clip.
    pub const fn color(mut self, color: Color32) -> Self {
        self.color = color;
        self
    }

    /// Disable clipping for a background-only surface.
    pub const fn clip_content(mut self, clip: bool) -> Self {
        self.clip = clip;
        self
    }

    fn physical(self, ui: &Ui) -> ([f32; 4], f32) {
        let [a, b, c, d] = self
            .radii
            .map(|r| if r > 0. { r.min(1_048_576.) } else { 0. });
        let radii = if !self.absolute && crate::controls::reading_rtl(ui) {
            [b, a, d, c]
        } else {
            [a, b, c, d]
        };
        let extension = if Squircle::of(ui).enabled() {
            self.extension
        } else {
            1.
        };
        (radii, extension)
    }

    /// Resolve the contour for a custom painter, including RTL and the nearest
    /// [Squircle] scope. Fill and child clipping settings do not affect geometry.
    pub fn contour(self, ui: &Ui, rect: egui::Rect) -> Vec<egui::Pos2> {
        let (radii, extension) = self.physical(ui);
        squircle_points_with_corners(rect, radii, extension)
    }

    /// Measure once and share the resulting contour between the background and
    /// the child clip. With four square corners only the fill is applied.
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let (radii, extension) = self.physical(ui);
        let round = radii != [0.; 4];
        let clip = self.clip && round;
        if !clip && self.color.a() == 0 {
            return ui.scope(content);
        }
        let base = ui.painter().add(Shape::Noop);
        let out = ui.scope(content);
        let rect = out.response.rect;
        if !round {
            ui.painter()
                .set(base, Shape::rect_filled(rect, 0., self.color));
            return out;
        }
        // SquircleShaderMaskNode draws the children without a mask while
        // an animated surface has zero width or height.
        if !rect.is_positive() && Squircle::of(ui).enabled() {
            return out;
        }
        let path = squircle_points_with_corners(rect, radii, extension);
        if clip {
            crate::material::clip::surface(ui, base, rect, &path);
        }
        if self.color.a() != 0 && path.len() >= 3 && ui.is_rect_visible(rect) {
            ui.painter()
                .set(base, Shape::convex_polygon(path, self.color, Stroke::NONE));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Pos2, Rect, UiBuilder, UiStackInfo, vec2};

    #[test]
    fn physical_corners_preserve_scope_and_independent_spans() {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rtl = UiBuilder::new().ui_stack_info(
                    UiStackInfo::default().with_tag_value("miuix.reading.rtl", true),
                );
                ui.scope_builder(rtl, |ui| {
                    let corners = SquircleSurface::corners(7., 3., 0., 12.).extension(1.4);
                    assert_eq!(corners.physical(ui), ([3., 7., 12., 0.], 1.4));
                    assert_eq!(corners.absolute().physical(ui), ([7., 3., 0., 12.], 1.4));
                    Squircle::new(false).scope(ui, |ui| {
                        assert_eq!(corners.physical(ui), ([3., 7., 12., 0.], 1.));
                    });
                    assert_eq!(SquircleSurface::new(f32::NAN).physical(ui).0, [0.; 4]);
                });
            });
        });
    }

    #[test]
    fn zero_size_mask_keeps_custom_child_paint() {
        for size in [vec2(48., 0.), vec2(0., 48.)] {
            let ctx = Context::default();
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let out = SquircleSurface::new(8.)
                        .color(Color32::BLUE)
                        .show(ui, |ui| {
                            ui.set_min_size(size);
                            ui.painter().circle_filled(
                                ui.min_rect().min + vec2(4., 4.),
                                2.,
                                Color32::RED,
                            );
                        });
                    assert!(!out.response.rect.is_positive());
                });
            });
            assert!(
                frame
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Circle(c) if c.fill == Color32::RED))
            );
        }
    }

    #[test]
    fn fill_only_and_clip_only_keep_the_same_layout() {
        for (fill, clip) in [(false, true), (true, false), (true, true)] {
            let ctx = Context::default();
            let mut bounds = Rect::NOTHING;
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let out = SquircleSurface::corners(24., 0., 0., 0.)
                        .absolute()
                        .clip_content(clip)
                        .color(if fill {
                            Color32::BLUE
                        } else {
                            Color32::TRANSPARENT
                        })
                        .show(ui, |ui| {
                            let rect = ui.allocate_space(vec2(96., 72.)).1;
                            ui.painter().rect_filled(rect, 0., Color32::RED);
                            rect
                        });
                    assert_eq!(out.response.rect, out.inner);
                    bounds = out.inner;
                });
            });
            let jobs = ctx.tessellate(frame.shapes, frame.pixels_per_point);
            let covers = |p: Pos2, color: Color32| {
                jobs.iter().any(|job| {
                    let egui::epaint::Primitive::Mesh(mesh) = &job.primitive else {
                        return false;
                    };
                    job.clip_rect.contains(p)
                        && mesh.triangles().any(|tri| {
                            let [a, b, c] = tri.map(|i| mesh.vertices[i as usize]);
                            if [a, b, c].iter().any(|v| v.color != color) {
                                return false;
                            }
                            let side = |x: Pos2, y: Pos2| (p - x).dot((y - x).rot90());
                            let d = [side(a.pos, b.pos), side(b.pos, c.pos), side(c.pos, a.pos)];
                            d.iter().all(|v| *v >= 0.) || d.iter().all(|v| *v <= 0.)
                        })
                })
            };
            let rounded = bounds.left_top() + vec2(2., 2.);
            assert_eq!(covers(rounded, Color32::RED), !clip);
            assert!(!covers(rounded, Color32::BLUE));
            assert!(covers(bounds.right_top() + vec2(-2., 2.), Color32::RED));
            assert_eq!(covers(bounds.center(), Color32::BLUE), fill);
        }
    }
}
