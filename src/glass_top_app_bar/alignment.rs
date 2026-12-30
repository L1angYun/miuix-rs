// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Compact title placement and obstruction transitions from TopAppBar.kt.

use super::*;
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub(super) struct Spring {
    pub value: f32,
    speed: f32,
}

impl Spring {
    pub fn at(value: f32) -> Self {
        Self { value, speed: 0. }
    }

    pub fn active(self, target: f32) -> bool {
        self.value != target || self.speed != 0.
    }

    pub fn step(&mut self, target: f32, response: f32, dt: f32) {
        if dt <= 0. || !self.active(target) {
            return;
        }
        let w = TAU / response;
        let delta = self.value - target;
        let shift = (self.speed + w * delta) * dt;
        let decay = (-w * dt).exp();
        self.value = target + (delta + shift) * decay;
        self.speed = (self.speed - w * shift) * decay;
        if (self.value - target).abs() < 0.0005 && self.speed.abs() < w * 0.0005 {
            *self = Self::at(target);
        }
    }
}

/// Measurement publishes canCenter. On the next composition LaunchedEffect
/// starts animateTo, whose first frame-clock sample establishes play time zero.
/// A second egui layout pass at the same time must not advance either phase.
#[derive(Clone, Copy)]
enum Clock {
    // The rail can publish its obstruction during a discarded initial pass.
    // Resolve the resulting width on the next composition, before launching.
    InitialLayout(u64),
    Measured(u64),
    Launched(u64),
    Playing(f64),
}

impl Clock {
    fn advance(&mut self, frame: u64, now: f64) -> f32 {
        match *self {
            Self::Measured(first) if first != frame => *self = Self::Launched(frame),
            Self::Launched(start) if start != frame => *self = Self::Playing(now),
            Self::Playing(last) => {
                *self = Self::Playing(now);
                return (now - last).max(0.) as f32;
            }
            _ => {}
        }
        0.
    }

    // FloatSpringSpec truncates elapsed play time to whole milliseconds.
    // Keep the fractional remainder for the next step, including layout retries.
    fn advance_millis(&mut self, frame: u64, now: f64) -> f32 {
        let Self::Playing(last) = *self else {
            return self.advance(frame, now);
        };
        let start_ns = (last * 1e9).round();
        let millis = ((now * 1e9).round() - start_ns).max(0.).div_euclid(1e6);
        *self = Self::Playing((start_ns + millis * 1e6) / 1e9);
        millis as f32 / 1e3
    }
}

#[derive(Clone, Copy)]
struct Alignment {
    initial_frame: u64,
    clock: Clock,
    motion: Spring,
    centered: bool,
}

pub(crate) fn position(ui: &Ui, id: Id, centered: bool, pinned_small: bool) -> f32 {
    let frame = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    let animate = ui.style().animation_time > 0.;
    let target = f32::from(centered);
    let (fraction, active) = ui.data_mut(|data| {
        let state = data.get_temp_mut_or_insert_with(id, || Alignment {
            initial_frame: frame,
            clock: Clock::Measured(frame),
            motion: Spring::at(if pinned_small { target } else { 0. }),
            centered,
        });
        if state.centered != centered {
            // The next animation starts on its own frame clock. Waiting for
            // window input before a resize must not consume the transition.
            state.clock = Clock::Measured(frame);
            state.centered = centered;
        }
        if animate {
            let dt = state.clock.advance(frame, now);
            state.motion.step(target, 0.35, dt);
        } else {
            state.motion = Spring::at(target);
            state.clock = Clock::Playing(now);
        }
        let fraction = if state.initial_frame == frame {
            target
        } else {
            unit(state.motion.value)
        };
        (fraction, state.motion.active(target))
    });
    if active {
        // TopAppBarLayout reads this spring during placement, including
        // when its compact title is transparent. The next placement also
        // refreshes the scene's mouse hit test at the old event time.
        crate::controls::schedule_pointer_refresh(ui);
        ui.ctx().request_repaint();
    }
    fraction
}

