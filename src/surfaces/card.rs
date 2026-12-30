// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// BasicCard and combined click handling from basic/Card.kt.

use super::{Colors, InnerResponse, Palette, PressFeedbackType, Surface, Ui};
use egui::{Color32, Event, Key, Margin, Pos2, Response, TouchPhase, response::Flags};

/// Full-width surface for grouping rows. Its default inner padding and row spacing are zero.
#[derive(Clone, Copy, Default)]
pub struct Card {
    padding: Margin,
    radius: Option<f32>,
    fill: Option<Color32>,
    ink: Option<Color32>,
    feedback: crate::PressFeedback,
    indication: bool,
    held: bool,
    clickable: Option<bool>,
    long_press: Option<bool>,
    corners: Option<crate::Squircle>,
}

impl Card {
    pub fn new() -> Self {
        Self::default()
    }

    /// Set all four content insets to the same number of logical points.
    pub fn padding(self, padding: i8) -> Self {
        self.inside_margin(Margin::same(padding))
    }

    /// Set each physical edge independently. Negative insets become zero.
    pub fn inside_margin(mut self, margin: Margin) -> Self {
        self.padding = Margin {
            left: margin.left.max(0),
            right: margin.right.max(0),
            top: margin.top.max(0),
            bottom: margin.bottom.max(0),
        };
        self
    }

    /// Radius shared by the background, content clip and indication. Defaults to 16 points.
    pub fn corner_radius(mut self, points: f32) -> Self {
        self.radius = Some(points.max(0.));
        self
    }

    /// Override the surface container color for this card.
    pub fn color(mut self, fill: Color32) -> Self {
        self.fill = Some(fill);
        self
    }

    /// Override the default color of text and icons inside this card.
    pub fn content_color(mut self, ink: Color32) -> Self {
        self.ink = Some(ink);
        self
    }

    /// Use continuous corners for the background and content clip (default).
    /// Pass false to keep the same radius with circular corners.
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.corners = Some(crate::Squircle::new(enabled));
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
    /// Pass false to suppress native long touches as well.
    pub fn long_press(mut self, enabled: bool) -> Self {
        self.long_press = Some(enabled);
        self
    }

    /// Sink or tilt the card on press. For compatibility, enabling an effect
    /// without specifying an action also enables short clicks.
    pub fn press_feedback(self, feedback: PressFeedbackType) -> Self {
        self.press_feedback_with(crate::PressFeedback::new(feedback))
    }

    /// Set a custom scale or tilt and spring. Click behavior follows [Self::press_feedback].
    pub fn press_feedback_with(mut self, feedback: crate::PressFeedback) -> Self {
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
        let long = self.long_press == Some(true);
        let short = self
            .clickable
            .unwrap_or(!long && (self.indication || self.feedback.kind != PressFeedbackType::None));
        let mut out = Surface::new()
            .color(self.fill.unwrap_or(fill))
            .content_color(self.ink.unwrap_or(ink))
            .corner_radius(self.radius.unwrap_or(16.))
            .squircle_enabled(
                self.corners
                    .unwrap_or_else(|| crate::Squircle::of(ui))
                    .enabled(),
            )
            .inside_margin(self.padding)
            .clickable(short || long)
            .show_indication(self.indication)
            .press_feedback_with(self.feedback)
            .hold_down(self.held)
            .show_card(ui, |ui| {
                if ui.available_width().is_finite() {
                    ui.set_min_width(ui.available_width());
                }
                ui.spacing_mut().item_spacing.y = 0.;
                content(ui)
            });
        match self.long_press {
            Some(true) => recognize_hold(ui, &mut out.response, short),
            Some(false) => out.response.flags.remove(Flags::LONG_TOUCHED),
            None => {}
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

pub(crate) fn recognize_hold(ui: &Ui, response: &mut Response, short: bool) {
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
