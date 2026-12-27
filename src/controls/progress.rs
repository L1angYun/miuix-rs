// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/ProgressIndicator.kt.

use super::{rounded_line, unit};
use crate::{
    Colors, Palette,
    geometry::{DEFAULT_EXTENSION, squircle_points_with_extension},
};
use egui::{
    Color32, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, Widget, WidgetInfo, WidgetType, vec2,
};
use std::f32::consts::TAU;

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
    if ui.is_rect_visible(response.rect) {
        ui.ctx().request_repaint();
    }
    now - start
}

fn dimension(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0. {
        value
    } else {
        fallback
    }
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
    squircle: bool,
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
            squircle: true,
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
        self.squircle = enabled;
        self
    }

    fn paint_ring(&self, ui: &Ui, rect: Rect, bg: Color32, fg: Color32, time: f64) {
        let stroke = self.stroke.min(rect.width());
        let radius = (rect.width() - stroke) * 0.5;
        let center = rect.center();
        ui.painter()
            .circle_stroke(center, radius, Stroke::new(stroke, bg));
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
        let points = (0..=segments)
            .map(|i| center + Vec2::angled(start + sweep * i as f32 / segments as f32) * radius)
            .collect();
        rounded_line(ui.painter(), points, Stroke::new(stroke, fg));
    }

    fn paint_bar(&self, ui: &Ui, rect: Rect, bg: Color32, fg: Color32, time: f64) {
        let height = rect.height();
        let width = rect.width();
        let smooth = self.squircle && width > height;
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
        let first = ui
            .painter()
            .add(Shape::convex_polygon(track.clone(), bg, Stroke::NONE));
        if self.fraction == Some(1.) {
            ui.painter()
                .add(Shape::convex_polygon(track, fg, Stroke::NONE));
            return;
        }
        let segment = |left: f32, length: f32, passes: usize| {
            let bounds = Rect::from_min_size(rect.min + vec2(left, 0.), vec2(length, height));
            let points = path(bounds);
            if points.len() >= 3 {
                let shape = Shape::convex_polygon(points, fg, Stroke::NONE);
                for _ in 0..passes {
                    ui.painter().add(shape.clone());
                }
            }
        };
        if let Some(fraction) = self.fraction {
            segment(0., height + (width - height) * fraction, 1);
        } else {
            let left = width * (time / 1.25).fract() as f32;
            let length = width * 0.45;
            let remaining = width - left;
            // The three coincident passes also affect translucent fills.
            segment(left, length.min(remaining), 3);
            if length > remaining {
                segment(0., length - remaining, 3);
            }
            if left >= height && left + length <= width - height {
                return;
            }
        }
        if smooth {
            crate::material::clip::children(ui, first, rect, &track, false);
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
        if ui.is_rect_visible(rect) && rect.is_positive() {
            let stroke = self.stroke.min(rect.width());
            let radius = (rect.width() - stroke) * 0.5;
            let orbit = radius - 2. * self.dot;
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
