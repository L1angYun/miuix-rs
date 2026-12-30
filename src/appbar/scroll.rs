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
    Waiting(f64, Option<egui::Id>),
    PendingPadding(u64),
    Spring {
        start: f64,
        from: f32,
        padded: bool,
        reversing: Option<egui::Id>,
    },
    ScrollBar {
        start: f64,
        from: f32,
        body: f32,
        release_at_top: Option<bool>,
    },
}

#[derive(Clone, Copy)]
struct TitlePadding {
    frame: u64,
    from: f32,
    target: f32,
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
            self.motion = Motion::Waiting(start, None);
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
        matches!(
            self.motion,
            Motion::Spring { .. } | Motion::ScrollBar { .. }
        )
    }

    /// Absolute egui input time for a pending snap, if any.
    pub fn settle_deadline(&self) -> Option<f64> {
        if let Motion::Waiting(at, _) = self.motion {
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

    // ScrollBar.kt reads the actual visual adapter position in physical pixels.
    // It animates only the title; the adapter already scrolled the body.
    pub(crate) fn scrollbar_moved(&mut self, ui: &Ui, offset: f32) {
        if self.travel == 0. {
            return;
        }
        let scale = ui.pixels_per_point();
        let body = if offset * scale <= 0.5 { 0. } else { offset };
        let target = if body == 0. { 0. } else { self.travel };
        if ui.style().animation_time <= 0.
            || (!matches!(self.motion, Motion::ScrollBar { .. })
                && (self.collapsed - target).abs() * scale < 0.5)
        {
            self.collapsed = target;
            self.motion = Motion::Idle;
        } else if let Motion::ScrollBar { body: previous, .. } = &mut self.motion
            && (*previous == 0.) == (body == 0.)
        {
            // A stream of deltas toward the same endpoint must not restart the spring.
            *previous = body;
        } else {
            self.motion = Motion::ScrollBar {
                start: ui.input(|i| i.time),
                from: self.collapsed,
                body,
                release_at_top: None,
            };
        }
        self.scroll = self.collapsed + body;
        ui.ctx().request_repaint();
    }

    pub(crate) fn scrollbar_pressed(&mut self) {
        if let Motion::ScrollBar { release_at_top, .. } = &mut self.motion {
            *release_at_top = None;
        }
    }

    pub(crate) fn scrollbar_released(&mut self, ui: &Ui, offset: f32) {
        if self.travel == 0. {
            return;
        }
        let at_top = offset * ui.pixels_per_point() <= 0.5;
        // The zero-velocity post-fling follows the title animation, including
        // when the last move and release arrived in the same input batch.
        if let Motion::ScrollBar { release_at_top, .. } = &mut self.motion {
            *release_at_top = Some(at_top);
        } else {
            self.finish_scroll(ui, f32::from(at_top));
        }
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
        let offset = area.scroll.state.offset.y;
        let returning =
            self.is_scrolling() && input == TopAppBarScroll::Idle && self.scroll > offset;
        self.record(ui, offset, input);
        if returning
            && let Motion::Waiting(at, _) = self.motion
            && ui.style().animation_time > 0.
        {
            self.motion = if offset < self.travel * 0.5 {
                // Let the list display the final downward padding before expanding.
                Motion::PendingPadding(ui.ctx().cumulative_frame_nr())
            } else {
                // The snap reverses direction. The title clock starts normally,
                // while the list must still measure the turning point.
                Motion::Waiting(at, Some(area.scroll.id))
            };
        }
    }

    pub(crate) fn measured_padding(ui: &Ui, area: egui::Id, target: f32) -> f32 {
        let key = crate::list_popup::viewport_key(ui.ctx(), area);
        let frame = ui.ctx().cumulative_frame_nr();
        ui.data(|data| data.get_temp::<TitlePadding>(key))
            .filter(|p| p.frame == frame && p.target == target)
            .map_or(target, |p| p.from)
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
            self.motion = Motion::Waiting(now + Self::WHEEL_SETTLE_DELAY.as_secs_f64(), None);
            wake_after(ui, Self::WHEEL_SETTLE_DELAY);
        } else {
            self.motion = Motion::Waiting(now, None);
            ui.ctx().request_repaint();
        }
    }

    /// Return the list position for this layout. The spring uses absolute
    /// time, so additional layout passes cannot integrate a second step.
    pub fn advance(&mut self, ui: &Ui) -> f32 {
        let (start, from, now, padded, mut reversing) = match self.motion {
            Motion::Idle | Motion::Active => return self.scroll_offset(),
            Motion::PendingPadding(frame) => {
                if ui.ctx().cumulative_frame_nr().wrapping_sub(frame) <= 1 {
                    ui.ctx().request_repaint();
                    return self.scroll_offset();
                }
                let now = ui.input(|i| i.time);
                (now, self.collapsed, now, true, None)
            }
            Motion::Waiting(at, area) => {
                let now = ui.input(|i| i.time);
                if now < at {
                    wake_after(ui, Duration::from_secs_f64(at - now));
                    return self.scroll_offset();
                }
                (now, self.collapsed, now, false, area)
            }
            Motion::Spring {
                start,
                from,
                padded,
                reversing,
            } => (start, from, ui.input(|i| i.time), padded, reversing),
            Motion::ScrollBar {
                start,
                from,
                body,
                release_at_top,
            } => {
                let target = if body == 0. { 0. } else { self.travel };
                // ScrollBar.kt uses Spring.StiffnessMediumLow (400).
                let t = 20. * (ui.input(|i| i.time) - start).max(0.) as f32;
                self.collapsed = spring(ui, from, target, t);
                self.scroll = body + self.collapsed;
                if self.collapsed == target {
                    self.motion = Motion::Idle;
                    if let Some(at_top) = release_at_top {
                        self.finish_scroll(ui, f32::from(at_top));
                    }
                }
                return self.scroll_offset();
            }
        };
        let target = if from < self.travel * 0.5 {
            0.
        } else {
            self.travel
        };
        // Unit mass, critical damping and stiffness 2500 from MiuixScrollBehavior.
        let elapsed = if padded {
            // Match the animation's elapsed whole milliseconds. Subtract
            // frame timestamps before truncating the interval.
            ((now * 1e9).round() - (start * 1e9).round())
                .max(0.)
                .div_euclid(1e6)
                / 1e3
        } else {
            (now - start).max(0.)
        };
        let t = 50. * elapsed as f32;
        let position = spring(ui, from, target, t);
        if now > start
            && let Some(area) = reversing.take()
            && position > from
            && position < target
        {
            // Scaffold measures the body with its last padding on the first
            // upward step. Keep the spring and the scrollbar on the new value.
            let key = crate::list_popup::viewport_key(ui.ctx(), area);
            let padding = TitlePadding {
                frame: ui.ctx().cumulative_frame_nr(),
                from,
                target: position,
            };
            ui.data_mut(|data| data.insert_temp(key, padding));
        }
        self.collapse_to(position);
        self.motion = if position == target {
            Motion::Idle
        } else {
            Motion::Spring {
                start,
                from,
                padded,
                reversing,
            }
        };
        self.scroll_offset()
    }
}

fn spring(ui: &Ui, from: f32, target: f32, t: f32) -> f32 {
    let position = target + (from - target) * (1. + t) * (-t).exp();
    if ui.style().animation_time <= 0. || (position - target).abs() * ui.pixels_per_point() < 0.01 {
        target
    } else {
        ui.ctx().request_repaint();
        position
    }
}

fn wake_after(ui: &Ui, delay: Duration) {
    // egui subtracts a predicted frame when scheduling a delayed wakeup.
    let prediction = Duration::try_from_secs_f32(ui.input(|i| i.predicted_dt)).unwrap_or_default();
    ui.ctx()
        .request_repaint_after(delay.saturating_add(prediction));
}
