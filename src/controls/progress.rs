// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/ProgressIndicator.kt.

use super::{rounded_line, unit};
use crate::{
    Colors, Palette,
    geometry::{DEFAULT_EXTENSION, squircle_points_with_extension},
};
use egui::{
    Color32, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, Widget,
    WidgetInfo, WidgetType, vec2,
};
use std::f32::consts::TAU;

const INDETERMINATE_PASSES: usize = 3;

#[derive(Clone, Copy, PartialEq)]
enum Cycle {
    Linear,
    Circular,
    Orbit,
}

#[derive(Clone, Copy)]
struct Clock {
    start: f64,
    frame: u64,
    cycle: Cycle,
}

// rememberInfiniteTransition starts on entry to its own composition branch.
fn elapsed(ui: &Ui, response: &Response, cycle: Option<Cycle>) -> f64 {
    let key = response.id.with("progress.clock");
    let Some(cycle) = cycle.filter(|_| ui.style().animation_time > 0.) else {
        ui.data_mut(|d| d.remove::<Clock>(key));
        return 0.;
    };
    let frame = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    let start = ui.data_mut(|d| {
        let entry = Clock {
            start: now,
            frame,
            cycle,
        };
        let clock = d.get_temp_mut_or(key, entry);
        if clock.cycle != cycle || frame.wrapping_sub(clock.frame) > 1 || now < clock.start {
            *clock = entry;
        }
        clock.frame = frame;
        clock.start
    });
    now - start
}

fn dimension(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0. {
        value
    } else {
        fallback
    }
}

