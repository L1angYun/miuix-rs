// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassTransformPopup.kt and GlassMotion.kt.

use super::{GlassPopup, MenuOptions, Picture, spring};
use crate::GlassSurface;
use egui::{
    Color32, Context, InnerResponse, LayerId, Margin, Rect, Response, Ui,
    emath::{RectAlign, TSTransform},
    layers::ShapeIdx,
};
use std::ops::Range;

/// A button and the drawing commands painted by that button in the current frame.
/// Capture only the anchor, so adjacent content stays visible while it expands.
pub struct GlassPopupAnchor {
    pub response: Response,
    layer: LayerId,
    shapes: Range<usize>,
}

impl GlassPopupAnchor {
    pub fn show(ui: &mut Ui, button: impl FnOnce(&mut Ui) -> Response) -> Self {
        let layer = ui.layer_id();
        let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
        let response = button(ui);
        let end = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
        Self {
            response,
            layer,
            shapes: start..end,
        }
    }
}

/// A glass menu that expands from its trigger. Call every frame through exit.
///
/// ```
/// fn menu(ui: &mut egui::Ui) {
///     let anchor = miuix::GlassPopupAnchor::show(ui, |ui| ui.button("More"));
///     miuix::GlassTransformPopup::anchored(&anchor).show(|ui| {
///         if ui.button("Done").clicked() { ui.close(); }
///     });
/// }
/// ```
#[must_use]
pub struct GlassTransformPopup<'a> {
    menu: GlassPopup<'a>,
    options: Options<'a>,
}

pub(super) struct Options<'a> {
    anchor: Option<&'a GlassPopupAnchor>,
    radius: f32,
    floating: bool,
    alpha: f32,
    back: f32,
    secondary_back: f32,
    pub(super) stacked: bool,
    pub(super) gap: f32,
    filter: Option<GlassPopupFilter>,
}

impl<'a> GlassTransformPopup<'a> {
    /// Transform from a response without taking ownership of its drawing.
    pub fn new(anchor: &'a Response) -> Self {
        Self {
            menu: GlassPopup::new(anchor),
            options: Options {
                anchor: None,
                radius: anchor.rect.width().min(anchor.rect.height()) * 0.5,
                floating: false,
                alpha: 1.,
                back: 0.,
                secondary_back: 0.,
                stacked: false,
                gap: 0.,
                filter: None,
            },
        }
    }
    /// Transfer the anchor drawing to the transition and restore it on collapse.
    pub fn anchored(anchor: &'a GlassPopupAnchor) -> Self {
        let mut popup = Self::new(&anchor.response);
        popup.options.anchor = Some(anchor);
        popup
    }
    pub fn surface(mut self, surface: GlassSurface) -> Self {
        self.menu = self.menu.surface(surface);
        self
    }
    pub fn align(mut self, align: RectAlign) -> Self {
        self.menu = self.menu.align(align);
        self
    }
    pub fn padding(mut self, padding: Margin) -> Self {
        self.menu = self.menu.padding(padding);
        self
    }
    pub fn width(mut self, width: f32) -> Self {
        self.menu = self.menu.width(width);
        self
    }
    /// Resolve horizontal start/end against the current language direction.
    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.menu = self.menu.right_to_left(rtl);
        self
    }
    pub fn window_bounds(mut self, bounds: Rect) -> Self {
        self.menu = self.menu.window_bounds(bounds);
        self
    }
    /// Composite the icon and rows in separate layers. Radius is in physical pixels.
    pub fn foreground_filter(mut self, filter: GlassPopupFilter) -> Self {
        self.options.filter = Some(filter);
        self
    }
    pub fn gap(mut self, gap: f32) -> Self {
        if gap.is_finite() {
            self.options.gap = gap;
        }
        self
    }
    pub fn corner_radius(mut self, anchor: f32, expanded: f32) -> Self {
        self.menu = self.menu.corner_radius(expanded);
        self.options.radius = anchor.max(0.);
        self
    }
    pub fn floating(mut self, alpha: f32) -> Self {
        self.options.floating = true;
        self.options.alpha = alpha.clamp(0., 1.);
        self
    }
    pub fn stacked(mut self, stacked: bool) -> Self {
        self.options.stacked = stacked;
        self
    }
    pub fn back_progress(mut self, progress: f32) -> Self {
        if progress.is_finite() {
            self.options.back = progress.clamp(0., 1.);
        }
        self
    }
    pub fn secondary_back_progress(mut self, progress: f32) -> Self {
        if progress.is_finite() {
            self.options.secondary_back = progress.clamp(0., 1.);
        }
        self
    }
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        self.show_with(MenuOptions::default(), |_| 0., content)
    }

    pub(crate) fn show_with<R>(
        mut self,
        mut options: MenuOptions<'_>,
        measure: impl FnOnce(&Ui) -> f32,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        options.back = options.back.max(self.options.back);
        self.menu.transform = Some(self.options);
        self.menu.show_with(options, measure, content)
    }

    pub(crate) fn secondary_visuals(trigger: &Response) -> (f32, f32) {
        let id = egui::Popup::default_response_id(trigger).with("miuix.glass.reveal");
        trigger
            .ctx
            .data(|d| d.get_temp::<super::Reveal>(id))
            .and_then(|state| state.transform)
            .map_or((0., 0.), |motion| {
                (
                    motion.size.clamp(0., 1.),
                    motion.secondary.popup_fraction(motion.arrow),
                )
            })
    }
}

