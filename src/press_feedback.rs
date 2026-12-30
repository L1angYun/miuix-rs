// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 utils/PressFeedback.kt.

//! Press effects for a surface and its contents. The widget's layout and
//! hit target stay fixed while its graphics move. Focused surfaces respond to
//! Enter and Space, with a keyboard press anchored at the surface center.
//!
//! ```
//! # fn example(ui: &mut egui::Ui) {
//! use miuix::{Card, PressFeedbackType};
//! let card = Card::new().padding(16).press_feedback(PressFeedbackType::Tilt)
//!     .show(ui, |ui| ui.label("Open"));
//! if card.response.clicked() { /* open the item */ }
//! # }
//! ```

use crate::{
    SpringSpec,
    glass::{GlassEasing, GlassTween},
};
use egui::{
    Event, Key, PointerButton, Pos2, Rect, Response, Shape, Ui, Vec2, emath::TSTransform,
    epaint::Primitive, layers::ShapeIdx, pos2, vec2,
};

mod pressable;
pub use pressable::{PressInteraction, PressOrigin, Pressable};

/// Visual feedback on press. The default leaves the paint layer unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PressFeedbackType {
    #[default]
    None,
    /// Scale around the center, down to 94% on compact surfaces.
    Sink,
    /// Tilt toward the initial press with the opposite corner anchored.
    Tilt,
}

/// Timing shared by press, hold, release and cancellation. Pass a [SpringSpec]
/// or [GlassTween] directly to [PressFeedback::animation_spec], or use
/// [Self::tween] for a custom curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressAnimationSpec(Timing);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Timing {
    Spring(SpringSpec),
    Tween(GlassTween, Option<Curve>),
}

#[derive(Clone, Copy, Debug)]
struct Curve(fn(f32) -> f32);

impl PartialEq for Curve {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

impl From<SpringSpec> for PressAnimationSpec {
    fn from(spec: SpringSpec) -> Self {
        Self(Timing::Spring(spec))
    }
}

impl From<GlassTween> for PressAnimationSpec {
    fn from(spec: GlassTween) -> Self {
        Self(Timing::Tween(spec, None))
    }
}

impl PressAnimationSpec {
    /// Ease a fraction of the elapsed duration after the delay. A zero
    /// duration snaps at the end of the delay. The curve should map 0 to 0
    /// and 1 to 1. Intermediate values may overshoot. If the squared magnitude
    /// of a sample overflows or is nonfinite, progress falls back to linear.
    /// Use a function or a noncapturing closure.
    #[must_use]
    pub const fn tween(duration_ms: u32, delay_ms: u32, easing: fn(f32) -> f32) -> Self {
        let clock = GlassTween {
            duration_ms,
            delay_ms,
            easing: GlassEasing::Linear,
        };
        Self(Timing::Tween(clock, Some(Curve(easing))))
    }
}

/// A surface press effect with adjustable strength and timing.
/// The target applies to cards up to 160 points on their longest side.
/// Larger cards attenuate both effects without changing their hit bounds.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{Card, GlassCard, PressFeedback};
/// let sink = PressFeedback::sink(0.90).spring(0.85, 500.);
/// Card::new().press_feedback_with(sink).show(ui, |ui| ui.label("Open"));
/// GlassCard::new().press_feedback_with(PressFeedback::tilt(5.))
///     .show(ui, |ui| ui.label("Details"));
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressFeedback {
    pub(crate) kind: PressFeedbackType,
    amount: f32,
    spec: PressAnimationSpec,
}

impl Default for PressFeedback {
    fn default() -> Self {
        Self::new(PressFeedbackType::None)
    }
}

impl PressFeedback {
    /// Start with the same defaults as the card's preset.
    pub const fn new(kind: PressFeedbackType) -> Self {
        let (amount, damping, stiffness) = match kind {
            PressFeedbackType::None => (0., 0., 0.),
            PressFeedbackType::Sink => (0.06, 0.8, 600.),
            PressFeedbackType::Tilt => (8., 0.6, 400.),
        };
        Self {
            kind,
            amount,
            spec: PressAnimationSpec(Timing::Spring(SpringSpec {
                damping_ratio: damping,
                stiffness,
                visibility_threshold: None,
            })),
        }
    }

    /// Set the target scale between zero and one. Invalid values use 0.94.
    pub fn sink(scale: f32) -> Self {
        let mut effect = Self::new(PressFeedbackType::Sink);
        // Keep the preset's exact 0.06 displacement at the default scale.
        if (0.0..=1.).contains(&scale) && scale != 1. - effect.amount {
            effect.amount = 1. - scale;
        }
        effect
    }

    /// Set the rotation about each axis in degrees. Nonfinite values use 8.
    pub fn tilt(degrees: f32) -> Self {
        let mut effect = Self::new(PressFeedbackType::Tilt);
        if degrees.is_finite() {
            effect.amount = degrees;
        }
        effect
    }

    /// Use a unit-mass spring with a positive, finite damping ratio and stiffness.
    /// A ratio of one is critically damped. Higher values produce overdamping.
    /// Invalid pairs leave the current timing unchanged.
    #[must_use]
    pub fn spring(self, damping_ratio: f32, stiffness: f32) -> Self {
        self.animation_spec(SpringSpec {
            damping_ratio,
            stiffness,
            visibility_threshold: None,
        })
    }

    /// Use the same animation for entering and leaving a press. A new
    /// target starts from the current value. Springs also retain velocity.
    /// An explicit spring visibility threshold is in scale units for Sink
    /// or degrees for Tilt. Invalid spring parameters leave the effect unchanged.
    ///
    /// ```
    /// use miuix::{PressFeedback, fast_out_slow_in, folme_spring};
    /// use miuix::glass::GlassMotion;
    /// use miuix::press_feedback::PressAnimationSpec;
    /// let sink = PressFeedback::sink(0.92)
    ///     .animation_spec(PressAnimationSpec::tween(160, 20, fast_out_slow_in));
    /// let tilt = PressFeedback::tilt(6.).animation_spec(GlassMotion::nav_content());
    /// let spring = sink.animation_spec(folme_spring(0.8, 0.3, Some(0.001)));
    /// ```
    #[must_use]
    pub fn animation_spec(mut self, spec: impl Into<PressAnimationSpec>) -> Self {
        let spec = spec.into();
        let valid = |x: f32| x.is_finite() && x > 0.;
        if let Timing::Spring(s) = spec.0
            && !(valid(s.damping_ratio)
                && valid(s.stiffness)
                && s.visibility_threshold.is_none_or(valid))
        {
            return self;
        }
        self.spec = spec;
        self
    }
}

/// Combines independently owned holds into one widget's `hold_down` flag.
/// Keep this state alongside the widget and each guard alongside its owner.
/// Dropping the last guard releases the hold, including on an early return.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{Card, press_feedback::HoldDownState};
/// let holds = HoldDownState::default();
/// let menu = holds.hold();
/// let submenu = holds.hold();
/// drop(menu);
/// assert!(holds.is_held());
/// Card::new().clickable(true).show_indication(true)
///     .hold_down(holds.is_held()).show(ui, |ui| ui.label("Options"));
/// drop(submenu);
/// assert!(!holds.is_held());
/// # }
/// ```
#[derive(Debug, Default)]
pub struct HoldDownState(std::sync::Arc<()>);

/// One active hold. Drop this guard to end just this interaction.
#[must_use = "the interaction ends when the guard is dropped"]
#[derive(Debug)]
pub struct HoldDown {
    _owner: std::sync::Arc<()>,
}

impl HoldDownState {
    /// Start a hold without generating a click or claiming pointer input.
    pub fn hold(&self) -> HoldDown {
        HoldDown {
            _owner: self.0.clone(),
        }
    }

