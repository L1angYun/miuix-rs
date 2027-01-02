// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from utils/Pressable.kt (Apache-2.0).

use super::PressInput;
use egui::{Color32, Id, PointerButton, Pos2, Response, ViewportId, WidgetInfo};
use std::time::Duration;

/// The original down, reused by the matching release or cancellation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressOrigin {
    pub widget: Id,
    /// Position in points relative to the widget's top-left corner.
    pub position: Pos2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PressInteraction {
    Press(PressOrigin),
    Release(PressOrigin),
    Cancel(PressOrigin),
}

#[derive(Debug)]
struct Active {
    origin: PressOrigin,
    down: Option<Pos2>,
    deadline: Option<f64>,
    awaiting_capture: bool,
}

// Modifier.pressable only produces press interactions. Keep this tint
// separate from any click, focus or hover indication owned by the widget.
#[derive(Debug)]
struct PressTint {
    target: (ViewportId, Id),
    frame: u64,
    release: Option<f64>,
    alpha: f32,
    velocity: f32,
}

/// Observe primary pointer presses without consuming input or changing
/// the target's click, keyboard or accessibility behavior. Keep one observer
/// per target. By default the press is delayed by 150 ms to allow scrolling.
///
/// ```
/// # fn example(ui: &mut egui::Ui, press: &mut miuix::Pressable, visible: bool,
/// #            events: &mut Vec<miuix::PressInteraction>) {
/// let hit = visible.then(|| ui.button("Preview"));
/// press.observe(hit.as_ref(), |event| events.push(event));
/// if press.is_pressed() {
///     ui.label("Holding");
/// }
/// # }
/// ```
#[derive(Debug)]
pub struct Pressable {
    delay: Duration,
    last: Option<(ViewportId, u64)>,
    active: Option<Active>,
    indication_style: Option<crate::MiuixIndication>,
    tint: Option<PressTint>,
}

impl Default for Pressable {
    fn default() -> Self {
        Self::new()
    }
}

impl Pressable {
    pub const fn new() -> Self {
        Self {
            delay: Duration::from_millis(150),
            last: None,
            active: None,
            indication_style: None,
            tint: None,
        }
    }

    /// Use `Duration::ZERO` for immediate feedback, as on cards.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// Opt into a press tint. Pass `None` (the default) to turn it off.
    /// Only the style's color and press alpha apply to this pointer observer.
    /// Read [Self::indication_color] after [Self::observe] to paint it behind
    /// the target's content, clipped to the target's shape.
    ///
    /// ```
    /// # fn example(ui: &mut egui::Ui) {
    /// // Keep this observer across frames.
    /// let mut press = miuix::Pressable::new().indication_style(miuix::MiuixIndication::default());
    /// let (rect, hit) = ui.allocate_exact_size(egui::vec2(96., 40.), egui::Sense::click());
    /// press.observe(Some(&hit), |_| {});
    /// ui.painter().rect_filled(rect, 12., press.indication_color());
    /// # }
    /// ```
    pub fn indication_style(mut self, style: impl Into<Option<crate::MiuixIndication>>) -> Self {
        self.indication_style = style.into();
        if self.indication_style.is_none() {
            self.tint = None;
        }
        self
    }

    /// A successful release holds the tint for 200 ms. A cancelled press
    /// starts fading immediately. This does not extend [Self::is_pressed].
    pub fn indication_color(&self) -> Color32 {
        match (self.indication_style, &self.tint) {
            (Some(style), Some(tint)) => style.color.gamma_multiply(tint.alpha.clamp(0., 1.)),
            _ => Color32::TRANSPARENT,
        }
    }

    /// True from the first emitted press until its matching end event.
    pub fn is_pressed(&self) -> bool {
        self.active.as_ref().is_some_and(|s| s.deadline.is_none())
    }

    fn cancel(&mut self, emit: &mut impl FnMut(PressInteraction)) {
        if let Some(s) = self.active.take()
            && s.deadline.is_none()
        {
            emit(PressInteraction::Cancel(s.origin));
        }
    }

    /// Call each frame with a click-sensing response, or `None` on removal.
    /// A quick tap emits Press and Release together, including each tap of
    /// a double click on the same widget. A cancelled pending press emits
    /// nothing. Notifications run outside egui's context locks.
    pub fn observe(&mut self, hit: Option<&Response>, mut emit: impl FnMut(PressInteraction)) {
        let mut released = false;
        self.observe_pointer(hit, |event| {
            released = matches!(event, PressInteraction::Release(_));
            emit(event);
        });
        if let Some(style) = self.indication_style {
            self.update_tint(hit, released, style.press_alpha);
        }
    }

    fn update_tint(&mut self, hit: Option<&Response>, released: bool, alpha: f32) {
        let pressed = self.is_pressed();
        if !pressed && !released && self.tint.is_none() {
            return;
        }
        let Some(hit) = hit.filter(|h| h.enabled() && h.sense.senses_click()) else {
            self.tint = None;
            return;
        };
        let ctx = &hit.ctx;
        let target = (ctx.viewport_id(), hit.id);
        let frame = ctx.cumulative_frame_nr();
        if self
            .tint
            .as_ref()
            .is_some_and(|t| t.target != target || frame.wrapping_sub(t.frame) > 1)
        {
            self.tint = None;
        }
        let tint = self.tint.get_or_insert(PressTint {
            target,
            frame: frame.wrapping_sub(1),
            release: None,
            alpha: 0.,
            velocity: 0.,
        });
        if tint.frame == frame {
            return;
        }
        tint.frame = frame;
        let (now, dt) = ctx.input(|i| (i.time, i.stable_dt));
        if pressed {
            tint.release = None;
        } else if released {
            tint.release = Some(now + 0.2);
        }
        if let Some(end) = tint.release {
            if let Ok(wait) = Duration::try_from_secs_f64(end - now)
                && !wait.is_zero()
            {
                ctx.request_repaint_after(wait);
            } else {
                tint.release = None;
            }
        }
        let active = pressed || tint.release.is_some();
        let goal = if active && !alpha.is_nan() {
            alpha.clamp(0., 1.)
        } else {
            0.
        };
        if ctx.style().animation_time <= 0. {
            tint.alpha = goal;
            tint.velocity = 0.;
        } else if tint.alpha != goal || tint.velocity != 0. {
            let response = if active { 0.15 } else { 0.30 };
            let spec = crate::easing::folme_spring::<f32>(0.99, response, None);
            let mut motion = super::Motion::default();
            motion.position.x = tint.alpha;
            motion.velocity.x = tint.velocity;
            motion.advance(egui::vec2(goal, 0.), dt, spec.damping_ratio, spec.stiffness);
            tint.alpha = motion.position.x;
            tint.velocity = motion.velocity.x;
        }
        if tint.alpha != goal || tint.velocity != 0. {
            ctx.request_repaint();
        } else if !active {
            self.tint = None;
        }
    }

