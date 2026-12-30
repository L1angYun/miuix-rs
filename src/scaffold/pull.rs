// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/PullToRefresh.kt and utils/{Overscroll,SpringUtils}.kt (Apache-2.0).

use super::fling::event_time;
use super::{
    PointerButton, PullToRefreshState, RefreshState, Ui, damping, overscroll::ScrollInput,
};
use crate::haptic::{HapticFeedbackType, perform_haptic_feedback};
use crate::nav::GestureVelocity;
use egui::{Event, Id, Pos2};

// The child may keep more precision than the combined scroll offset. A
// host scroll, a range clamp or a scale change invalidates this sample.
#[derive(Clone, Copy, Debug)]
struct BodySample {
    pixels: f32,
    offset: f32,
    density: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Gesture {
    last: Pos2,
    // The first decisive motion locks the axis until UP, even if the
    // pointer later turns a corner or batches both motions into one pass.
    claimed: Option<bool>,
    touch_slop: f32,
    finger: bool,
    header: f32,
    body: Option<BodySample>,
    refresh: bool,
    // Keep finger distances while held. The inverse loses precision near
    // full stretch, so use it only when catching a running spring.
    pull: f32,
    edge: f32,
}

fn touch(offset: f32, range: f32) -> f32 {
    let t = (1. - 3. * f64::from(offset.abs()) / f64::from(range)).max(0.);
    offset.signum() * range * (1. - t.cbrt()) as f32
}

impl Gesture {
    fn drag_delta(&mut self, pointer: Pos2, axis: usize, free_pan: bool, scale: f32) -> f32 {
        // For a nested title subtract physical endpoints, not scaled deltas.
        let movement = pointer * scale - self.last * scale;
        let slop = self.touch_slop * scale;
        let mut delta = movement[axis];
        if self.claimed.is_none() && free_pan {
            // A canvas has one touch threshold along the drag vector, not
            // a second dead zone when the finger changes direction.
            let distance = movement.length();
            if distance <= slop {
                return 0.;
            }
            delta -= slop * (delta / distance);
            self.touch_slop = 0.;
            // Leave a returning spring alone until this axis actually moves.
            if delta == 0. {
                return 0.;
            }
            self.claimed = Some(true);
        } else if self.claimed.is_none() {
            // Compare total displacement from DOWN. High-rate touches can
            // report a tiny sideways wobble before the intended movement.
            let cross = movement[1 - axis].abs();
            // egui still accepts a click at exactly max_click_dist. Do not
            // start a fling when there is no post-slop movement to consume.
            if delta.abs() == cross || delta.abs().max(cross) <= slop {
                return 0.;
            }
            self.claimed = Some(delta.abs() > cross);
            // Compose TouchSlopDetector starts with the post-slop distance.
            delta -= slop.copysign(delta);
        }
        if self.claimed != Some(true) {
            return 0.;
        }
        self.last = pointer;
        delta
    }

    // LazyListState consumes through the first row, then TopAppBar reports
    // the difference of two Float heights. The outer modifier sees even a
    // negative rounding remainder, which can reverse the first spring step.
    fn return_to_title(&mut self, dy_px: f32, offset: &mut f32, density: f32, range: f32) {
        let title = self.header * density;
        let body = self
            .body
            .take()
            .filter(|s| s.offset == *offset && s.density == density)
            .map_or(*offset * density - title, |s| s.pixels);
        let next = body - dy_px;
        if next > 0.5 {
            *offset -= dy_px / density;
            self.body = Some(BodySample {
                pixels: next,
                offset: *offset,
                density,
            });
            return;
        }
        if body > 0. && next.abs() <= 0.5 {
            // The list keeps subpixel travel when its first row reaches 0.
            *offset = self.header;
            return;
        }
        let available = -next;
        let height = (title - available).max(0.);
        let residual = available - (title - height);
        *offset = height / density;
        self.edge = (residual / density).clamp(-range, range);
    }

