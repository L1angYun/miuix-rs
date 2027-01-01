// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 PagerGestureUtils.kt, PagerNonTouchScroll.kt and example AppContent.kt.

//! Horizontal page selection and fling settling for bottom bars and rails.

use crate::nav::GestureVelocity;
use egui::{
    Context, Event, InputState, MouseWheelUnit, Pos2, Rect, TouchDeviceId, TouchId, TouchPhase,
    Vec2,
};
use std::time::Duration;

mod wheel;

pub const PAGER_STIFFNESS: f32 = 322.2;
const DECAY: f32 = 32.31 / 2.;
const FLING_THRESHOLD: f32 = 400.; // logical points / second
const WHEEL_TIMEOUT: f64 = 0.050;
const WHEEL_IMMEDIATE: f32 = 6.; // points; the rest animates at 1 point/ms
const WHEEL_MAX_DURATION: f64 = 0.1;

type Finger = (TouchDeviceId, TouchId);

#[derive(Clone, Debug)]
struct Drag {
    id: Finger,
    other: Vec<(Finger, Pos2)>,
    last: Pos2,
    accumulated: Vec2,
    acquired: bool,
    single_move_start: Option<f64>,
    history: GestureVelocity,
}

#[derive(Clone, Debug)]
struct Wheel {
    last: f64,
    history: GestureVelocity,
    single_velocity: f32,
    smooth: bool,
    from: f32,
    to: f32,
    duration: f64,
}

/// Continuous position measured in pages. Keep one instance per pager.
#[derive(Debug, Clone)]
pub struct PagerState {
    position: f32,
    velocity: f32,
    target: usize,
    navigating: bool,
    spring_remainder_ns: u32,
    spring_residual: f32,
    drag: Option<Drag>,
    cross_axis_starts: usize,
    wheel: Option<Wheel>,
    wheel_tail: [bool; 2],
    viewport: Option<(Vec2, f32, usize)>,
    frame: Option<u64>,
    requested: Option<usize>,
    reversed: bool,
    horizontal_children: Vec<Rect>,
}

impl PagerState {
    pub fn new(page: usize) -> Self {
        Self {
            position: page as f32,
            velocity: 0.,
            target: page,
            navigating: false,
            spring_remainder_ns: 0,
            spring_residual: 0.,
            drag: None,
            cross_axis_starts: 0,
            wheel: None,
            wheel_tail: [false; 2],
            viewport: None,
            frame: None,
            requested: None,
            reversed: false,
            horizontal_children: Vec::new(),
        }
    }