    /// Read this during layout. Request a repaint if changing holds outside
    /// the UI's normal input cycle.
    pub fn is_held(&self) -> bool {
        // The state owns one strong reference. Only live guards own others.
        std::sync::Arc::strong_count(&self.0) > 1
    }
}

fn size_ratio(rect: Rect) -> f32 {
    // egui positions are already in density-independent points.
    (rect.size().max_elem() / 160.).max(1.)
}

fn strength(ratio: f32) -> f32 {
    2. / (1. + ratio)
}

fn direction(rect: Rect, press: Pos2) -> Vec2 {
    vec2(
        if press.y < rect.center().y { 1. } else { -1. },
        if press.x < rect.center().x { -1. } else { 1. },
    )
}

#[derive(Default)]
pub(crate) struct PressInput {
    pointer_start: Option<Pos2>,
    pointer_down: bool,
    pointer_cancelled: bool,
    key_start: [bool; 2],
    key_down: [bool; 2],
    tap: bool,
}

impl PressInput {
    pub(crate) fn read(response: &Response) -> Self {
        let ctx = &response.ctx;
        let focused = response.has_focus();
        let captured = response.is_pointer_button_down_on();
        let clicked = response.clicked_by(PointerButton::Primary);
        let synthetic = response.clicked() && !clicked;
        let (transform, slop) = ctx.memory(|m| {
            (
                m.to_global.get(&response.layer_id).map(|t| t.inverse()),
                m.options.input_options.max_click_dist,
            )
        });
        ctx.input(|input| {
            if !input.focused
                || input.key_pressed(Key::Escape)
                || input
                    .events
                    .iter()
                    .any(|e| matches!(e, Event::WindowFocused(false)))
            {
                return Self {
                    pointer_cancelled: true,
                    ..Default::default()
                };
            }
            let keys = [Key::Enter, Key::Space];
            let key_start = keys.map(|key| {
                focused
                    && input.events.iter().any(|event| {
                        matches!(
                            event,
                            Event::Key { key: pressed, pressed: true, repeat: false, .. }
                                if *pressed == key
                        )
                    })
            });
            let key_down = keys.map(|key| focused && input.key_down(key));
            let mut press = Self {
                key_start,
                key_down,
                tap: (0..2).any(|i| key_start[i] && !key_down[i])
                    || (synthetic && !keys.iter().any(|&k| input.key_pressed(k))),
                ..Default::default()
            };
            let pointer = &input.pointer;
            press.pointer_cancelled = input.events.iter().any(|e| {
                matches!(
                    e,
                    Event::Touch {
                        phase: egui::TouchPhase::Cancel,
                        ..
                    }
                ) || (matches!(e, Event::PointerGone) && !pointer.primary_released())
            });
            if press.pointer_cancelled
                || (pointer.latest_pos().is_none() && !pointer.primary_released())
            {
                return press;
            }
            // A completed tap has already cleared press_origin(). Recover its
            // original quadrant, even if the finger crossed the center line.
            if pointer.primary_pressed() && (captured || clicked) {
                let origin = pointer.press_origin().or_else(|| {
                    input.events.iter().rev().find_map(|event| {
                        if let Event::PointerButton {
                            pos,
                            pressed: true,
                            button: PointerButton::Primary,
                            ..
                        } = event
                        {
                            Some(*pos)
                        } else {
                            None
                        }
                    })
                });
                press.pointer_start = origin.map(|p| transform.map_or(p, |t| t * p));
                press.tap |= clicked && pointer.primary_released();
            }
            // egui drops a click candidate after its long-click timeout. A
            // stationary finger should keep the surface depressed until lift.
            press.pointer_down = pointer.primary_down() && captured;
            if pointer.primary_down()
                && !captured
                && !pointer.primary_pressed()
                && response.contains_pointer()
                && let Some((start, pos)) = pointer.press_origin().zip(pointer.interact_pos())
            {
                press.pointer_down = start.distance(pos) <= slop
                    && !input
                        .events
                        .iter()
                        .any(|e| matches!(e, Event::PointerMoved(p) if start.distance(*p) > slop));
            }
            press
        })
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Motion {
    pointer: bool,
    keys: [bool; 2],
    pub(crate) tap_frame: Option<u64>,
    direction: Vec2,
    pub(crate) position: Vec2,
    pub(crate) velocity: Vec2,
    pub(crate) frame: Option<u64>,
}

impl Motion {
    // Latch ownership at the start of the press. A key held while tabbing
    // between controls or regaining focus must not depress the new target.
    pub(crate) fn pressed(&mut self, input: PressInput, rect: Rect, frame: u64) -> bool {
        // TiltFeedbackNode retains the pivot on release, but clears it on
        // pointer cancellation even if an external hold is still active.
        if self.pointer && input.pointer_cancelled {
            self.direction = Vec2::ZERO;
        }
        self.pointer = input.pointer_down && (self.pointer || input.pointer_start.is_some());
        for (index, down) in self.keys.iter_mut().enumerate() {
            *down = input.key_down[index] && (*down || input.key_start[index]);
        }
        if input.tap {
            self.tap_frame = Some(frame);
        }
        let keyboard = self.keys.contains(&true);
        if let Some(origin) = input.pointer_start {
            self.direction = direction(rect, origin);
        } else if !self.pointer && (input.tap || keyboard) {
            // A key can outlive the pointer that temporarily owned the pivot.
            self.direction = direction(rect, rect.center());
        }
        self.pointer || keyboard || self.tap_frame == Some(frame)
    }

    // Exact unit-mass spring. Retain both axis velocities when
    // releasing early or pressing again during the return stroke.
    pub(crate) fn advance(&mut self, target: Vec2, dt: f32, damping: f32, stiffness: f32) {
        self.advance_to(target, dt, damping, stiffness, 1e-6);
    }

    fn advance_to(
        &mut self,
        target: Vec2,
        dt: f32,
        damping: f32,
        stiffness: f32,
        threshold_sq: f32,
    ) {
        if dt <= 0. {
            return;
        }
        let offset = self.position - target;
        let velocity = self.velocity;
        if damping >= 1. {
            // Compute changes in f64 before converting to Vec2. Rounding the
            // position coefficient to 1 first would erase small displacements.
            let z = f64::from(damping);
            let omega = f64::from(stiffness).sqrt();
            let t = f64::from(dt);
            let (shift, travel, retain) = if damping == 1. {
                // Repeated root at -omega.
                let x = -omega * t;
                let e = x.exp();
                (x.exp_m1() - x * e, t * e, (1. + x) * e)
            } else {
                // Distinct real roots. The reciprocal avoids cancellation
                // in the slow mode, even for a very large damping ratio.
                let factor = z + (z * z - 1.).sqrt();
                let slow = -omega / factor;
                let fast = -omega * factor;
                let x = slow * t;
                let b = (fast * t).exp();
                let s = (x.exp() - b) / (slow - fast);
                (x.exp_m1() - slow * s, s, b + slow * s)
            };
            self.position += offset * shift as f32 + velocity * travel as f32;
            self.velocity =
                velocity * retain as f32 - offset * (f64::from(stiffness) * travel) as f32;
        } else {
            let decay = damping * stiffness.sqrt();
            let frequency = (stiffness - decay * decay).max(0.).sqrt();
            let (sin, cos) = (frequency * dt).sin_cos();
            let envelope = (-decay * dt).exp();
            // sin(w * dt) / w approaches dt at critical damping.
            let s = if frequency == 0. { dt } else { sin / frequency };
            self.position = target + (offset * cos + (velocity + offset * decay) * s) * envelope;
            self.velocity =
                (velocity * cos - (offset * stiffness + velocity * decay) * s) * envelope;
        }
        if !self.position.is_finite()
            || !self.velocity.is_finite()
            || ((self.position - target).length_sq() < threshold_sq
                && self.velocity.length_sq() <= threshold_sq * stiffness)
        {
            self.position = target;
            self.velocity = Vec2::ZERO;
        }
    }
}

// Each Animatable samples the same starting displacement and velocity until it
// is retargeted. Keep this clock local to cards: button tints use Motion too.
#[derive(Clone, Copy, Default)]
struct FeedbackMotion {
    effect: PressFeedback,
    motion: Motion,
    // Only the final layout pass determines the destination of the next interval.
    requested: Vec2,
    sampled_at: f64,
    clock_reset: bool,
    target: Vec2,
    started: f64,
    start_position: Vec2,
    start_velocity: Vec2,
    // An overshooting easing may pass the target before its clock ends.
    tween_pending: bool,
}

impl FeedbackMotion {
    fn is_animating(&self) -> bool {
        self.motion.position != self.requested
            || self.motion.velocity != Vec2::ZERO
            || (self.tween_pending && self.target == self.requested)
    }

    fn sample(&mut self, target: Vec2, now: f64, animate: bool, frame: u64) {
        let fresh = self.motion.frame != Some(frame);
        // A discarded egui pass can temporarily change hold_down. Commit the
        // previous frame's final request at its original timestamp, so a retry
        // cannot restart an in-flight delay, easing curve or spring.
        if fresh {
            self.clock_reset = !now.is_finite()
                || !self.sampled_at.is_finite()
                || (self.motion.frame.is_some() && now < self.sampled_at);
            if self.target != self.requested {
                self.target = self.requested;
                self.started = self.sampled_at;
                self.start_position = self.motion.position;
                self.start_velocity = self.motion.velocity;
                self.tween_pending = false;
            }
            self.sampled_at = now;
        }
        let snap = !animate
            || self.clock_reset
            || matches!(self.effect.spec.0, Timing::Tween(clock, _)
                if clock.duration_ms == 0 && clock.delay_ms == 0);
        let advance = fresh && self.is_animating();
        let m = &mut self.motion;
        if snap {
            self.target = target;
            self.tween_pending = false;
            m.position = target;
            m.velocity = Vec2::ZERO;
        } else if advance {
            let ns = ((now - self.started) * 1e9).round() as u64;
            match self.effect.spec.0 {
                Timing::Spring(s) => {
                    // FloatSpringSpec samples total play time in whole milliseconds.
                    let dt = (ns / 1_000_000) as f32 * 0.001;
                    m.position = self.start_position;
                    m.velocity = self.start_velocity;
                    if let Some(limit) = s.visibility_threshold {
                        // FeedbackMotion tracks unit displacement before size attenuation.
                        let limit = (limit / self.effect.amount.abs())
                            .powi(2)
                            .max(f32::MIN_POSITIVE);
                        m.advance_to(self.target, dt, s.damping_ratio, s.stiffness, limit);
                    } else {
                        m.advance(self.target, dt, s.damping_ratio, s.stiffness);
                    }
                }
                Timing::Tween(clock, curve) => {
                    let delay = u64::from(clock.delay_ms) * 1_000_000;
                    self.tween_pending = ns < delay + u64::from(clock.duration_ms) * 1_000_000;
                    m.position = if !self.tween_pending {
                        self.target
                    } else if ns <= delay {
                        self.start_position
                    } else {
                        let fraction = clock.progress(ns as f64 * 1e-9);
                        let progress = curve.map_or(fraction, |Curve(f)| f(fraction));
                        let delta = self.target - self.start_position;
                        let sample = self.start_position + delta * progress;
                        // A finite but extreme negative overshoot can otherwise
                        // overflow even a small card's paint transform.
                        if sample.length_sq().is_finite() {
                            sample
                        } else {
                            self.start_position + delta * fraction
                        }
                    };
                }
            }
        }
        self.requested = target;
        m.frame = Some(frame);
    }
}

impl PressFeedback {
    pub(crate) fn apply(self, ui: &Ui, response: &Response, first: ShapeIdx, held: bool) {
        if self.kind == PressFeedbackType::None || self.amount == 0. {
            return;
        }
        let rect = response.rect;
        if !rect.is_positive() || !rect.is_finite() {
            return;
        }
        let id = response.id.with("press_feedback");
        if !response.enabled() {
            ui.data_mut(|data| data.remove::<FeedbackMotion>(id));
            return;
        }
        // An untouched visible card needs no Motion entry or input scan.
        // A released tilt can still own a pivot for a later external hold.
        let previous = ui.data(|data| data.get_temp::<FeedbackMotion>(id));
        if previous.is_none()
            && !held
            && !response.is_pointer_button_down_on()
            && !response.clicked()
            && !response.has_focus()
        {
            return;
        }
        let frame = ui.ctx().cumulative_frame_nr();
        let now = ui.input(|i| i.time);
        let input = PressInput::read(response);
        let animate = ui.style().animation_time > 0.;
        // Pressable.kt replaces the indication node when its factory changes.
        // Sample user easing outside egui's context lock.
        let mut feedback = previous
            .filter(|s| {
                s.effect == self
                    && s.motion
                        .frame
                        .is_some_and(|last| frame.saturating_sub(last) <= 1)
            })
            .unwrap_or_else(|| FeedbackMotion {
                effect: self,
                ..Default::default()
            });
        let pressed = feedback.motion.pressed(input, rect, frame);
        let target = if !pressed && !held {
            Vec2::ZERO
        } else if self.kind == PressFeedbackType::Sink {
            Vec2::X
        } else {
            // A hold retains the last tilt, but cannot pick the initial pivot.
            feedback.motion.direction
        };
        feedback.sample(target, now, animate, frame);
        ui.data_mut(|data| *data.get_temp_mut_or_default::<FeedbackMotion>(id) = feedback);
        let state = feedback.motion;
        // Even with reduced motion, a one-frame tap needs a repaint to reset.
        if state.tap_frame == Some(frame) || feedback.is_animating() {
            ui.ctx().request_repaint();
        }
        if state.position == Vec2::ZERO {
            return;
        }
        match self.kind {
            PressFeedbackType::Sink => {
                // A large shrink and a lightly damped spring can overshoot zero.
                let scale = 1. - self.amount * state.position.x * strength(size_ratio(rect));
                sink(ui, first, rect.center(), scale.max(f32::EPSILON));
            }
            PressFeedbackType::Tilt => {
                Tilt::new(rect, state.direction, state.position, self.amount).paint(ui, first)
            }
            PressFeedbackType::None => {}
        }
    }
}

pub(crate) fn sink(ui: &Ui, first: ShapeIdx, center: Pos2, scale: f32) {
    let transform = TSTransform::new(center.to_vec2() * (1. - scale), scale);
    let layer = ui.layer_id();
    let clip = ui.clip_rect();
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let end = list.next_idx();
        list.transform_range(first, end, transform);
        // Keep the parent viewport stationary even when the spring overshoots.
        let transformed = transform.mul_rect(clip);
        for i in first.0..end.0 {
            list.mutate_shape(ShapeIdx(i), |entry| {
                entry.clip_rect = if entry.clip_rect == transformed {
                    clip
                } else {
                    entry.clip_rect.intersect(clip)
                };
            });
        }
    });
}

struct Tilt {
    pivot: Pos2,
    x: (f32, f32),
    y: (f32, f32),
    distance: f32,
}

impl Tilt {
    fn new(rect: Rect, direction: Vec2, angles: Vec2, degrees: f32) -> Self {
        let ratio = size_ratio(rect);
        let radians = degrees.to_radians() * strength(ratio);
        let rotation = |angle: f32| {
            let value = angle * radians;
            if value.is_finite() {
                value.sin_cos()
            } else {
                // A finite but very large angle can overflow on overshoot.
                let (s, c) = (f64::from(angle) * f64::from(radians)).sin_cos();
                (s as f32, c as f32)
            }
        };
        Self {
            pivot: if direction == Vec2::ZERO {
                rect.center()
            } else {
                pos2(
                    if direction.y < 0. {
                        rect.right()
                    } else {
                        rect.left()
                    },
                    if direction.x > 0. {
                        rect.bottom()
                    } else {
                        rect.top()
                    },
                )
            },
            x: rotation(angles.x),
            y: rotation(angles.y),
            // Convert the graphics layer's 12 camera units to logical points
            // using the Skia camera's 72 points per unit.
            distance: 12. * 72. * ratio,
        }
    }