    // Return the list's movement and the part still available at an edge.
    fn scroll(&self, mut delta: f32, offset: &mut f32, max: f32) -> (f32, f32) {
        // TopAppBar.onPreScroll consumes the entire last upward packet,
        // even when only part of it was needed to collapse the title.
        if self.finger && delta < 0. && *offset < self.header {
            delta = delta.max(*offset - self.header);
        }
        let next = (*offset - delta).clamp(0., max);
        let used = *offset - next;
        *offset = next;
        (used, delta - used)
    }

    fn shift(&mut self, mut delta: f32, offset: &mut f32, max: f32, range: f32, density: f32) {
        // An exposed header takes the entire reversing pre-scroll event.
        // Its signed offset can cross zero without scrolling the list twice.
        if self.pull > 0. && delta < 0. {
            self.pull = (self.pull + delta).clamp(-range, range);
            return;
        }
        if delta < 0. {
            self.pull = 0.;
        }
        // Overscroll.onPreScroll yields the whole reversal to the child
        // when the damped stretch is at most one physical pixel.
        if self.edge * delta < 0. && damping(self.edge.abs(), range) * density > 1. {
            let undo = delta.signum() * self.edge.abs().min(delta.abs());
            self.edge += undo;
            delta -= undo;
        }
        let (used, available) = self.scroll(delta, offset, max);
        // Newly appended rows can consume motion in the same direction as
        // the old stretch. Unwind that stale displacement as they scroll in.
        if self.edge * used > 0. {
            self.edge -= used.signum() * used.abs().min(self.edge.abs());
        }
        if available > 0. && *offset == 0. {
            if self.refresh {
                self.pull = (self.pull + available).min(range);
            } else {
                self.edge = (self.edge + available).min(range);
            }
        } else if available < 0. && *offset == max {
            self.edge = (self.edge + available).max(-range);
        }
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Edge {
    pub(super) offset: f32,
    velocity: f32,
    slow: bool,
    awaiting_frame: bool,
}

// SpringEngine integrates velocity before position, stops on crossing the
// target and chooses its period from the *initial* physical velocity.
pub(super) fn step(position: &mut f32, velocity: &mut f32, target: f32, dt: f32, slow: bool) {
    let dt = dt.clamp(0.001, 0.016);
    let omega = std::f32::consts::TAU / if slow { 0.55 } else { 0.4 };
    *velocity = *velocity * (1. - 2. * omega * dt) + omega * omega * (target - *position) * dt;
    let next = *position + *velocity * dt;
    *position = if (next - target) * (*position - target) < 0. {
        target
    } else {
        next
    };
}

impl Edge {
    pub(super) fn active(&self) -> bool {
        self.offset != 0. || self.velocity != 0.
    }

    // Overscroll.kt and OverscrollFactory.kt start a spring for velocity
    // or more than one pixel of stretch. Smaller stored offsets still need
    // cleanup and can determine the first post-fling step's direction.
    pub(super) fn rebounding(&self, density: f32) -> bool {
        self.velocity != 0. || self.offset.abs() * density > 1.
    }

    pub(super) fn start(&mut self, velocity: f32, density: f32) {
        self.velocity = velocity;
        self.slow = velocity.abs() * density > 5000.;
        self.awaiting_frame = false;
    }

    pub(super) fn start_after_touch_fling(&mut self, velocity: f32, density: f32) {
        self.start(velocity, density);
        // A touch decay reaches the edge inside a frame. SpringUtils.kt
        // starts its frame clock at the next callback, without stepping.
        self.awaiting_frame = true;
    }

    fn advance(&mut self, dt: f32, density: f32) {
        if !std::mem::take(&mut self.awaiting_frame) && self.active() {
            step(&mut self.offset, &mut self.velocity, 0., dt, self.slow);
            if self.offset.abs() * density < 1. {
                *self = Self::default();
            }
        }
    }

    fn during_touch_fling(&mut self, dt: f32, density: f32, returning_to_title: bool) {
        // A subpixel drag remainder is dormant until post-fling.
        // Stepping it now would erase its sign before contact.
        if returning_to_title && !self.rebounding(density) {
            return;
        }
        self.advance(dt, density);
    }
}

impl PullToRefreshState {
    pub(super) fn is_dragging(&self) -> bool {
        self.gesture
            .is_some_and(|gesture| gesture.claimed == Some(true))
    }

    pub(super) fn cancel_gesture(&mut self, ui: &Ui, id: Id) -> bool {
        if self.gesture.take().is_none() {
            return false;
        }
        ui.data_mut(|d| d.remove::<GestureVelocity>(id));
        true
    }

    fn release(&mut self, velocity: f32, density: f32, free_pan: bool) {
        // PullToRefresh.onPreFling checks the phase. A reversal can leave
        // a negative signed offset, but the header is already idle.
        if self.phase != RefreshState::Idle {
            return;
        }
        // onPreFling consumes all outward velocity, and only part of a
        // reversal. The remaining velocity belongs to the scrollable.
        self.velocity = velocity;
        if self.edge.offset.abs() * density > 1. {
            self.edge.start(velocity, density);
            self.velocity = if velocity * self.edge.offset < 0. {
                // OverscrollFactory passes this share to the child, whereas
                // the single-axis modifier consumes it during pre-fling.
                let share = velocity / 2.13333;
                if free_pan { share } else { velocity - share }
            } else {
                0.
            };
        }
    }

    // Return the velocity still available to nested post-fling at the edge.
    fn coast(&mut self, dt: f32, max: f32, density: f32) -> Option<f32> {
        const DECAY: f32 = 8.;
        const STOP: f32 = 3.;
        self.edge.advance(dt, density);
        let speed = self.velocity.abs();
        if speed <= STOP {
            self.velocity = 0.;
            return None;
        }
        // Integrate the exponential decay up to the earlier of the frame
        // end and the stop threshold. Using v * dt overtravels at low Hz
        // and can turn a near miss into a spurious boundary haptic.
        let next = (speed * (-DECAY * dt).exp()).max(STOP);
        let distance = (speed - next) / DECAY;
        self.haptic
            .on_pre_scroll(distance.copysign(self.velocity) * density);
        self.offset = self.offset.clamp(0., max);
        let boundary = if self.velocity > 0. { 0. } else { max };
        let available = (self.offset - boundary).abs();
        if distance > available {
            // For dv/dt = -k v the speed lost over distance x is k x.
            // Transfer only the remainder at contact, once, to the spring.
            let remaining = (speed - DECAY * available).copysign(self.velocity);
            self.offset = boundary;
            self.edge.start(remaining / 1.53333, density);
            self.velocity = 0.;
            return Some(remaining);
        }
        self.offset = (self.offset - distance.copysign(self.velocity)).clamp(0., max);
        self.velocity = if next > STOP {
            next.copysign(self.velocity)
        } else {
            0.
        };
        None
    }

    pub(super) fn update_scroll<const HORIZONTAL: bool>(
        &mut self,
        ui: &Ui,
        input: &ScrollInput,
        range: f32,
        trigger: Option<f32>,
    ) -> Option<f32> {
        if input.overscroll_disabled {
            // The modifier may disappear between layout passes, or while the
            // finger is held. Drop both the spring and its raw drag distance.
            self.edge = Edge::default();
            if let Some(gesture) = &mut self.gesture {
                gesture.edge = 0.;
            }
        }
        if !self.haptic.begin_frame(ui.ctx()) {
            return None;
        }
        self.coast_header_pass = None;
        let previous_padding = std::mem::take(&mut self.pending_header);
        let drag = &input.drag;
        let owner = input.id.with("drag");
        let axis = usize::from(!HORIZONTAL);
        if self.gesture.is_none()
            && self.phase == RefreshState::Idle
            && self.velocity == 0.
            && !self.edge.active()
            && !drag.drag_started()
        {
            return None;
        }
        let density = ui.pixels_per_point();
        let animate = ui.style().animation_time > 0.;
        let max = (self.content_extent - input.rect.size()[axis]).max(0.);
        let (now, dt, cancelled, pressed) = ui.input(|i| {
            (
                i.time,
                i.stable_dt.clamp(0., 0.05),
                !i.focused
                    || i.key_pressed(egui::Key::Escape)
                    || i.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            } | egui::Event::WindowFocused(false)
                        )
                    }),
                i.pointer.any_pressed(),
            )
        });
        let cancelled = cancelled
            || !ui.is_enabled()
            || input.locked()
            || (self.phase == RefreshState::Idle
                && self.gesture.is_none()
                && !ui.is_rect_visible(input.rect));
        let released = drag.drag_stopped_by(PointerButton::Primary);
        let was_armed = self.phase == RefreshState::ThresholdReached;
        let mut scroll_to = None;
        if !cancelled
            && (drag.dragged_by(PointerButton::Primary) || released)
            && drag.interact_pointer_pos().is_some()
        {
            let transform = ui.ctx().layer_transform_from_global(drag.layer_id);
            let local = |pos: Pos2| {
                let mut pos: Pos2 = transform.map_or(pos, |t| t * pos);
                pos[axis] *= input.direction;
                pos
            };
            if drag.drag_started()
                && let Some(pos) = ui.input(|i| i.pointer.press_origin())
            {
                // Mirror the pager's configured touch threshold. Grabbing a
                // moving list or a returning edge remains immediate.
                let finger = ui.input(|i| {
                    i.any_touches() || i.events.iter().any(|e| matches!(e, Event::Touch { .. }))
                });
                let touch_slop = if self.velocity == 0.
                    && !self.edge.active()
                    && self.drag_offset == 0.
                    && finger
                {
                    input.touch_slop.unwrap_or_else(|| {
                        ui.ctx().options(|o| o.input_options.max_click_dist.max(0.))
                    })
                } else {
                    0.
                };
                self.velocity = 0.;
                self.haptic.begin_fling(0.);
                self.spring_time = None;
                self.spring_velocity = 0.;
                self.gesture = Some(Gesture {
                    last: local(pos),
                    claimed: None,
                    touch_slop,
                    finger,
                    header: input.header,
                    body: self.spline.take().and_then(|fling| {
                        let pixels =
                            fling.interrupted_body_px(self.offset, input.header, density)?;
                        Some(BodySample {
                            pixels,
                            offset: self.offset,
                            density,
                        })
                    }),
                    refresh: trigger.is_some(),
                    pull: touch(self.drag_offset, range),
                    edge: touch(self.edge.offset, range),
                });
            }
            if let Some(gesture) = &mut self.gesture {
                self.offset = self.offset.clamp(0., max);
                // Nested pre-scroll consumes each reversal separately. Stop
                // at primary UP even when a hover move shares its input batch.
                let deciding = gesture.claimed.is_none();
                let finger = gesture.finger;
                if gesture.header != input.header {
                    gesture.body = None;
                }
                gesture.header = input.header;
                let nested_title = finger && gesture.header > 0. && !gesture.refresh;
                let scale = if nested_title { density } else { 1. };
                let old_header = self.offset.min(gesture.header);
                let first = if finger && drag.drag_started() {
                    ui.input(|i| i.pointer.press_start_time())
                        .map(|t| (event_time(t), gesture.last[axis]))
                } else {
                    None
                };
                let mut explicit_move = false;
                let sample = ui.input(|state| {
                    let mut sample =
                        (drag.drag_started() || released).then_some(gesture.last[axis]);
                    let mut started = !drag.drag_started() || !state.pointer.primary_pressed();
                    for event in &state.events {
                        let (pos, up) = match event {
                            Event::PointerButton {
                                button: PointerButton::Primary,
                                pressed: true,
                                ..
                            } => {
                                started = true;
                                continue;
                            }
                            Event::PointerMoved(pos) if started => {
                                explicit_move = true;
                                (*pos, false)
                            }
                            Event::PointerButton {
                                button: PointerButton::Primary,
                                pressed: false,
                                pos,
                                ..
                            } => (*pos, true),
                            _ => continue,
                        };
                        if pos.is_finite() {
                            let pos = local(pos);
                            let packet = gesture.drag_delta(pos, axis, input.free_pan, scale);
                            let delta = packet / scale;
                            if delta != 0. {
                                let returning = nested_title
                                    && delta > 0.
                                    && self.offset >= gesture.header
                                    && gesture.edge == 0.;
                                if returning {
                                    gesture.return_to_title(
                                        packet,
                                        &mut self.offset,
                                        density,
                                        range,
                                    );
                                    if input.overscroll_disabled {
                                        gesture.edge = 0.;
                                    }
                                } else {
                                    gesture.body = None;
                                    if input.overscroll_disabled {
                                        // A reversal in this same batch immediately moves the list.
                                        gesture.scroll(delta, &mut self.offset, max);
                                    } else {
                                        gesture.shift(delta, &mut self.offset, max, range, density);
                                    }
                                }
                            }
                            if !HORIZONTAL {
                                self.haptic.on_pre_scroll(delta * density);
                            }
                            sample = Some(pos[axis]);
                        }
                        if up {
                            break;
                        }
                    }
                    sample
                });
                // Track the owned contact through UP. egui can omit the
                // last touch position on PointerGone or include later hover.
                // A redraw without input is not a stationary touch sample.
                let velocity = if gesture.claimed == Some(false) {
                    // The other axis owns the rest of this contact.
                    if deciding {
                        ui.data_mut(|data| data.remove::<GestureVelocity>(owner));
                    }
                    0.
                } else if let Some(position) = sample {
                    ui.data_mut(|data| {
                        let samples = data.get_temp_mut_or_default::<GestureVelocity>(owner);
                        if drag.drag_started() {
                            *samples = GestureVelocity::default();
                            if let Some((t, y)) = first {
                                samples.add(t, y);
                            }
                        }
                        let time = if finger { event_time(now) } else { now };
                        if !finger || !released || explicit_move {
                            samples.add(time, position);
                        }
                        if released {
                            let velocity = if finger {
                                samples.touch_release(time, position, density)
                            } else {
                                samples.velocity().unwrap_or_default()
                            };
                            data.remove::<GestureVelocity>(owner);
                            velocity
                        } else {
                            0.
                        }
                    })
                } else {
                    0.
                };
                let claimed = gesture.claimed == Some(true);
                if claimed {
                    if finger {
                        self.pending_header = self.offset.min(gesture.header) - old_header;
                        if self.pending_header != 0. {
                            ui.ctx().request_repaint();
                        }
                    }
                    self.edge.velocity = 0.;
                    self.edge.offset = gesture.edge.signum() * damping(gesture.edge.abs(), range);
                    scroll_to = Some(self.offset);
                } else if animate && self.edge.active() {
                    // Overscroll.kt leaves a spring running until this axis
                    // receives motion. A nested list may own the whole drag.
                    self.edge.advance(dt, density);
                    if gesture.claimed.is_none() {
                        gesture.edge = touch(self.edge.offset, range);
                    }
                }
                if claimed && let Some(trigger) = trigger {
                    self.drag_offset = gesture.pull.signum() * damping(gesture.pull.abs(), range);
                    self.phase = if self.drag_offset <= 0. {
                        RefreshState::Idle
                    } else if self.drag_offset >= trigger {
                        RefreshState::ThresholdReached
                    } else {
                        RefreshState::Pulling
                    };
                    if self.phase == RefreshState::ThresholdReached && !was_armed {
                        perform_haptic_feedback(
                            ui.ctx(),
                            owner,
                            HapticFeedbackType::GestureThresholdActivate,
                        );
                    }
                }
                if released {
                    self.gesture = None;
                    if animate && claimed {
                        self.release(velocity, density, input.free_pan);
                        if input.overscroll_disabled
                            && ((self.offset == 0. && self.velocity > 0.)
                                || (self.offset == max && self.velocity < 0.))
                        {
                            self.velocity = 0.;
                        }
                        self.spline = None;
                        if finger {
                            self.launch_touch(now, input.header, previous_padding, density);
                        }
                        // The optional vertical list haptic is separate
                        // from the theme's two-axis overscroll effect.
                        if !HORIZONTAL && !input.free_pan {
                            self.haptic.begin_fling(self.velocity);
                        }
                    }
                }
            }
        } else {
            // A missing pointer is a cancellation, never an armed release.
            if (self.cancel_gesture(ui, owner) || cancelled)
                && self.phase == RefreshState::ThresholdReached
            {
                self.phase = RefreshState::Pulling;
                self.spring_velocity = 0.;
            }
            if pressed && ui.rect_contains_pointer(input.rect) {
                self.velocity = 0.;
                self.haptic.begin_fling(0.);
            }
            let wheel_here = self.velocity != 0.
                && ui.input(|i| i.smooth_scroll_delta[axis] != 0.)
                && ui.rect_contains_pointer(input.rect);
            if animate && !cancelled && wheel_here {
                // Wait for child controls to consume their wheel input.
                self.edge.advance(dt, density);
            } else if animate && !cancelled {
                let moving = self.velocity != 0.;
                let remaining = if moving && self.spline.is_some() {
                    self.edge.during_touch_fling(
                        dt,
                        density,
                        input.header > 0. && self.velocity > 0.,
                    );
                    let impact = self.coast_touch(now, max, density, input.header);
                    // A hit may already have dropped the spline. Keep the
                    // layout sample separate from the motion and snap state.
                    if self.pending_header < 0. && (self.spline.is_some() || impact.is_some()) {
                        self.coast_header_pass = Some(ui.ctx().cumulative_pass_nr());
                    }
                    impact
                } else {
                    self.coast(dt, max, density)
                };
                // Both mouse and touch decay transfer impact velocity to the
                // edge. Discard that transfer before scheduling or painting.
                if input.overscroll_disabled && remaining.is_some() {
                    self.edge = Edge::default();
                }
                if moving {
                    scroll_to = Some(self.offset);
                }
                if !HORIZONTAL
                    && !input.free_pan
                    && let Some(velocity) = remaining
                {
                    self.haptic.finish_overscroll(ui.ctx(), owner, velocity);
                }
            }
        }
        if !self.is_dragging() {
            self.drag_offset = self.drag_offset.max(0.);
            if cancelled || !animate {
                self.velocity = 0.;
                self.edge = Edge::default();
            } else if self.velocity != 0. || self.edge.active() || self.pending_header != 0. {
                ui.ctx().request_repaint();
            }
        }
        scroll_to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subpixel_offset_needs_cleanup_but_velocity_starts_a_rebound() {
        let mut edge = Edge {
            offset: 0.5,
            ..Default::default()
        };
        assert!(edge.active());
        assert!(!edge.rebounding(2.));
        assert!(edge.rebounding(3.));
        edge.start_after_touch_fling(-100., 2.);
        assert!(edge.rebounding(2.));
    }