    fn observe_pointer(&mut self, hit: Option<&Response>, mut emit: impl FnMut(PressInteraction)) {
        let Some(hit) = hit else {
            self.cancel(&mut emit);
            return;
        };
        let clicked = hit.clicked_by(PointerButton::Primary);
        let ctx = &hit.ctx;
        let repressed = hit.contains_pointer()
            && !hit.is_pointer_button_down_on()
            && ctx.input(|i| {
                i.pointer.primary_down()
                    && i.pointer.primary_pressed()
                    && i.pointer.primary_released()
                    && i.pointer.latest_pos().is_some()
                    && i.pointer.could_any_button_be_click()
            });
        if self.active.is_none() && !hit.is_pointer_button_down_on() && !clicked && !repressed {
            return;
        }
        let stamp = (ctx.viewport_id(), ctx.cumulative_frame_nr());
        let previous = self.last.replace(stamp);
        if !hit.enabled()
            || !hit.sense.senses_click()
            || !hit.interact_rect.is_positive()
            || !ctx.memory(|m| m.allows_interaction(hit.layer_id))
        {
            self.cancel(&mut emit);
            return;
        }
        if previous
            .is_some_and(|(view, frame)| view != stamp.0 || stamp.1.saturating_sub(frame) > 1)
            || self
                .active
                .as_ref()
                .is_some_and(|s| s.origin.widget != hit.id)
        {
            self.cancel(&mut emit);
        }
        // A discarded layout pass must not replay a tap or restart a drag.
        if previous == Some(stamp) {
            return;
        }
        let input = PressInput::read(hit);
        if input.pointer_cancelled || hit.dragged() || hit.drag_stopped() {
            self.cancel(&mut emit);
            return;
        }
        if let Some(active) = &mut self.active
            && active.awaiting_capture
        {
            // Only the new capture owner may publish this press. A release
            // before the repaint can confirm ownership with a click instead.
            if clicked
                || hit.long_touched()
                || hit.is_pointer_button_down_on()
                || ctx
                    .read_response(hit.id)
                    .is_some_and(|r| r.is_pointer_button_down_on())
            {
                active.awaiting_capture = false;
            } else {
                self.active = None;
            }
        }
        let (now, down, released, moved) = ctx.input(|i| {
            (
                i.time,
                i.pointer.press_origin(),
                i.pointer.primary_released(),
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::PointerMoved(_))),
            )
        });
        // A release and the next press can share one input batch. egui has
        // just one clicked flag and clears the down flag on any release.
        let from =
            if released && (input.pointer_start.is_some() || repressed && self.active.is_some()) {
                self.finish_earlier_taps(hit, &mut emit)
            } else if repressed {
                // The previous release belonged to a different observer.
                ctx.input(|i| {
                    i.events
                        .iter()
                        .rposition(|e| {
                            matches!(
                                e,
                                egui::Event::PointerButton {
                                    button: PointerButton::Primary,
                                    pressed: true,
                                    ..
                                }
                            )
                        })
                        .unwrap_or(0)
                })
            } else {
                0
            };
        // A drag-capable parent and its clickable child can both report
        // pointer-down. Use the actual targets at the new down, after any
        // earlier taps in this batch and before the pointer can move away.
        if hit.sense.senses_drag()
            && (input.pointer_start.is_some() || repressed)
            && ctx.viewport(|v| {
                v.hits.drag.is_some_and(|w| w.id == hit.id)
                    && v.hits.click.is_some_and(|w| w.id != hit.id)
            })
        {
            self.cancel(&mut emit);
            return;
        }
        // The clicked ID belongs to the previous release, while several
        // overlapping controls may contain the new down. Wait for egui to
        // expose the capture on the next frame before notifying either one.
        let awaiting_capture = repressed && (!clicked || Self::overlaps_click_target(hit));
        let start = if awaiting_capture {
            down.map(|p| Self::local_pos(hit, p))
        } else {
            input.pointer_start
        };
        if (from != 0 || awaiting_capture) && start.is_none_or(|p| !Self::valid_start(hit, p)) {
            return;
        }
        let up = released
            && !repressed
            && Self::valid_release(hit, self.active.as_ref().and_then(|s| s.down), from);
        let held = hit.contains_pointer() && (input.pointer_down || repressed);
        if (moved && Self::mouse_left_while_down(hit, self.active.is_some(), from)) || !(up || held)
        {
            self.cancel(&mut emit);
            return;
        }
        if let Some(pos) = start {
            self.cancel(&mut emit);
            self.active = Some(Active {
                origin: PressOrigin {
                    widget: hit.id,
                    position: pos - hit.rect.min.to_vec2(),
                },
                down,
                deadline: Some(now + self.delay.as_secs_f64()),
                awaiting_capture,
            });
            if awaiting_capture {
                ctx.request_repaint();
                return;
            }
        }
        let Some(s) = &mut self.active else { return };
        if let Some(end) = s.deadline {
            if !up && end > now {
                // Floating-point addition can leave a sub-nanosecond
                // remainder at the exact deadline. Never wait another frame
                // for a duration that rounds to zero.
                let wait = Duration::try_from_secs_f64(end - now).unwrap_or(self.delay);
                if !wait.is_zero() {
                    ctx.request_repaint_after(wait);
                    return;
                }
            }
            s.deadline = None;
            emit(PressInteraction::Press(s.origin));
        }
        if up {
            let origin = s.origin;
            self.active = None;
            emit(PressInteraction::Release(origin));
        }
    }

    fn overlaps_click_target(hit: &Response) -> bool {
        // read_response needs its own context lock.
        let under_pointer = hit.ctx.interaction_snapshot(|s| s.contains_pointer.clone());
        under_pointer.into_iter().any(|id| {
            id != hit.id
                && hit
                    .ctx
                    .read_response(id)
                    .is_some_and(|other| other.enabled() && other.sense.senses_click())
        })
    }

    fn local_pos(hit: &Response, global: Pos2) -> Pos2 {
        hit.ctx
            .layer_transform_from_global(hit.layer_id)
            .map_or(global, |t| t * global)
    }

    fn valid_start(hit: &Response, local: Pos2) -> bool {
        // egui expands small targets. Outside the exact bounds we can only
        // confirm a sample at the host's current interaction point. During
        // a capture handoff the new response may not have a position yet.
        hit.interact_rect.contains(local)
            || (hit.contains_pointer()
                && hit
                    .ctx
                    .pointer_interact_pos()
                    .is_some_and(|p| Self::local_pos(hit, p) == local))
    }

    // Process only complete gestures preceding another down. The final
    // gesture keeps the ordinary delay, capture and release path above.
    fn finish_earlier_taps(
        &mut self,
        hit: &Response,
        emit: &mut impl FnMut(PressInteraction),
    ) -> usize {
        let mut from = 0;
        while let Some((next, start)) = hit.ctx.input(|input| {
            let mut start = None;
            let mut released = false;
            for (index, event) in input.events.iter().enumerate().skip(from) {
                if let egui::Event::PointerButton {
                    button: PointerButton::Primary,
                    pressed,
                    pos,
                    ..
                } = event
                {
                    if !pressed {
                        released = true;
                    } else if released {
                        return Some((index, start));
                    } else {
                        start = Some(*pos);
                    }
                }
            }
            None
        }) {
            let first = std::mem::replace(&mut from, next);
            let (origin, down, published) = if let Some(pos) = start {
                self.cancel(emit);
                let local = Self::local_pos(hit, pos);
                if !Self::valid_start(hit, local) {
                    continue;
                }
                let origin = PressOrigin {
                    widget: hit.id,
                    position: local - hit.rect.min.to_vec2(),
                };
                (origin, None, false)
            } else if let Some(active) = self.active.take() {
                (active.origin, active.down, active.deadline.is_none())
            } else {
                continue;
            };
            if Self::valid_release(hit, down, first)
                && !Self::mouse_left_while_down(hit, down.is_some(), first)
            {
                if !published {
                    emit(PressInteraction::Press(origin));
                }
                emit(PressInteraction::Release(origin));
            } else if published {
                emit(PressInteraction::Cancel(origin));
            }
        }
        from
    }

    // waitForUpOrCancellation observes every movement. A short excursion
    // across an edge and back can fit within egui's click slop and one frame.
    fn mouse_left_while_down(hit: &Response, mut down: bool, from: usize) -> bool {
        let bounds = hit
            .ctx
            .layer_transform_to_global(hit.layer_id)
            .map_or(hit.interact_rect, |t| t * hit.interact_rect);
        hit.ctx.input(|input| {
            // Touch uses the host's expanded target, not exact mouse bounds.
            if input.any_touches()
                || input
                    .events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Touch { .. }))
            {
                return false;
            }
            for event in input.events.iter().skip(from) {
                match event {
                    egui::Event::PointerButton {
                        button: PointerButton::Primary,
                        pressed,
                        ..
                    } => {
                        if !pressed {
                            break;
                        }
                        down = true;
                    }
                    egui::Event::PointerGone if down => return true,
                    egui::Event::PointerMoved(pos) if down && !bounds.contains(*pos) => {
                        return true;
                    }
                    _ => {}
                }
            }
            false
        })
    }

    // A hold may outlive egui's click timeout. Conversely, egui may report
    // a click if the first large displacement arrives in the up event.
    // Evaluate the gesture up to that event, not the end of the frame.
    fn valid_release(hit: &Response, mut start: Option<Pos2>, from: usize) -> bool {
        let ctx = &hit.ctx;
        let limit = ctx.options(|o| o.input_options.max_click_dist);
        let release = ctx.input(|i| {
            for event in i.events.iter().skip(from) {
                match event {
                    egui::Event::PointerMoved(pos)
                        if start.is_some_and(|p| p.distance(*pos) > limit) =>
                    {
                        return None;
                    }
                    egui::Event::PointerGone if start.is_some() => return None,
                    egui::Event::PointerButton {
                        button: PointerButton::Primary,
                        pressed,
                        pos,
                        ..
                    } => {
                        if *pressed {
                            start = Some(*pos);
                        } else {
                            return (start?.distance(*pos) <= limit)
                                .then_some((*pos, Some(*pos) == i.pointer.interact_pos()));
                        }
                    }
                    _ => {}
                }
            }
            None
        });
        let Some((pos, at_pointer)) = release else {
            return false;
        };
        if at_pointer {
            return hit.contains_pointer();
        }
        hit.interact_rect.contains(Self::local_pos(hit, pos))
    }

    /// Publish accessibility information for a custom target, then call [Self::observe].
    /// The response supplies the enabled state and actions. `info` supplies the role,
    /// value, selection and optional label. Nonempty child labels are appended in
    /// reading order, one per line. This does not hide or merge child nodes in egui.
    /// To keep independent child controls under this target in the accessibility
    /// tree, use [Self::observe_with_children] instead.
    ///
    /// Call once per pass with a fresh response. Pass `None` if only a frozen
    /// drawing remains. Controls such as [crate::Switch] already publish their
    /// own [Response::widget_info]. Use [Self::observe] alone for those controls
    /// to avoid duplicate click announcements.
    ///
    /// ```
    /// # fn example(press: &mut miuix::Pressable, hit: &egui::Response) {
    /// let info = egui::WidgetInfo::new(egui::WidgetType::Button);
    /// press.observe_with_info(Some(hit), &info, &["Network", "Home Wi-Fi"], |_| {});
    /// # }
    /// ```
    pub fn observe_with_info(
        &mut self,
        hit: Option<&Response>,
        info: &WidgetInfo,
        child_labels: &[&str],
        emit: impl FnMut(PressInteraction),
    ) {
        if let Some(hit) = hit {
            hit.widget_info(|| {
                let mut merged = info.clone();
                merged.enabled = hit.enabled();
                for child in child_labels
                    .iter()
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                {
                    let label = merged.label.get_or_insert_with(String::new);
                    if !label.is_empty() {
                        label.push('\n');
                    }
                    label.push_str(child);
                }
                merged
            });
            // egui derives these actions from Sense even on disabled nodes.
            // The response cannot honor them while disabled.
            #[cfg(feature = "accesskit")]
            if !hit.enabled() {
                let _ = hit.ctx.accesskit_node_builder(hit.id, |node| {
                    node.remove_action(egui::accesskit::Action::Click);
                    node.remove_action(egui::accesskit::Action::Focus);
                });
            }
        }
        self.observe(hit, emit);
    }

    /// Publish a custom target and scope its separately actionable descendants.
    /// Pass the text of passive, painter-only captions in `child_labels`. Ordinary
    /// widgets created in `children` keep their own labels, focus and actions.
    /// Do not repeat their labels in the parent's description.
    ///
    /// When the host enables AccessKit, egui attaches new nodes to this target.
    /// Existing nodes cannot be reparented. The closure runs once with or without
    /// AccessKit, or never for a missing target. Use the target's child UI for
    /// layout and disabled state.
    pub fn observe_with_children<R>(
        &mut self,
        hit: Option<&Response>,
        info: &WidgetInfo,
        child_labels: &[&str],
        emit: impl FnMut(PressInteraction),
        children: impl FnOnce() -> R,
    ) -> Option<R> {
        // egui expects the parent node to exist before the first child is created.
        self.observe_with_info(hit, info, child_labels, emit);
        let hit = hit?;
        Some(hit.ctx.with_accessibility_parent(hit.id, children))
    }
}

