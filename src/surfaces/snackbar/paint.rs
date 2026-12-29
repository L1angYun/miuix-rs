// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/Snackbar.kt (Apache-2.0).

use std::sync::Arc;

use super::{Snackbar, SnackbarResponse};
use crate::{
    Colors, Symbol,
    geometry::fill_squircle,
    surfaces::{focus_ring, paint_feedback},
    toolbar::shadow,
    typography::{TextStyle, TextStyles},
};
use egui::{
    Context, CursorIcon, Event, Galley, PointerButton, Pos2, Rect, Sense, TouchPhase, Ui, Vec2,
    WidgetInfo, WidgetType, vec2,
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
                let next = (drag.scroll + delta.y).clamp(0., max_scroll);
                if *scroll != next {
                    *scroll = next;
                    ui.ctx().request_repaint();
                }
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
    action: Option<(Arc<Galley>, Vec2)>,
    close: f32,
    message_style: TextStyle,
    message: Arc<Galley>,
}

// Snackbar.kt explicitly overrides the TextButton style, unlike RichTooltip.
const ACTION_STYLE: TextStyle = TextStyle::new(15.);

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
        // The nullable label influences the accessibility timeout even
        // when an empty string suppresses the default action button.
        let action = bar
            .action
            .as_ref()
            .filter(|label| !label.is_empty())
            .map(|label| {
                let limit = (available - close * 1.4) * 0.6;
                let text =
                    ACTION_STYLE.layout_galley(ui, label, p.on_primary, (limit - 24.).max(1.));
                let size = vec2(
                    (text.size().x + 24.).max(26.).min(limit),
                    text.size().y.max(26.),
                );
                (text, size)
            });
        let action_size = action.as_ref().map_or(Vec2::ZERO, |(_, size)| *size);
        let gap = if action.is_some() { inset } else { 0. };
        let remaining = (available - action_size.x - gap - close * 1.4).max(1.);
        let message_style = TextStyles::of(ui).body2;
        let mut job = message_style.layout_job(ui, &bar.message, p.secondary_variant, remaining);
        job.wrap.max_rows = 2;
        job.wrap.overflow_character = Some('…');
        let message = ui.painter().layout_job(job);
        Self {
            height: 24. + message.size().y.max(action_size.y).max(24.),
            inset,
            action,
            close,
            message_style,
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
            + self.message_style.galley_offset(ui, &self.message);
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
        if let Some((label, size)) = self.action {
            let button = Rect::from_center_size(
                rect.right_center() - vec2(self.inset + self.close * 1.4 + size.x * 0.5, 0.),
                size,
            );
            let response = control(button, bar.id.with("action"));
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, active, label.text()));
            let radius = (size.y * 0.5).min(50.);
            fill_squircle(ui.painter(), button, radius, p.primary);
            if active {
                paint_feedback(ui, &response, button, radius);
                focus_ring(ui, &response, button, radius);
            }
            let pos = button.center() - label.rect.center().to_vec2()
                + ACTION_STYLE.galley_offset(ui, &label);
            ui.painter()
                .with_clip_rect(button)
                .galley(pos, label, p.on_primary);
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

#[test]
fn snackbar_theme_wraps_the_message_and_keeps_the_inline_action_at_fifteen_points() {
    let message = "First\nSecond\nThird";
    let action = "Try\nagain";
    for nested in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut host = super::SnackbarHostState::new();
        let id = host.enqueue(Snackbar::new(message).action(action));
        let styles = TextStyles {
            body2: TextStyle::new(21.).line_height(1.4),
            button: TextStyle::new(28.).bold(),
            ..TextStyles::default()
        };
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut draw = |ui: &mut Ui| {
                    let bounds = Rect::from_min_size(ui.next_widget_position(), vec2(300., 200.));
                    host.show_in_ui(ui, bounds);
                };
                if nested {
                    styles.scope(ui, draw);
                } else {
                    draw(ui);
                }
            });
        });
        let label = |text: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => Some(&t.galley),
                    _ => None,
                })
                .unwrap()
        };
        let body = label(message);
        let format = &body.job.sections[0].format;
        let style = if nested {
            styles.body2
        } else {
            TextStyle::new(14.)
        };
        assert_eq!(format.font_id.size, style.font_size);
        assert_eq!(format.line_height, Some(style.line_height_points()));
        assert!(body.elided);
        assert_eq!(body.rows.len(), 2);
        let button = label(action);
        assert_eq!(button.job.sections[0].format.font_id.size, 15.);
        assert_eq!(button.rows.len(), 2);
        assert!(!button.elided);
        let hit = ctx.read_response(id.with("action")).unwrap().rect;
        assert!(hit.height() > 26.);
        assert!(hit.height() >= button.size().y);
        let row = ctx.read_response(id.with("message")).unwrap().rect;
        assert!(row.contains_rect(hit));
    }
}