    #[test]
    fn a_held_finger_uses_the_current_scroll_target_and_scale() {
        let mut gesture = Gesture {
            last: Pos2::ZERO,
            claimed: Some(true),
            touch_slop: 0.,
            finger: true,
            header: 74.,
            body: None,
            refresh: false,
            pull: 0.,
            edge: 0.,
        };
        let mut offset = 94.;
        gesture.return_to_title(15., &mut offset, 1., 600.);
        assert_eq!(offset, 79.);
        // Five body pixels remain. A host jump or zoom between events
        // must replace that distance before applying the next six pixels.
        for (mut target, density, expected) in [
            (79., 1., 73.),
            (374., 1., 368.),
            (79., 2., 76.),
            (75., 1., 69.),
        ] {
            let mut held = gesture;
            held.return_to_title(6., &mut target, density, 600.);
            assert_eq!(target, expected);
            assert_eq!(held.edge, 0.);
        }
    }

    #[test]
    fn signed_title_remainder_survives_until_the_first_post_fling_step() {
        // Instrumented Home trace. The first decay has left 35 pixels of
        // body scroll with +0.18410873 pending, independent of title height.
        let density = 1.75;
        let header = 74. / density;
        let body = 35. - 0.184_108_73;
        let range = 1563. / density;
        for (shift, height, residual) in [
            (8., 64.815_89, -2_f32.powi(-18)),
            (9., 63.815_89, 0.),
            (11., 62., 0.),
        ] {
            let mut offset = (74. + body) / density;
            let mut gesture = Gesture {
                last: egui::pos2(0., (703.35 - shift) / density),
                claimed: None,
                touch_slop: 0.,
                finger: true,
                header,
                body: Some(BodySample {
                    pixels: body,
                    offset,
                    density,
                }),
                refresh: false,
                pull: 0.,
                edge: 0.,
            };
            for y in [715.35, 727.35, 739.35] {
                let dy = gesture.drag_delta(egui::pos2(0., y / density), 1, false, density);
                gesture.return_to_title(dy, &mut offset, density, range);
            }
            assert_eq!(offset, height / density);
            assert_eq!(gesture.edge, residual / density);

            let mut state = PullToRefreshState {
                offset,
                ..Default::default()
            };
            state.edge.offset = gesture.edge.signum() * damping(gesture.edge.abs(), range);
            state.release(771.32 / density, density, false);
            state.launch_touch(0., header, 0., density);
            for frame in 1..=20 {
                state.edge.during_touch_fling(0.016, density, true);
                if state
                    .coast_touch(f64::from(frame) / 60., 600., density, header)
                    .is_some()
                {
                    break;
                }
            }
            assert!(state.edge.velocity > 0.);
            state.edge.advance(0.016, density);
            state.edge.advance(0.016, density);
            assert_eq!(state.edge.offset > 0., residual == 0.);
            assert_eq!(state.edge.active(), residual == 0.);
        }
    }