impl PressInput {
    // egui stops reporting clicks after max_click_duration. A stationary
    // press still emits a visual Release in Miuix, without a new activation.
    pub(crate) fn held_release(&self, hit: &Response, origin: &mut Option<Pos2>) -> bool {
        if self.pointer_down {
            if self.pointer_start.is_some() {
                *origin = hit.ctx.input(|i| i.pointer.press_origin());
            }
            return false;
        }
        let Some(start) = origin.take() else {
            return false;
        };
        !self.pointer_cancelled
            && hit.sense.senses_click()
            && !hit.dragged()
            && !hit.drag_stopped()
            && hit
                .ctx
                .input(|i| i.pointer.primary_released() && !i.pointer.primary_clicked())
            && hit.ctx.memory(|m| m.allows_interaction(hit.layer_id))
            && Pressable::valid_release(hit, Some(start), 0)
    }
}

#[cfg(test)]
mod tests {
    use super::{PressInteraction::*, *};
    use egui::{CentralPanel, Context, Event, Frame, Modifiers, RawInput, Rect, Sense, pos2, vec2};

    fn button(pressed: bool) -> Event {
        button_at(pos2(24., 28.), pressed)
    }

    fn button_at(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn down() -> Vec<Event> {
        vec![Event::PointerMoved(pos2(24., 28.)), button(true)]
    }

    fn origin() -> PressOrigin {
        PressOrigin {
            widget: Id::new("preview"),
            position: pos2(16., 18.),
        }
    }

    fn draw(
        ctx: &Context,
        press: &mut Pressable,
        time: f64,
        events: Vec<Event>,
        target: &str,
    ) -> Vec<PressInteraction> {
        let mut sent = Vec::new();
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    if target == "disabled" {
                        ui.disable();
                    }
                    let hit = (target != "hidden").then(|| {
                        ui.interact(
                            Rect::from_min_size(pos2(8., 10.), vec2(100., 64.)),
                            Id::new(if target == "disabled" {
                                "preview"
                            } else {
                                target
                            }),
                            Sense::click(),
                        )
                    });
                    for _ in 0..2 {
                        press.observe(hit.as_ref(), |event| sent.push(event));
                    }
                });
            },
        );
        sent
    }

    #[test]
    fn optional_tint_uses_only_published_presses_and_successful_releases() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let style = crate::MiuixIndication {
            color: Color32::RED,
            press_alpha: 0.5,
            hover_alpha: 1.,
            focus_alpha: 1.,
        };
        let mut press = Pressable::new().indication_style(style);
        let tint = style.color.gamma_multiply(style.press_alpha);
        let clear = Color32::TRANSPARENT;
        let mut frame = |t, events, target| {
            let sent = draw(&ctx, &mut press, t, events, target);
            (sent, press.indication_color())
        };
        frame(0., vec![], "preview");
        ctx.memory_mut(|m| m.request_focus(origin().widget));
        assert_eq!(
            frame(0.05, vec![Event::PointerMoved(pos2(24., 28.))], "preview").1,
            clear
        );
        assert_eq!(frame(0.1, down(), "preview").1, clear);
        let (events, ink) = frame(0.15, vec![button(false)], "preview");
        assert_eq!(events, [Press(origin()), Release(origin())]);
        assert_eq!(ink, tint);
        assert_eq!(frame(0.34, vec![], "preview").1, tint);
        assert_eq!(frame(0.36, vec![], "preview").1, clear);
        assert_eq!(frame(0.4, down(), "preview").1, clear);
        assert_eq!(frame(0.56, vec![], "preview").1, tint);
        let (events, ink) = frame(0.57, vec![Event::PointerGone], "preview");
        assert_eq!(events, [Cancel(origin())]);
        assert_eq!(ink, clear);
        frame(0.6, vec![button(false)], "preview");
        frame(0.7, down(), "preview");
        assert_eq!(frame(0.72, vec![], "disabled").1, clear);
        assert_eq!(frame(0.73, vec![button(false)], "preview").1, clear);
        assert!(!press.is_pressed());
    }

    #[test]
    fn press_and_tint_end_their_wait_at_the_exact_millisecond() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut press = Pressable::new().indication_style(crate::MiuixIndication {
            color: Color32::RED,
            press_alpha: 0.5,
            ..Default::default()
        });
        draw(&ctx, &mut press, 0., vec![], "preview");
        draw(
            &ctx,
            &mut press,
            0.1,
            vec![button(true), button(false)],
            "preview",
        );
        draw(&ctx, &mut press, 0.299, vec![], "preview");
        assert_ne!(press.indication_color(), Color32::TRANSPARENT);
        draw(&ctx, &mut press, 0.300, vec![], "preview");
        assert_eq!(press.indication_color(), Color32::TRANSPARENT);

        assert!(draw(&ctx, &mut press, 0.8, down(), "preview").is_empty());
        assert!(draw(&ctx, &mut press, 0.949, vec![], "preview").is_empty());
        assert_eq!(
            draw(&ctx, &mut press, 0.950, vec![], "preview"),
            [Press(origin())]
        );
        assert_eq!(
            draw(&ctx, &mut press, 0.96, vec![button(false)], "preview"),
            [Release(origin())]
        );
    }

    #[test]
    fn animated_tint_does_not_replay_or_follow_a_replacement_widget() {
        let ctx = Context::default();
        let mut press =
            Pressable::new()
                .delay(Duration::ZERO)
                .indication_style(crate::MiuixIndication {
                    color: Color32::BLUE,
                    press_alpha: 1.,
                    ..Default::default()
                });
        draw(&ctx, &mut press, 0., vec![], "preview");
        draw(&ctx, &mut press, 0.016, down(), "preview");
        let first = press.indication_color();
        assert!((1..255).contains(&first.a()));
        draw(&ctx, &mut press, 0.032, vec![button(false)], "preview");
        assert!(press.indication_color().a() > first.a());
        draw(&ctx, &mut press, 0.048, vec![], "other");
        assert_eq!(press.indication_color(), Color32::TRANSPARENT);
        let mut press = press.indication_style(None);
        draw(&ctx, &mut press, 0.064, down(), "other");
        assert!(press.is_pressed());
        assert_eq!(press.indication_color(), Color32::TRANSPARENT);
    }

    #[test]
    fn short_taps_are_paired_and_never_replayed() {
        let ctx = Context::default();
        let mut press = Pressable::new();
        let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
        assert!(frame(0., vec![]).is_empty());
        assert!(frame(0.1, down()).is_empty());
        let pair = [Press(origin()), Release(origin())];
        assert_eq!(frame(0.15, vec![button(false)]), pair);
        let mut tap = down();
        tap.extend([button(false), Event::PointerGone]);
        assert_eq!(frame(0.2, tap), pair);
        assert!(!press.is_pressed());
    }

    #[test]
    fn batched_taps_keep_the_host_confirmed_hit_margin() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.interaction.interact_radius = 5.);
        let mut press = Pressable::new();
        let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
        frame(0., vec![]);
        // The widget's left edge is x=8. The host accepts a tap at x=6.
        let tap = |x| {
            [
                button_at(pos2(x, 28.), true),
                button_at(pos2(x, 28.), false),
            ]
        };
        let edge = PressOrigin {
            position: pos2(-2., 18.),
            ..origin()
        };
        let pair = [Press(edge), Release(edge)];
        assert_eq!(frame(0.1, tap(6.).to_vec()), pair);
        assert_eq!(frame(0.2, [tap(6.), tap(6.)].concat()), pair.repeat(2));
        assert_eq!(frame(0.3, [tap(1.), tap(6.)].concat()), pair);
    }

    #[test]
    fn both_taps_of_a_batched_double_click_keep_their_own_origins() {
        let ctx = Context::default();
        let mut press = Pressable::new();
        let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
        frame(0., vec![]);
        let second = pos2(27., 30.);
        let other = PressOrigin {
            position: pos2(19., 20.),
            ..origin()
        };
        let mut taps = down();
        taps.extend([
            button(false),
            button_at(second, true),
            button_at(second, false),
        ]);
        assert_eq!(
            frame(0.1, taps),
            [
                Press(origin()),
                Release(origin()),
                Press(other),
                Release(other)
            ]
        );

        // The first gesture's excessive movement cannot invalidate the next tap.
        let mut invalid = down();
        invalid.extend([
            Event::PointerMoved(pos2(70., 28.)),
            button(false),
            button_at(second, true),
            button_at(second, false),
        ]);
        assert_eq!(frame(0.2, invalid), [Press(other), Release(other)]);
        assert!(!press.is_pressed());
    }

    #[test]
    fn a_batched_repress_finishes_the_first_press_then_waits_its_own_delay() {
        for delay in [Duration::ZERO, Duration::from_millis(150)] {
            let ctx = Context::default();
            let mut press = Pressable::new().delay(delay);
            let second = pos2(27., 30.);
            let other = PressOrigin {
                position: pos2(19., 20.),
                ..origin()
            };
            let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
            frame(0., vec![]);
            let first = frame(0.05, down());
            let next = frame(0.10, vec![button(false), button_at(second, true)]);
            if delay.is_zero() {
                assert_eq!(first, [Press(origin())]);
                assert_eq!(next, [Release(origin()), Press(other)]);
                assert!(frame(0.26, vec![]).is_empty());
            } else {
                assert!(first.is_empty());
                assert_eq!(next, [Press(origin()), Release(origin())]);
                assert!(frame(0.24, vec![]).is_empty());
                assert_eq!(frame(0.26, vec![]), [Press(other)]);
            }
            assert_eq!(
                frame(0.30, vec![button_at(second, false)]),
                [Release(other)]
            );
            assert!(!press.is_pressed());
        }
    }

    #[test]
    fn overlapping_targets_publish_only_the_confirmed_repress() {
        // Include a handoff to a second control just inside its hit margin.
        for (cancel, left, pointer_x) in [(false, 55., 64.), (true, 55., 64.), (false, 120., 118.)]
        {
            let ctx = Context::default();
            ctx.style_mut(|s| s.interaction.interact_radius = 5.);
            let mut observers = [
                Pressable::new().delay(Duration::ZERO),
                Pressable::new().delay(Duration::ZERO),
            ];
            let front = PressOrigin {
                widget: Id::new("front"),
                position: pos2(pointer_x - left, 18.),
            };
            let mut frame = |time, events| {
                let mut sent = Vec::new();
                let input = RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let hits = [(origin().widget, 8.), (front.widget, left)].map(|(id, x)| {
                            ui.interact(
                                Rect::from_min_size(pos2(x, 10.), vec2(100., 64.)),
                                id,
                                Sense::click(),
                            )
                        });
                        for (observer, hit) in observers.iter_mut().zip(&hits) {
                            for _ in 0..2 {
                                observer.observe(Some(hit), |event| sent.push(event));
                            }
                        }
                    });
                });
                sent
            };
            let pos = pos2(pointer_x, 28.);
            assert!(frame(0., vec![]).is_empty());
            assert_eq!(frame(0.05, down()), [Press(origin())]);
            assert_eq!(
                frame(0.1, vec![button(false), button_at(pos, true)]),
                [Release(origin())]
            );
            if cancel {
                assert!(frame(0.12, vec![Event::PointerGone]).is_empty());
                assert!(frame(0.14, vec![button_at(pos, false)]).is_empty());
            } else {
                assert_eq!(frame(0.12, vec![]), [Press(front)]);
                assert_eq!(frame(0.14, vec![button_at(pos, false)]), [Release(front)]);
            }
            assert!(observers.iter().all(|observer| !observer.is_pressed()));
        }
    }

    #[test]
    fn delayed_press_keeps_its_origin_through_a_long_hold() {
        let ctx = Context::default();
        let mut press = Pressable::default();
        let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
        assert!(frame(0., vec![]).is_empty());
        assert!(frame(0.1, down()).is_empty());
        assert!(frame(0.249, vec![Event::PointerMoved(pos2(25., 28.))]).is_empty());
        assert_eq!(frame(0.25, vec![]), [Press(origin())]);
        assert!(frame(1., vec![]).is_empty());
        assert_eq!(frame(1.1, vec![button(false)]), [Release(origin())]);
        assert!(!press.is_pressed());
    }

    #[test]
    fn a_hold_ends_at_the_release_event_even_with_batched_motion() {
        let away = Event::PointerMoved(pos2(200., 200.));
        for (events, end) in [
            (vec![button(false), away.clone()], Release(origin())),
            (vec![away, button(false)], Cancel(origin())),
        ] {
            let ctx = Context::default();
            let mut press = Pressable::default();
            let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
            assert!(frame(0., vec![]).is_empty());
            assert!(frame(0.1, down()).is_empty());
            assert_eq!(frame(0.25, vec![]), [Press(origin())]);
            assert!(frame(1., vec![]).is_empty());
            assert_eq!(frame(1.1, events), [end]);
            assert!(frame(1.2, vec![]).is_empty());
            assert!(!press.is_pressed());
        }
    }

    #[test]
    fn a_displaced_up_without_a_move_is_not_a_tap() {
        let ctx = Context::default();
        let mut press = Pressable::new();
        let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
        let up = Event::PointerButton {
            pos: pos2(80., 28.),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        };
        assert!(frame(0., vec![]).is_empty());
        assert!(frame(0.1, down()).is_empty());
        assert!(frame(0.15, vec![up.clone()]).is_empty());
        let mut tap = down();
        tap.push(up);
        assert!(frame(0.2, tap).is_empty());
        assert!(!press.is_pressed());
    }

    #[test]
    fn batched_release_uses_layer_local_bounds_and_the_original_down() {
        let ctx = Context::default();
        let mut press = Pressable::new().delay(Duration::ZERO);
        let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
        assert!(frame(0., vec![]).is_empty());
        let layer = ctx.read_response(origin().widget).unwrap().layer_id;
        let transform = egui::emath::TSTransform::new(vec2(140., 0.), 2.);
        ctx.set_transform_layer(layer, transform);
        let pos = transform * pos2(24., 28.);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(
            frame(0.1, vec![Event::PointerMoved(pos), button(true)]),
            [Press(origin())]
        );
        assert_eq!(
            frame(1., vec![button(false), Event::PointerMoved(Pos2::ZERO)]),
            [Release(origin())]
        );
    }

    #[test]
    fn a_batched_mouse_excursion_under_click_slop_cancels_once() {
        for release_in_batch in [false, true] {
            let ctx = Context::default();
            ctx.options_mut(|o| o.input_options.max_click_dist = 24.);
            let mut press = Pressable::new().delay(Duration::ZERO);
            let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
            frame(0., vec![]);
            assert_eq!(frame(0.01, down()), [Press(origin())]);
            // Left edge is x=8. The final position is back at the origin.
            let mut events = vec![
                Event::PointerMoved(pos2(7., 28.)),
                Event::PointerMoved(pos2(24., 28.)),
            ];
            if release_in_batch {
                events.push(button(false));
            }
            assert_eq!(frame(0.02, events), [Cancel(origin())]);
            if !release_in_batch {
                assert!(frame(0.03, vec![button(false)]).is_empty());
            }
            assert!(!press.is_pressed());
        }
    }

    #[test]
    fn a_hold_obeys_the_host_slop_and_cannot_resume_after_an_excursion() {
        for (limit, expected) in [(10., Release(origin())), (3., Cancel(origin()))] {
            let ctx = Context::default();
            ctx.options_mut(|o| o.input_options.max_click_dist = limit);
            let mut press = Pressable::default().delay(Duration::ZERO);
            let mut frame = |t, events| draw(&ctx, &mut press, t, events, "preview");
            assert!(frame(0., vec![]).is_empty());
            assert_eq!(frame(0.1, down()), [Press(origin())]);
            let step = Event::PointerMoved(pos2(32., 28.));
            let mut events = vec![step];
            if limit < 8. {
                events.push(Event::PointerMoved(pos2(24., 28.)));
            }
            let mut end = frame(1., events);
            end.extend(frame(1.1, vec![button(false)]));
            assert_eq!(end, [expected]);
            assert!(!press.is_pressed());
        }
    }

    #[test]
    fn custom_target_announces_its_role_and_labels_without_extra_actions() {
        use egui::{WidgetType, output::OutputEvent};

        let ctx = Context::default();
        let mut press = Pressable::new().delay(Duration::ZERO);
        let mut frame = |events, enabled: bool| {
            let mut sent = Vec::new();
            let out = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        if !enabled {
                            ui.disable();
                        }
                        let mut hit = ui.interact(
                            Rect::from_min_size(pos2(8., 10.), vec2(100., 64.)),
                            origin().widget,
                            Sense::click(),
                        );
                        if enabled {
                            hit.request_focus();
                        } else {
                            // A programmatic update can still announce a disabled control.
                            hit.mark_changed();
                        }
                        let info = WidgetInfo::selected(WidgetType::Checkbox, true, true, "Wi-Fi");
                        press.observe_with_info(
                            Some(&hit),
                            &info,
                            &[" Home ", "", "Connected"],
                            |e| sent.push(e),
                        );
                    });
                },
            );
            (out.platform_output.events, sent)
        };
        let (events, sent) = frame(vec![], true);
        let [OutputEvent::FocusGained(info)] = events.as_slice() else {
            panic!("expected a single focus announcement");
        };
        assert!(info.enabled && sent.is_empty());
        assert_eq!(info.typ, WidgetType::Checkbox);
        assert_eq!(info.selected, Some(true));
        assert_eq!(info.label.as_deref(), Some("Wi-Fi\nHome\nConnected"));

        let enter = Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let (events, sent) = frame(vec![enter], true);
        assert!(matches!(events.as_slice(), [OutputEvent::Clicked(i)] if i == info));
        assert!(sent.is_empty());

        let mut tap = down();
        tap.push(button(false));
        let (events, sent) = frame(tap, true);
        assert!(matches!(events.as_slice(), [OutputEvent::Clicked(i)] if i == info));
        assert_eq!(sent, [Press(origin()), Release(origin())]);

        let (events, sent) = frame(vec![], false);
        let [OutputEvent::ValueChanged(disabled)] = events.as_slice() else {
            panic!("expected only a disabled state update");
        };
        assert!(!disabled.enabled);
        assert!(disabled.description().contains("Wi-Fi\nHome\nConnected"));
        assert!(disabled.description().contains("disabled"));
        assert!(sent.is_empty());

        // Replaying a frozen drawing has no response or accessibility target.
        frame(vec![], true);
        assert_eq!(frame(down(), true).1, [Press(origin())]);
        let mut sent = Vec::new();
        let out = ctx.run(RawInput::default(), |_| {
            press.observe_with_info(None, info, &[], |event| sent.push(event));
        });
        assert_eq!(sent, [Cancel(origin())]);
        assert!(out.platform_output.events.is_empty());
    }

    #[test]
    fn grouped_target_keeps_its_passive_caption_and_independent_child_action() {
        use egui::{WidgetType, output::OutputEvent};

        let ctx = Context::default();
        let mut press = Pressable::new();
        let info = WidgetInfo::new(WidgetType::Button);
        let out = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let rect = Rect::from_min_size(pos2(8., 10.), vec2(160., 64.));
                let mut parent = ui.interact(rect, origin().widget, Sense::click());
                parent.mark_changed();
                let child_id = origin().widget.with("toggle");
                let result = press.observe_with_children(
                    Some(&parent),
                    &info,
                    &["Network", "Home"],
                    |_| panic!("programmatic updates are not presses"),
                    || {
                        let mut child = ui.interact(
                            Rect::from_center_size(rect.center(), vec2(30., 20.)),
                            child_id,
                            Sense::click(),
                        );
                        child.mark_changed();
                        child.widget_info(|| {
                            WidgetInfo::selected(WidgetType::Checkbox, true, true, "Wi-Fi")
                        });
                        child.id
                    },
                );
                assert_eq!(result, Some(child_id));
            });
        });
        let [
            OutputEvent::ValueChanged(parent),
            OutputEvent::ValueChanged(child),
        ] = out.platform_output.events.as_slice()
        else {
            panic!("expected one event per target");
        };
        assert_eq!(parent.typ, WidgetType::Button);
        assert_eq!(parent.label.as_deref(), Some("Network\nHome"));
        assert_eq!(child.typ, WidgetType::Checkbox);
        assert_eq!(child.label.as_deref(), Some("Wi-Fi"));
        assert_eq!(child.selected, Some(true));
        let missing: Option<()> = press.observe_with_children(
            None,
            &info,
            &[],
            |_| panic!("unexpected press"),
            || panic!("stale child"),
        );
        assert!(missing.is_none());
    }

    #[test]
    fn grouped_drag_target_leaves_a_narrow_child_its_click() {
        for delay in [Duration::ZERO, Duration::from_millis(150)] {
            let ctx = Context::default();
            let mut press = Pressable::new().delay(delay);
            let mut frame = |time, events| {
                let mut hits = None;
                let mut sent = Vec::new();
                let input = RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let parent = ui.interact(
                            Rect::from_min_size(pos2(8., 10.), vec2(160., 64.)),
                            origin().widget,
                            Sense::click_and_drag(),
                        );
                        let child = press
                            .observe_with_children(
                                Some(&parent),
                                &WidgetInfo::new(egui::WidgetType::Button),
                                &["Network"],
                                |e| sent.push(e),
                                || {
                                    ui.interact(
                                        Rect::from_min_size(pos2(20., 16.), vec2(8., 24.)),
                                        parent.id.with("toggle"),
                                        Sense::click(),
                                    )
                                },
                            )
                            .unwrap();
                        hits = Some((parent, child));
                    });
                });
                let (parent, child) = hits.unwrap();
                (parent, child, sent)
            };
            frame(0., vec![]);
            let (parent, child, sent) = frame(0.1, down());
            assert!(parent.is_pointer_button_down_on() && child.is_pointer_button_down_on());
            assert!(sent.is_empty());
            let (parent, child, sent) = frame(0.12, vec![button(false)]);
            assert!(!parent.clicked() && child.clicked());
            assert!(sent.is_empty());

            let pos = pos2(80., 28.);
            assert!(frame(0.2, down()).2.is_empty());
            let (parent, _, sent) = frame(0.22, vec![Event::PointerMoved(pos)]);
            assert!(parent.dragged() && sent.is_empty());
            assert!(frame(0.24, vec![button_at(pos, false)]).2.is_empty());

            let mut sent = frame(0.3, vec![button_at(pos, true)]).2;
            let (parent, child, end) = frame(0.32, vec![button_at(pos, false)]);
            assert!(parent.clicked() && !child.clicked());
            sent.extend(end);
            let direct = PressOrigin {
                position: pos2(72., 18.),
                ..origin()
            };
            assert_eq!(sent, [Press(direct), Release(direct)]);

            // The old parent release and new child down can share a pass.
            // Moving off the child before the next pass must not arm the
            // parent's drag candidate as a fresh press.
            ctx.options_mut(|o| o.input_options.max_click_dist = 10.);
            let mut sent = frame(0.4, vec![button_at(pos, true)]).2;
            sent.extend(frame(0.42, vec![button_at(pos, false), button(true)]).2);
            assert_eq!(sent, [Press(direct), Release(direct)]);
            let edge = pos2(30., 28.);
            assert!(frame(0.43, vec![Event::PointerMoved(edge)]).2.is_empty());
            assert!(frame(0.44, vec![button_at(edge, false)]).2.is_empty());
        }
    }

    #[cfg(feature = "accesskit")]
    #[test]
    fn accesskit_keeps_grouped_actions_independent_and_drops_disabled_actions() {
        use egui::{
            WidgetType,
            accesskit::{Action, ActionRequest, NodeId, Role, Toggled, TreeUpdate},
        };
        let ctx = Context::default();
        let parent = origin().widget;
        let child = parent.with("toggle");
        let parent_node = NodeId(parent.value());
        let child_node = NodeId(child.value());
        let mut group = Pressable::new().delay(Duration::ZERO);
        let mut toggle = Pressable::new().delay(Duration::ZERO);
        let mut draw = |enabled: bool, events| {
            let mut clicks = [0usize; 2];
            let raw = RawInput {
                events,
                ..Default::default()
            };
            let output = ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    if !enabled {
                        ui.disable();
                    }
                    let rect = Rect::from_min_size(pos2(8., 10.), vec2(160., 64.));
                    let row = ui.interact(rect, parent, Sense::click_and_drag());
                    clicks[0] += usize::from(row.clicked());
                    group
                        .observe_with_children(
                            Some(&row),
                            &WidgetInfo::new(WidgetType::Button),
                            &[" Network ", "", " Home "],
                            |_| panic!("accessibility actions must not emit pointer presses"),
                            || {
                                let hit = ui.interact(
                                    Rect::from_center_size(rect.center(), vec2(30., 20.)),
                                    child,
                                    Sense::click(),
                                );
                                clicks[1] += usize::from(hit.clicked());
                                toggle.observe_with_info(
                                    Some(&hit),
                                    &WidgetInfo::selected(
                                        WidgetType::Checkbox,
                                        enabled,
                                        true,
                                        "Wi-Fi",
                                    ),
                                    &[],
                                    |_| panic!("unexpected pointer interaction"),
                                );
                            },
                        )
                        .unwrap();
                });
            });
            (output.platform_output.accesskit_update, clicks)
        };
        assert!(draw(true, vec![]).0.is_none());
        ctx.enable_accesskit();
        let action = |target, action| {
            Event::AccessKitActionRequest(ActionRequest {
                target,
                action,
                data: None,
            })
        };
        let check = |tree: &TreeUpdate, enabled: bool| {
            let node = |id| &tree.nodes.iter().find(|(n, _)| *n == id).unwrap().1;
            let parent = node(parent_node);
            let child = node(child_node);
            assert_eq!(parent.role(), Role::Button);
            assert_eq!(parent.label(), Some("Network\nHome"));
            assert_eq!(parent.children(), &[child_node]);
            assert_eq!(child.role(), Role::CheckBox);
            assert_eq!(child.label(), Some("Wi-Fi"));
            assert_eq!(child.toggled(), Some(Toggled::True));
            for node in [parent, child] {
                assert_eq!(node.is_disabled(), !enabled);
                assert_eq!(node.supports_action(Action::Click), enabled);
                assert_eq!(node.supports_action(Action::Focus), enabled);
            }
        };
        let requests = || {
            vec![
                action(child_node, Action::Focus),
                action(child_node, Action::Click),
            ]
        };
        let (tree, clicks) = draw(true, requests());
        let tree = tree.unwrap();
        check(&tree, true);
        assert_eq!(tree.focus, child_node);
        assert_eq!(clicks, [0, 1]);
        let (tree, clicks) = draw(false, requests());
        let tree = tree.unwrap();
        check(&tree, false);
        assert_ne!(tree.focus, child_node);
        assert_eq!(clicks, [0, 0]);
        let (tree, clicks) = draw(true, vec![action(parent_node, Action::Click)]);
        check(&tree.unwrap(), true);
        assert_eq!(clicks, [1, 0]);
    }

    #[test]
    fn existing_switch_owns_its_click_and_respects_input_blocking() {
        use egui::{UiBuilder, WidgetType, output::OutputEvent};

        for (enabled, covered) in [(true, false), (false, false), (true, true), (false, true)] {
            let ctx = Context::default();
            let mut press = Pressable::new();
            let mut checked = false;
            let mut draw = |events| {
                let mut sent = Vec::new();
                let out = ctx.run(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            let mut page = ui.new_child(
                                UiBuilder::new()
                                    .ui_stack_info(crate::nav::page_stack_info(ui, !covered)),
                            );
                            if covered {
                                page.disable();
                                page.set_opacity(ui.opacity());
                            }
                            let hit = page.add(crate::Switch::new(&mut checked).enabled(enabled));
                            assert_eq!(hit.enabled(), enabled && !covered);
                            press.observe(Some(&hit), |event| sent.push(event));
                        });
                    },
                );
                (out.platform_output.events, sent)
            };
            draw(vec![]);
            let pos = pos2(38., 14.);
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let (events, sent) = draw(vec![Event::PointerMoved(pos), button(true), button(false)]);
            assert_eq!(checked, enabled && !covered);
            if checked {
                let [OutputEvent::Clicked(info)] = events.as_slice() else {
                    panic!("expected one switch click");
                };
                assert_eq!(
                    (info.typ, info.selected, info.enabled),
                    (WidgetType::Checkbox, Some(true), true)
                );
                assert!(matches!(sent.as_slice(), [Press(a), Release(b)] if a == b));
            } else {
                assert!(events.is_empty() && sent.is_empty());
            }
        }
    }

    #[test]
    fn keyboard_clicks_stay_with_the_focused_control() {
        for key in [egui::Key::Enter, egui::Key::Space] {
            let ctx = Context::default();
            let mut press = Pressable::default().delay(Duration::ZERO);
            assert!(draw(&ctx, &mut press, 0., vec![], "preview").is_empty());
            ctx.memory_mut(|m| m.request_focus(origin().widget));
            let event = Event::Key {
                key,
                pressed: true,
                physical_key: None,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            assert!(draw(&ctx, &mut press, 0.1, vec![event], "preview").is_empty());
            let hit = ctx.read_response(origin().widget).unwrap();
            assert!(hit.has_focus() && hit.clicked());
            assert!(!press.is_pressed());
        }
    }

    #[test]
    fn cancellation_only_ends_published_presses_and_never_restarts() {
        for delay in [Duration::ZERO, Duration::from_millis(150)] {
            for (target, cancel) in [
                ("hidden", vec![]),
                ("disabled", vec![]),
                ("replacement", vec![]),
                ("preview", vec![Event::WindowFocused(false), button(false)]),
                (
                    "preview",
                    vec![
                        Event::Touch {
                            device_id: egui::TouchDeviceId(1),
                            id: egui::TouchId(1),
                            phase: egui::TouchPhase::Cancel,
                            pos: pos2(24., 28.),
                            force: None,
                        },
                        button(false),
                    ],
                ),
                (
                    "preview",
                    vec![
                        Event::PointerMoved(pos2(80., 28.)),
                        Event::PointerButton {
                            pos: pos2(80., 28.),
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                ),
                ("preview", vec![Event::PointerMoved(pos2(200., 200.))]),
            ] {
                let ctx = Context::default();
                let mut press = Pressable::default().delay(delay);
                assert!(draw(&ctx, &mut press, 0., vec![], "preview").is_empty());
                let start = draw(&ctx, &mut press, 0.05, down(), "preview");
                assert_eq!(press.is_pressed(), delay.is_zero());
                let end = draw(&ctx, &mut press, 0.08, cancel, target);
                if delay.is_zero() {
                    assert_eq!(start, [Press(origin())]);
                    assert_eq!(end, [Cancel(origin())]);
                } else {
                    assert!(start.is_empty() && end.is_empty());
                }
                assert!(draw(&ctx, &mut press, 0.3, vec![button(false)], "preview").is_empty());
                assert!(!press.is_pressed());
            }
        }
    }
}
