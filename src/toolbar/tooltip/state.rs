// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 Tooltip.kt and ListPopupDefaults in ListPopup.kt.

use crate::easing::fast_out_slow_in;
use egui::{
    Context, Event, Id, Key, LayerId, Modifiers, Order, PointerButton, Rect, Response, Ui, Vec2,
};
use std::{hash::Hash, time::Duration};

/// A stable handle to one tooltip. Store the handle or recreate it from the
/// same unique key every frame, then bind it with `TooltipBox::state`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooltipState(Id);

#[derive(Clone, Copy)]
enum Command {
    Show(Option<Duration>),
    Dismiss,
}

impl TooltipState {
    pub fn new(key: impl Hash) -> Self {
        Self(Id::new(("miuix_tooltip", key)))
    }

    /// The default state for a tooltip attached to this anchor.
    pub fn for_anchor(anchor: &Response) -> Self {
        Self(anchor.id.with("miuix_tooltip"))
    }

    pub(super) fn key(self, ctx: &Context) -> Id {
        self.0.with(ctx.viewport_id())
    }

    fn send(self, ctx: &Context, command: Command) {
        let key = self.key(ctx).with("request");
        ctx.data_mut(|d| d.insert_temp(key, command));
        ctx.request_repaint();
    }

    /// Start or restart the default timeout. Persistent boxes stay open.
    pub fn show(self, ctx: &Context) {
        self.send(ctx, Command::Show(None));
    }

    /// Show for a specific duration, including for a persistent box.
    pub fn show_for(self, ctx: &Context, duration: Duration) {
        self.send(ctx, Command::Show(Some(duration)));
    }

    /// Request dismissal. The popup remains mounted during the exit.
    pub fn dismiss(self, ctx: &Context) {
        self.send(ctx, Command::Dismiss);
    }

    /// True while entering, open or animating out.
    pub fn is_visible(self, ctx: &Context) -> bool {
        let id = self.key(ctx);
        owner(ctx).is_some_and(|o| o.id == id)
    }

    /// The target state, excluding the exit transition.
    pub fn is_open(self, ctx: &Context) -> bool {
        let id = self.key(ctx);
        self.is_visible(ctx)
            && ctx.data(|d| d.get_temp::<Runtime>(id).is_some_and(|s| s.motion.open))
    }
}

#[derive(Clone, Copy)]
struct Owner {
    id: Id,
    input: bool,
    acquired: u64,
    frame: u64,
}

fn group(ctx: &Context) -> Id {
    Id::new(("miuix_active_tooltip", ctx.viewport_id()))
}

fn owner(ctx: &Context) -> Option<Owner> {
    let key = group(ctx);
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<Owner>(key))
        .filter(|o| frame.saturating_sub(o.frame) <= 1)
}

fn claim(ctx: &Context, id: Id, input: bool) -> bool {
    let frame = ctx.cumulative_frame_nr();
    if let Some(previous) = owner(ctx)
        && previous.id != id
    {
        // User input has priority over programmatic requests. Resolve
        // simultaneous equal requests in layout order.
        if (previous.input && !input) || (previous.acquired == frame && previous.input == input) {
            return false;
        }
        // The outgoing anchor may already have drawn in this pass.
        let layer = LayerId::new(Order::Tooltip, previous.id);
        ctx.graphics_mut(|g| *g.entry(layer) = Default::default());
        ctx.set_transform_layer(layer, egui::emath::TSTransform::IDENTITY);
        ctx.data_mut(|d| {
            let old = d.get_temp_mut_or_default::<Runtime>(previous.id);
            old.motion = Motion::default();
            old.deadline = None;
        });
    }
    let key = group(ctx);
    ctx.data_mut(|d| {
        d.insert_temp(
            key,
            Owner {
                id,
                frame,
                acquired: frame,
                input,
            },
        )
    });
    true
}

