// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/Snackbar.kt (Apache-2.0).

use std::sync::Arc;

use super::{Snackbar, SnackbarResponse};
use crate::{
    Colors, Symbol,
    geometry::fill_squircle,
    surfaces::{focus_ring, line, paint_feedback},
    toolbar::shadow,
    typography::TextStyles,
};
use egui::{
    Align2, Context, CursorIcon, Event, FontId, Galley, PointerButton, Pos2, Rect, Sense,
    TouchPhase, Ui, Vec2, WidgetInfo, WidgetType, vec2,
};

#[derive(Default)]
pub(super) struct Swipe {
    pub(super) offset: f32,
    drag: Option<Drag>,
    motion: Option<(f64, f32, f32)>,
}

struct Drag {
    origin: Pos2,
    initial: f32,
    scroll: f32,
    horizontal: bool,
}

impl Swipe {
    pub(super) fn advance(&mut self, ctx: &Context, now: f64, animate: bool) -> bool {
        let Some((start, from, target)) = self.motion else {
            return false;
        };
        let t = if animate {
            (now - start) as f32 / 0.18
        } else {
            1.
        };
        if t >= 1. || from == target {
            self.motion = None;
            self.offset = target;
            return target != 0.;
        }
        self.offset = target + (from - target) * (1. - t).powi(3);
        ctx.request_repaint();
        false
    }
}

impl Snackbar {
    pub(super) fn interact(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        width: f32,
        scroll: &mut f32,
        max_scroll: f32,
    ) -> bool {
        let active = self.active();
        let mut sense = Sense::CLICK;
        if active && (self.can_swipe || max_scroll > 0.) {
            sense |= Sense::DRAG;
        }
        let reader = ui.memory(|m| m.options.screen_reader);
        if active && reader {
            sense |= Sense::FOCUSABLE;
        }
        let body = rect.translate(vec2(self.horizontal_offset(width), 0.));
        let mut hit = ui.interact(body, self.id.with("message"), sense);
        if active && reader && !self.announced && !ui.is_sizing_pass() {
            // Publish the untruncated text once, without stealing focus.
            hit.mark_changed();
            self.announced = true;
        }
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Label, active, &self.message));
        if !active {
            return false;
        }
        let (time, pos, velocity, cancelled) = ui.input(|input| {
            let cancelled = !input.focused
                || input.events.iter().any(|event| {
                    matches!(
                        event,
                        Event::WindowFocused(false)
                            | Event::Touch {
                                phase: TouchPhase::Cancel,
                                ..
                            }
                    )
                });
            (
                input.time,
                input.pointer.interact_pos(),
                input.pointer.velocity(),
                cancelled,
            )
        });
        let swipe = &mut self.swipe;
        if hit.drag_started_by(PointerButton::Primary)
            && !cancelled
            && let (Some(origin), Some(pos)) = (ui.input(|i| i.pointer.press_origin()), pos)
        {
            let delta = pos - origin;
            swipe.motion = None;
            swipe.drag = Some(Drag {
                origin,
                initial: swipe.offset,
                scroll: *scroll,
                horizontal: self.can_swipe && delta.x.abs() > delta.y.abs(),
            });
        }
        let Some(drag) = &swipe.drag else {
            return false;
        };
        let released = hit.drag_stopped_by(PointerButton::Primary);
        if !cancelled && let Some(pos) = pos {
            let delta = pos - drag.origin;
            if drag.horizontal {
                swipe.offset = (drag.initial + delta.x / width).clamp(-1., 1.);
            } else if max_scroll > 0. {
                *scroll = (drag.scroll + delta.y).clamp(0., max_scroll);
                ui.ctx().request_repaint();
            }
        }
        if !cancelled && !released && hit.dragged_by(PointerButton::Primary) {
            return false;
        }
        // AnchoredDraggable's positional threshold is half a width. A fast
        // release heads to the next anchor in the direction of the fling.
        let fling = velocity.x.abs() >= 125. && velocity.x.abs() > velocity.y.abs();
        let dismiss = !cancelled
            && drag.horizontal
            && released
            && if fling {
                swipe.offset * velocity.x > 0.
            } else {
                swipe.offset.abs() >= 0.5
            };
        let target = if dismiss { swipe.offset.signum() } else { 0. };
        swipe.drag = None;
        swipe.motion = Some((time, swipe.offset, target));
        swipe.advance(ui.ctx(), time, ui.style().animation_time > 0.)
    }
}