    #[test]
    fn a_touch_impact_waits_for_the_first_spring_frame() {
        // Home edge trace: release at f20, contact at f27. Measure
        // the elastic layer separately from the app bar's padding.
        let density = 1.75;
        let velocity = 841.85 / density;
        let mut state = PullToRefreshState {
            offset: 67. / density,
            velocity,
            spline: crate::scaffold::fling::Spline::launch(20. / 60., velocity),
            ..Default::default()
        };
        for frame in 21..27 {
            assert_eq!(
                state.coast_touch(frame as f64 / 60., 600., density, 74. / density),
                None
            );
        }
        assert!(
            state
                .coast_touch(27. / 60., 600., density, 74. / density)
                .is_some()
        );
        assert_eq!(state.offset, 0.);
        assert!(state.edge.active());
        for px in [0., 2., 3., 3., 3., 2., 2., 2., 2., 1., 1., 1., 0.] {
            state.edge.advance(1. / 60., density);
            assert_eq!((state.edge.offset * density).round_ties_even(), px);
        }
        assert!(!state.edge.active());
    }

    #[test]
    fn a_free_pan_passes_the_attenuated_reversal_to_the_content() {
        let mut state = PullToRefreshState::default();
        state.edge.offset = -40.;
        state.release(1200., 2., true);
        assert_eq!(state.velocity, 1200. / 2.13333);
        assert_eq!(state.edge.velocity, 1200.);
    }

