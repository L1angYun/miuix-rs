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

#[cfg(test)]
mod priority_tests;

/// Arbitration within one tooltip group and viewport, from lowest to highest.
/// A later pass can replace an equal priority. Simultaneous ties keep the
/// first anchor in layout order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum TooltipPriority {
    /// Ordinary programmatic requests. Transient boxes time out after 1.5 s.
    #[default]
    Default,
    /// Hover and long press use this priority, without an automatic timeout.
    UserInput,
    /// Outrank hover and long press. On a transient box the default 1.5 s timeout
    /// releases this priority without dismissing the tooltip.
    PreventUserInput,
}

/// A stable handle to one tooltip. Store the handle or recreate it from the
/// same unique key every frame, then bind it with `TooltipBox::state`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooltipState {
    id: Id,
    group: Option<Id>,
}

#[derive(Clone, Copy, Default)]
enum Command {
    Show(TooltipPriority, Option<Duration>),
    #[default]
    Dismiss,
}

impl TooltipState {
    pub fn new(key: impl Hash) -> Self {
        Self {
            id: Id::new(("miuix_tooltip", key)),
            group: None,
        }
    }

    /// The default state for a tooltip attached to this anchor.
    pub fn for_anchor(anchor: &Response) -> Self {
        Self {
            id: anchor.id.with("miuix_tooltip"),
            group: None,
        }
    }

    /// Mutually exclude only tooltips using this group in this viewport.
    /// Different groups may reuse anchor keys. Bind and show the same handle.
    /// Omitting this call retains the shared default group.
    #[must_use]
    pub fn group(mut self, key: impl Hash) -> Self {
        self.group = Some(Id::new(key));
        self
    }

    pub(super) fn key(self, ctx: &Context) -> Id {
        let id = self.id.with(ctx.viewport_id());
        self.group.map_or(id, |group| id.with(group))
    }

    fn send(self, ctx: &Context, command: Command) {
        let key = self.key(ctx).with("request");
        // A lower-priority restart must not erase an unconsumed request
        // on the same anchor. Dismissal always supersedes a pending show.
        if let Command::Show(priority, _) = command
            && let Some(Command::Show(pending, _)) = ctx.data(|d| d.get_temp::<Command>(key))
            && pending > priority
        {
            return;
        }
        store_popup_state(ctx, key, command, [None; 2]);
        ctx.request_repaint();
    }

    /// Start or restart the default timeout. Persistent boxes stay open.
    pub fn show(self, ctx: &Context) {
        self.show_with_priority(ctx, TooltipPriority::Default);
    }

    /// Show at the requested priority, using its normal timeout policy.
    pub fn show_with_priority(self, ctx: &Context, priority: TooltipPriority) {
        self.send(ctx, Command::Show(priority, None));
    }

    /// Show for a specific duration, including for a persistent box.
    pub fn show_for(self, ctx: &Context, duration: Duration) {
        self.show_for_with_priority(ctx, duration, TooltipPriority::Default);
    }

    /// Explicit durations dismiss at expiry for every priority, even on
    /// persistent boxes.
    pub fn show_for_with_priority(
        self,
        ctx: &Context,
        duration: Duration,
        priority: TooltipPriority,
    ) {
        self.send(ctx, Command::Show(priority, Some(duration)));
    }

    /// Request dismissal. The popup remains mounted during the exit.
    pub fn dismiss(self, ctx: &Context) {
        self.send(ctx, Command::Dismiss);
    }

