// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Badge.kt. The canvas clip and explicit placement rulers are independent.

use super::*;
use egui::{Painter, Vec2, emath::GuiRounding, epaint::Galley, pos2};
use std::sync::Arc;

#[derive(Clone, Copy, Default)]
pub(crate) struct BadgeStyle {
    container: Option<Color32>,
    content: Option<Color32>,
    scale: Option<f32>,
    squircle: Option<bool>,
}

/// A dot, short text or a custom row. Overlay a control with [Self::paint_on]
/// without adding another click target or changing the parent's layout.
#[derive(Clone, Copy)]
pub struct Badge<'a> {
    label: Option<&'a str>,
    style: BadgeStyle,
    bounds: Option<Rect>,
}

struct Metrics {
    size: Vec2,
    style: TextStyle,
    text: Option<Arc<Galley>>,
    ink: Color32,
    fill: Color32,
}

impl<'a> Badge<'a> {
    pub fn dot() -> Self {
        Self {
            label: None,
            style: Default::default(),
            bounds: None,
        }
    }
    pub fn new(text: &'a str) -> Self {
        Self {
            label: Some(text),
            ..Self::dot()
        }
    }
    pub fn container_color(mut self, color: Color32) -> Self {
        self.style.container = Some(color);
        self
    }
    pub fn content_color(mut self, color: Color32) -> Self {
        self.style.content = Some(color);
        self
    }
    pub fn font_scale(mut self, scale: f32) -> Self {
        if scale.is_finite() && scale > 0. {
            self.style.scale = Some(scale);
        }
        self
    }
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.style.squircle = Some(enabled);
        self
    }
    /// Optional top and trailing limits, equivalent to badgeBounds.
    /// Use the painter clip separately when content must be hidden.
    pub fn bounds(mut self, bounds: Rect) -> Self {
        self.bounds = Some(bounds);
        self
    }
    pub(crate) fn text(self) -> Option<&'a str> {
        self.label
    }
    pub(crate) fn style(self) -> BadgeStyle {
        self.style
    }
    pub(crate) fn styled(mut self, style: BadgeStyle) -> Self {
        self.style = style;
        self
    }

    fn measure(self, ui: &Ui, scale: f32) -> Metrics {
        let density = ui.pixels_per_point();
        let colors = Colors::of(ui);
        let ink = self.style.content.unwrap_or(colors.on_error);
        let fill = self.style.container.unwrap_or(colors.error);
        let style = TextStyle::new(11. * self.style.scale.unwrap_or(scale)).line_height(16. / 11.);
        let text = self.label.map(|label| {
            let mut job = style.layout_job(ui, label, ink, f32::INFINITY);
            job.break_on_newline = false;
            ui.painter().layout_job(job)
        });
        let size = text.as_ref().map_or_else(
            || Vec2::splat(6.).round_to_pixels(density),
            |g| content_size(g.size(), density),
        );
        Metrics {
            size,
            style,
            text,
            ink,
            fill,
        }
    }

    pub(crate) fn size(self, ui: &Ui) -> Vec2 {
        self.measure(ui, 1.).size
    }
    pub(crate) fn paint(self, ui: &Ui, rect: Rect) {
        self.draw(ui, ui.painter(), rect, self.measure(ui, 1.), true);
    }

    fn draw(self, ui: &Ui, painter: &Painter, rect: Rect, metrics: Metrics, squircle: bool) {
        crate::glass::fill_capsule(
            painter,
            rect,
            metrics.fill,
            self.style.squircle.unwrap_or(squircle),
        );
        if let Some(text) = metrics.text {
            let at = rect.center() - text.rect.center().to_vec2()
                + metrics.style.galley_offset(ui, &text);
            painter.galley(at, text, metrics.ink);
        }
    }

    pub fn paint_on(self, ui: &Ui, anchor: Rect) -> Rect {
        self.overlay(ui, anchor, 1., 1., true, None)
    }

    pub(crate) fn overlay(
        self,
        ui: &Ui,
        anchor: Rect,
        scale: f32,
        opacity: f32,
        squircle: bool,
        item: Option<Rect>,
    ) -> Rect {
        let metrics = self.measure(ui, scale);
        let mut painter = item.map_or_else(|| ui.painter().clone(), |rect| ui.painter_at(rect));
        painter.multiply_opacity(opacity);
        let bounds = match (self.bounds, item) {
            (Some(a), Some(b)) => a.intersect(b),
            _ => self.bounds.or(item).unwrap_or(Rect::EVERYTHING),
        };
        let rect = position(ui, anchor, metrics.size, bounds);
        self.draw(ui, &painter, rect, metrics, squircle);
        rect
    }

    /// Center custom content of the supplied intrinsic size inside a badge.
    /// This slot replaces any text and inherits the resolved content color.
    pub fn show<R>(
        self,
        ui: &mut Ui,
        intrinsic: Vec2,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let size = if intrinsic.is_finite() {
            intrinsic.max(Vec2::ZERO)
        } else {
            Vec2::ZERO
        };
        let (rect, response) =
            ui.allocate_exact_size(content_size(size, ui.pixels_per_point()), Sense::hover());
        let mut metrics = Self {
            label: None,
            ..self
        }
        .measure(ui, 1.);
        let ink = metrics.ink;
        metrics.size = rect.size();
        self.draw(ui, ui.painter(), rect, metrics, true);
        let layout = if ui.layout().prefer_right_to_left() {
            Layout::right_to_left(Align::Center)
        } else {
            Layout::left_to_right(Align::Center)
        };
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_center_size(rect.center(), size))
                .layout(layout),
        );
        child.shrink_clip_rect(rect);
        child.visuals_mut().override_text_color = Some(ink);
        let inner = content(&mut child);
        InnerResponse { inner, response }
    }
}