#[derive(Default, Clone)]
pub(super) struct TransformMotion {
    pub(super) stacked: bool,
    size: f32,
    velocity: f32,
    center: f32,
    travel: f32,
    push: f32,
    push_speed: f32,
    push_target: bool,
    arrow: f32,
    arrow_speed: f32,
    secondary: super::GlassPopupBackProgress,
    icon: f32,
    content: f32,
    start: (f32, f32),
    changed: f64,
}

impl TransformMotion {
    pub(super) fn set_stack(&mut self, options: &Options<'_>, animate: bool) {
        self.stacked = options.stacked;
        self.secondary.sync(self.stacked, true, self.stacked, false);
        if self.stacked && options.secondary_back > 0. {
            self.secondary.start(options.secondary_back);
        } else if !animate {
            self.secondary.reset();
        } else if self.stacked {
            self.secondary = self.secondary.with_reset_spring(0.95, 0.35);
            self.secondary.cancel();
        }
    }

    pub(super) fn advance(&mut self, now: f64, dt: f32, changed: bool, open: bool, animate: bool) {
        let goal = f32::from(open);
        let stack = f32::from(self.stacked);
        let stack_changed = self.push_target != self.stacked;
        self.push_target = self.stacked;
        if changed {
            self.start = (self.icon, self.content);
            self.changed = now;
        }
        if !animate {
            self.size = goal;
            self.center = goal;
            self.icon = goal;
            self.content = goal;
            self.push = stack;
            self.arrow = stack;
            self.arrow_speed = 0.;
            self.velocity = 0.;
            self.travel = 0.;
            self.push_speed = 0.;
            return;
        }
        let (size, position) = if open { (0.4, 0.25) } else { (0.28, 0.4) };
        spring(&mut self.size, &mut self.velocity, dt, goal, 0.8, size);
        spring(&mut self.center, &mut self.travel, dt, goal, 0.8, position);
        self.secondary.advance(dt);
        let stack_dt = if stack_changed { 0. } else { dt };
        spring(
            &mut self.arrow,
            &mut self.arrow_speed,
            stack_dt,
            stack,
            0.95,
            if self.stacked { 0.2 } else { 0.3 },
        );
        spring(
            &mut self.push,
            &mut self.push_speed,
            stack_dt,
            stack,
            0.95,
            if self.stacked { 0.35 } else { 0.2 },
        );
        let fade = |from: f32, delayed: bool| {
            let elapsed = (now - self.changed) as f32 - 0.05 * f32::from(delayed);
            egui::lerp(from..=goal, (elapsed / 0.08).clamp(0., 1.))
        };
        self.icon = fade(self.start.0, !open);
        self.content = fade(self.start.1, open);
    }
    pub(super) fn collapsed(&self) -> bool {
        self.size <= 0.0015 && self.center <= 0.0015
    }
    pub(super) fn settled(&self) -> bool {
        self.size == 1.
            && self.velocity == 0.
            && self.center == 1.
            && self.travel == 0.
            && self.icon == 1.
            && self.content == 1.
            && self.push == f32::from(self.stacked)
            && self.push_speed == 0.
            && self.arrow == f32::from(self.stacked)
            && self.arrow_speed == 0.
            && !self.secondary.is_recovering()
    }

