// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/TopAppBar.kt (Apache-2.0).

use egui::Ui;
use std::time::Duration;

#[cfg(test)]
mod tests;

/// Input owned by this scroll viewport. A wheel event consumed by a sibling
/// or an unmoved pointer belongs to [Self::Idle].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TopAppBarScroll {
    #[default]
    Idle,
    /// A wheel displacement, including the last tick of a smoothed wheel.
    Wheel,
    /// A drag, scrollbar scrub or ongoing fling. Report Idle on release.
    Active,
}

#[derive(Clone, Copy, Debug, Default)]
enum Motion {
    #[default]
    Idle,
    Active,
    Waiting(f64),
    Spring {
        start: f64,
        from: f32,
    },
}

/// Hoisted title and content positions for [super::TopAppBar] and
/// [crate::GlassTopAppBar]. Distances are logical points. Signed offsets
/// follow Compose (negative upward). [Self::scroll_offset] is the positive
/// combined position used by egui's vertical ScrollArea.
///
/// Measure the title whenever the available width or typography changes.
/// Advance before laying out the list, then record only input it consumed.
/// The list owns inertia. The title waits until the fling has ended.
///
/// ```
/// # fn page(ui: &mut egui::Ui, state: &mut miuix::appbar::TopAppBarState) {
/// use miuix::{TopAppBar, OverscrollArea};
/// let bar = TopAppBar::new("Account");
/// state.set_travel(bar.title_travel(ui));
/// let offset = state.advance(ui);
/// bar.scroll_state(state).show(ui, |_| {}, |_| {});
/// let out = OverscrollArea::vertical().scroll_offset(offset).show(ui, |list| {
///     list.add_space(offset.min(state.travel()));
///     for i in 0..80 { list.label(format!("Item {i}")); }
/// });
/// state.record_overscroll(ui, &out);
/// # }
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct TopAppBarState {
    travel: f32,
    collapsed: f32,
    scroll: f32,
    overscroll: f32,
    motion: Motion,
}

impl TopAppBarState {
    /// Inactivity after the last consumed wheel tick.
    pub const WHEEL_SETTLE_DELAY: Duration = Duration::from_millis(180);

    /// Start expanded. Zero travel represents the pinned layout.
    pub fn new(travel: f32) -> Self {
        let mut state = Self::default();
        state.set_travel(travel);
        state
    }

    /// A snapshot for hosts that already manage an egui scroll position.
    pub fn from_scroll_offset(travel: f32, offset: f32) -> Self {
        let mut state = Self::new(travel);
        state.jump_to(offset);
        state
    }

    pub fn travel(&self) -> f32 {
        self.travel
    }

    /// Keep the absolute displacement when wrapping changes. A pinned title
    /// restores fully collapsed only if the body had scrolled underneath it.
    pub fn set_travel(&mut self, travel: f32) {
        let travel = if travel.is_finite() {
            travel.max(0.)
        } else {
            0.
        };
        if travel == self.travel {
            return;
        }
        self.travel = travel;
        let collapsed = if self.scroll > self.collapsed {
            travel
        } else {
            self.collapsed.min(travel)
        };
        self.collapse_to(collapsed);
        if let Motion::Spring { start, .. } = self.motion {
            self.motion = Motion::Waiting(start);
        }
        if (self.collapsed == 0. || self.collapsed == travel) && !self.is_scrolling() {
            self.motion = Motion::Idle;
        }
    }

    pub fn height_offset_limit(&self) -> f32 {
        -self.travel
    }

    pub fn height_offset(&self) -> f32 {
        -self.collapsed
    }

    pub fn content_offset(&self) -> f32 {
        self.collapsed - self.scroll
    }

    pub fn scroll_offset(&self) -> f32 {
        self.scroll
    }

    pub fn overscroll_offset(&self) -> f32 {
        self.overscroll
    }

    /// Supply the damped displacement during a pull and its return spring.
    /// This affects visual material only, never the title or list position.
    pub fn set_overscroll_offset(&mut self, displacement: f32) {
        self.overscroll = if displacement.is_finite() {
            displacement
        } else {
            0.
        };
    }

    pub fn visual_content_offset(&self) -> f32 {
        self.content_offset() + self.overscroll
    }

    pub fn collapsed_fraction(&self) -> f32 {
        if self.travel > 0. {
            self.collapsed / self.travel
        } else {
            0.
        }
    }

    pub fn overlapped_fraction(&self) -> f32 {
        if self.travel > 0. {
            (-self.content_offset() / self.travel).min(1.)
        } else {
            0.
        }
    }

    pub fn is_scrolling(&self) -> bool {
        matches!(self.motion, Motion::Active)
    }

    pub fn is_snapping(&self) -> bool {
        matches!(self.motion, Motion::Spring { .. })
    }

    /// Absolute egui input time for a pending snap, if any.
    pub fn settle_deadline(&self) -> Option<f64> {
        if let Motion::Waiting(at) = self.motion {
            Some(at)
        } else {
            None
        }
    }

    /// Restore a positive combined position without starting a snap.
    /// A jump also cancels pending wheel motion and visual overscroll.
    pub fn jump_to(&mut self, offset: f32) {
        self.motion = Motion::Idle;
        self.overscroll = 0.;
        self.set_position(offset);
    }

    fn set_position(&mut self, offset: f32) {
        let offset = if offset.is_finite() {
            offset.max(0.)
        } else {
            0.
        };
        self.collapsed = offset.min(self.travel);
        // Retain the exact input. Subtracting title travel then adding it
        // back can move a fractional offset by an ulp and cancel host inertia.
        self.scroll = offset;
    }

