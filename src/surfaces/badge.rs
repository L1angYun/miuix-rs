// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Badge.kt. The canvas clip and explicit placement rulers are independent.

use super::*;
use crate::typography::{FontWeight, TextStyles};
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

// Rail placement needs the measured width before the final paint location
// is known. Keep the exact galley for this pass, including its baseline.
pub(crate) struct PreparedBadge {
    pub(crate) size: Vec2,
    offset: Vec2,
    text: Option<Arc<Galley>>,
    ink: Color32,
    fill: Color32,
    squircle: bool,
}

impl PreparedBadge {
    pub(crate) fn paint(self, ui: &Ui, rect: Rect) {
        self.draw(ui.painter(), rect);
    }

    fn draw(self, painter: &Painter, rect: Rect) {
        crate::glass::fill_capsule(painter, rect, self.fill, self.squircle);
        if let Some(text) = self.text {
            crate::typography::paint_galley(painter, rect.center() + self.offset, text, self.ink);
        }
    }
}

impl BadgeStyle {
    fn colors(self, ui: &Ui) -> (Color32, Color32) {
        if let (Some(fill), Some(ink)) = (self.container, self.content) {
            return (fill, ink);
        }
        let colors = Colors::of(ui);
        (
            self.container.unwrap_or(colors.error),
            self.content.unwrap_or(colors.on_error),
        )
    }

    // Badge.kt merges footnote2 into main, replacing the line height with
    // 16sp. Only the font scale changes that line height, not the role size.
    fn label_style(self, styles: &TextStyles, scale: f32) -> TextStyle {
        let mut style = styles.footnote2;
        if style.font_weight == FontWeight::Normal {
            style.font_weight = styles.main.font_weight;
        }
        if !style.font_size.is_finite() || style.font_size <= 0. {
            style.font_size = TextStyles::default().footnote2.font_size;
        }
        let line_height = 16. / style.font_size;
        style.font_size *= self.scale.unwrap_or(scale);
        style.line_height(line_height)
    }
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

    fn measure(self, ui: &Ui, scale: f32, squircle: bool) -> PreparedBadge {
        let density = ui.pixels_per_point();
        let (fill, ink) = self.style.colors(ui);
        let (size, offset, text) = if let Some(label) = self.label {
            let style = self.style.label_style(&TextStyles::of(ui), scale);
            let mut job = style.layout_job(ui, label, ink, f32::INFINITY);
            job.break_on_newline = false;
            let text = ui.painter().layout_job(job);
            let mut intrinsic = text.size();
            if let Some(width) = style.single_line_width(ui, label) {
                intrinsic.x = width;
            }
            let offset = style.galley_offset(ui, &text) - text.rect.min.to_vec2() - intrinsic * 0.5;
            (content_size(intrinsic, density), offset, Some(text))
        } else {
            (Vec2::splat(6.).round_to_pixels(density), Vec2::ZERO, None)
        };
        PreparedBadge {
            size,
            offset,
            text,
            ink,
            fill,
            squircle: self.style.squircle.unwrap_or(squircle),
        }
    }

    pub(crate) fn prepare(self, ui: &Ui) -> PreparedBadge {
        self.measure(ui, 1., crate::Squircle::of(ui).enabled())
    }

    pub fn paint_on(self, ui: &Ui, anchor: Rect) -> Rect {
        self.overlay(ui, anchor, 1., 1., crate::Squircle::of(ui).enabled(), None)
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
        let metrics = self.measure(ui, scale, squircle);
        let bounds = match (self.bounds, item) {
            (Some(a), Some(b)) => a.intersect(b),
            _ => self.bounds.or(item).unwrap_or(Rect::EVERYTHING),
        };
        let rect = position(ui, anchor, metrics.size, bounds);
        if item.is_none() && opacity == 1. {
            metrics.paint(ui, rect);
        } else if opacity > 0. {
            let mut painter = item.map_or_else(|| ui.painter().clone(), |rect| ui.painter_at(rect));
            painter.multiply_opacity(opacity);
            metrics.draw(&painter, rect);
        }
        rect
    }