fn content_size(text: Vec2, density: f32) -> Vec2 {
    let minimum = Vec2::splat(16.).round_to_pixels(density);
    let pad = 4.0_f32.round_to_pixels(density);
    minimum.max(text.round_to_pixels(density) + vec2(2. * pad, 0.))
}

fn position(ui: &Ui, anchor: Rect, size: Vec2, bounds: Rect) -> Rect {
    let density = ui.pixels_per_point();
    let delta = if size.x > 6.0_f32.round_to_pixels(density) {
        vec2(12., 14.)
    } else {
        Vec2::splat(6.)
    };
    let overlap = delta.round_to_pixels(density);
    let x = if ui.layout().prefer_right_to_left() {
        (anchor.left() + overlap.x - size.x).max(bounds.left())
    } else {
        (anchor.right() - overlap.x).min(bounds.right() - size.x)
    };
    let y = (anchor.top() + overlap.y - size.y).max(bounds.top());
    Rect::from_min_size(pos2(x, y), size)
}

impl Widget for Badge<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let metrics = self.measure(ui, 1.);
        let (rect, response) = ui.allocate_exact_size(metrics.size, Sense::hover());
        self.draw(ui, ui.painter(), rect, metrics, true);
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, RawInput};

    fn scene(density: f32, mut test: impl FnMut(&mut Ui)) {
        let ctx = Context::default();
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(density);
        let mut colors = Colors::fixed(false);
        colors.error = Color32::BLUE;
        colors.on_error = Color32::YELLOW;
        colors.apply(&ctx);
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| test(ui));
        });
    }

    #[test]
    fn rtl_and_explicit_rulers_do_not_move_when_scrolled() {
        scene(1., |ui| {
            for rtl in [false, true] {
                let layout = if rtl {
                    Layout::right_to_left(Align::Center)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                let anchor = Rect::from_min_size(pos2(100., 50.), Vec2::splat(24.));
                let mut layer = ui.new_child(UiBuilder::new().layout(layout).max_rect(anchor));
                layer.shrink_clip_rect(anchor);
                let cursor = layer.cursor();
                let badge = Badge::new("1");
                let free = badge.paint_on(&layer, anchor);
                assert_eq!(free.min, pos2(if rtl { 96. } else { 112. }, 48.));
                let bounded = badge.bounds(anchor).paint_on(&layer, anchor);
                assert_eq!(bounded.min, pos2(if rtl { 100. } else { 108. }, 50.));
                assert_eq!(cursor, layer.cursor());
            }
        });
    }

    #[test]
    fn theme_overrides_and_scaling_use_the_same_measured_galley() {
        scene(1., |ui| {
            let badge = Badge::new("88");
            let base = badge.measure(ui, 1.);
            assert_eq!((base.fill, base.ink), (Color32::BLUE, Color32::YELLOW));
            let large = badge
                .container_color(Color32::RED)
                .content_color(Color32::GREEN)
                .font_scale(2.)
                .measure(ui, 1.);
            assert_eq!((large.fill, large.ink), (Color32::RED, Color32::GREEN));
            assert!(large.size.x > base.size.x && large.size.y == 32.);
            let g = large.text.unwrap();
            assert_eq!(g.job.sections[0].format.color, Color32::GREEN);
            assert_eq!(g.rows.len(), 1);
        });
    }
    #[test]
    fn fractional_padding_dot_and_custom_slot_share_physical_pixel_rounding() {
        for density in [1., 1.25, 1.75, 2., 3.] {
            scene(density, |ui| {
                let dot = Badge::dot();
                let anchor = Rect::from_min_size(pos2(40., 50.), Vec2::splat(25.));
                let r = dot.paint_on(ui, anchor);
                assert!((r.right() - anchor.right()).abs() < 0.001);
                assert!((r.top() - anchor.top()).abs() < 0.001);
                assert!((r.width() * density - (6. * density).round()).abs() < 0.001);
                let result = dot.show(ui, vec2(31., 11.), |slot| {
                    assert_eq!(slot.visuals().override_text_color, Some(Color32::YELLOW));
                    slot.max_rect()
                });
                assert!(
                    result
                        .inner
                        .center()
                        .distance(result.response.rect.center())
                        < 0.02
                );
                let expected = (31. * density).round() + 2. * (4. * density).round();
                assert!((result.response.rect.width() * density - expected).abs() < 0.04);
            });
        }
    }
}
