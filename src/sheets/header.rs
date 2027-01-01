// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// BottomSheetContentLayout.kt, GlassHeaderContext.kt and GlassMotion.kt (Apache-2.0).

use egui::{Color32, Rect, Shape, Stroke, TextureId, Ui, UiStackInfo};

const MATERIAL: &str = "miuix.glass.header.material";

#[derive(Clone, Copy)]
pub(crate) struct HeaderMaterial {
    pub(crate) alpha: f32,
    pub(crate) backdrop: Option<TextureId>,
}

pub(crate) fn material_info(alpha: f32, backdrop: Option<TextureId>) -> UiStackInfo {
    UiStackInfo::default().with_tag_value(MATERIAL, HeaderMaterial { alpha, backdrop })
}

pub(crate) fn header_material(ui: &Ui) -> Option<HeaderMaterial> {
    ui.stack()
        .iter()
        .find_map(|s| s.tags().get_downcast::<HeaderMaterial>(MATERIAL).copied())
}

// All three animations belong to the current sheet session. A reversed
// dismissal keeps them, a completed dismissal drops them with the sheet.
#[derive(Clone, Copy, Default)]
pub(super) struct HeaderMotion {
    press: HandlePress,
    mask: Tween,
    material: Tween,
}

impl HeaderMotion {
    pub(super) fn start_handle_drag(&mut self) {
        // DragHandleArea runs animateHandlePressDown on both onPress and
        // onDragStarted, even if the width is already at its pressed target.
        self.press.restart = true;
    }

    pub(super) fn press(&mut self, ui: &Ui, held: bool) -> f32 {
        let p = &mut self.press;
        let restart = std::mem::take(&mut p.restart) && held;
        let changed = p.held != held || restart;
        if !changed && p.last_frame.is_none() {
            return p.value;
        }
        let target = if held { 1. } else { 0. };
        if ui.style().animation_time <= 0. {
            *p = HandlePress {
                held,
                value: target,
                ..Default::default()
            };
            return target;
        }
        let now = ui.input(|i| i.time);
        if changed {
            // Animatable.animateTo inherits the last sampled frame and value
            // of an interrupted animation. An idle tween starts on this frame.
            p.start = p.last_frame.unwrap_or(now);
            p.from = p.value;
            p.held = held;
        }
        let duration = if held { 0.10 } else { 0.15 };
        let t = ((now - p.start) as f32 / duration).clamp(0., 1.);
        p.value = egui::lerp(p.from..=target, crate::easing::fast_out_slow_in(t));
        // Compose's fixed duration also applies to equal start and end values.
        p.last_frame = (t < 1.).then_some(now);
        if p.last_frame.is_some() {
            ui.ctx().request_repaint();
        }
        p.value
    }

    pub(super) fn reset_overlay(&mut self) {
        // Switching to a stacked header disposes the floating transition.
        // A handle press can continue across the switch.
        self.mask = Tween::default();
        self.material = Tween::default();
    }

    pub(super) fn overlay(&mut self, ui: &Ui, scrolled: bool) -> (f32, f32) {
        // GlassMotion.headerBandFade and topBarButtonFloat are independent
        // linear tweens. Only the button surfaces fade, never the title or ink.
        let mask = self.mask.update(ui, scrolled, 0.10, |t| t);
        let alpha = self.material.update(ui, scrolled, 0.35, |t| t);
        (mask, alpha)
    }
}

#[derive(Clone, Copy, Default)]
struct HandlePress {
    start: f64,
    last_frame: Option<f64>,
    from: f32,
    value: f32,
    held: bool,
    restart: bool,
}

pub(super) fn paint_handle(ui: &Ui, rect: Rect, press: f32, color: Color32, native: bool) {
    let painter = ui.painter();
    if press == 0. {
        crate::geometry::fill_squircle(painter, rect, 2., color);
        return;
    }
    if !painter.is_visible() || !rect.is_positive() {
        return;
    }
    // graphicsLayer scales both the painted rectangle and its squircle clip
    // about the center of the already measured and placed 4 dp handle.
    let mut path = crate::geometry::squircle_points(rect, 2.);
    if path.len() < 3 {
        return;
    }
    let center = rect.center().y;
    let growth = 0.15 * press;
    for p in &mut path {
        p.y += (p.y - center) * growth;
    }
    let density = ui.pixels_per_point();
    let extra = 0.5 * rect.height() * density * growth;
    if !native || extra.fract() == 0. {
        painter.add(Shape::convex_polygon(path, color, Stroke::NONE));
        return;
    }
    // Skia applies drawRect coverage on top of the antialiased clip. Only
    // the outermost two rows can be partially covered by the scaled rect.
    let top = rect.top() - extra.floor() / density;
    let bottom = rect.bottom() + extra.floor() / density;
    let pixel = 1. / density;
    let edge = color.gamma_multiply(extra.fract());
    for y in [top - pixel..=top, bottom..=bottom + pixel] {
        ui.painter_at(Rect::from_x_y_ranges(rect.x_range(), y))
            .add(Shape::convex_polygon(path.clone(), edge, Stroke::NONE));
    }
    ui.painter_at(Rect::from_x_y_ranges(rect.x_range(), top..=bottom))
        .add(Shape::convex_polygon(path, color, Stroke::NONE));
}

#[derive(Clone, Copy, Default)]
struct Tween {
    start: f64,
    from: f32,
    target: f32,
    duration: f32,
}

impl Tween {
    fn update(&mut self, ui: &Ui, active: bool, duration: f32, ease: fn(f32) -> f32) -> f32 {
        let goal = if active { 1. } else { 0. };
        if self.from == goal && self.target == goal {
            return goal;
        }
        if ui.style().animation_time <= 0. {
            self.from = goal;
            self.target = goal;
            return goal;
        }
        let now = ui.input(|i| i.time);
        let value = if self.from == self.target {
            self.target
        } else {
            let t = ((now - self.start) as f32 / self.duration).clamp(0., 1.);
            egui::lerp(self.from..=self.target, ease(t))
        };
        if goal != self.target {
            self.start = now;
            self.from = value;
            self.target = goal;
            self.duration = duration;
        }
        if value == self.target {
            self.from = self.target;
        } else {
            ui.ctx().request_repaint();
        }
        value
    }
}
