// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from utils/Pressable.kt (Apache-2.0).

use super::PressInput;
use egui::{Id, PointerButton, Pos2, Response, ViewportId, WidgetInfo};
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
        }
    }

    /// Use `Duration::ZERO` for immediate feedback, as on cards.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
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
    /// A quick tap emits Press and Release together. A cancelled pending
    /// press emits nothing. Notifications run outside egui's context locks.
    pub fn observe(&mut self, hit: Option<&Response>, mut emit: impl FnMut(PressInteraction)) {
        let Some(hit) = hit else {
            self.cancel(&mut emit);
            return;
        };
        let clicked = hit.clicked_by(PointerButton::Primary);
        if self.active.is_none() && !hit.is_pointer_button_down_on() && !clicked {
            return;
        }
        let ctx = &hit.ctx;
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
        let up = released
            && !input.pointer_cancelled
            && Self::valid_release(hit, self.active.as_ref().and_then(|s| s.down));
        if hit.dragged()
            || hit.drag_stopped()
            || (moved && Self::mouse_left_while_down(hit, self.active.is_some()))
            || (!up && (!hit.contains_pointer() || !input.pointer_down))
        {
            self.cancel(&mut emit);
            return;
        }
        if let Some(pos) = input.pointer_start {
            self.cancel(&mut emit);
            self.active = Some(Active {
                origin: PressOrigin {
                    widget: hit.id,
                    position: pos - hit.rect.min.to_vec2(),
                },
                down,
                deadline: Some(now + self.delay.as_secs_f64()),
            });
        }
        let Some(s) = &mut self.active else { return };
        if let Some(end) = s.deadline {
            if !up && end > now {
                ctx.request_repaint_after(
                    Duration::try_from_secs_f64(end - now).unwrap_or(self.delay),
                );
                return;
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

    // waitForUpOrCancellation observes every movement. A short excursion
    // across an edge and back can fit within egui's click slop and one frame.
    fn mouse_left_while_down(hit: &Response, mut down: bool) -> bool {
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
            for event in &input.events {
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
    fn valid_release(hit: &Response, mut start: Option<Pos2>) -> bool {
        let ctx = &hit.ctx;
        let limit = ctx.options(|o| o.input_options.max_click_dist);
        let release = ctx.input(|i| {
            for event in &i.events {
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
        let local = ctx
            .layer_transform_from_global(hit.layer_id)
            .map_or(pos, |t| t * pos);
        hit.interact_rect.contains(local)
    }

    /// Publish accessibility information for a custom target, then call [Self::observe].
    /// The response supplies the enabled state and actions. `info` supplies the role,
    /// value, selection and optional label. Nonempty child labels are appended in
    /// reading order, one per line. This does not hide or merge child nodes in egui.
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
        }
        self.observe(hit, emit);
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
            && Pressable::valid_release(hit, Some(start))
    }
}

#[cfg(test)]
mod tests {
    use super::{PressInteraction::*, *};
    use egui::{CentralPanel, Context, Event, Frame, Modifiers, RawInput, Rect, Sense, pos2, vec2};

    fn button(pressed: bool) -> Event {
        Event::PointerButton {
            pos: pos2(24., 28.),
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