    fn project(&self, point: Pos2) -> Pos2 {
        let p = point - self.pivot;
        let (sx, cx) = self.x;
        let (sy, cy) = self.y;
        let z = p.y * sx * cy - p.x * sy;
        let perspective = self.distance / (self.distance - z).max(1.);
        self.pivot + vec2(p.x * cy + p.y * sx * sy, p.y * cx) * perspective
    }

    fn paint(&self, ui: &Ui, first: ShapeIdx) {
        let layer = ui.layer_id();
        let shapes = ui.ctx().graphics(|g| {
            g.get(layer)
                .map(|list| list.all_entries().skip(first.0).cloned().collect())
                .unwrap_or_default()
        });
        // Tessellation uses the context's font atlas. It must run outside either
        // graphics lock, and it converts text as well as paths into triangles.
        let mut primitives = ui.ctx().tessellate(shapes, ui.pixels_per_point());
        for item in &mut primitives {
            if let Primitive::Mesh(mesh) = &mut item.primitive {
                for vertex in &mut mesh.vertices {
                    vertex.pos = self.project(vertex.pos);
                }
            }
        }
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(layer);
            let end = list.next_idx().0;
            // Texture changes or a nested Shape::Vec can split one source
            // shape into several draws. Preserve the original order and clips.
            let mut index = first.0;
            for item in primitives {
                let shape = match item.primitive {
                    Primitive::Mesh(mesh) => Shape::mesh(mesh),
                    // Renderer-specific callbacks have no accessible vertices.
                    Primitive::Callback(callback) => Shape::Callback(callback),
                };
                if index < end {
                    list.set(ShapeIdx(index), item.clip_rect, shape);
                } else {
                    list.add(item.clip_rect, shape);
                }
                index += 1;
            }
            for i in index..end {
                list.reset_shape(ShapeIdx(i));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Card, Surface};
    use egui::{CentralPanel, Color32, Context, Modifiers, PaintCallback, RawInput, TextureId};
    use std::sync::Arc;

    fn sample(
        ctx: &Context,
        feedback: PressFeedbackType,
        events: Vec<Event>,
    ) -> (Response, Motion) {
        let mut rendered = None;
        let idle = events.is_empty();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(240., 160.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let response = Card::new()
                    .press_feedback(feedback)
                    .show(ui, |ui| {
                        ui.allocate_space(vec2(120., 80.));
                    })
                    .response;
                let id = response.id.with("press_feedback");
                let state = ui
                    .data(|data| data.get_temp::<FeedbackMotion>(id))
                    .map(|s| s.motion)
                    .unwrap_or_else(|| {
                        assert!(idle);
                        Motion::default()
                    });
                rendered = Some((response, state));
            });
        });
        rendered.unwrap()
    }

    fn key(key: Key, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn pointer(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn external_hold_retains_only_a_live_tilt_direction() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw_with = |events, effect| {
            let mut result = None;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let hit = Card::new()
                            .press_feedback_with(effect)
                            .hold_down(true)
                            .show(ui, |ui| {
                                ui.allocate_space(vec2(120., 80.));
                            })
                            .response;
                        let id = hit.id.with("press_feedback");
                        let state = ui.data(|d| d.get_temp::<FeedbackMotion>(id)).unwrap();
                        result = Some((hit.rect, state.motion.position));
                    });
                },
            );
            result.unwrap()
        };
        let draw = |events| draw_with(events, PressFeedback::tilt(8.));
        let (rect, initial) = draw(vec![]);
        assert_eq!(initial, Vec2::ZERO);
        let pos = rect.left_top() + vec2(20., 20.);
        let tilt = vec2(1., -1.);
        assert_eq!(
            draw(vec![Event::PointerMoved(pos), pointer(pos, true)]).1,
            tilt
        );
        assert_eq!(draw(vec![pointer(pos, false)]).1, tilt);
        assert_eq!(draw(vec![]).1, tilt);
        let _ = ctx.run(Default::default(), |_| {});
        assert_eq!(draw(vec![]).1, Vec2::ZERO);
        assert_eq!(
            draw(vec![Event::PointerMoved(pos), pointer(pos, true)]).1,
            tilt
        );
        let cancel = Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase: egui::TouchPhase::Cancel,
            pos,
            force: None,
        };
        assert_eq!(draw(vec![cancel]).1, Vec2::ZERO);
        assert_eq!(draw(vec![pointer(pos, false)]).1, Vec2::ZERO);
        for replacement in [
            PressFeedback::tilt(12.),
            PressFeedback::tilt(8.).spring(1., 400.),
        ] {
            assert_eq!(
                draw(vec![Event::PointerMoved(pos), pointer(pos, true)]).1,
                tilt
            );
            assert_eq!(draw(vec![pointer(pos, false)]).1, tilt);
            assert_eq!(draw_with(vec![], replacement).1, Vec2::ZERO);
            assert_eq!(draw(vec![]).1, Vec2::ZERO);
        }
    }

    #[test]
    fn a_synthetic_click_stays_with_the_control_and_only_pulses_the_effect() {
        let mut observer = Pressable::new();
        let _ = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let mut hit = ui.allocate_response(vec2(80., 32.), egui::Sense::click());
                // egui sets this flag for an accessibility Click action.
                hit.flags
                    .insert(egui::response::Flags::FAKE_PRIMARY_CLICKED);
                observer.observe(Some(&hit), |_| panic!("unexpected pointer interaction"));
                let mut m = Motion::default();
                assert!(m.pressed(PressInput::read(&hit), hit.rect, 1));
                assert!(hit.clicked() && !observer.is_pressed());
                assert!(!m.pressed(PressInput::default(), hit.rect, 2));
            });
        });
    }

    #[test]
    fn focused_enter_and_space_hold_then_release_without_moving_hit_bounds() {
        for (kind, target) in [
            (PressFeedbackType::Sink, Vec2::X),
            (PressFeedbackType::Tilt, vec2(-1., 1.)),
        ] {
            for button in [Key::Enter, Key::Space] {
                let ctx = Context::default();
                ctx.style_mut(|style| style.animation_time = 0.);
                let (initial, _) = sample(&ctx, kind, vec![]);
                initial.request_focus();
                let (response, down) = sample(&ctx, kind, vec![key(button, true)]);
                assert_eq!(response.rect, initial.rect);
                assert!(response.clicked());
                assert_eq!(down.position, target);
                assert_eq!(sample(&ctx, kind, vec![]).1.position, target);
                let (response, up) = sample(&ctx, kind, vec![key(button, false)]);
                assert!(!response.clicked());
                assert_eq!(up.position, Vec2::ZERO);
            }
        }
    }

    #[test]
    fn a_tap_with_both_events_in_one_frame_still_has_a_release_frame() {
        for kind in [PressFeedbackType::Sink, PressFeedbackType::Tilt] {
            let ctx = Context::default();
            ctx.style_mut(|style| style.animation_time = 0.);
            let (initial, _) = sample(&ctx, kind, vec![]);
            let start = initial.rect.center() - Vec2::splat(1.);
            let end = initial.rect.center() + Vec2::splat(1.);
            let (response, tap) = sample(
                &ctx,
                kind,
                vec![
                    Event::PointerMoved(start),
                    pointer(start, true),
                    pointer(end, false),
                    Event::PointerGone,
                ],
            );
            assert!(response.clicked());
            assert_eq!(tap.direction, vec2(1., -1.));
            assert_ne!(tap.position, Vec2::ZERO);
            assert_eq!(sample(&ctx, kind, vec![]).1.position, Vec2::ZERO);
            response.request_focus();
            let (_, tap) = sample(
                &ctx,
                kind,
                vec![key(Key::Space, true), key(Key::Space, false)],
            );
            assert_eq!(tap.direction, vec2(-1., 1.));
            assert_ne!(tap.position, Vec2::ZERO);
            assert_eq!(sample(&ctx, kind, vec![]).1.position, Vec2::ZERO);
        }
    }

    #[test]
    fn losing_focus_cancels_keyboard_ownership_until_a_new_press() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let run = |events| sample(&ctx, PressFeedbackType::Sink, events);
        let (response, _) = run(vec![]);
        response.request_focus();
        assert_eq!(run(vec![key(Key::Space, true)]).1.position, Vec2::X);
        response.surrender_focus();
        assert_eq!(run(vec![]).1.position, Vec2::ZERO);
        response.request_focus();
        assert_eq!(run(vec![key(Key::Space, true)]).1.position, Vec2::ZERO);
        run(vec![key(Key::Space, false)]);
        assert_eq!(run(vec![key(Key::Space, true)]).1.position, Vec2::X);
        assert_eq!(
            run(vec![Event::WindowFocused(false)]).1.position,
            Vec2::ZERO
        );
    }

    #[test]
    fn pointer_cancel_cannot_restart_while_the_button_stays_down() {
        for kind in [PressFeedbackType::Sink, PressFeedbackType::Tilt] {
            let ctx = Context::default();
            ctx.style_mut(|style| style.animation_time = 0.);
            let run = |events| sample(&ctx, kind, events);
            let pos = run(vec![]).0.rect.center();
            let (_, down) = run(vec![Event::PointerMoved(pos), pointer(pos, true)]);
            assert_ne!(down.position, Vec2::ZERO);
            let cancel = Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase: egui::TouchPhase::Cancel,
                pos,
                force: None,
            };
            assert_eq!(run(vec![cancel]).1.position, Vec2::ZERO);
            assert_eq!(run(vec![]).1.position, Vec2::ZERO);
            assert_eq!(run(vec![pointer(pos, false)]).1.position, Vec2::ZERO);
        }
    }

    #[test]
    fn independent_holds_release_on_drop_in_any_order() {
        let row = HoldDownState::default();
        let other = HoldDownState::default();
        assert!(!row.is_held());
        let first = row.hold();
        {
            let _second = row.hold();
            drop(first);
            assert!(row.is_held());
            assert!(!other.is_held());
        }
        assert!(!row.is_held());
        let replacement = row.hold();
        drop(row.hold());
        assert!(row.is_held());
        drop(replacement);
        assert!(!row.is_held());
    }

    #[test]
    fn card_presets_preserve_their_defaults_and_the_critical_spring_limit() {
        let sink = PressFeedback::new(PressFeedbackType::Sink);
        let tilt = PressFeedback::new(PressFeedbackType::Tilt);
        assert_eq!(PressFeedback::sink(0.94), sink);
        assert_eq!(PressFeedback::tilt(8.), tilt);
        assert_eq!(PressFeedback::sink(f32::NAN).spring(0., 10.), sink);
        assert_eq!(
            PressFeedback::tilt(f32::INFINITY).spring(0.7, f32::NAN),
            tilt
        );
        assert_eq!(tilt.spring(f32::INFINITY, 400.), tilt);
        let effect = sink.spring(1., 400.);
        let mut m = Motion::default();
        let Timing::Spring(s) = effect.spec.0 else {
            unreachable!()
        };
        m.advance(Vec2::X, 0.05, s.damping_ratio, s.stiffness);
        let e = std::f32::consts::E;
        assert!((m.position.x - (1. - 2. / e)).abs() < 1e-6);
        assert!((m.velocity.x - 20. / e).abs() < 1e-5);
        let effect = tilt.spring(1.25, 400.);
        let mut m = Motion::default();
        let Timing::Spring(s) = effect.spec.0 else {
            unreachable!()
        };
        m.advance(Vec2::X, 0.1, s.damping_ratio, s.stiffness);
        // Roots -10 and -40 for a step from rest.
        assert!((m.position.x - (1. - (4. / e - e.powi(-4)) / 3.)).abs() < 1e-6);
        assert!((m.velocity.x - 40. * (1. / e - e.powi(-4)) / 3.).abs() < 1e-5);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(320., 60.));
        let custom = PressFeedback::tilt(15.);
        let projection = Tilt::new(rect, Vec2::X, Vec2::X, custom.amount);
        assert!((projection.x.0 - 10_f32.to_radians().sin()).abs() < 1e-6);
    }

    #[test]
    fn critical_and_overdamped_springs_keep_small_steps_and_match_at_the_limit() {
        for (z, k, dt, expected) in [(1., 0.0001, 0.001, 5e-11), (1e8, 400., 0.1, 1e-8)] {
            let mut m = Motion::default();
            m.advance(Vec2::X, dt, z, k);
            assert!((m.position.x / expected - 1.).abs() < 1e-4);
        }
        let sample = |z| {
            let mut m = Motion {
                position: vec2(-0.25, 0.125),
                velocity: vec2(3., -7.),
                ..Default::default()
            };
            m.advance(Vec2::X, 0.05, z, 400.);
            m
        };
        let critical = sample(1.);
        for z in [1. - f32::EPSILON, 1. + f32::EPSILON] {
            let m = sample(z);
            assert!((m.position - critical.position).length() < 1e-6);
            assert!((m.velocity - critical.velocity).length() < 1e-5);
        }
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(120., 60.));
        let tilt = Tilt::new(rect, Vec2::X, Vec2::splat(64.), f32::MAX);
        assert!(tilt.project(rect.center()).is_finite());
    }

    #[test]
    fn feedback_samples_play_time_once_and_does_not_backdate_a_repress() {
        let mut state = FeedbackMotion {
            effect: PressFeedback::sink(0.90).spring(1., 400.),
            ..Default::default()
        };
        state.sample(Vec2::X, 12., true, 0);
        assert_eq!(state.motion.position, Vec2::ZERO);
        for i in 1..=6 {
            state.sample(Vec2::X, 12. + i as f64 / 60., true, i);
        }
        let e = (-2_f32).exp();
        assert!((state.motion.position.x - (1. - 3. * e)).abs() < 1e-6);
        assert!((state.motion.velocity.x - 40. * e).abs() < 1e-5);
        let peak = state.motion.position;
        state.sample(Vec2::ZERO, 12.1, true, 6);
        assert_eq!(state.motion.position, peak);
        state.sample(Vec2::X, 12.101, true, 7);
        assert!(state.motion.position.x > peak.x);
        let repeated = state.motion.position;
        state.sample(Vec2::X, 12.101, true, 7);
        assert_eq!(state.motion.position, repeated);
        state.sample(Vec2::X, 12.102, false, 8);
        assert_eq!(state.motion.position, Vec2::X);
        assert_eq!(state.motion.velocity, Vec2::ZERO);
        state.sample(Vec2::ZERO, 13., true, 9);
        assert_eq!(state.motion.position, Vec2::X);
        state.sample(Vec2::ZERO, 13.05, true, 10);
        assert!((state.motion.position.x - 2. / std::f32::consts::E).abs() < 1e-6);
    }

    #[test]
    fn custom_tween_scales_both_cards_on_hold_release_and_repress() {
        for glass in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.2);
            let effect =
                PressFeedback::sink(0.85).animation_spec(PressAnimationSpec::tween(100, 20, |x| {
                    crate::AccelerateEasing::default().transform(x)
                }));
            for (time, held, progress) in [
                (0_f64, true, 0_f32),
                (0.02, true, 0.),
                (0.07, true, 0.25),
                (0.12, true, 1.),
                (0.20, false, 1.),
                (0.22, false, 1.),
                (0.27, true, 0.75),
                (0.34, true, 0.8125),
                (0.39, true, 1.),
                (0.40, false, 1.),
                (0.52, false, 0.),
            ] {
                // At 320 points the 15% sink attenuates to 10%.
                let _ =
                    check_card_frame(&ctx, glass, effect, held, Some(time), 1. - progress * 0.1);
            }
        }
    }

    #[test]
    fn delayed_keyboard_tween_survives_a_discarded_release_and_repress() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static SAMPLES: AtomicUsize = AtomicUsize::new(0);
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.2);
        let effect =
            PressFeedback::sink(0.9).animation_spec(PressAnimationSpec::tween(100, 20, |t| {
                SAMPLES.fetch_add(1, Ordering::Relaxed);
                t * t
            }));
        let draw = |time, events, held: bool, reflow: bool| {
            let input = RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(240., 160.))),
                events,
                ..Default::default()
            };
            let mut result = None;
            let output = ctx.run(input, |ctx| {
                let discard = reflow && ctx.current_pass_index() == 0;
                CentralPanel::default().show(ctx, |ui| {
                    let hit = Card::new()
                        .press_feedback_with(effect)
                        .hold_down(if discard { !held } else { held })
                        .show(ui, |ui| ui.allocate_space(vec2(120., 80.)))
                        .response;
                    let id = hit.id.with("press_feedback");
                    let state = ui
                        .data(|d| d.get_temp::<FeedbackMotion>(id))
                        .unwrap_or_default();
                    result = Some((hit, state.motion.position.x));
                });
                if discard {
                    ctx.request_discard("Remeasure external hold");
                }
            });
            assert_eq!(
                output.platform_output.num_completed_passes,
                if reflow { 2 } else { 1 }
            );
            result.unwrap()
        };
        draw(0., vec![], false, false).0.request_focus();
        assert_eq!(draw(1., vec![key(Key::Space, true)], false, true).1, 0.);
        // The first pass releases the key, but the final pass hands it off
        // to an external hold. The original 20 ms delay must not restart.
        let (_, during) = draw(1.06, vec![key(Key::Space, false)], true, true);
        assert!((during - 0.16).abs() < 1e-6);
        assert_eq!(SAMPLES.load(Ordering::Relaxed), 1);
        assert_eq!(draw(1.07, vec![], true, false).1, 0.25);
        assert_eq!(draw(1.12, vec![], false, false).1, 1.);
        assert_eq!(draw(1.19, vec![key(Key::Enter, true)], false, true).1, 0.75);
        assert_eq!(draw(1.26, vec![], false, false).1, 0.8125);
        assert_eq!(draw(100., vec![key(Key::Enter, false)], false, false).1, 1.);
        assert_eq!(draw(200., vec![], false, false).1, 0.);
        assert_eq!(SAMPLES.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn a_held_key_recovers_its_tilt_after_the_pointer_ends() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(120., 60.));
        for cancelled in [false, true] {
            let mut motion = Motion::default();
            let key_down = [false, true];
            let both = PressInput {
                key_down,
                key_start: key_down,
                pointer_down: true,
                pointer_start: Some(rect.left_top()),
                ..Default::default()
            };
            assert!(motion.pressed(both, rect, 0));
            assert_eq!(motion.direction, vec2(1., -1.));
            let keyboard = PressInput {
                key_down,
                pointer_cancelled: cancelled,
                ..Default::default()
            };
            assert!(motion.pressed(keyboard, rect, 1));
            assert_eq!(motion.direction, vec2(-1., 1.));
        }
    }

    #[test]
    fn rewind_within_a_tween_snaps_and_large_gaps_skip_the_callback() {
        let mut state = FeedbackMotion {
            effect: PressFeedback::sink(0.9).animation_spec(PressAnimationSpec::tween(
                100,
                20,
                |x| x,
            )),
            ..Default::default()
        };
        state.sample(Vec2::X, 3., true, 0);
        state.sample(Vec2::X, 3.07, true, 1);
        assert_eq!(state.motion.position.x, 0.5);
        // The clock discontinuity applies to every pass of this frame.
        state.sample(Vec2::ZERO, 3.04, true, 2);
        assert_eq!(state.motion.position, Vec2::ZERO);
        state.sample(Vec2::X, 3.04, true, 2);
        assert_eq!(state.motion.position, Vec2::X);
        assert!(!state.is_animating());
        state.sample(Vec2::ZERO, 3.05, true, 3);
        state.sample(Vec2::ZERO, 3.12, true, 4);
        assert_eq!(state.motion.position.x, 0.5);
        state.sample(Vec2::ZERO, 3., true, 5);
        assert_eq!(state.motion.position, Vec2::ZERO);
        assert!(!state.is_animating());

        let mut long = FeedbackMotion {
            effect: PressFeedback::sink(0.9).animation_spec(PressAnimationSpec::tween(
                u32::MAX,
                u32::MAX,
                |_| panic!("not inside the easing interval"),
            )),
            ..Default::default()
        };
        long.sample(Vec2::X, 0., true, 0);
        long.sample(Vec2::X, 4_000_000., true, 1);
        assert_eq!(long.motion.position, Vec2::ZERO);
        assert!(long.is_animating());
        long.sample(Vec2::X, 1e20, true, 2);
        assert_eq!(long.motion.position, Vec2::X);
        assert!(!long.is_animating());
    }

    #[test]
    fn unsafe_custom_overshoot_falls_back_before_transforming_the_card() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.2);
        let effect =
            PressFeedback::sink(0.85).animation_spec(PressAnimationSpec::tween(100, 0, |t| {
                if t < 0.5 {
                    f32::NAN
                } else if t == 0.5 {
                    f32::INFINITY
                } else {
                    f32::MIN
                }
            }));
        for (time, scale) in [
            (0., 1.),
            (0.025, 0.975),
            (0.05, 0.95),
            (0.075, 0.925),
            (0.1, 0.9),
        ] {
            let _ = check_card_frame(&ctx, false, effect, true, Some(time), scale);
        }
    }

    #[test]
    fn tween_redirects_both_tilt_axes_and_obeys_delay_snap_and_reduced_motion() {
        let mut state = FeedbackMotion {
            effect: PressFeedback::tilt(8.).animation_spec(crate::glass::GlassMotion::fade_in()),
            ..Default::default()
        };
        let tilt = vec2(1., -1.);
        state.sample(tilt, 1., true, 0);
        state.sample(-tilt, 1.04, true, 1);
        assert_eq!(state.motion.position, tilt * 0.5);
        state.sample(-tilt, 1.08, true, 2);
        assert_eq!(state.motion.position, tilt * -0.25);
        state.sample(-tilt, 1.10, true, 2);
        assert_eq!(state.motion.position, tilt * -0.25);
        state.sample(-tilt, 1.12, true, 3);
        assert_eq!(state.motion.position, -tilt);
        assert!(!state.tween_pending);
        state.sample(Vec2::ZERO, 1.13, false, 4);
        assert_eq!(state.motion.position, Vec2::ZERO);
        assert!(!state.tween_pending);

        for delay in [0, 25] {
            let mut state = FeedbackMotion {
                effect: PressFeedback::sink(0.9).animation_spec(PressAnimationSpec::tween(
                    0,
                    delay,
                    |x| x,
                )),
                ..Default::default()
            };
            state.sample(Vec2::X, 2., true, 0);
            assert_eq!(state.is_animating(), delay != 0);
            assert_eq!(
                state.motion.position,
                if delay == 0 { Vec2::X } else { Vec2::ZERO }
            );
            state.sample(Vec2::X, 2.025, true, 1);
            assert_eq!(state.motion.position, Vec2::X);
            assert!(!state.tween_pending);
        }
    }

    #[test]
    fn easing_can_cross_the_target_before_completion_and_springs_can_replace_it() {
        let spec = PressAnimationSpec::tween(100, 0, |x| 3. * x - 2. * x * x);
        let effect = PressFeedback::sink(0.9).animation_spec(spec);
        let mut state = FeedbackMotion {
            effect,
            ..Default::default()
        };
        state.sample(Vec2::X, 0., true, 0);
        state.sample(Vec2::X, 0.05, true, 1);
        assert_eq!(state.motion.position, Vec2::X);
        assert!(state.tween_pending);
        state.sample(Vec2::X, 0.075, true, 2);
        assert_eq!(state.motion.position.x, 1.125);
        state.sample(Vec2::X, 0.1, true, 3);
        assert_eq!(state.motion.position, Vec2::X);
        assert!(!state.tween_pending);

        let spring = SpringSpec {
            damping_ratio: 1.,
            stiffness: 400.,
            visibility_threshold: None,
        };
        assert_eq!(effect.animation_spec(spring), effect.spring(1., 400.));
        assert_eq!(effect.spring(0., 400.), effect);
        let at_200_ms = |limit| {
            let mut state = FeedbackMotion {
                effect: effect.animation_spec(SpringSpec {
                    visibility_threshold: limit,
                    ..spring
                }),
                ..Default::default()
            };
            state.sample(Vec2::X, 0., true, 0);
            state.sample(Vec2::X, 0.2, true, 1);
            state.motion.position.x
        };
        assert!((at_200_ms(None) - (1. - 5. * (-4_f32).exp())).abs() < 1e-6);
        assert_eq!(at_200_ms(Some(0.02)), 1.);
    }

    // Exercise both renderers and measure a child's painted radius, not just
    // the state stored by the indication.
    fn check_card_frame(
        ctx: &Context,
        glass: bool,
        effect: PressFeedback,
        held: bool,
        time: Option<f64>,
        scale: f32,
    ) -> Option<FeedbackMotion> {
        let input = RawInput {
            time,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 240.))),
            ..Default::default()
        };
        let mut motion = None;
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let child = |ui: &mut Ui| {
                        let (_, rect) = ui.allocate_space(vec2(200., 60.));
                        ui.painter().circle_filled(rect.center(), 10., Color32::RED)
                    };
                    let card = if glass {
                        crate::GlassCard::new()
                            .press_feedback_with(effect)
                            .hold_down(held)
                            .show(ui, child)
                    } else {
                        Card::new()
                            .press_feedback_with(effect)
                            .hold_down(held)
                            .show(ui, child)
                    };
                    assert_eq!(card.response.rect.width(), 320.);
                    assert!(card.response.sense.senses_click());
                    let id = card.response.id.with("press_feedback");
                    motion = ui.data(|d| d.get_temp::<FeedbackMotion>(id));
                    let layer = ui.layer_id();
                    ctx.graphics(|g| {
                        let entry = g
                            .get(layer)
                            .unwrap()
                            .all_entries()
                            .nth(card.inner.0)
                            .unwrap();
                        let Shape::Circle(c) = &entry.shape else {
                            panic!("interior circle missing")
                        };
                        assert!((c.radius - 10. * scale).abs() < 1e-5, "{glass} at {time:?}");
                    });
                });
        });
        motion
    }

    #[test]
    fn idle_cards_skip_motion_and_both_materials_scale_the_child_on_hold() {
        for glass in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let effect = PressFeedback::sink(0.85);
            assert!(check_card_frame(&ctx, glass, effect, false, None, 1.).is_none());
            let held = check_card_frame(&ctx, glass, effect, true, None, 0.90).unwrap();
            assert_eq!(held.motion.position, Vec2::X);
            let _ = check_card_frame(&ctx, glass, effect, false, None, 1.);
        }
    }
    #[test]
    fn strength_uses_the_longest_side_in_logical_points() {
        let scale = |w, h| {
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
            1. - 0.06 * strength(size_ratio(rect))
        };
        assert_eq!(scale(80., 160.), 0.94);
        assert_eq!(scale(320., 100.), 0.96);
        assert_eq!(scale(100., 320.), 0.96);
        assert_eq!(scale(480., 480.), 0.97);
    }

    #[test]
    fn tilt_preserves_the_diagonally_opposite_corner() {
        let rect = Rect::from_min_size(pos2(10., 40.), vec2(160., 80.));
        for (press, pivot, axes) in [
            (rect.left_top(), rect.right_bottom(), vec2(1., -1.)),
            (rect.left_bottom(), rect.right_top(), vec2(-1., -1.)),
            (rect.right_top(), rect.left_bottom(), vec2(1., 1.)),
            (rect.right_bottom(), rect.left_top(), vec2(-1., 1.)),
        ] {
            assert_eq!(direction(rect, press), axes);
            let tilt = Tilt::new(rect, axes, axes, 8.);
            assert_eq!(tilt.project(pivot), pivot);
            let moved = tilt.project(press);
            assert!(rect.contains(moved));
            assert!(moved.distance(pivot) < press.distance(pivot));
        }
        assert_eq!(direction(rect, rect.center()), vec2(-1., 1.));
        let large = Tilt::new(rect.expand(80.), Vec2::X, Vec2::X, 8.);
        assert_eq!(large.distance, 2. * 12. * 72.);
        assert!(large.x.0 < 8_f32.to_radians().sin());
    }

    #[test]
    fn springs_retarget_without_losing_velocity_and_settle() {
        for (damping, stiffness) in [(0.8, 600.), (0.6, 400.)] {
            let mut motion = Motion::default();
            motion.advance(Vec2::X, 0.04, damping, stiffness);
            let initial = motion.position.x;
            motion.advance(Vec2::ZERO, 0.001, damping, stiffness);
            assert!(motion.position.x > initial && initial > 0.);
            motion.advance(Vec2::ZERO, 1., damping, stiffness);
            assert_eq!(motion.position, Vec2::ZERO);
            assert_eq!(motion.velocity, Vec2::ZERO);
        }
    }

    #[test]
    fn held_sink_scales_content_and_keeps_layout_and_clip_stable() {
        let _ = Context::default().run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.style_mut().animation_time = 0.;
                for enabled in [true, false] {
                    let card = Surface::new()
                        .enabled(enabled)
                        .hold_down(true)
                        .press_feedback(PressFeedbackType::Sink)
                        .show(ui, |ui| {
                            let (_, rect) = ui.allocate_space(vec2(120., 80.));
                            ui.painter().rect_filled(rect, 0., Color32::RED)
                        });
                    let rect = card.response.rect;
                    let layer = ui.layer_id();
                    let clip = ui.clip_rect();
                    assert_eq!(rect.size(), vec2(120., 80.));
                    ctx.graphics(|g| {
                        let item = g
                            .get(layer)
                            .unwrap()
                            .all_entries()
                            .nth(card.inner.0)
                            .unwrap();
                        assert_eq!(item.clip_rect, clip);
                        let painted = item.shape.visual_bounding_rect();
                        let factor = if enabled { 0.94 } else { 1. };
                        assert!(painted.center().distance(rect.center()) < 0.001);
                        assert!((painted.size() - rect.size() * factor).length() < 0.001);
                    });
                }
            });
        });
    }

    #[test]
    fn pointer_tilt_projects_text_until_release_and_keeps_callbacks() {
        let ctx = Context::default();
        let mut initial = Rect::NOTHING;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(260., 180.));
        for step in 0..3 {
            let mut input = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            if step > 0 {
                let pos = initial.min + Vec2::splat(5.);
                input.events.push(Event::PointerMoved(pos));
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: step == 1,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.style_mut().animation_time = 0.;
                    let layer = ui.layer_id();
                    let before = ui.painter().add(Shape::Noop);
                    let out = Card::new()
                        .padding(16)
                        .press_feedback_with(PressFeedback::tilt(15.))
                        .show(ui, |ui| {
                            let rect = ui.label("Tilt").rect;
                            ui.painter().add(Shape::Vec(vec![
                                Shape::Callback(PaintCallback {
                                    rect,
                                    callback: Arc::new(42_u32),
                                }),
                                Shape::image(
                                    TextureId::User(7),
                                    rect,
                                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                    Color32::WHITE,
                                ),
                            ]));
                            rect.left_top()
                        });
                    if step == 0 {
                        initial = out.response.rect;
                    }
                    assert_eq!(initial, out.response.rect);
                    assert_eq!(out.response.is_pointer_button_down_on(), step == 1);
                    assert_eq!(out.response.clicked(), step == 2);
                    ctx.graphics(|g| {
                        let list = g.get(layer).unwrap();
                        let mut items = list.all_entries().skip(before.0);
                        assert!(matches!(items.next().unwrap().shape, Shape::Noop));
                        let shapes = items.map(|entry| &entry.shape).collect::<Vec<_>>();
                        assert_eq!(
                            shapes.iter().any(|s| matches!(s, Shape::Text(_))),
                            step != 1
                        );
                        if step == 1 {
                            assert!(shapes.iter().any(|s| matches!(s, Shape::Callback(_))));
                            let axes = vec2(1., -1.);
                            let corner = Tilt::new(initial, axes, axes, 15.).project(out.inner);
                            assert!(shapes.iter().any(|s| matches!(s, Shape::Mesh(m) if
                                m.texture_id == TextureId::User(7) && m.is_valid()
                                && m.vertices.iter().any(|v| v.pos.distance(corner) < 1e-4))));
                        }
                    });
                });
            });
        }
    }
}