pub(super) struct Layout {
    pub(super) height: f32,
    inset: f32,
    action: f32,
    close: f32,
    message: Arc<Galley>,
}

impl Layout {
    pub(super) fn measure(ui: &Ui, bar: &Snackbar, width: f32) -> Self {
        let p = Colors::of(ui);
        let inset = 12_f32.min(width * 0.08);
        let available = width - 2. * inset;
        let close = if bar.close_button {
            20_f32.min(available * 0.25)
        } else {
            0.
        };
        let action = bar.action.as_ref().map_or(0., |label| {
            let text =
                ui.painter()
                    .layout_no_wrap(label.clone(), FontId::proportional(15.), p.on_primary);
            (text.size().x + 24.)
                .max(26.)
                .min((available - close * 1.4) * 0.6)
        });
        let gap = if action > 0. { inset } else { 0. };
        let remaining = (available - action - gap - close * 1.4).max(1.);
        let mut job = TextStyles::default().body2.layout_job(
            ui,
            &bar.message,
            p.secondary_variant,
            remaining,
        );
        job.wrap.max_rows = 2;
        job.wrap.overflow_character = Some('…');
        let message = ui.painter().layout_job(job);
        Self {
            height: 24. + message.size().y.max(if action > 0. { 26. } else { 24. }),
            inset,
            action,
            close,
            message,
        }
    }

    pub(super) fn paint(
        self,
        ui: &mut Ui,
        bar: &Snackbar,
        rect: Rect,
        opacity: f32,
    ) -> SnackbarResponse {
        let mut result = SnackbarResponse::default();
        let active = bar.active() && bar.swipe.drag.is_none() && bar.swipe.motion.is_none();
        let p = Colors::of(ui);
        let previous = ui.opacity();
        ui.multiply_opacity(opacity);
        ui.painter().add(shadow(rect, 16., 10., 26));
        fill_squircle(ui.painter(), rect, 16., p.on_secondary_variant);
        let origin = rect.left_center()
            + vec2(self.inset, -self.message.size().y * 0.5)
            + TextStyles::default().body2.galley_offset(ui, &self.message);
        ui.painter()
            .galley(origin, self.message, p.secondary_variant);
        let control = |rect, id| {
            if active {
                ui.interact(rect, id, Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
            } else {
                ui.interact(rect, id, Sense::hover())
            }
        };
        if let Some(label) = &bar.action {
            let button = Rect::from_center_size(
                rect.right_center() - vec2(self.inset + self.close * 1.4 + self.action * 0.5, 0.),
                vec2(self.action, 26.),
            );
            let response = control(button, bar.id.with("action"));
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, active, label));
            fill_squircle(ui.painter(), button, 13., p.primary);
            if active {
                paint_feedback(ui, &response, button, 13.);
                focus_ring(ui, &response, button, 13.);
            }
            line(
                ui,
                button,
                label,
                FontId::proportional(15.),
                p.on_primary,
                Align2::CENTER_CENTER,
            );
            result.action_clicked = active && response.clicked();
        }
        if bar.close_button {
            let button = Rect::from_center_size(
                rect.right_center() - vec2(self.inset + self.close * 0.5, 0.),
                Vec2::splat(self.close),
            );
            let response = control(button, bar.id.with("close"));
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, active, "Dismiss"));
            Symbol::Close1.paint(ui.painter(), button, p.on_surface_container_variant);
            if active {
                focus_ring(ui, &response, button, self.close * 0.5);
            }
            result.close_clicked = active && !result.action_clicked && response.clicked();
        }
        ui.set_opacity(previous);
        result
    }
}