#[derive(Clone, Copy, Default)]
struct Motion {
    open: bool,
    alpha: f32,
    scale: f32,
    velocity: f32,
    from_alpha: f32,
    changed: f64,
    sample: f64,
}

impl Motion {
    fn target(&mut self, open: bool, now: f64) {
        if open != self.open {
            self.open = open;
            self.changed = now;
            self.from_alpha = self.alpha;
        }
    }

    fn advance(&mut self, now: f64, animate: bool) {
        let goal = f32::from(self.open);
        let dt = (now - self.sample).clamp(0., 1.) as f32;
        self.sample = now;
        if !animate {
            self.alpha = goal;
            self.scale = goal;
            self.velocity = 0.;
            return;
        }
        let duration = if self.open { 0.2 } else { 0.15 };
        let t = ((now - self.changed) as f32 / duration).clamp(0., 1.);
        self.alpha = egui::lerp(self.from_alpha..=goal, fast_out_slow_in(t));
        // Exact solution of the incoming (underdamped) and exiting
        // (critically damped) springs, retaining velocity on reversal.
        let x = self.scale - goal;
        let v = self.velocity;
        let (k, stiffness) = if self.open {
            (0.82 * 362.5_f32.sqrt(), 362.5)
        } else {
            (1500_f32.sqrt(), 1500.)
        };
        let (s, c) = if self.open {
            let f = (stiffness - k * k).sqrt();
            ((f * dt).sin() / f, (f * dt).cos())
        } else {
            (dt, 1.)
        };
        let envelope = (-k * dt).exp();
        self.scale = goal + envelope * (x * c + (v + k * x) * s);
        self.velocity = envelope * (v * c - (stiffness * x + k * v) * s);
        if (self.scale - goal).abs() < 0.001 && self.velocity.abs() < 0.0625 {
            self.scale = goal;
            self.velocity = 0.;
        }
    }

