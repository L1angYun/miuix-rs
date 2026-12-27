// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassPress.kt, GlassPressGuard.kt, GlassMotion.kt and
// GlassFloatingActionButton.kt (Apache-2.0).

//! Centered press feedback for a glass surface. The original response keeps
//! its layout and hit target throughout the animation.
//!
//! ```
//! # fn example(ui: &mut egui::Ui) {
//! let button = miuix::GlassPress::new().show(ui, |ui| ui.button("Open"));
//! if button.clicked() { /* open the item */ }
//! # }
//! ```

use crate::press_feedback::{Motion, PressInput, sink};
use egui::{Event, Id, InputState, Key, Rect, Response, Sense, TouchPhase, Ui, Vec2, vec2};

#[cfg(test)]
mod tests;

const MIN_SCALE: f32 = 0.9;

/// Subtract 10 dp across the entire shorter side, down to 90% of the original.
/// Supply physical pixels and pixels per dp, or egui points and a density of 1.
pub fn glass_press_scale(shorter_side_px: f32, density: f32) -> f32 {
    if !(shorter_side_px.is_finite() && shorter_side_px > 0. && density.is_finite() && density > 0.)
    {
        return 1.;
    }
    ((shorter_side_px - 10. * density) / shorter_side_px).max(MIN_SCALE)
}

#[derive(Clone, Copy, Default)]
struct State {
    motion: Motion,
    source: Option<Id>,
    cancelled_hold: bool,
}

/// A press effect driven by the primary pointer, Enter, Space, or an external hold.
#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct GlassPress {
    enabled: bool,
    held: bool,
    source: Option<Id>,
    floating: bool,
}

impl Default for GlassPress {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassPress {
    pub const fn new() -> Self {
        Self {
            enabled: true,
            held: false,
            source: None,
            floating: false,
        }
    }

    /// The floating action button uses a fixed scale and critical damping.
    pub(crate) const fn floating_action_button() -> Self {
        Self {
            floating: true,
            ..Self::new()
        }
    }