    pub(super) fn frame(&self, start: Rect, end: Rect, preview: f32) -> Rect {
        let progress = 1. - preview.clamp(0., 1.);
        let push = self.secondary.popup_fraction(self.push).clamp(0., 1.);
        if self.size == 1. && self.center == 1. && progress == 1. && push == 0. {
            return end;
        }
        let rect = transform_frame(start, end, self.size * progress, self.center * progress);
        stacked_frame(rect, start, end, push)
    }
}

fn transform_frame(start: Rect, end: Rect, size: f32, position: f32) -> Rect {
    let center = start.center() + (end.center() - start.center()) * position;
    let dimensions = start.size() + (end.size() - start.size()) * size;
    Rect::from_center_size(center, dimensions.max(egui::Vec2::splat(0.01)))
}

pub(crate) fn origin(anchor: &Response) -> Rect {
    anchor
        .ctx
        .layer_transform_to_global(anchor.layer_id)
        .map_or(anchor.rect, |transform| transform * anchor.rect)
}

// The corner facing the trigger stays fixed as the primary is pushed back.
fn stacked_frame(rect: Rect, start: Rect, end: Rect, push: f32) -> Rect {
    let inset = rect.size() * (0.05 * push);
    let x = if start.center().x < end.center().x {
        0.
    } else {
        inset.x
    };
    let y = if start.center().y < end.center().y {
        0.
    } else {
        inset.y
    };
    Rect::from_min_size(rect.min + egui::vec2(x, y), rect.size() - inset)
}

pub(super) fn align_top(anchor: Rect, window: Rect, height: f32) -> bool {
    let top = (window.top() + 12.).min(anchor.top()).max(window.top());
    let below = window.bottom() - 12. - anchor.top();
    let above = anchor.bottom() - top;
    height <= below || below >= above
}

pub(super) fn place(
    anchor: Rect,
    window: Rect,
    size: egui::Vec2,
    align: egui::Align,
    rtl: bool,
) -> Rect {
    let margin = 12.;
    let x = match align {
        egui::Align::Center => anchor.center().x - size.x * 0.5,
        edge if (edge == egui::Align::Min) != rtl => anchor.left(),
        _ => anchor.right() - size.x,
    };
    let left = window.left() + margin;
    let x = x.clamp(left, (window.right() - size.x - margin).max(left));
    let top = (window.top() + margin).min(anchor.top()).max(window.top());
    let y = if align_top(anchor, window, size.y) {
        anchor.top()
    } else {
        anchor.bottom() - size.y
    };
    let y = y.clamp(top, (window.bottom() - size.y - margin).max(top));
    Rect::from_min_size(egui::pos2(x, y), size)
}

pub type GlassPopupFilter = fn(&egui::Painter, ShapeIdx, Rect, f32, f32);