/// A visibility flip launches animateTo during composition. Its next frame
/// sets the time origin. The measured alignment has a separate, earlier clock.
pub(crate) fn compact(ui: &Ui, id: Id, visible: bool) -> f32 {
    let frame = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    let target = f32::from(visible);
    let animate = ui.style().animation_time > 0.;
    let motion = ui.data_mut(|data| {
        let (motion, previous, clock) = data.get_temp_mut_or_insert_with(id, || {
            (Spring::at(target), visible, Clock::Launched(frame))
        });
        if *previous != visible {
            *clock = Clock::Launched(frame);
            *previous = visible;
        }
        if animate {
            motion.step(
                target,
                if visible { 0.3 } else { 0.15 },
                clock.advance_millis(frame, now),
            );
        } else {
            *motion = Spring::at(target);
        }
        *motion
    });
    if motion.active(target) {
        ui.ctx().request_repaint();
    }
    unit(motion.value)
}

/// TopAppBarLayout and SmallTopAppBarLayout compare the remaining space
/// with MinTitleWidth *after* rounding the individual constraints to pixels.
pub(crate) fn obstruction_limit(
    obstruction: Option<f32>,
    leading: f32,
    gap: f32,
    scale: f32,
) -> f32 {
    let Some(edge) = obstruction else {
        return f32::INFINITY;
    };
    let px = |points: f32| (points * scale).round();
    let available = px(edge) - px(gap) - px(leading);
    if available < px(48.) {
        0.
    } else {
        available / scale
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Obstruction {
    limit: f32,
    last_visible: f32,
    content_width: f32,
    elided: bool,
    clock: Clock,
    alpha: Spring,
    blur: Spring,
    response: f32,
}

impl Obstruction {
    fn new(limit: f32, clock: Clock) -> Self {
        Self {
            limit,
            last_visible: limit,
            content_width: 0.,
            elided: false,
            clock,
            alpha: Spring::at(f32::from(limit > 0.)),
            blur: Spring::at(0.),
            response: 0.35,
        }
    }

    pub fn measure(ui: &Ui, normal_width: f32, limit: f32) -> Self {
        let frame = ui.ctx().cumulative_frame_nr();
        let now = ui.input(|i| i.time);
        if ui.style().animation_time <= 0. {
            return Self::new(limit, Clock::Playing(now));
        }
        let id = ui.id().with("title-obstruction");
        let Some(mut this) = ui
            .data(|data| data.get_temp::<Self>(id))
            .filter(|s| !matches!(s.clock, Clock::InitialLayout(start) if start == frame))
        else {
            return Self::new(limit, Clock::InitialLayout(frame));
        };
        // Like TopAppBar.kt, use hasVisualOverflow from the first committed
        // layout. An unconstrained probe before the rail measured is obsolete.
        let initial = matches!(this.clock, Clock::InitialLayout(_));
        if limit != this.limit || (initial && this.initial_overflow()) {
            this.clock = Clock::Measured(frame);
            if limit == 0. {
                // Keep painting the previous layout until the hide finishes.
                this.response = 0.15;
            } else if this.limit == 0. {
                this.response = 0.3;
            } else if this.elided || this.content_width > limit.min(normal_width) {
                // A line has to be re-elided. Mask the change at its new width.
                this.alpha = Spring::at(0.25);
                this.blur = Spring::at(1.);
                this.response = 0.35;
            } else {
                this.alpha = Spring::at(1.);
                this.blur = Spring::at(0.);
            }
            this.limit = limit;
            if limit > 0. {
                this.last_visible = limit;
            }
        } else if initial {
            this.clock = Clock::Playing(now);
        }
        // There is no previous layout to fade when the title is hidden on
        // the first measure. Don't schedule a blur for an empty layer.
        if this.last_visible == 0. {
            return this;
        }
        let visible = f32::from(limit > 0.);
        let dt = this.clock.advance(frame, now);
        this.alpha.step(visible, this.response, dt);
        this.blur.step(1. - visible, this.response, dt);
        if this.alpha.active(visible) || this.blur.active(1. - visible) {
            ui.ctx().request_repaint();
        }
        this
    }

    pub fn width(self) -> f32 {
        self.last_visible
    }

    pub fn alpha(self) -> f32 {
        unit(self.alpha.value)
    }

    pub fn blur(self) -> f32 {
        unit(self.blur.value)
    }

    fn initial_overflow(self) -> bool {
        self.limit.is_finite() && self.limit > 0. && self.elided
    }

    pub fn remember(mut self, ui: &Ui, width: f32, elided: bool) {
        self.content_width = width;
        self.elided = elided;
        if matches!(self.clock, Clock::InitialLayout(_)) && self.initial_overflow() {
            ui.ctx().request_repaint();
        }
        let id = ui.id().with("title-obstruction");
        ui.data_mut(|data| *data.get_temp_mut_or_insert_with(id, || self) = self);
    }
}