// A stroked arc and its two round caps form one paint operation in Compose.
// Painting separate discs would darken a translucent stroke, particularly at
// 0.1 degrees. Sweep the union once, splitting overlapping caps at the middle
// of the remaining gap. Each radial strip includes its two antialiased edges.
fn translucent_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    start: f32,
    sweep: f32,
    stroke: Stroke,
    segments: usize,
) {
    let half = stroke.width * 0.5;
    let density = painter.pixels_per_point();
    let aa = painter.ctx().tessellation_options(|opts| {
        if opts.feathering {
            opts.feathering_size_in_pixels / density
        } else {
            0.
        }
    });
    let outer = half + aa * 0.5;
    let inner = (half - aa * 0.5).max(0.);
    let mut cap = (TAU - sweep) * 0.5;
    if radius > outer {
        cap = cap.min((outer / radius).asin());
    }
    let cap_steps = (4. * (outer * density).sqrt()).ceil().clamp(4., 96.) as usize;
    let mut mesh = Mesh::default();
    let strips = segments + 2 * cap_steps;
    mesh.reserve_vertices((strips + 1) * 4);
    mesh.reserve_triangles(strips * 6);
    let color_at = |distance: f32| {
        if aa > 0. {
            stroke
                .color
                .gamma_multiply(((outer - distance).min(stroke.width) / aa).clamp(0., 1.))
        } else if distance <= half {
            stroke.color
        } else {
            Color32::TRANSPARENT
        }
    };
    let center_color = color_at(radius);
    for i in 0..=strips {
        let along = i.saturating_sub(cap_steps).min(segments);
        let extra = i as isize - (cap_steps + along) as isize;
        // Sample more densely near the cap tangent.
        let angle = cap * (extra as f32 / cap_steps as f32 * TAU * 0.25).sin();
        let ray = Vec2::angled(start + sweep * along as f32 / segments as f32 + angle);
        let (sin, cos) = angle.sin_cos();
        let mid = radius * cos;
        let distance = radius * sin.abs();
        // Intersect the ray with the outer and inner coverage circles.
        let chord = |r: f32| (r * r - distance * distance).max(0.).sqrt();
        let (edge, solid) = (chord(outer), chord(inner));
        let ink = color_at(if mid < 0. { radius } else { distance });
        for (r, tint) in [
            (mid - edge, Color32::TRANSPARENT),
            (mid - solid, ink),
            (mid + solid, ink),
            (mid + edge, Color32::TRANSPARENT),
        ] {
            mesh.colored_vertex(
                center + ray * r.max(0.),
                if r <= 0. { center_color } else { tint },
            );
        }
        if i > 0 {
            for j in 0..3 {
                let k = (i as u32 - 1) * 4 + j;
                mesh.add_triangle(k, k + 1, k + 4);
                mesh.add_triangle(k + 4, k + 1, k + 5);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// A 6-point linear bar or a 30-point ring, with optional indeterminate motion.
#[must_use = "add the progress indicator to a Ui"]
pub struct ProgressIndicator {
    fraction: Option<f32>,
    width: Option<f32>,
    circular: bool,
    height: f32,
    stroke: f32,
    foreground: Option<Color32>,
    background: Option<Color32>,
    squircle: Option<crate::Squircle>,
}

impl ProgressIndicator {
    /// Values outside 0..=1 are clamped. Like Miuix, zero is a single dot.
    pub fn new(fraction: f32) -> Self {
        Self {
            fraction: Some(unit(fraction)),
            ..Self::indeterminate()
        }
    }

    /// A repeating 1.25-second sweep, or a rotating arc in circular mode.
    pub fn indeterminate() -> Self {
        Self {
            fraction: None,
            width: None,
            circular: false,
            height: 6.,
            stroke: 4.,
            foreground: None,
            background: None,
            squircle: None,
        }
    }

    /// Width of a linear bar, or diameter of a ring.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn circular(mut self) -> Self {
        self.circular = true;
        self
    }

    /// Height of the linear track and its segments.
    pub fn height(mut self, height: f32) -> Self {
        self.height = dimension(height, self.height);
        self
    }

    /// Thickness of the circular track and arc.
    pub fn stroke_width(mut self, width: f32) -> Self {
        self.stroke = dimension(width, self.stroke);
        self
    }

    pub fn foreground_color(mut self, color: Color32) -> Self {
        self.foreground = Some(color);
        self
    }

    pub fn background_color(mut self, color: Color32) -> Self {
        self.background = Some(color);
        self
    }

    /// Set to false for ordinary circular caps.
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.squircle = Some(crate::Squircle::new(enabled));
        self
    }

    fn paint_ring(&self, ui: &Ui, rect: Rect, bg: Color32, fg: Color32, time: f64) {
        let stroke = self.stroke.min(rect.width());
        let radius = (rect.width() - stroke) * 0.5;
        let center = rect.center();
        if radius == 0. {
            ui.painter().circle_filled(center, stroke * 0.5, bg);
            ui.painter().circle_filled(center, stroke * 0.5, fg);
            return;
        }
        ui.painter()
            .circle_stroke(center, radius, Stroke::new(stroke, bg));
        if fg == Color32::TRANSPARENT {
            return;
        }
        let (start, sweep) = if let Some(fraction) = self.fraction {
            (-TAU * 0.25, (0.1_f32 + 359.9 * fraction).to_radians())
        } else {
            let t = (time / 1.6).fract() as f32;
            let wave = 1. - (2. * t - 1.).abs();
            (TAU * time.fract() as f32, (30. + wave * 90.).to_radians())
        };
        if sweep >= TAU {
            ui.painter()
                .circle_stroke(center, radius, Stroke::new(stroke, fg));
            return;
        }
        let segments = (sweep * radius * ui.pixels_per_point() / 2.)
            .ceil()
            .clamp(2., 512.) as usize;
        // A fading or disabled Ui applies opacity to each shape separately.
        // Keep the caps and body in one stroke even for an opaque theme color.
        if fg.a() < 255 || ui.opacity() < 1. {
            translucent_arc(
                ui.painter(),
                center,
                radius,
                start,
                sweep,
                Stroke::new(stroke, fg),
                segments,
            );
            return;
        }
        let points = (0..=segments)
            .map(|i| center + Vec2::angled(start + sweep * i as f32 / segments as f32) * radius)
            .collect();
        rounded_line(ui.painter(), points, Stroke::new(stroke, fg));
    }

    fn paint_bar(&self, ui: &Ui, rect: Rect, bg: Color32, fg: Color32, time: f64) {
        let height = rect.height();
        let width = rect.width();
        let smooth = width > height
            && self
                .squircle
                .unwrap_or_else(|| crate::Squircle::of(ui))
                .enabled();
        let path = |r: Rect| {
            let extension = if smooth && r.width() > height {
                DEFAULT_EXTENSION
            } else {
                1.
            };
            squircle_points_with_extension(r, height / 2., extension)
        };
        let track = path(rect);
        if track.len() < 3 {
            return;
        }
        if fg == Color32::TRANSPARENT {
            ui.painter()
                .add(Shape::convex_polygon(track, bg, Stroke::NONE));
            return;
        }
        if self.fraction == Some(1.) {
            ui.painter()
                .add(Shape::convex_polygon(track.clone(), bg, Stroke::NONE));
            ui.painter()
                .add(Shape::convex_polygon(track, fg, Stroke::NONE));
            return;
        }
        let sweep = self.fraction.is_none().then(|| {
            let left = width * (time / 1.25).fract() as f32;
            (left, width * 0.45)
        });
        let clip = smooth
            && sweep.is_none_or(|(left, length)| left < height || left + length > width - height);
        let contour = clip.then(|| track.clone());
        let first = ui
            .painter()
            .add(Shape::convex_polygon(track, bg, Stroke::NONE));
        let segment = |left: f32, length: f32, passes: usize| {
            let bounds = Rect::from_min_size(rect.min + vec2(left, 0.), vec2(length, height));
            let points = path(bounds);
            if points.len() >= 3 {
                let shape = Shape::convex_polygon(points, fg, Stroke::NONE);
                for _ in 1..passes {
                    ui.painter().add(shape.clone());
                }
                ui.painter().add(shape);
            }
        };
        if let Some(fraction) = self.fraction {
            segment(0., height + (width - height) * fraction, 1);
        } else if let Some((left, length)) = sweep {
            let remaining = width - left;
            let passes = if clip { 1 } else { INDETERMINATE_PASSES };
            segment(left, length.min(remaining), passes);
            if length > remaining {
                segment(0., length - remaining, passes);
            }
        }
        if let Some(contour) = contour {
            crate::material::clip::children(ui, first, rect, &contour, false);
            if sweep.is_some() {
                // ProgressIndicator.kt repeats each segment for coverage. Clip
                // it once and share the resulting Arc<Mesh> across all passes.
                let layer = ui.layer_id();
                ui.ctx().graphics_mut(|g| {
                    let list = g.entry(layer);
                    for i in first.0 + 1..list.next_idx().0 {
                        list.mutate_shape(egui::layers::ShapeIdx(i), |entry| {
                            if let Shape::Vec(parts) = &mut entry.shape {
                                let count = parts.len();
                                for _ in 1..INDETERMINATE_PASSES {
                                    parts.extend_from_within(..count);
                                }
                            } else {
                                let shape = std::mem::replace(&mut entry.shape, Shape::Noop);
                                entry.shape = Shape::Vec(vec![shape; INDETERMINATE_PASSES]);
                            }
                        });
                    }
                });
            }
        }
    }
}

impl Widget for ProgressIndicator {
    fn ui(self, ui: &mut Ui) -> Response {
        let width = self.width.filter(|n| n.is_finite());
        let size = if self.circular {
            Vec2::splat(width.unwrap_or(30.).max(8.))
        } else {
            vec2(
                dimension(width.unwrap_or(ui.available_width()), self.height),
                self.height,
            )
        };
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        response.widget_info(|| {
            let mut info = WidgetInfo::new(WidgetType::ProgressIndicator);
            info.value = self.fraction.map(|v| f64::from(v) * 100.);
            info
        });
        let cycle = if self.circular {
            Cycle::Circular
        } else {
            Cycle::Linear
        };
        let time = elapsed(ui, &response, self.fraction.is_none().then_some(cycle));
        if ui.is_rect_visible(rect) && rect.is_positive() {
            let palette = Palette::of(ui);
            let bg = self.background.unwrap_or_else(|| {
                Colors::installed(ui).map_or(palette.track, |c| c.secondary_container)
            });
            let fg = self.foreground.unwrap_or(palette.primary);
            // Keep the clock mounted across theme changes, but a transparent
            // segment leaves only the stationary track on screen.
            if fg == Color32::TRANSPARENT && bg == Color32::TRANSPARENT {
                return response;
            }
            if self.fraction.is_none()
                && fg != Color32::TRANSPARENT
                && ui.style().animation_time > 0.
                && (!self.circular || self.stroke < rect.width())
            {
                ui.ctx().request_repaint();
            }
            if self.circular {
                self.paint_ring(ui, rect, bg, fg, time);
            } else {
                self.paint_bar(ui, rect, bg, fg, time);
            }
        }
        response
    }
}

/// A ring with a dot orbiting its center once every 800 ms.
#[must_use = "add the progress indicator to a Ui"]
pub struct InfiniteProgressIndicator {
    size: f32,
    stroke: f32,
    dot: f32,
    color: Color32,
}

impl Default for InfiniteProgressIndicator {
    fn default() -> Self {
        Self {
            size: 20.,
            stroke: 2.,
            dot: 2.,
            color: Color32::from_gray(0x88),
        }
    }
}

impl InfiniteProgressIndicator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn size(mut self, diameter: f32) -> Self {
        self.size = dimension(diameter, self.size);
        self
    }

    pub fn stroke_width(mut self, width: f32) -> Self {
        self.stroke = dimension(width, self.stroke);
        self
    }

    /// Radius of the moving dot, in points.
    pub fn orbiting_dot_size(mut self, radius: f32) -> Self {
        self.dot = dimension(radius, self.dot);
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = color;
        self
    }
}

impl Widget for InfiniteProgressIndicator {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(self.size), Sense::hover());
        response.widget_info(|| WidgetInfo::new(WidgetType::ProgressIndicator));
        let time = elapsed(ui, &response, Some(Cycle::Orbit));
        if self.color != Color32::TRANSPARENT && ui.is_rect_visible(rect) && rect.is_positive() {
            let stroke = self.stroke.min(rect.width());
            let radius = (rect.width() - stroke) * 0.5;
            let orbit = radius - 2. * self.dot;
            if orbit != 0. && ui.style().animation_time > 0. {
                ui.ctx().request_repaint();
            }
            let angle = TAU * (time / 0.8).fract() as f32;
            ui.painter()
                .circle_stroke(rect.center(), radius, Stroke::new(stroke, self.color));
            ui.painter().circle_filled(
                rect.center() + Vec2::angled(angle) * orbit,
                self.dot,
                self.color,
            );
        }
        response
    }
}