    fn collapse_to(&mut self, collapsed: f32) {
        self.scroll = (self.scroll - self.collapsed) + collapsed;
        self.collapsed = collapsed;
    }

    /// Update from a ScrollArea after layout. Pass Active until the viewport
    /// stops moving, including all inertia frames. A new gesture interrupts
    /// the spring at the current position.
    pub fn record(&mut self, ui: &Ui, offset: f32, input: TopAppBarScroll) {
        self.set_position(offset);
        self.input(ui, input);
    }

    /// Receive drag, fling, wheel and elastic displacement from a vertical
    /// [crate::OverscrollArea] without polling global input or applying inertia twice.
    pub fn record_overscroll<R>(&mut self, ui: &Ui, area: &crate::OverscrollAreaOutput<R>) {
        self.set_overscroll_offset(area.overscroll_offset);
        let input = if area.scrolling {
            TopAppBarScroll::Active
        } else if area.wheel_delta != 0. {
            TopAppBarScroll::Wheel
        } else {
            TopAppBarScroll::Idle
        };
        self.record(ui, area.scroll.state.offset.y, input);
    }

    /// For independent nested scrolling, call before dispatching to the body.
    /// Upward motion is consumed in full while the title can collapse, even
    /// when the final step is longer than the remaining title travel.
    pub fn on_pre_scroll(&mut self, ui: &Ui, available_y: f32, input: TopAppBarScroll) -> f32 {
        if !available_y.is_finite() || available_y >= 0. || self.collapsed >= self.travel {
            return 0.;
        }
        self.collapse_to((self.collapsed - available_y).min(self.travel));
        self.input(ui, input);
        available_y
    }

    /// After nested scrolling, use the signed delta consumed by the list
    /// and its unconsumed remainder. Only the latter can reopen the title.
    pub fn on_post_scroll(
        &mut self,
        ui: &Ui,
        consumed_y: f32,
        available_y: f32,
        input: TopAppBarScroll,
    ) -> f32 {
        if !consumed_y.is_finite() || !available_y.is_finite() {
            return 0.;
        }
        let body = (-self.content_offset() - consumed_y).clamp(0., f32::MAX);
        let previous = self.collapsed;
        let delta = if consumed_y < 0. || available_y < 0. {
            consumed_y
        } else {
            available_y
        };
        self.collapsed = (previous - delta).clamp(0., self.travel);
        self.scroll = body + self.collapsed;
        if previous != self.collapsed || input != TopAppBarScroll::Wheel {
            self.input(ui, input);
        }
        previous - self.collapsed
    }

    /// Finish a nested drag once the host has exhausted its velocity.
    /// A downward remainder indicates that the list reached its start.
    pub fn finish_scroll(&mut self, ui: &Ui, remaining_velocity_y: f32) {
        if remaining_velocity_y > 0. {
            self.scroll = self.collapsed;
        }
        self.motion = Motion::Active;
        self.input(ui, TopAppBarScroll::Idle);
    }

    fn input(&mut self, ui: &Ui, input: TopAppBarScroll) {
        let wheel = match input {
            TopAppBarScroll::Active => {
                self.motion = Motion::Active;
                return;
            }
            TopAppBarScroll::Idle if !self.is_scrolling() => return,
            TopAppBarScroll::Idle => false,
            TopAppBarScroll::Wheel => true,
        };
        let fraction = self.collapsed_fraction();
        // The wheel timer excludes both end margins. settleAppBar after a
        // fling ignores only the expanded margin and exact full collapse.
        if !(0.01..1.).contains(&fraction) || (wheel && fraction > 0.99) {
            self.motion = Motion::Idle;
            return;
        }
        let now = ui.input(|i| i.time);
        if wheel {
            self.motion = Motion::Waiting(now + Self::WHEEL_SETTLE_DELAY.as_secs_f64());
            wake_after(ui, Self::WHEEL_SETTLE_DELAY);
        } else {
            self.motion = Motion::Waiting(now);
            ui.ctx().request_repaint();
        }
    }

    /// Return the list position for this layout. The spring uses absolute
    /// time, so additional layout passes cannot integrate a second step.
    pub fn advance(&mut self, ui: &Ui) -> f32 {
        let (start, from, now) = match self.motion {
            Motion::Idle | Motion::Active => return self.scroll_offset(),
            Motion::Waiting(at) => {
                let now = ui.input(|i| i.time);
                if now < at {
                    wake_after(ui, Duration::from_secs_f64(at - now));
                    return self.scroll_offset();
                }
                (now, self.collapsed, now)
            }
            Motion::Spring { start, from } => (start, from, ui.input(|i| i.time)),
        };
        let target = if from < self.travel * 0.5 {
            0.
        } else {
            self.travel
        };
        // Unit mass, critical damping and stiffness 2500 from MiuixScrollBehavior.
        let t = 50. * (now - start).max(0.) as f32;
        let position = target + (from - target) * (1. + t) * (-t).exp();
        if ui.style().animation_time <= 0.
            || (position - target).abs() * ui.pixels_per_point() < 0.01
        {
            self.motion = Motion::Idle;
            self.collapse_to(target);
        } else {
            self.motion = Motion::Spring { start, from };
            self.collapse_to(position);
            ui.ctx().request_repaint();
        }
        self.scroll_offset()
    }
}

fn wake_after(ui: &Ui, delay: Duration) {
    // egui subtracts a predicted frame when scheduling a delayed wakeup.
    let prediction = Duration::try_from_secs_f32(ui.input(|i| i.predicted_dt)).unwrap_or_default();
    ui.ctx()
        .request_repaint_after(delay.saturating_add(prediction));
}
