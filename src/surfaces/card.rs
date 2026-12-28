// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// BasicCard and combined click handling from basic/Card.kt.

use super::{Colors, InnerResponse, Palette, PressFeedbackType, Surface, Ui};
use egui::{Event, Key, Pos2, Response, TouchPhase, Vec2, response::Flags};

/// Full-width surface for grouping rows. Its default inner padding and row spacing are zero.
#[derive(Clone, Copy, Default)]
pub struct Card {
    padding: i8,
    feedback: PressFeedbackType,
    indication: bool,
    held: bool,
    clickable: Option<bool>,
    long_press: bool,
}

impl Card {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn padding(mut self, padding: i8) -> Self {
        self.padding = padding.max(0);
        self
    }

    /// Enable short clicks independently of the optional visual feedback.
    /// Interactive children keep their own click targets.
    pub fn clickable(mut self, enabled: bool) -> Self {
        self.clickable = Some(enabled);
        self
    }

    /// Recognize a held primary pointer, including a stationary mouse.
    /// Read `response.long_touched()` once at the host's long-press timeout.
    /// Add `clickable(true)` to handle short clicks on the same card.
    pub fn long_press(mut self, enabled: bool) -> Self {
        self.long_press = enabled;
        self
    }

    /// Sink or tilt the card on press. For compatibility, enabling an effect
    /// without specifying an action also enables short clicks.
    pub fn press_feedback(mut self, feedback: PressFeedbackType) -> Self {
        self.feedback = feedback;
        self
    }

    /// Enable the clickable card's hover and press tint. Off by default.
    pub fn show_indication(mut self, show: bool) -> Self {
        self.indication = show;
        self
    }

    /// Keep the press effect active after a long press until dismissed.
    pub fn hold_down(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let (fill, ink) = match Colors::installed(ui) {
            Some(c) => (c.surface_container, c.on_surface_container),
            None => {
                let p = Palette::of(ui);
                (
                    p.surface,
                    ui.visuals().override_text_color.unwrap_or(p.on_surface),
                )
            }
        };
        let short = self.clickable.unwrap_or(
            !self.long_press && (self.indication || self.feedback != PressFeedbackType::None),
        );
        let interactive = short || self.long_press;
        let mut out = Surface::new()
            .color(fill)
            .content_color(ink)
            .corner_radius(16.)
            .padding(Vec2::splat(f32::from(self.padding)))
            .clickable(interactive)
            .show_indication(self.indication)
            .press_feedback(if interactive {
                self.feedback
            } else {
                PressFeedbackType::None
            })
            .hold_down(self.held)
            .show(ui, |ui| {
                if ui.available_width().is_finite() {
                    ui.set_min_width(ui.available_width());
                }
                ui.spacing_mut().item_spacing.y = 0.;
                content(ui)
            });
        if self.long_press {
            recognize_hold(ui, &mut out.response, short);
        }
        out
    }
}

#[derive(Clone, Copy)]
struct Hold {
    origin: Pos2,
    start: f64,
    frame: u64,
    consumed: bool,
}

fn recognize_hold(ui: &Ui, response: &mut Response, short: bool) {
    let key = response.id.with("card.hold");
    let frame = ui.ctx().cumulative_frame_nr();
    let mut hold = ui
        .data(|d| d.get_temp::<Hold>(key))
        .filter(|s| frame.saturating_sub(s.frame) <= 1);
    let (timeout, slop) = ui.ctx().options(|o| {
        (
            o.input_options.max_click_duration,
            o.input_options.max_click_dist,
        )
    });
    let (time, down, pressed, pos, cancel) = ui.input(|i| {
        (
            i.time,
            i.pointer.primary_down(),
            i.pointer.primary_pressed(),
            i.pointer.interact_pos(),
            !i.focused
                || i.key_pressed(Key::Escape)
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::WindowFocused(false)
                            | Event::Touch {
                                phase: TouchPhase::Cancel,
                                ..
                            }
                    )
                }),
        )
    });
    let cancel =
        cancel || !response.enabled() || !ui.memory(|m| m.allows_interaction(response.layer_id));
    if pressed {
        hold = pos
            .filter(|_| down && response.is_pointer_button_down_on())
            .map(|origin| Hold {
                origin,
                start: time,
                frame,
                consumed: cancel,
            });
    }
    if let Some(state) = &mut hold {
        state.frame = frame;
        state.consumed |= cancel
            || pos.is_none_or(|p| p.distance(state.origin) > slop)
            || ui.input(|i| {
                i.events.iter().any(
                    |e| matches!(e, Event::PointerMoved(at) if at.distance(state.origin) > slop),
                )
            });
        if state.consumed {
            response.flags.remove(Flags::LONG_TOUCHED);
        } else {
            let remaining = timeout - (time - state.start);
            if response.long_touched() || remaining <= 0. {
                state.consumed = true;
                response.flags.insert(Flags::LONG_TOUCHED);
            } else if down && remaining.is_finite() {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(remaining));
            }
        }
        if state.consumed {
            response.flags.remove(Flags::CLICKED);
        }
        ui.data_mut(|d| {
            if down {
                d.insert_temp(key, *state);
            } else {
                d.remove::<Hold>(key);
            }
        });
    }
    if !short || cancel {
        response
            .flags
            .remove(Flags::CLICKED | Flags::FAKE_PRIMARY_CLICKED);
    }
}