    /// Center custom content of the supplied intrinsic size inside a badge.
    /// The row replaces any text. Its default text uses the badge's ink,
    /// the surrounding footnote2 face, and a 16sp line height.
    pub fn show<R>(
        self,
        ui: &mut Ui,
        intrinsic: Vec2,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        self.custom(ui, None, intrinsic, content)
    }

    /// Overlay a custom badge on an existing anchor without advancing the
    /// parent layout. The supplied row width can exceed the anchor width.
    /// [Self::bounds] limits placement at the top and trailing edges.
    pub fn show_on<R>(
        self,
        ui: &mut Ui,
        anchor: Rect,
        intrinsic: Vec2,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        self.custom(ui, Some(anchor), intrinsic, content)
    }

    fn custom<R>(
        self,
        ui: &mut Ui,
        anchor: Option<Rect>,
        intrinsic: Vec2,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let size = if intrinsic.is_finite() {
            intrinsic.max(Vec2::ZERO)
        } else {
            Vec2::ZERO
        };
        let outer = content_size(size, ui.pixels_per_point());
        let (rect, response) = if let Some(anchor) = anchor {
            let rect = position(ui, anchor, outer, self.bounds.unwrap_or(Rect::EVERYTHING));
            let id = ui.next_auto_id().with("badge.overlay");
            (rect, ui.interact(rect, id, Sense::hover()))
        } else {
            ui.allocate_exact_size(outer, Sense::hover())
        };
        let (fill, ink) = self.style.colors(ui);
        crate::glass::fill_capsule(
            ui.painter(),
            rect,
            fill,
            self.style
                .squircle
                .unwrap_or_else(|| crate::Squircle::of(ui).enabled()),
        );
        let layout = if ui.layout().prefer_right_to_left() {
            Layout::right_to_left(Align::Center)
        } else {
            Layout::left_to_right(Align::Center)
        };
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_center_size(rect.center(), size))
                .layout(layout)
                .ui_stack_info(crate::text::content_scope()),
        );
        child.shrink_clip_rect(rect);
        child.spacing_mut().item_spacing.x = 0.;
        child.style_mut().interaction.selectable_labels = false;
        child.visuals_mut().override_text_color = Some(ink);
        let mut styles = TextStyles::of(ui);
        styles.main = self.style.label_style(&styles, 1.);
        let inner = styles.scope(&mut child, content).inner;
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
    let x = if crate::controls::reading_rtl(ui) {
        (anchor.left() + overlap.x - size.x).max(bounds.left())
    } else {
        (anchor.right() - overlap.x).min(bounds.right() - size.x)
    };
    let y = (anchor.top() + overlap.y - size.y).max(bounds.top());
    Rect::from_min_size(pos2(x, y), size)
}

impl Widget for Badge<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let metrics = self.prepare(ui);
        let sense = if self.label.is_some() && ui.memory(|memory| memory.options.screen_reader) {
            Sense::focusable_noninteractive()
        } else {
            Sense::hover()
        };
        let (rect, mut response) = ui.allocate_exact_size(metrics.size, sense);
        response.intrinsic_size = Some(metrics.size);
        if let Some(label) = self.label {
            response
                .widget_info(|| WidgetInfo::labeled(WidgetType::Label, response.enabled(), label));
        }
        metrics.paint(ui, rect);
        response
    }
}

#[cfg(test)]
mod custom_tests;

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
                // A glass bar may live in a slot packed against its reading order.
                let opposite = layer
                    .new_child(UiBuilder::new().ui_stack_info(crate::menus::direction_info(!rtl)));
                let swapped = badge.paint_on(&opposite, anchor);
                assert_eq!(swapped.min, pos2(if rtl { 112. } else { 96. }, 48.));
            }
        });
    }

    #[test]
    fn theme_overrides_and_scaling_use_the_same_measured_galley() {
        scene(1., |ui| {
            let badge = Badge::new("88");
            let base = badge.prepare(ui);
            assert_eq!((base.fill, base.ink), (Color32::BLUE, Color32::YELLOW));
            let large = badge
                .container_color(Color32::RED)
                .content_color(Color32::GREEN)
                .font_scale(2.)
                .prepare(ui);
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