    #[test]
    fn release_and_reversal_preserve_only_unconsumed_velocity() {
        let mut state = PullToRefreshState::default();
        state.edge.offset = -40.;
        state.release(-3000., 2., false);
        assert!(state.edge.slow);
        assert_eq!(state.velocity, 0.);
        assert_eq!(state.edge.velocity, -3000.);
        state.release(1200., 2., false);
        assert!(!state.edge.slow);
        assert_eq!(state.edge.velocity, 1200.);
        assert!((state.velocity - (1200. - 1200. / 2.13333)).abs() < 0.001);
        for _ in 0..80 {
            state.edge.advance(0.016, 2.);
            assert!(state.edge.offset <= 0.);
        }
        assert_eq!(state.edge.offset, 0.);
        assert_eq!(state.edge.velocity, 0.);
    }

    #[test]
    fn either_fling_boundary_stops_the_list_and_settles_without_a_refresh() {
        for (start, velocity, end) in [(2., 1000., 0.), (98., -1000., 100.)] {
            let mut state = PullToRefreshState {
                offset: start,
                velocity,
                ..Default::default()
            };
            let remaining = velocity.signum() * (1000. - 8. * 2.);
            assert_eq!(state.coast(0.016, 100., 1.), Some(remaining));
            assert_eq!(state.offset, end);
            assert_eq!(state.velocity, 0.);
            assert_eq!(state.edge.velocity, remaining / 1.53333);
            assert_eq!(state.coast(0.016, 100., 1.), None);
            assert!(state.edge.offset * velocity > 0.);
            for _ in 0..80 {
                assert_eq!(state.coast(0.016, 100., 1.), None);
            }
            assert_eq!(state.offset, end);
            assert_eq!(state.edge.offset, 0.);
            assert_eq!(state.edge.velocity, 0.);
            assert_eq!(state.phase, RefreshState::Idle);
        }
    }