    pub fn position(&self) -> f32 {
        self.position
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.acquired) || self.wheel.is_some()
    }

    /// Drain this frame's touch drag starts for [`PagerGesture::CrossAxis`].
    /// This corresponds to Kotlin's `pagerGestureOverride(onTriggered = ...)`.
    /// A gesture counts once when it clears horizontal slop, even at a page
    /// boundary or if it ends in the same input batch. Wheel and keyboard
    /// navigation do not count. Unread starts expire on the next frame's
    /// update, and a repeated layout pass cannot deliver them twice.
    ///
    /// ```
    /// # fn draw(ctx: &egui::Context, pager: &mut miuix::PagerState, page: &mut usize,
    /// #         viewport: egui::Rect, hint_visible: &mut bool) {
    /// let gesture = Some(miuix::PagerGesture::CrossAxis);
    /// *page = pager.update_selection(ctx, *page, 3, viewport, gesture, false);
    /// if pager.take_cross_axis_starts() > 0 {
    ///     *hint_visible = false;
    /// }
    /// # }
    /// ```
    pub fn take_cross_axis_starts(&mut self) -> usize {
        std::mem::take(&mut self.cross_axis_starts)
    }

    /// Visible page indices and their left offsets as fractions of the viewport.
    pub fn visible_pages(&self, count: usize) -> impl Iterator<Item = (usize, f32)> + use<> {
        let x = self.position;
        let sign = self.direction();
        let first = x.floor() as usize;
        (first..=(x.ceil() as usize))
            .take_while(move |&i| i < count)
            .map(move |i| (i, (x - i as f32) * sign))
    }

    fn direction(&self) -> f32 {
        if self.reversed { 1. } else { -1. }
    }

    /// Set the physical order of pages. Reversing a right-to-left layout
    /// restores left-to-right order. Defaults to left-to-right.
    pub fn set_layout_direction(&mut self, rtl: bool, reverse_layout: bool) {
        let reversed = rtl ^ reverse_layout;
        if reversed != self.reversed {
            self.reversed = reversed;
            self.reset_spring();
            self.drag = None;
            self.wheel = None;
            self.velocity = 0.;
        }
    }

    /// Explicit navigation overrides an outstanding gesture, including
    /// a request for the current page. The next update clamps and returns
    /// the request. Ordinary per-frame selection sync has no such effect.
    pub fn request_page(&mut self, page: usize) {
        self.navigating = true;
        self.reset_spring();
        self.drag = None;
        self.wheel = None;
        self.velocity = 0.;
        self.requested = Some(page);
    }

    /// Bounded page-left action for keyboard or accessibility hosts.
    pub fn page_left(&mut self, count: usize) -> bool {
        self.navigate_by(self.direction() as isize, count)
    }

    /// Bounded page-right action for keyboard or accessibility hosts.
    pub fn page_right(&mut self, count: usize) -> bool {
        self.navigate_by(-self.direction() as isize, count)
    }

    fn navigate_by(&mut self, pages: isize, count: usize) -> bool {
        let Some(next) = (self.position.round() as usize)
            .checked_add_signed(pages)
            .filter(|&p| p < count)
        else {
            return false;
        };
        self.request_page(next);
        true
    }

    /// Reserve the visible bounds of a nested horizontal list, rebounding
    /// row or inner pager. Call after drawing each child in every frame.
    /// egui drag-only controls do not expose their axis to their parent.
    pub fn register_horizontal_child(&mut self, bounds: Rect) {
        if bounds.is_positive() && bounds.is_finite() {
            self.horizontal_children.push(bounds);
        }
    }

    fn select(&mut self, page: usize) {
        if self.target != page {
            self.target = page;
            self.navigating = true;
            self.reset_spring();
            // springAnimateToPage restarts from the actual offset at rest.
            self.velocity = 0.;
            self.drag = None;
            self.wheel = None;
        }
    }

    fn release(&mut self, speed: f32, width: f32) {
        self.target = if speed > FLING_THRESHOLD {
            self.position.ceil()
        } else if speed < -FLING_THRESHOLD {
            self.position.floor()
        } else {
            self.position.round()
        } as usize;
        self.reset_spring();
        let velocity = speed / width;
        self.velocity = if self.position == self.target as f32 || !velocity.is_finite() {
            0.
        } else {
            velocity
        };
    }

    fn reset_spring(&mut self) {
        self.spring_remainder_ns = 0;
        self.spring_residual = 0.;
    }

    fn step(&mut self, dt: f32, scale: f32, last: usize) {
        // FloatSpringSpec samples cumulative play time in whole milliseconds.
        // Carry the fraction forward instead of repeatedly truncating each dt.
        let ns = (f64::from(dt.clamp(0., 4.)) * 1e9).round() as u32 + self.spring_remainder_ns;
        self.spring_remainder_ns = ns % 1_000_000;
        let dt = (ns / 1_000_000) as f32 * 0.001;
        let dest = self.target as f32;
        let omega = (PAGER_STIFFNESS - DECAY * DECAY).sqrt();
        // animateToPage integrates displacement relative to the destination.
        // Retain the rounding error from adding a large page index. Otherwise
        // every small step can round to the very same position forever.
        let x = (self.position - dest) + self.spring_residual;
        let v = self.velocity;
        let envelope = (-DECAY * dt).exp();
        let (s, c) = (omega * dt).sin_cos();
        let relative = envelope * (x * c + (v + DECAY * x) * s / omega);
        self.position = dest + relative;
        self.spring_residual = relative - (self.position - dest);
        self.velocity = envelope * (v * c - (PAGER_STIFFNESS * x + DECAY * v) * s / omega);
        if self.position < 0. || self.position > last as f32 {
            self.position = self.position.clamp(0., last as f32);
            self.spring_residual = 0.;
            self.velocity = 0.;
        }
        if (self.position - dest).abs() * scale <= 0.5 && self.velocity.abs() * scale <= 31.25 {
            self.position = dest;
            self.spring_residual = 0.;
            self.velocity = 0.;
        }
    }

    // A cancelled user scroll settles without fling velocity. Before
    // horizontal slop, or after an explicit request superseded the gesture,
    // leave the programmatic destination and its spring alone.
    fn cancel_input(&mut self, width: f32) {
        let acquired = self.drag.take().is_some_and(|drag| drag.acquired);
        if self.wheel.take().is_some() || acquired {
            self.release(0., width);
        }
    }

    /// Returns whether this touch change belongs to the pager, including
    /// an End that crosses the slop without a preceding Move.
    fn touch(
        &mut self,
        e: &Event,
        rect: Rect,
        last: usize,
        cross_axis: bool,
        now: f64,
        slop: f32,
    ) -> bool {
        let Event::Touch {
            device_id,
            id,
            phase,
            pos,
            ..
        } = *e
        else {
            return false;
        };
        let finger = (device_id, id);
        let sign = self.direction();
        if phase == TouchPhase::Start {
            if !rect.contains(pos) {
                return false;
            }
            if let Some(drag) = &mut self.drag {
                if device_id == drag.id.0
                    && finger != drag.id
                    && !drag.other.iter().any(|(id, _)| *id == finger)
                {
                    drag.other.push((finger, pos));
                    return drag.acquired;
                }
            } else {
                self.cancel_input(rect.width());
                let mut history = GestureVelocity::default();
                history.add(now, pos.x);
                self.drag = Some(Drag {
                    id: finger,
                    other: Vec::new(),
                    last: pos,
                    accumulated: Vec2::ZERO,
                    acquired: false,
                    single_move_start: Some(now),
                    history,
                });
            }
            return false;
        }
        let Some(drag) = self.drag.as_mut() else {
            return false;
        };
        if drag.id != finger {
            if let Some(index) = drag.other.iter().position(|(id, _)| *id == finger) {
                if phase == TouchPhase::Move {
                    drag.other[index].1 = pos;
                } else {
                    drag.other.remove(index);
                }
                return drag.acquired;
            }
            return false;
        }
        if phase == TouchPhase::Cancel {
            let acquired = drag.acquired;
            self.cancel_input(rect.width());
            return acquired;
        }
        if phase == TouchPhase::End && !drag.other.is_empty() {
            // The primary pointer stream ends here, but raw Touch events
            // keep the other contacts alive. Preserve displacement, never
            // the spatial jump or the previous finger's velocity.
            (drag.id, drag.last) = drag.other.remove(0);
            drag.single_move_start = None;
            drag.history = GestureVelocity::default();
            drag.history.add(now, drag.last.x);
            return drag.acquired;
        }
        // Compose Desktop tracks DOWN and MOVE for the cross-axis drag.
        // UP only expires the fit. On reversal the fitted tangent can exceed
        // the last segment's speed and change which page wins the fling.
        let fitted = if cross_axis && phase == TouchPhase::End {
            drag.history.velocity_before_up(now)
        } else {
            None
        };
        drag.history.add(now, pos.x);
        let delta = pos - drag.last;
        if phase == TouchPhase::Move
            && (drag.acquired
                || drag.accumulated != Vec2::ZERO
                || delta.x == 0.
                || drag.single_move_start.is_some_and(|start| now <= start))
        {
            drag.single_move_start = None;
        }
        drag.last = pos;
        let mut dx = delta.x;
        if !drag.acquired {
            drag.accumulated += delta;
            let x = drag.accumulated.x.abs();
            let y = drag.accumulated.y.abs();
            let threshold = y * if cross_axis { 1. } else { 2. };
            if x > slop && x > threshold {
                drag.acquired = true;
                if cross_axis {
                    self.cross_axis_starts += 1;
                }
                dx = drag.accumulated.x - slop.copysign(drag.accumulated.x);
            } else if (y > slop && x < threshold) || phase == TouchPhase::End {
                self.drag = None;
                return false;
            } else {
                return false;
            }
        }
        self.navigating = false;
        self.velocity = 0.;
        self.position = (self.position + sign * dx / rect.width()).clamp(0., last as f32);
        if phase == TouchPhase::End {
            let speed = fitted.unwrap_or_else(|| {
                // Keep the sparse-input fallback for a single slop-crossing
                // move after the tracker's 40 ms gap and a stationary UP.
                match (drag.history.velocity(), drag.single_move_start) {
                    (Some(0.), Some(start)) if delta.x == 0. && now <= start + 0.100 => {
                        drag.accumulated.x / (now - start) as f32
                    }
                    (velocity, _) => velocity.unwrap_or_default(),
                }
            });
            self.drag = None;
            self.release(sign * speed, rect.width());
        }
        true
    }

    fn scroll(
        &mut self,
        input: &mut InputState,
        viewport: Rect,
        last: usize,
        os: egui::os::OperatingSystem,
        options: &egui::InputOptions,
    ) {
        let density = input.pixels_per_point();
        // Compose supplies the pager's measured IntSize, not the host window.
        let bounds = (viewport.size() * density).round();
        let width = bounds.x.max(1.) / density;
        let now = input.time;
        // The desktop adapter forwards precise PixelDelta as Point and
        // notched LineDelta as Line. Neither egui event includes PanEnd.
        if let Some(wheel) = &self.wheel {
            if wheel.duration > 0. {
                let t = ((now - wheel.last) / wheel.duration).clamp(0., 1.) as f32;
                self.position = egui::lerp(wheel.from..=wheel.to, t);
            }
            if now >= wheel.last + WHEEL_TIMEOUT.max(wheel.duration) {
                let speed = wheel
                    .history
                    .velocity()
                    .filter(|v| *v != 0.)
                    .unwrap_or(wheel.single_velocity);
                self.wheel = None;
                self.release(speed, width);
            }
        }
        // Never replay events after another pager has claimed this axis.
        if input.raw_scroll_delta.x == 0.
            || !input.raw_scroll_delta.is_finite()
            || input.pointer.any_down()
            || !input
                .pointer
                .hover_pos()
                .is_some_and(|p| viewport.contains(p))
        {
            return;
        }
        let Some(delta) = wheel::project(input, bounds, os, options) else {
            return;
        };
        let dx = self.direction() * delta.x;
        // A wheel animation keeps the first packet's precision classification.
        let smooth = self.wheel.as_ref().map_or(delta.smooth, |w| w.smooth);
        let base = self.wheel.as_ref().map_or(self.position, |w| w.to);
        let next = (base + dx / width).clamp(0., last as f32);
        if next == self.position && self.wheel.is_none() {
            return;
        }
        let distance = (next - self.position) * width;
        let duration = if smooth && distance.abs() > WHEEL_IMMEDIATE {
            self.position += WHEEL_IMMEDIATE.copysign(distance) / width;
            f64::from((distance.abs() - WHEEL_IMMEDIATE).round() / 1000.).min(WHEEL_MAX_DURATION)
        } else {
            0.
        };
        if duration == 0. {
            self.position = next;
        }
        self.navigating = false;
        self.velocity = 0.;
        let wheel = self.wheel.get_or_insert_with(|| Wheel {
            last: now,
            history: GestureVelocity::default(),
            single_velocity: 0.,
            smooth,
            from: self.position,
            to: next,
            duration,
        });
        wheel.last = now;
        wheel.from = self.position;
        wheel.to = next;
        wheel.duration = duration;
        wheel.history.add(now, next * width);
        // PagerNonTouchScroll uses the projected travel over 100 ms, capped
        // at 1 dp/ms. A single line need not reach the fling threshold.
        wheel.single_velocity = (dx / WHEEL_MAX_DURATION as f32).clamp(-1000., 1000.);
        // A diagonal event belongs to one axis only. Keep independent
        // vertical input for the child even if it arrived in the same batch.
        for axis in 0..=usize::from(delta.diagonal) {
            self.wheel_tail[axis] =
                delta.smooth || input.smooth_scroll_delta[axis] != input.raw_scroll_delta[axis];
            input.raw_scroll_delta[axis] = 0.;
            input.smooth_scroll_delta[axis] = 0.;
        }
    }

    fn consume_wheel_tail(&mut self, ctx: &Context) {
        let options = ctx.options(|o| o.input_options);
        ctx.input_mut(|input| {
            for (axis, tail) in self.wheel_tail.iter_mut().enumerate() {
                if !*tail {
                    continue;
                }
                // Fresh input must pass through normal hit testing, even if
                // another pager has already consumed its raw delta.
                if input.raw_scroll_delta[axis] != 0.
                    || input.events.iter().any(|event| {
                        matches!(event, Event::MouseWheel { delta, modifiers, .. }
                            if wheel::axes(*delta, *modifiers, &options)[axis] != 0.)
                    })
                {
                    *tail = false;
                    continue;
                }
                // A discarded layout can have a zero sample before another
                // residual arrives on the next frame.
                *tail = std::mem::take(&mut input.smooth_scroll_delta[axis]) != 0.
                    || input.stable_dt == 0.;
            }
        });
    }

    fn input(
        &mut self,
        ctx: &Context,
        viewport: Rect,
        last: usize,
        mode: Option<PagerGesture>,
        owner: Option<egui::LayerId>,
    ) {
        // The parent can still be sliding when an incoming child receives
        // a down. Touch deltas are already in screen space. Only a change in
        // measured extent, density or page bounds invalidates this gesture.
        let density = ctx.pixels_per_point();
        let geometry = ((viewport.size() * density).round(), density, last);
        let resized = self
            .viewport
            .replace(geometry)
            .is_some_and(|old| old != geometry);
        if resized && (self.drag.is_some() || self.wheel.is_some()) {
            self.drag = None;
            self.wheel = None;
            self.position = self.target as f32;
            self.velocity = 0.;
            self.reset_spring();
            return;
        }
        // Programmatic animations and idle pages have no contacts to
        // arbitrate. Avoid looking up modal layers and per-frame ownership.
        if self.drag.is_none()
            && self.wheel.is_none()
            && ctx.input(|i| {
                i.raw_scroll_delta.x == 0.
                    && !i.events.iter().any(|e| matches!(e, Event::Touch { .. }))
            })
        {
            return;
        }
        if mode.is_none()
            || last == 0
            || !viewport.is_finite()
            || !viewport.is_positive()
            || ctx.memory(|m| m.top_modal_layer().is_some_and(|top| Some(top) != owner))
            || egui::Popup::is_any_open(ctx)
        {
            self.cancel_input(viewport.width());
            return;
        }
        if ctx.input(|i| !i.focused) {
            // The host may deliver Cancel in the same frame as focus loss.
            self.cancel_input(viewport.width());
            return;
        }

        // A ScrollArea takes a drag-only response immediately on press.
        // Give click-and-drag controls (sliders, switches, text fields) the
        // first choice of axis, including on a fast press-release sequence.
        let child_drag = |id| {
            ctx.read_response(id)
                .is_some_and(|r| r.enabled() && r.sense.senses_drag() && r.sense.senses_click())
        };
        if ctx
            .dragged_id()
            .or_else(|| ctx.drag_stopped_id())
            .is_some_and(child_drag)
        {
            self.cancel_input(viewport.width());
            return;
        }
        let over_control = self.drag.is_none()
            && self.wheel.is_none()
            && ctx.input(|i| i.pointer.any_pressed() || i.raw_scroll_delta.x != 0.)
            && ctx
                .interaction_snapshot(|s| s.hovered.clone())
                .into_iter()
                .any(child_drag);
        let reserved = self.drag.is_none()
            && !self.horizontal_children.is_empty()
            && ctx.input(|i| {
                let inside = |p| self.horizontal_children.iter().any(|r| r.contains(p));
                i.events.iter().any(|e| {
                    matches!(e,
                    Event::Touch { phase: TouchPhase::Start, pos, .. } if inside(*pos))
                }) || (i.raw_scroll_delta.x != 0. && i.pointer.hover_pos().is_some_and(inside))
            });
        if over_control || reserved {
            self.cancel_input(viewport.width());
            return;
        }
        let options = ctx.options(|o| o.input_options);
        let slop = options.max_click_dist.max(0.);
        let os = ctx.os();
        // Raw touch events have no consumed flag in egui. Share ownership
        // only for this viewport and frame, so an outer pager updated first
        // can take over a contact without stealing unrelated touches.
        let key = egui::Id::new(("miuix.pager.contacts", ctx.viewport_id()));
        let frame = ctx.cumulative_frame_nr();
        let mut consumed = ctx
            .data_mut(|data| data.remove_temp::<(u64, Vec<bool>)>(key))
            .filter(|(n, _)| *n == frame)
            .map(|(_, changes)| changes)
            .unwrap_or_default();
        ctx.input_mut(|i| {
            // Other widgets may remove consumed key events between calls.
            // Number the touch changes alone to preserve their ordering.
            let mut touch_index = 0;
            for event in &i.events {
                // Focus can leave and return before a single redraw. Cancel
                // the old contact before a synthetic Up, while still allowing
                // a fresh down later in this same batch.
                if matches!(event, Event::WindowFocused(false)) {
                    self.cancel_input(viewport.width());
                    continue;
                }
                if !matches!(event, Event::Touch { .. }) {
                    continue;
                }
                let idx = touch_index;
                touch_index += 1;
                if consumed.get(idx) == Some(&true) {
                    if matches!((event, &self.drag),
                        (Event::Touch { device_id, id, .. }, Some(d)) if d.id == (*device_id, *id))
                    {
                        self.cancel_input(viewport.width());
                    }
                    continue;
                }
                if self.touch(
                    event,
                    viewport,
                    last,
                    mode == Some(PagerGesture::CrossAxis),
                    i.time,
                    slop,
                ) {
                    consumed.resize(i.events.len(), false);
                    consumed[idx] = true;
                }
            }
            if self.drag.is_none() {
                self.scroll(i, viewport, last, os, &options);
            }
        });
        if !consumed.is_empty() {
            ctx.data_mut(|data| data.insert_temp(key, (frame, consumed)));
        }
        if let Some(wheel) = &self.wheel {
            let (elapsed, predicted_dt) = ctx.input(|i| (i.time - wheel.last, i.predicted_dt));
            if elapsed < wheel.duration {
                ctx.request_repaint();
            } else {
                // egui subtracts one predicted frame. Sleep until the
                // wheel timeout, including the last fraction of a frame.
                let remaining = Duration::from_secs_f64((WHEEL_TIMEOUT - elapsed).max(0.));
                let prediction = Duration::try_from_secs_f32(predicted_dt).unwrap_or_default();
                ctx.request_repaint_after(remaining.saturating_add(prediction));
            }
        } else if self.is_dragging() && ctx.dragged_id().is_some() {
            ctx.stop_dragging();
        }
    }

    fn highlighted(&self) -> usize {
        if self.navigating {
            self.target
        } else {
            self.position.round() as usize
        }
    }

    /// Keep the highlighted tab in sync with manual scrolling. Feed the returned
    /// selection back on the next frame, replacing it when a tab is activated.
    /// Programmatic navigation highlights the destination throughout travel.
    pub fn update_selection(
        &mut self,
        ctx: &Context,
        selected: usize,
        count: usize,
        viewport: Rect,
        gesture: Option<PagerGesture>,
        snap: bool,
    ) -> usize {
        // Compare with the highlight BEFORE this frame's motion. Echoing the
        // nearest page back as a new target would cancel the drag or fling.
        // An explicit request can also navigate back to the old target.
        if self.requested.is_none() && selected != self.highlighted() {
            self.request_page(selected);
        }
        self.update(ctx, self.target, count, viewport, gesture, snap);
        self.highlighted()
    }

    /// Follow a selected tab, returning the destination after a possible swipe.
    /// Use [`Self::update_selection`] instead for a tab that tracks drag progress.
    /// The viewport excludes fixed navigation controls. `snap` affects
    /// commanded page changes, not gestures released between pages.
    pub fn update(
        &mut self,
        ctx: &Context,
        selected: usize,
        count: usize,
        viewport: Rect,
        gesture: Option<PagerGesture>,
        snap: bool,
    ) -> usize {
        self.update_owned((ctx, None), selected, count, viewport, gesture, snap)
    }

    /// Like [Self::update], but allow swipes inside the topmost modal when
    /// the pager belongs to that modal. Underlying layers remain blocked.
    pub fn update_in(
        &mut self,
        ui: &egui::Ui,
        selected: usize,
        count: usize,
        viewport: Rect,
        gesture: Option<PagerGesture>,
        snap: bool,
    ) -> usize {
        self.update_owned(
            (ui.ctx(), Some(ui.layer_id())),
            selected,
            count,
            viewport,
            gesture.filter(|_| ui.is_enabled()),
            snap,
        )
    }

    fn update_owned(
        &mut self,
        host: (&Context, Option<egui::LayerId>),
        selected: usize,
        count: usize,
        viewport: Rect,
        gesture: Option<PagerGesture>,
        snap: bool,
    ) -> usize {
        let (ctx, owner) = host;
        let last = count.saturating_sub(1);
        let selected = self.requested.take().unwrap_or(selected);
        self.select(selected.min(last));
        self.position = self.position.min(last as f32);
        let frame = ctx.cumulative_frame_nr();
        if self.wheel_tail != [false; 2]
            && (self.frame != Some(frame) || ctx.current_pass_index() > 0)
        {
            if self.frame.is_some_and(|last| frame.wrapping_sub(last) > 1) {
                self.wheel_tail = [false; 2];
            } else {
                self.consume_wheel_tail(ctx);
            }
        }
        if self.frame != Some(frame) {
            if self
                .frame
                .is_some_and(|last_frame| frame.wrapping_sub(last_frame) > 1)
            {
                // An omitted nested pager cannot observe UP, Cancel or the
                // wheel timeout while its parent is offscreen. Restore the
                // nearest selection without replaying that old fling.
                if self.is_dragging() {
                    self.target = self.position.round() as usize;
                    self.position = self.target as f32;
                    self.velocity = 0.;
                    self.reset_spring();
                }
                self.drag = None;
                self.wheel = None;
                self.horizontal_children.clear();
            }
            self.frame = Some(frame);
            self.cross_axis_starts = 0;
            self.input(ctx, viewport, last, gesture, owner);
            if !self.is_dragging() {
                // A wide rail snaps commanded page changes only. A touch
                // release still runs the paging spring in that layout.
                if (snap && self.navigating) || ctx.style().animation_time <= 0. {
                    self.position = self.target as f32;
                    self.velocity = 0.;
                    self.reset_spring();
                } else if self.position != self.target as f32 || self.velocity != 0. {
                    self.step(
                        ctx.input(|i| i.stable_dt),
                        (viewport.width() * ctx.pixels_per_point()).max(1.),
                        last,
                    );
                }
            }
        }
        // Keep only the children of the final layout. A discarded pass can
        // place a horizontal list where the final pass leaves a vertical one.
        self.horizontal_children.clear();
        if !self.is_dragging() {
            if self.position != self.target as f32 || self.velocity != 0. {
                ctx.request_repaint();
            } else {
                self.navigating = false;
            }
        }
        self.target
    }
}

