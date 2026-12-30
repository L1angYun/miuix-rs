// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 Tooltip.kt and ListPopupDefaults in ListPopup.kt.

use crate::{
    easing::fast_out_slow_in,
    list_popup::{store_popup_state, store_popup_with_input},
};
use egui::{
    Context, Event, Id, Key, LayerId, Modifiers, Order, PointerButton, Rect, Response, TouchPhase,
    Ui, Vec2,
};
use std::{hash::Hash, time::Duration};

/// A stable handle to one tooltip. Store the handle or recreate it from the
/// same unique key every frame, then bind it with `TooltipBox::state`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooltipState(Id);

#[derive(Clone, Copy, Default)]
enum Command {
    Show(Option<Duration>),
    #[default]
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
        store_popup_state(ctx, key, command, [None; 2]);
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
    pass: u64,
}

fn group(ctx: &Context) -> Id {
    Id::new(("miuix_active_tooltip", ctx.viewport_id()))
}

fn stored_owner(ctx: &Context, key: Id) -> Option<Owner> {
    ctx.data(|d| d.get_temp::<Option<Owner>>(key).flatten())
}

fn owner(ctx: &Context) -> Option<Owner> {
    let key = group(ctx);
    let pass = ctx.cumulative_pass_nr();
    stored_owner(ctx, key).filter(|o| pass.wrapping_sub(o.pass) <= 1)
}