impl Options<'_> {
    fn draw_layer(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        alpha: f32,
        draw: impl FnOnce(&egui::Painter),
    ) {
        if alpha <= 0. {
            return;
        }
        let radius_px = 50. * (1. - alpha);
        let mut layer = painter.clone();
        if let Some(filter) = self.filter.filter(|_| radius_px > 0.5) {
            layer.set_opacity(1.);
            let slot = layer.add(egui::Shape::Noop);
            draw(&layer);
            filter(&layer, slot, rect, alpha, radius_px);
        } else {
            layer.set_opacity(alpha);
            draw(&layer);
        }
    }

    pub(super) fn paint(
        &self,
        picture: &Picture,
        ctx: &Context,
        layer: LayerId,
        popup: &GlassPopup<'_>,
        motion: &TransformMotion,
        preview: f32,
    ) -> Rect {
        let start = origin(popup.anchor);
        let end = picture.area;
        if !start.is_positive() || !end.is_positive() {
            return end;
        }
        let progress = 1. - preview.clamp(0., 1.);
        let push = motion.secondary.popup_fraction(motion.push).clamp(0., 1.);
        let size = motion.size * progress;
        let radius = egui::lerp(self.radius..=popup.radius, size) * (1. - 0.05 * push);
        let rect = motion.frame(start, end, preview);
        let icon = motion.icon * progress;
        let panel = if self.floating {
            egui::lerp(self.alpha..=1., size.clamp(0., 1.))
        } else {
            icon
        };
        let mut painter = ctx.layer_painter(layer).with_clip_rect(popup.host());
        if panel > 0. {
            let face = popup.surface.corner_radius(radius);
            painter.set_opacity(panel);
            painter.add(face.popup_face(&painter, picture.palette, rect));
        }
        let at_center = |from: Rect| {
            let scale = rect.width() / from.width();
            TSTransform::new(
                rect.center().to_vec2() - from.center().to_vec2() * scale,
                scale,
            )
        };
        if let Some(anchor) = self.anchor {
            let commands: Vec<_> = ctx.graphics_mut(|graphics| {
                let list = graphics.entry(anchor.layer);
                let mut shapes = Vec::new();
                for i in anchor.shapes.start..anchor.shapes.end.min(list.next_idx().0) {
                    list.mutate_shape(ShapeIdx(i), |item| {
                        let shape = std::mem::replace(&mut item.shape, egui::Shape::Noop);
                        if icon < 1. && !matches!(shape, egui::Shape::Noop) {
                            shapes.push(shape);
                        }
                    });
                }
                shapes
            });
            self.draw_layer(&painter, rect, 1. - icon, |painter| {
                let transform = at_center(anchor.response.rect);
                for mut shape in commands {
                    shape.transform(transform);
                    painter.with_clip_rect(rect).add(shape);
                }
            });
        }
        self.draw_layer(
            &painter,
            rect,
            motion.content * progress * panel,
            |painter| {
                let transform = super::row_transform(end, rect);
                for row in picture.rows.iter() {
                    let clip = rect.intersect(transform.mul_rect(row.clip_rect));
                    if clip.is_positive() {
                        let mut shape = row.shape.clone();
                        shape.transform(transform);
                        painter.with_clip_rect(clip).add(shape);
                    }
                }
            },
        );
        if push > 1. / 256. {
            let mask = if picture.palette.dark {
                Color32::BLACK
            } else {
                Color32::WHITE
            };
            painter.set_opacity(push * 0.4 * panel);
            painter.rect_filled(rect, radius, mask);
        }
        rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Popup, RawInput, pos2, vec2};

    #[test]
    fn placement_shares_the_anchor_edge_and_respects_safe_bounds() {
        use egui::Align;
        let window = Rect::from_min_size(pos2(10., 20.), vec2(420., 840.));
        let size = vec2(220., 180.);
        let top = Rect::from_min_size(pos2(360., 25.), vec2(44., 44.));
        let below = place(top, window, size, Align::Max, false);
        assert_eq!(below.right_top(), top.right_top());
        assert_eq!(place(top, window, size, Align::Min, true), below);
        let bottom = Rect::from_min_size(pos2(26., 800.), vec2(44., 44.));
        assert_eq!(
            place(bottom, window, size, Align::Min, false).left_bottom(),
            bottom.left_bottom()
        );
        assert_eq!(
            place(bottom, window, size, Align::Center, false).left(),
            22.
        );
        let center = Rect::from_center_size(window.center(), vec2(44., 44.));
        assert_eq!(
            place(center, window, size, Align::Center, false).center_top(),
            center.center_top()
        );
    }

    #[test]
    fn a_settled_primary_waits_for_the_secondary_arrow_and_then_sleeps() {
        let mut motion = TransformMotion::default();
        motion.advance(0., 0., true, true, false);
        assert!(motion.settled());
        motion.stacked = true;
        motion.advance(0.1, 0., false, true, true);
        assert!(!motion.settled());
        motion.advance(1.1, 1., false, true, true);
        assert!(motion.settled());
        motion.stacked = false;
        motion.advance(1.2, 0., false, true, true);
        motion.advance(1.55, 0.35, false, true, true);
        assert_eq!(motion.push, 0.);
        assert!(motion.arrow > 0.);
        assert!(!motion.settled());
        motion.advance(2.55, 1., false, true, true);
        assert!(motion.settled());
    }

    #[test]
    fn center_travels_independently_and_overshoot_is_preserved() {
        let source = Rect::from_center_size(pos2(10., 20.), vec2(44., 44.));
        let target = Rect::from_center_size(pos2(110., 220.), vec2(244., 144.));
        assert_eq!(transform_frame(source, target, 0., 0.), source);
        assert_eq!(transform_frame(source, target, 1., 1.), target);
        let mid = transform_frame(source, target, 0.25, 0.75);
        assert_eq!(mid.center(), pos2(85., 170.));
        assert_eq!(mid.size(), vec2(94., 69.));
        assert!(transform_frame(source, target, 1.02, 1.).width() > target.width());
    }

    #[test]
    fn material_delay_reverses_without_an_opacity_jump() {
        let mut m = TransformMotion::default();
        m.advance(0., 0., true, true, true);
        m.advance(0.04, 0.04, false, true, true);
        assert!(m.center > m.size && m.size > 0.);
        assert_eq!((m.icon, m.content), (0.5, 0.));
        m.advance(0.09, 0.05, false, true, true);
        assert!((m.content - 0.5).abs() < 1e-5);
        let before = (m.icon, m.content, m.size, m.center);
        m.advance(0.09, 0., true, false, true);
        assert_eq!((m.icon, m.content, m.size, m.center), before);
        m.advance(0.13, 0.04, false, false, true);
        assert!(m.content < before.1 && m.icon == 1.);
        m.advance(0.2, 0.07, false, false, false);
        assert!(m.collapsed());
    }

    #[test]
    fn stacked_parent_keeps_its_picture_and_skips_all_live_widgets() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let frame = |activate: bool, stacked: bool, close: bool| {
            let mut calls = 0;
            let mut open = false;
            let output = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = GlassPopupAnchor::show(ui, |ui| ui.button("Menu"));
                    let id = Popup::default_response_id(&anchor.response);
                    if activate {
                        Popup::open_id(ctx, id);
                    }
                    if close {
                        Popup::close_id(ctx, id);
                    }
                    GlassTransformPopup::anchored(&anchor)
                        .stacked(stacked)
                        .show(|ui| {
                            calls += 1;
                            let rect = ui.allocate_space(vec2(120., 48.)).1;
                            ui.painter().rect_filled(rect, 0., Color32::RED);
                        });
                    open = Popup::is_id_open(ctx, id);
                });
            });
            let red = output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill==Color32::RED));
            (calls, open, red)
        };
        assert!(frame(true, false, false).0 > 0);
        assert!(frame(false, false, false).0 > 0);
        for _ in 0..3 {
            assert_eq!(frame(false, true, false), (0, true, true));
        }
        assert!(frame(false, false, false).0 > 0);
        assert_eq!(frame(false, false, true), (0, false, false));
    }
}