    fn running(self) -> bool {
        let goal = f32::from(self.open);
        self.alpha != goal || self.scale != goal || self.velocity != 0.
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Runtime {
    frame: u64,
    hover: bool,
    focus: bool,
    popup_focus: bool,
    controlled: Option<bool>,
    deadline: Option<f64>,
    motion: Motion,
    pub bounds: Option<Rect>,
    pub size: Vec2,
}

impl Runtime {
    pub fn load(ctx: &Context, id: Id) -> Self {
        let frame = ctx.cumulative_frame_nr();
        ctx.data(|d| d.get_temp::<Self>(id))
            .filter(|s| frame.saturating_sub(s.frame) <= 1)
            .unwrap_or_default()
    }

    pub fn open(&self) -> bool {
        self.motion.open
    }

    pub fn remember_focus(&mut self, ctx: &Context, layer: LayerId) {
        self.popup_focus = ctx
            .memory(|m| m.focused())
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|r| r.layer_id == layer);
    }

    pub fn restore_focus(&mut self, anchor: &Response) {
        if self.popup_focus {
            anchor.request_focus();
            self.focus = true;
            self.popup_focus = false;
        }
    }

    pub fn alpha(&self) -> f32 {
        self.motion.alpha
    }

    pub fn scale(&self) -> f32 {
        0.9 + self.motion.scale * 0.1
    }

    pub fn close(&mut self, ui: &Ui) {
        self.deadline = None;
        self.motion.target(false, ui.input(|i| i.time));
        if ui.style().animation_time <= 0. {
            self.motion = Motion::default();
        }
        ui.ctx().request_repaint();
    }

    pub fn save(self, ctx: &Context, id: Id) {
        let key = group(ctx);
        let mut active = owner(ctx).filter(|o| o.id == id);
        if self.motion.running() {
            ctx.request_repaint();
        }
        if !self.open() && !self.motion.running() {
            ctx.set_transform_layer(
                LayerId::new(Order::Tooltip, id),
                egui::emath::TSTransform::IDENTITY,
            );
            if active.take().is_some() {
                ctx.data_mut(|d| d.remove::<Owner>(key));
            }
        }
        ctx.data_mut(|d| {
            if let Some(mut o) = active {
                o.frame = self.frame;
                o.input &= self.open();
                d.insert_temp(key, o);
            }
            d.insert_temp(id, self);
        });
    }

    pub fn update<const RICH: bool>(
        &mut self,
        ui: &Ui,
        id: Id,
        anchor: &Response,
        options: &super::AnchoredTooltip<'_, RICH>,
        available: bool,
    ) -> bool {
        let ctx = ui.ctx();
        let (now, focused, touch, press) = ctx.input(|i| {
            (
                i.time,
                i.focused,
                i.any_touches() || i.events.iter().any(|e| matches!(e, Event::Touch { .. })),
                i.pointer
                    .any_pressed()
                    .then(|| i.pointer.interact_pos())
                    .flatten(),
            )
        });
        self.frame = ctx.cumulative_frame_nr();
        let enabled = options.enabled && anchor.enabled() && ui.is_enabled();
        let hover = enabled && anchor.hovered() && !touch;
        let focus = enabled && anchor.has_focus() && !touch;
        let entered = (hover && !self.hover) || (focus && !self.focus);
        let left = (self.hover && !hover) || (self.focus && !focus && !hover);
        self.hover = hover;
        self.focus = focus;
        let controlled = options.visible == Some(true) && self.controlled != Some(true);
        self.controlled = options.visible;
        let command = ctx.data_mut(|d| {
            let request = id.with("request");
            let c = d.get_temp::<Command>(request);
            d.remove::<Command>(request);
            c
        });
        if !available || !focused || !anchor.enabled() || !ui.is_enabled() {
            self.motion = Motion::default();
            self.deadline = None;
            return false;
        }

        let animate = ui.style().animation_time > 0.;
        self.motion.advance(now, animate);
        let owns = owner(ctx).is_some_and(|o| o.id == id);
        if !owns {
            self.motion = Motion::default();
            self.motion.sample = now;
            self.deadline = None;
        }
        let keyboard = enabled
            && options.visible.is_none()
            && focus
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1));
        let by_input = enabled && options.visible.is_none() && (entered || anchor.long_touched());
        let explicit = match command {
            Some(Command::Show(duration)) => Some(duration),
            _ if keyboard => Some(None),
            _ => None,
        };
        let dismiss = matches!(command, Some(Command::Dismiss)) || options.visible == Some(false);
        if !dismiss && (controlled || by_input || explicit.is_some()) && claim(ctx, id, by_input) {
            self.motion.target(true, now);
            self.deadline = explicit
                .and_then(|duration| {
                    duration
                        .or_else(|| (!options.persistent).then_some(Duration::from_millis(1500)))
                })
                .map(|duration| now + duration.as_secs_f64());
        }
        if self.open() {
            let outside = press.is_some_and(|pos| {
                !anchor.rect.contains(pos) && !self.bounds.is_some_and(|r| r.contains(pos))
            });
            let back = ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::NONE, Key::BrowserBack)
                    || i.pointer.button_pressed(PointerButton::Extra1)
            });
            if dismiss
                || outside
                || back
                || self.deadline.is_some_and(|limit| now >= limit)
                || (options.visible.is_none()
                    && !options.persistent
                    && left
                    && self.deadline.is_none())
                || (!enabled
                    && options.visible.is_none()
                    && explicit.is_none()
                    && owner(ctx).is_some_and(|o| o.input))
            {
                if back && !outside {
                    self.restore_focus(anchor);
                }
                self.close(ui);
            }
        }
        if let Some(deadline) = self.deadline
            && let Ok(remaining) = Duration::try_from_secs_f64((deadline - now).max(0.))
        {
            ctx.request_repaint_after(remaining);
        }
        self.motion.advance(now, animate);
        self.open() || self.motion.running()
    }
}
