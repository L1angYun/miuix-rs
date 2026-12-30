// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Badge.kt. The canvas clip and explicit placement rulers are independent.

use super::*;
use crate::typography::{FontWeight, TextStyles};
use egui::{Painter, Vec2, emath::GuiRounding, epaint::Galley, pos2};
use std::sync::Arc;

const DOT_SIZE: f32 = 6.;
const MAX_FONT_SCALE: f32 = 1.2;
const LINE_HEIGHT_EM: f32 = 1.3;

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

    // Cap the inherited scale only. A row's explicit font size still gets
    // proportional leading when it overrides the merged footnote2 role.
    fn label_style(self, styles: &TextStyles, scale: f32) -> TextStyle {
        let mut style = styles.footnote2;
        if style.font_weight == FontWeight::Normal {
            style.font_weight = styles.main.font_weight;
        }
        if !style.font_size.is_finite() || style.font_size <= 0. {
            style.font_size = TextStyles::default().footnote2.font_size;
        }
        style.font_size *= self.scale.unwrap_or(scale).min(MAX_FONT_SCALE);
        style.line_height(LINE_HEIGHT_EM)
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
    /// Set the font scale for the default label, capped at 1.2×.
    /// This takes precedence over the surrounding bar's font scale.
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

    // An enclosing badgeBounds modifier adds placement limits without
    // replacing an explicit ruler or changing the painter's scissor.
    pub(crate) fn within(self, bounds: Rect) -> Self {
        self.bounds(self.bounds.map_or(bounds, |own| own.intersect(bounds)))
    }

    pub(crate) fn overlap(size: Vec2, density: f32) -> Vec2 {
        let dot = DOT_SIZE.round_to_pixels(density);
        if size.x > dot || size.y > dot {
            vec2(12., 14.).round_to_pixels(density)
        } else {
            Vec2::splat(dot)
        }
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
            let (size, shift) = content_layout(ui, intrinsic);
            let offset = style.galley_offset(ui, &text) - text.rect.min.to_vec2() - intrinsic * 0.5;
            (size, offset + shift, Some(text))
        } else {
            (
                Vec2::splat(DOT_SIZE).round_to_pixels(density),
                Vec2::ZERO,
                None,
            )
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
        let bounds = item
            .map_or(self, |rect| self.within(rect))
            .bounds
            .unwrap_or(Rect::EVERYTHING);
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
    /// the surrounding footnote2 face, and a 1.3em line height. Tall rows
    /// expand the capsule horizontally until it is at least as wide as tall.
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
        let (outer, shift) = content_layout(ui, size);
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
        let layout = if crate::controls::reading_rtl(ui) {
            Layout::right_to_left(Align::Center)
        } else {
            Layout::left_to_right(Align::Center)
        };
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_center_size(rect.center() + shift, size))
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

// Return the capsule size and the content's displacement from its center.
fn content_layout(ui: &Ui, text: Vec2) -> (Vec2, Vec2) {
    let density = ui.pixels_per_point();
    let minimum = Vec2::splat((16. * density).round());
    let pad = (4. * density).round();
    let text = (text * density).round();
    let padded = minimum.max(text + vec2(2. * pad, 0.));
    let width = padded.x.max(padded.y);

    // Row centers inside its padded minimum, rounding half pixels up.
    // BadgeContentModifier then centers that entire row with integer
    // division and placeRelative. Only the outer offset mirrors in RTL.
    let inner = ((padded.x - text.x) * 0.5).round();
    let extra = width - padded.x;
    let start = (extra * 0.5).floor();
    let outer = if extra > 0. && crate::controls::reading_rtl(ui) {
        extra - start
    } else {
        start
    };
    let shift = outer + inner - (width - text.x) * 0.5;
    (vec2(width, padded.y) / density, vec2(shift / density, 0.))
}

fn position(ui: &Ui, anchor: Rect, size: Vec2, bounds: Rect) -> Rect {
    let overlap = Badge::overlap(size, ui.pixels_per_point());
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

    pub(super) fn scene(density: f32, mut test: impl FnMut(&mut Ui)) {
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
    fn font_scale_caps_single_digits_while_wide_labels_expand_horizontally() {
        for density in [1., 1.25, 1.75, 2., 3.] {
            scene(density, |ui| {
                let anchor = Rect::from_min_size(pos2(100., 80.), Vec2::splat(25.));
                let capped = Badge::new("1").font_scale(1.2).prepare(ui).size;
                for scale in [1_f32, 1.2, 1.5, 2.] {
                    let digit = Badge::new("1").measure(ui, scale, false);
                    let font = 11. * scale.min(1.2);
                    let expected = (font * 1.3 * density).round().max((16. * density).round());
                    assert!((digit.size.y * density - expected).abs() < 0.001);
                    assert!(digit.size.x >= digit.size.y && digit.size.y <= 20.);
                    if scale >= 1.2 {
                        assert_eq!(digit.size, capped);
                    }
                    let text = digit.text.unwrap();
                    assert_eq!(text.job.sections[0].format.font_id.size, font);
                    assert_eq!(text.job.sections[0].format.line_height, Some(font * 1.3));
                    let pill = Badge::new("99+").font_scale(scale).paint_on(ui, anchor);
                    assert!(pill.width() > pill.height());
                    assert!((pill.height() - digit.size.y).abs() < 0.001);
                    assert!(
                        (anchor.right() - pill.left() - 12_f32.round_to_pixels(density)).abs()
                            < 0.001
                    );
                    assert!(
                        (pill.bottom() - anchor.top() - 14_f32.round_to_pixels(density)).abs()
                            < 0.001
                    );
                }
                // A caller may choose a smaller scale than the parent bar.
                let small = Badge::new("1").font_scale(0.8).measure(ui, 2., true);
                assert_eq!(
                    small.text.unwrap().job.sections[0].format.font_id.size,
                    11. * 0.8
                );
            });
        }
    }

    #[test]
    fn tall_badges_place_the_padded_row_before_mirroring_the_outer_offset() {
        // Density, physical row dimensions and expected physical left inset.
        for (density, w, h, ltr, rtl) in [
            (1., 6., 17., 5., 6.),
            (1.75, 15., 30., 7., 8.),
            (2., 17., 34., 8., 9.),
            (1., 5., 17., 6., 7.),  // odd space inside and outside the row
            (1., 5., 16., 6., 6.),  // inner rounding alone
            (1., 15., 16., 4., 4.), // no extra space
        ] {
            scene(density, |ui| {
                let anchor = Rect::from_min_size(pos2(100., 80.), Vec2::splat(25.));
                for (reverse, expected) in [(false, ltr), (true, rtl)] {
                    let mut layer = ui.new_child(
                        UiBuilder::new().ui_stack_info(crate::menus::direction_info(reverse)),
                    );
                    let row = vec2(w, h) / density;
                    let badge =
                        Badge::dot().show_on(&mut layer, anchor, row, |slot| slot.max_rect());
                    let left = (badge.inner.left() - badge.response.rect.left()) * density;
                    assert!(
                        (left - expected).abs() < 0.05,
                        "{density} {row:?} {reverse}: {left}"
                    );
                }
            });
        }
    }

    #[test]
    fn either_dimension_beyond_the_rounded_dot_uses_content_offsets() {
        for density in [1_f32, 1.25, 1.75, 2.] {
            let dot = Vec2::splat(6.).round_to_pixels(density);
            let content = vec2(12., 14.).round_to_pixels(density);
            let pixel = 1. / density;
            assert_eq!(Badge::overlap(dot, density), dot);
            assert_eq!(Badge::overlap(dot + vec2(pixel, 0.), density), content);
            assert_eq!(Badge::overlap(dot + vec2(0., pixel), density), content);
        }
    }

    #[test]
    fn enclosing_rulers_keep_stricter_user_limits_without_cropping_the_badge() {
        scene(1., |ui| {
            let anchor = Rect::from_min_size(pos2(100., 50.), Vec2::splat(25.));
            let own = Rect::from_min_max(pos2(0., 53.), pos2(130., 90.));
            let parent = Rect::from_min_max(pos2(100., 48.), pos2(118., 59.));
            let badge = Badge::new("99+").bounds(own).within(parent);
            let rect = badge.paint_on(ui, anchor);
            assert_eq!(rect.top(), own.top());
            assert_eq!(rect.right(), parent.right());
            assert_eq!(rect.size(), badge.prepare(ui).size);
            assert!(rect.bottom() > parent.bottom());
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
            assert!(large.size.x > base.size.x);
            assert_eq!(large.size.y, 17.);
            assert_eq!(large.size, badge.font_scale(1.2).prepare(ui).size);
            let g = large.text.unwrap();
            assert_eq!(g.job.sections[0].format.color, Color32::GREEN);
            assert_eq!(g.job.sections[0].format.font_id.size, 11. * 1.2);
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