    #[test]
    fn fling_range_and_boundary_velocity_are_independent_of_frame_rate() {
        for hz in [30, 60, 90, 120, 144, 240] {
            for direction in [-1., 1.] {
                for range in [100., 128.] {
                    let mut state = PullToRefreshState {
                        offset: if direction > 0. { range } else { 0. },
                        velocity: direction * 1000.,
                        ..Default::default()
                    };
                    let impacts: Vec<_> = (0..hz)
                        .filter_map(|_| state.coast(1. / hz as f32, range, 1.))
                        .collect();
                    let distance = if direction > 0. {
                        range - state.offset
                    } else {
                        state.offset
                    };
                    assert_eq!(state.velocity, 0.);
                    if range == 100. {
                        assert_eq!(distance, range);
                        assert_eq!(impacts.len(), 1);
                        assert!((impacts[0] - direction * 200.).abs() < 0.002);
                    } else {
                        assert!(impacts.is_empty());
                        assert!((distance - (1000. - 3.) / 8.).abs() < 0.001);
                    }
                }
            }
        }
    }

    #[test]
    fn regrab_unwinds_raw_stretch_before_scrolling_and_after_growth() {
        let mut gesture = Gesture {
            last: Pos2::ZERO,
            claimed: Some(true),
            touch_slop: 0.,
            finger: false,
            header: 0.,
            body: None,
            refresh: true,
            edge: touch(-damping(60., 600.), 600.),
            pull: 0.,
        };
        let mut offset = 80.;
        gesture.shift(40., &mut offset, 80., 600., 1.);
        assert_eq!(offset, 80.);
        assert!((gesture.edge + 20.).abs() < 0.001);
        gesture.shift(30., &mut offset, 80., 600., 1.);
        assert!((offset - 70.).abs() < 0.001);
        assert_eq!(gesture.edge, 0.);
        gesture.shift(-1000., &mut offset, 80., 600., 1.);
        assert_eq!(gesture.edge, -600.);
        gesture.shift(50., &mut offset, 80., 600., 1.);
        assert_eq!(gesture.edge, -550.);
        gesture.shift(-100., &mut offset, 200., 600., 1.);
        assert_eq!(offset, 180.);
        assert_eq!(gesture.edge, -450.);
    }

    #[test]
    fn reversal_reclaims_only_stretch_over_one_physical_pixel() {
        for (density, expected) in [(1., 70.), (2., 70.75)] {
            let mut gesture = Gesture {
                last: Pos2::ZERO,
                claimed: Some(true),
                touch_slop: 0.,
                finger: false,
                header: 0.,
                body: None,
                refresh: false,
                edge: -0.75,
                pull: 0.,
            };
            let mut offset = 80.;
            gesture.shift(10., &mut offset, 80., 600., density);
            assert_eq!(offset, expected);
        }
    }
}

#[cfg(test)]
mod input_tests;