    /// True while entering, open or animating out.
    pub fn is_visible(self, ctx: &Context) -> bool {
        let id = self.key(ctx);
        owner(ctx, group_key(ctx, self.group)).is_some_and(|o| o.id == id)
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
    priority: TooltipPriority,
    until: Option<f64>,
    input: bool,
    acquired: u64,
    pass: u64,
}

fn group_key(ctx: &Context, group: Option<Id>) -> Id {
    let key = Id::new(("miuix_active_tooltip", ctx.viewport_id()));
    group.map_or(key, |group| key.with(group))
}

fn stored_owner(ctx: &Context, key: Id) -> Option<Owner> {
    ctx.data(|d| d.get_temp::<Option<Owner>>(key).flatten())
}

fn owner(ctx: &Context, key: Id) -> Option<Owner> {
    let pass = ctx.cumulative_pass_nr();
    stored_owner(ctx, key).filter(|o| pass.wrapping_sub(o.pass) <= 1)
}

fn release_layer(ctx: &Context, id: Id, drawn: bool) {
    let layer = LayerId::new(Order::Tooltip, id);
    let transform = if drawn {
        // Resetting the transform now would paint a dismissed tooltip at
        // its provisional measurement origin. Removing its paint alone
        // would leave this pass's Area targets there for the next press.
        ctx.graphics_mut(|g| *g.entry(layer) = Default::default());
        ctx.request_repaint();
        let shift = ctx.screen_rect().width() * 2. + ctx.style().interaction.interact_radius;
        egui::emath::TSTransform::from_translation(Vec2::new(shift, 0.))
    } else {
        egui::emath::TSTransform::IDENTITY
    };
    ctx.set_transform_layer(layer, transform);
}

fn claim(ctx: &Context, key: Id, next: Owner, now: f64) -> bool {
    let pass = next.pass;
    if let Some(previous) = stored_owner(ctx, key) {
        // The challenger may be laid out before an expired owner or one
        // explicitly dismissed while both anchors were between passes.
        if pass.wrapping_sub(previous.pass) <= 1
            && previous.until.is_none_or(|deadline| now < deadline)
            && (previous.priority > next.priority
                || (previous.id != next.id
                    && previous.acquired == pass
                    && previous.priority == next.priority))
            && !matches!(
                ctx.data(|d| d.get_temp::<Command>(previous.id.with("request"))),
                Some(Command::Dismiss)
            )
        {
            return false;
        }
        if previous.id != next.id {
            // The outgoing anchor may already have drawn in this pass.
            let replaced = previous.pass == pass;
            release_layer(ctx, previous.id, replaced);
            if let Some(mut old) = ctx.data(|d| d.get_temp::<Runtime>(previous.id)) {
                old.retire(ctx);
                old.release_transform = replaced;
                ctx.data_mut(|d| d.insert_temp(previous.id, old));
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(key, Some(next)));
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
    group: Option<Id>,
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

    pub fn close_after_layout(&mut self, ui: &Ui) {
        self.close(ui);
        self.release_transform = !self.motion.running();
    }

    fn close(&mut self, ui: &Ui) {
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
        let key = group_key(ctx, self.group);
        let mut active = owner(ctx, key).filter(|o| o.id == id);
        if self.motion.running() {
            ctx.request_repaint();
        }
        if !self.open() && !self.motion.running() {
            self.retire(ctx);
            if active.take().is_some() {
                release_layer(ctx, id, self.release_transform);
                ctx.data_mut(|d| d.remove::<Option<Owner>>(key));
            }
            if !self.hover
                && !self.focus
                && !self.release_transform
                && self.controlled != Some(true)
                && self.touch_started.is_none()
            {
                ctx.data_mut(|d| d.remove::<Runtime>(id));
                return;
            }
        }
        if let Some(mut o) = active {
            o.pass = self.pass;
            if !self.open() {
                o.input = false;
                o.priority = TooltipPriority::Default;
                o.until = None;
            }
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
            (active.is_some() || self.release_transform)
                .then_some(LayerId::new(Order::Tooltip, id)),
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
        self.group = options.state.and_then(|state| state.group);
        let key = group_key(ctx, self.group);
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
        let owns = owner(ctx, key).is_some_and(|o| o.id == id);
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
        let explicit = matches!(command, Some(Command::Show(..))) || keyboard;
        let dismiss = matches!(command, Some(Command::Dismiss)) || options.visible == Some(false);
        if !dismiss && (controlled || by_input || explicit) {
            let (requested, duration) = match command {
                Some(Command::Show(priority, duration)) => (priority, duration),
                _ => (TooltipPriority::Default, None),
            };
            // A simultaneous hover outranks a normal timed show. An explicit
            // higher priority remains independent of automatic input triggers.
            let input = by_input && requested == TooltipPriority::Default;
            let priority = if input {
                TooltipPriority::UserInput
            } else {
                requested
            };
            let until = if input || !explicit {
                None
            } else {
                duration
                    .or_else(|| {
                        (!options.persistent && priority != TooltipPriority::UserInput)
                            .then_some(Duration::from_millis(1500))
                    })
                    .map(|duration| now + duration.as_secs_f64())
            };
            let next = Owner {
                id,
                priority,
                until,
                input,
                pass: self.pass,
                acquired: self.pass,
            };
            if claim(ctx, key, next, now) {
                self.motion.target(true, now);
                // TooltipStateImpl releases PreventUserInput's mutex on the
                // implicit timeout, but its finally block skips dismissal.
                self.deadline = until.filter(|_| {
                    duration.is_some() || priority != TooltipPriority::PreventUserInput
                });
            }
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
                    && self.deadline.is_none()
                    && owner(ctx, key)
                        .is_some_and(|o| o.input || o.priority == TooltipPriority::Default))
                || (!enabled
                    && options.visible.is_none()
                    && !explicit
                    && owner(ctx, key).is_some_and(|o| o.input))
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