    /// Turn off the effect without changing the widget's enabled state.
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Keep the surface depressed while another interaction owns it.
    pub const fn held(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    /// Replacing an interaction source releases presses owned by its predecessor.
    pub const fn source(mut self, id: Id) -> Self {
        self.source = Some(id);
        self
    }

    /// Scale for custom painting around the unscaled response's center.
    pub fn scale(self, ui: &Ui, response: &Response) -> f32 {
        (1. - self.sample(ui, response).x).clamp(MIN_SCALE, 1.)
    }

    /// Normalized strength for an accompanying tint. Sampling this and [`Self::scale`]
    /// in one frame advances the spring only once.
    pub fn progress(self, ui: &Ui, response: &Response) -> f32 {
        self.sample(ui, response).y.clamp(0., 1.)
    }

    /// Scale only the shapes painted by the supplied widget on the current layer.
    pub fn show(self, ui: &mut Ui, widget: impl FnOnce(&mut Ui) -> Response) -> Response {
        let layer = ui.layer_id();
        let first = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
        let response = widget(ui);
        let scale = self.scale(ui, &response);
        if scale != 1. && response.layer_id == layer {
            sink(ui, first, response.rect.center(), scale);
        }
        response
    }

    fn sample(self, ui: &Ui, response: &Response) -> Vec2 {
        let id = response.id.with("miuix.glass.press");
        let rect = response.rect;
        if !self.enabled
            || !response.enabled()
            || !rect.is_positive()
            || !rect.is_finite()
            || !ui.is_rect_visible(rect)
        {
            ui.data_mut(|d| d.remove::<State>(id));
            return Vec2::ZERO;
        }

        let frame = ui.ctx().cumulative_frame_nr();
        let animate = ui.style().animation_time > 0.;
        let (dt, cancel) = ui.input(|i| (i.stable_dt, interrupted(i)));
        let input = PressInput::read(response);
        let (value, repaint) = ui.data_mut(|d| {
            let state = d.get_temp_mut_or_default::<State>(id);
            if state
                .motion
                .frame
                .is_some_and(|f| frame.saturating_sub(f) > 1)
            {
                // Detached widgets cannot inherit a held pointer on re-entry.
                *state = State::default();
            }
            let motion = &mut state.motion;
            if self.source != state.source {
                let old = std::mem::take(motion);
                motion.position = old.position;
                motion.velocity = old.velocity;
                motion.frame = old.frame;
                state.source = self.source;
                state.cancelled_hold = false;
            }
            state.cancelled_hold = self.held && (cancel || state.cancelled_hold);
            let pressed =
                motion.pressed(input, rect, frame) || (self.held && !state.cancelled_hold);
            // Track the scale displacement separately from tint strength so that
            // resizing a held surface retargets the spring without a scale jump.
            let target = if pressed {
                let scale = if self.floating {
                    MIN_SCALE
                } else {
                    glass_press_scale(rect.size().min_elem(), 1.)
                };
                vec2(1. - scale, 1.)
            } else {
                Vec2::ZERO
            };
            if !animate || !dt.is_finite() {
                motion.position = target;
                motion.velocity = Vec2::ZERO;
            } else if motion.frame != Some(frame) {
                self.advance(motion, target, dt);
            }
            motion.frame = Some(frame);
            let repaint = motion.position != target
                || motion.velocity != Vec2::ZERO
                || motion.tap_frame == Some(frame);
            (motion.position, repaint)
        });
        if repaint {
            ui.ctx().request_repaint();
        }
        value
    }

    fn advance(self, motion: &mut Motion, target: Vec2, dt: f32) {
        let response = if target.y > 0. { 0.15 } else { 0.3 };
        let omega = std::f32::consts::TAU / response;
        if !self.floating {
            motion.advance(target, dt, 0.99, omega * omega);
            return;
        }
        // Critical limit of the damped response, preserving velocity on reversal.
        let x = motion.position - target;
        let c = motion.velocity + omega * x;
        let decay = (-omega * dt).exp();
        motion.position = target + (x + c * dt) * decay;
        motion.velocity = (motion.velocity - c * (omega * dt)) * decay;
        if (motion.position - target).length_sq() < 1e-6 && motion.velocity.length_sq() < 1e-4 {
            motion.position = target;
            motion.velocity = Vec2::ZERO;
        }
    }
}

fn interrupted(input: &InputState) -> bool {
    !input.focused
        || input.key_pressed(Key::Escape)
        || input.events.iter().any(|event| {
            matches!(
                event,
                Event::WindowFocused(false)
                    | Event::Touch {
                        phase: TouchPhase::Cancel,
                        ..
                    }
            ) || (matches!(event, Event::PointerGone) && !input.pointer.any_released())
        })
}

#[derive(Clone, Copy, Default)]
struct Session {
    frame: Option<u64>,
    down: bool,
    allowed: bool,
}

/// A visibility change invalidates the whole pointer gesture, including its release.
#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct VisibilityPressGuard {
    id: Id,
    allowed: bool,
}

impl VisibilityPressGuard {
    /// Gate actions when the caller already owns a response.
    pub const fn allows_press(self) -> bool {
        self.allowed
    }

    /// Keep an input barrier for hidden controls while they animate out.
    /// Only a press begun in the current visibility session can activate them.
    pub fn interact(self, ui: &Ui, rect: Rect, sense: Sense) -> Option<Response> {
        if self.allowed {
            Some(ui.interact(rect, self.id, sense))
        } else {
            ui.interact(rect, self.id, Sense::CLICK | Sense::DRAG)
                .surrender_focus();
            None
        }
    }
}

/// Call every frame with a stable control ID, including hidden frames.
pub fn remember_visibility_press_guard(ui: &Ui, id: Id, visible: bool) -> VisibilityPressGuard {
    let frame = ui.ctx().cumulative_frame_nr();
    let (down, fresh, cancelled) = ui.input(|input| {
        let p = &input.pointer;
        (
            p.any_down(),
            p.any_pressed() || (!p.any_down() && !p.any_released()),
            interrupted(input),
        )
    });
    let visible = visible && ui.is_enabled() && ui.is_visible() && !cancelled;
    let allowed = ui.data_mut(|d| {
        let session = d.get_temp_mut_or_default::<Session>(id.with("glass.visibility"));
        if session.frame != Some(frame) {
            if !session.down || session.frame != frame.checked_sub(1) {
                session.allowed = fresh;
            }
            session.frame = Some(frame);
        }
        // Multiple egui passes can hide and show a control in a single frame.
        session.allowed &= visible;
        session.down = down;
        session.allowed
    });
    VisibilityPressGuard { id, allowed }
}