fn claim(ctx: &Context, id: Id, input: bool) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let key = group(ctx);
    if let Some(previous) = stored_owner(ctx, key) {
        // User input has priority over programmatic requests. Resolve
        // simultaneous equal requests in layout order.
        if pass.wrapping_sub(previous.pass) <= 1
            && ((previous.input && !input)
                || (previous.id != id && previous.acquired == pass && previous.input == input))
        {
            return false;
        }
        if previous.id != id {
            // The outgoing anchor may already have drawn in this pass.
            let layer = LayerId::new(Order::Tooltip, previous.id);
            ctx.graphics_mut(|g| *g.entry(layer) = Default::default());
            // Removing the shapes does not unregister an interactive Area.
            // Its old targets participate in the next pass's pointer hit test.
            let replaced = previous.pass == pass;
            let transform = if replaced {
                ctx.request_repaint();
                egui::emath::TSTransform::from_translation(Vec2::new(
                    ctx.screen_rect().width() * 2.,
                    0.,
                ))
            } else {
                egui::emath::TSTransform::IDENTITY
            };
            ctx.set_transform_layer(layer, transform);
            if let Some(mut old) = ctx.data(|d| d.get_temp::<Runtime>(previous.id)) {
                old.retire(ctx);
                old.release_transform = replaced;
                ctx.data_mut(|d| d.insert_temp(previous.id, old));
            }
        }
    }
    ctx.data_mut(|d| {
        d.insert_temp(
            key,
            Some(Owner {
                id,
                pass,
                acquired: pass,
                input,
            }),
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
        if !self.running() {
            return;
        }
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
    pass: u64,
    hover: bool,
    focus: bool,
    popup_focus: bool,
    release_transform: bool,
    touch_started: Option<f64>,
    controlled: Option<bool>,
    deadline: Option<f64>,
    motion: Motion,
    pub bounds: Option<Rect>,
    pub size: Vec2,
    pub scroll: Option<Id>,
}

impl Runtime {
    pub fn load(ctx: &Context, id: Id) -> Self {
        let pass = ctx.cumulative_pass_nr();
        ctx.data(|d| d.get_temp::<Self>(id))
            .filter(|s| pass.wrapping_sub(s.pass) <= 1)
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

    fn retire(&mut self, ctx: &Context) {
        self.motion = Motion::default();
        self.deadline = None;
        self.bounds = None;
        self.popup_focus = false;
        if let Some(scroll) = self.scroll.take() {
            ctx.data_mut(|d| d.remove::<egui::scroll_area::State>(scroll));
        }
    }

    pub fn save(mut self, ctx: &Context, id: Id) {
        let key = group(ctx);
        let mut active = owner(ctx).filter(|o| o.id == id);
        if self.motion.running() {
            ctx.request_repaint();
        }
        if !self.open() && !self.motion.running() {
            self.retire(ctx);
            if active.take().is_some() {
                ctx.set_transform_layer(
                    LayerId::new(Order::Tooltip, id),
                    egui::emath::TSTransform::IDENTITY,
                );
                ctx.data_mut(|d| d.remove::<Option<Owner>>(key));
            }
            if !self.hover
                && !self.focus
                && self.controlled != Some(true)
                && self.touch_started.is_none()
            {
                ctx.data_mut(|d| d.remove::<Runtime>(id));
                return;
            }
        }
        if let Some(mut o) = active {
            o.pass = self.pass;
            o.input &= self.open();
            // A recreated viewport restarts its pass counter. Retire ownership
            // with the runtime so a previous hover cannot veto a new request.
            store_popup_state(ctx, key, Some(o), [None; 2]);
        }
        // A page can unmount without ever calling the exit path.
        store_popup_with_input(
            ctx,
            id,
            Some(self),
            [self.scroll, None],
            active.map(|_| LayerId::new(Order::Tooltip, id)),
        );
    }

    // egui only delivers long_touched to a widget with click sense. A
    // TooltipBox may also wrap an image or label. Observe the touch without
    // adding a click target that would steal short taps from its parent.
    fn long_touch(&mut self, ctx: &Context, anchor: &Response, now: f64) -> bool {
        if anchor.sense.senses_click() {
            self.touch_started = None;
            return anchor.long_touched();
        }
        if self.touch_started.is_none() && !anchor.contains_pointer() {
            return false;
        }
        let timing = ctx.options(|o| o.input_options);
        let (started, cancelled) = ctx.input(|i| {
            let started = i.pointer.primary_pressed()
                && anchor.contains_pointer()
                && i.events.iter().any(|e| {
                    matches!(e, Event::Touch { phase: TouchPhase::Start, .. })
                });
            let cancelled = !i.any_touches()
                || !i.pointer.primary_down()
                || i.pointer.press_origin().is_none_or(|pos| {
                    !anchor.rect.contains(pos)
                        || i.pointer.interact_pos().is_none_or(|p| !anchor.rect.contains(p))
                        || i.events.iter().any(|e| {
                            matches!(e, Event::PointerMoved(p) if p.distance(pos) > timing.max_click_dist)
                        })
                });
            (started, cancelled)
        });
        if cancelled {
            self.touch_started = None;
        } else if started {
            self.touch_started = Some(now);
        }
        if let Some(start) = self.touch_started {
            let remaining = timing.max_click_duration - (now - start);
            if remaining <= 0. {
                self.touch_started = None;
                return true;
            }
            if let Ok(wait) = Duration::try_from_secs_f64(remaining) {
                ctx.request_repaint_after(wait);
            }
        }
        false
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
        let (now, focused, touch, pointer_present, press) = ctx.input(|i| {
            (
                i.time,
                i.focused,
                i.any_touches() || i.events.iter().any(|e| matches!(e, Event::Touch { .. })),
                i.pointer.hover_pos().is_some(),
                // A consumed Back press must not also count as an
                // outside pointer press over a persistent tooltip.
                (i.pointer.any_pressed() && !i.pointer.button_pressed(PointerButton::Extra1))
                    .then(|| i.pointer.interact_pos())
                    .flatten(),
            )
        });
        self.pass = ctx.cumulative_pass_nr();
        if std::mem::take(&mut self.release_transform) {
            ctx.set_transform_layer(
                LayerId::new(Order::Tooltip, id),
                egui::emath::TSTransform::IDENTITY,
            );
        }
        let enabled = options.enabled && anchor.enabled() && ui.is_enabled();
        // egui hit-tests against interact_pos, which survives PointerGone
        // until the next pass for releases. Hover ends in the exit pass.
        let hover = enabled && pointer_present && !touch && anchor.hovered();
        let focus = enabled && anchor.has_focus() && !touch;
        let entered = (hover && !self.hover) || (focus && !self.focus);
        let left = (self.hover && !hover) || (self.focus && !focus && !hover);
        self.hover = hover;
        self.focus = focus;
        let controlled = options.visible == Some(true) && self.controlled != Some(true);
        self.controlled = options.visible;
        let command = ctx.data_mut(|d| d.remove_temp::<Command>(id.with("request")));
        if !available || !focused || !anchor.enabled() || !ui.is_enabled() {
            self.hover = false;
            self.focus = false;
            self.controlled = None;
            self.touch_started = None;
            self.retire(ctx);
            return false;
        }

        let animate = ui.style().animation_time > 0.;
        let owns = owner(ctx).is_some_and(|o| o.id == id);
        if !owns {
            self.retire(ctx);
            self.motion.sample = now;
        } else if let Some(deadline) = self.deadline.filter(|deadline| *deadline <= now) {
            // A sleeping or suspended host can miss the scheduled wake.
            // Integrate both sides of the timeout before retargeting.
            self.motion.advance(deadline, animate);
            self.motion.target(false, deadline);
            self.deadline = None;
            if press.is_none() {
                self.restore_focus(anchor);
            }
        }
        self.motion.advance(now, animate);
        let keyboard = enabled
            && options.visible.is_none()
            && focus
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1));
        let long_touch = if touch && enabled && options.visible.is_none() {
            self.long_touch(ctx, anchor, now)
        } else {
            self.touch_started = None;
            false
        };
        let by_input = enabled && options.visible.is_none() && (entered || long_touch);
        let explicit = match command {
            Some(Command::Show(duration)) => Some(duration),
            _ if keyboard => Some(None),
            _ => None,
        };
        let dismiss = matches!(command, Some(Command::Dismiss)) || options.visible == Some(false);
        if !dismiss && (controlled || by_input || explicit.is_some()) && claim(ctx, id, by_input) {
            self.motion.target(true, now);
            self.deadline = explicit
                .filter(|_| !by_input)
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
            let back = ctx.input_mut(crate::nav::take_discrete_back);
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
                if (back || dismiss) && !outside {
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
        if !animate {
            self.motion.advance(now, false);
        }
        self.open() || self.motion.running()
    }
}