/// Directional threshold for horizontal gestures inside vertically scrolling pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagerGesture {
    Horizontal,
    CrossAxis,
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Id, Modifiers, RawInput, Sense, Vec2, pos2, vec2};

    mod contracts;
    mod projection;
    mod selection;

    struct Scene {
        ctx: Context,
        pager: PagerState,
        viewport: Rect,
        child: Option<Sense>,
        modal: bool,
        popup: bool,
    }

    impl Scene {
        fn new() -> Self {
            Self {
                ctx: Context::default(),
                pager: PagerState::new(1),
                viewport: Rect::from_min_size(Pos2::ZERO, vec2(400., 800.)),
                child: None,
                modal: false,
                popup: false,
            }
        }

        fn frame(&mut self, time: f64, events: Vec<Event>) -> usize {
            let input = RawInput {
                time: Some(time),
                screen_rect: Some(self.viewport),
                events,
                ..Default::default()
            };
            let mut selected = self.pager.target;
            let _ = self.ctx.run(input, |ctx| {
                selected = self.pager.update(
                    ctx,
                    selected,
                    5,
                    self.viewport,
                    Some(PagerGesture::CrossAxis),
                    false,
                );
                if self.popup {
                    egui::Popup::open_id(ctx, Id::new("popup"));
                }
                if self.modal {
                    ctx.memory_mut(|m| {
                        m.set_modal_layer(egui::LayerId::new(
                            egui::Order::Foreground,
                            Id::new("modal"),
                        ))
                    });
                }
                if let Some(sense) = self.child {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.interact(ui.max_rect(), Id::new("child"), sense);
                    });
                }
            });
            selected
        }
    }

    // Mirror the primary-touch pointer stream from the desktop event adapter.
    fn finger(phase: TouchPhase, x: f32) -> Vec<Event> {
        let pos = pos2(x, 100.);
        let mut events = vec![
            Event::Touch {
                device_id: TouchDeviceId(1),
                id: TouchId(1),
                phase,
                pos,
                force: None,
            },
            Event::PointerMoved(pos),
        ];
        if phase != TouchPhase::Move {
            events.push(Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: phase == TouchPhase::Start,
                modifiers: Modifiers::NONE,
            });
            if phase != TouchPhase::Start {
                events.push(Event::PointerGone);
            }
        }
        events
    }

    fn wheel(delta: Vec2, unit: MouseWheelUnit, modifiers: Modifiers) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos2(150., 100.)),
            Event::MouseWheel {
                delta,
                unit,
                modifiers,
            },
        ]
    }

    #[test]
    fn fast_short_swipes_use_recent_velocity_in_both_directions() {
        for (end, release, target) in [(220., 0.08, 2), (370., 0.08, 0), (220., 0.35, 1)] {
            let mut scene = Scene::new();
            scene.frame(0., finger(TouchPhase::Start, 300.));
            scene.frame(0.05, finger(TouchPhase::Move, end));
            assert!(scene.pager.is_dragging());
            assert_eq!(scene.frame(release, finger(TouchPhase::End, end)), target);
            assert!(!scene.pager.is_dragging());
        }
    }

    #[test]
    fn a_sparse_swipe_cannot_revive_a_pause_or_overrule_braking() {
        for (moved, release, brake) in [
            (0.05, 0.095, false),
            (0.08, 0.11, false),
            (0.05, 0.08, true),
        ] {
            let mut s = Scene::new();
            s.frame(0., finger(TouchPhase::Start, 300.));
            s.frame(moved, finger(TouchPhase::Move, 220.));
            if brake {
                s.frame(0.065, finger(TouchPhase::Move, 220.));
            }
            assert_eq!(s.frame(release, finger(TouchPhase::End, 220.)), 1);
            assert!(!s.pager.is_dragging());
        }
    }

    #[test]
    fn trackpad_and_shift_wheel_settle_once_and_leave_vertical_scroll_alone() {
        let mut scene = Scene::new();
        scene.ctx.set_os(egui::os::OperatingSystem::Windows);
        let pad = |x, y| wheel(vec2(x, y), MouseWheelUnit::Point, Modifiers::NONE);
        scene.frame(0., pad(-2., -70.));
        assert_eq!(scene.pager.position(), 1.);
        assert_eq!(scene.ctx.input(|i| i.raw_scroll_delta.y), -70.);
        scene.frame(0.02, pad(-20., 0.));
        scene.frame(0.04, pad(-30., 0.));
        assert!((scene.pager.position() - 1.125).abs() < 0.001);
        assert!(scene.pager.is_dragging());
        assert_eq!(scene.frame(0.11, vec![]), 2);
        assert!(!scene.pager.is_dragging());
        assert_eq!(scene.frame(1., vec![]), 2);
        scene.frame(
            1.1,
            // A three-line Windows notch travels 60 points on this page.
            wheel(vec2(0., 3.), MouseWheelUnit::Line, Modifiers::SHIFT),
        );
        assert_eq!(scene.frame(1.2, vec![]), 1);
    }

    #[test]
    fn wheel_noise_below_half_a_physical_pixel_cannot_start_or_extend_a_gesture() {
        let mut s = Scene::new();
        s.ctx.set_pixels_per_point(2.);
        let pad = |x| wheel(vec2(x, 0.), MouseWheelUnit::Point, Modifiers::NONE);
        s.frame(0., vec![]);
        assert_eq!(s.ctx.pixels_per_point(), 2.);
        s.frame(0.01, pad(-0.24));
        assert_eq!(s.pager.position(), 1.);
        assert!(!s.pager.is_dragging());
        s.frame(0.02, pad(-0.25));
        assert!(s.pager.is_dragging());
        let position = s.pager.position();
        assert!(position > 1.);
        s.frame(0.06, pad(0.24));
        assert_eq!(s.pager.position(), position);
        s.frame(0.08, vec![]);
        assert!(!s.pager.is_dragging());
    }

    #[test]
    fn pending_trackpad_release_sleeps_until_the_timeout() {
        for predicted_dt in [1. / 30., 1. / 60., 1. / 144.] {
            let mut s = Scene::new();
            s.frame(
                0.,
                wheel(vec2(-2., 0.), MouseWheelUnit::Point, Modifiers::NONE),
            );
            let mut delay = |time| {
                let input = RawInput {
                    time: Some(time),
                    predicted_dt,
                    screen_rect: Some(s.viewport),
                    ..Default::default()
                };
                let out = s.ctx.run(input, |ctx| {
                    s.pager
                        .update(ctx, 1, 5, s.viewport, Some(PagerGesture::CrossAxis), false);
                });
                out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
            };
            for i in 1..=4 {
                delay(f64::from(i) * 0.005);
            }
            assert_eq!(delay(0.045), Duration::from_millis(5));
            assert_eq!(delay(0.050), Duration::ZERO);
            assert!(!s.pager.is_dragging());
        }
    }

    #[test]
    fn discarded_horizontal_child_does_not_steal_the_next_swipe() {
        let mut s = Scene::new();
        let mut passes = 0;
        let _ = s.ctx.run(
            RawInput {
                screen_rect: Some(s.viewport),
                time: Some(0.),
                ..Default::default()
            },
            |ctx| {
                s.pager
                    .update(ctx, 1, 5, s.viewport, Some(PagerGesture::CrossAxis), false);
                if passes == 0 {
                    s.pager.register_horizontal_child(s.viewport);
                    ctx.request_discard("child moved during layout");
                } else {
                    s.pager.register_horizontal_child(Rect::from_min_max(
                        pos2(0., 400.),
                        s.viewport.max,
                    ));
                }
                passes += 1;
            },
        );
        assert_eq!(passes, 2);
        s.frame(0.02, finger(TouchPhase::Start, 300.));
        s.frame(0.05, finger(TouchPhase::Move, 160.));
        assert!(s.pager.is_dragging());
    }

    #[test]
    fn rotation_cancels_touch_and_pending_trackpad_fling() {
        for touch in [true, false] {
            let mut scene = Scene::new();
            if touch {
                scene.frame(0., finger(TouchPhase::Start, 350.));
                scene.frame(0.04, finger(TouchPhase::Move, 65.));
            } else {
                scene.frame(
                    0.04,
                    wheel(vec2(-260., 0.), MouseWheelUnit::Point, Modifiers::NONE),
                );
            }
            assert!(scene.pager.is_dragging());
            scene.viewport = Rect::from_min_size(Pos2::ZERO, vec2(800., 400.));
            scene.frame(0.06, vec![]);
            assert!(!scene.pager.is_dragging());
            assert_eq!(scene.pager.position(), 1.);
            let events = if touch {
                finger(TouchPhase::End, 10.)
            } else {
                vec![]
            };
            assert_eq!(scene.frame(0.12, events), 1);
        }
    }

    #[test]
    fn popup_and_modal_block_page_content_gestures() {
        for modal in [false, true] {
            let mut scene = Scene::new();
            scene.modal = modal;
            scene.popup = !modal;
            scene.frame(0., vec![]);
            scene.frame(0.02, finger(TouchPhase::Start, 350.));
            scene.frame(0.04, finger(TouchPhase::Move, 70.));
            assert_eq!(scene.frame(0.06, finger(TouchPhase::End, 30.)), 1);
            scene.frame(
                0.08,
                wheel(vec2(-240., 0.), MouseWheelUnit::Point, Modifiers::NONE),
            );
            assert_eq!(scene.frame(0.2, vec![]), 1);
            assert_eq!(scene.pager.position(), 1.);
        }
    }

    #[test]
    fn slider_owns_touch_but_drag_only_scroll_area_yields_the_horizontal_axis() {
        for (sense, expected) in [(Sense::click_and_drag(), 1), (Sense::drag(), 2)] {
            let mut scene = Scene::new();
            scene.child = Some(sense);
            scene.frame(0., vec![]);
            scene.frame(0.02, finger(TouchPhase::Start, 350.));
            scene.frame(0.05, finger(TouchPhase::Move, 90.));
            assert_eq!(scene.pager.is_dragging(), expected == 2);
            assert_eq!(scene.frame(0.08, finger(TouchPhase::End, 20.)), expected);
        }
    }

    #[test]
    fn spring_samples_are_independent_of_frame_rate() {
        let mut p = PagerState::new(0);
        p.select(4);
        let mut q = p.clone();
        p.step(0.1, 720., 4);
        for _ in 0..10 {
            q.step(0.01, 720., 4);
        }
        assert!((p.position() - q.position()).abs() < 0.00001);
        let visible = p.visible_pages(5).collect::<Vec<_>>();
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[1].1 - visible[0].1, 1.);
        let at = p.position();
        p.select(0);
        assert_eq!(p.position(), at);
        for _ in 0..60 {
            p.step(1. / 60., 720., 4);
        }
        assert_eq!(p.position(), 0.);
        assert_eq!(p.visible_pages(5).count(), 1);
    }

    #[test]
    fn an_unrelated_finger_end_is_ignored_and_cancel_snaps_to_nearest_page() {
        let mut p = PagerState::new(1);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400., 800.));
        let touch = |id, phase, x, y| Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(id),
            phase,
            pos: pos2(x, y),
            force: None,
        };
        p.touch(
            &touch(1, TouchPhase::Start, 300., 100.),
            rect,
            4,
            true,
            0.,
            8.,
        );
        p.touch(
            &touch(1, TouchPhase::Move, 60., 105.),
            rect,
            4,
            true,
            0.02,
            8.,
        );
        assert!((p.position() - 1.58).abs() < 1e-5);
        p.touch(
            &touch(2, TouchPhase::End, 300., 100.),
            rect,
            4,
            true,
            0.04,
            8.,
        );
        assert!(p.is_dragging());
        p.touch(
            &touch(1, TouchPhase::Cancel, 60., 105.),
            rect,
            4,
            true,
            0.05,
            8.,
        );
        assert_eq!(p.target, 2);
        assert_eq!(p.velocity, 0.);
        assert!(!p.is_dragging());
        p.touch(
            &touch(3, TouchPhase::Start, 250., 90.),
            rect,
            4,
            true,
            0.1,
            8.,
        );
        p.touch(
            &touch(3, TouchPhase::End, 230., 520.),
            rect,
            4,
            true,
            0.2,
            8.,
        );
        assert_eq!(p.target, 2);
        assert!(!p.is_dragging());
    }
}
