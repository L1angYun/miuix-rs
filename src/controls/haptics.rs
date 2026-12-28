// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from SliderHapticState and RangeSliderHapticState in basic/Slider.kt.

use super::{SliderPointer, SliderScale};
use crate::haptic::{HapticFeedbackType, perform_haptic_feedback, perform_haptic_feedback_at};
use egui::{Id, Ui};

/// Pointer feedback for sliders. Requests are available through
/// [`crate::haptic::take_haptic_events`] after the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SliderHapticEffect {
    /// No requests.
    None,
    /// Signal arrival at an outer endpoint during a gesture.
    #[default]
    Edge,
    /// Also signal step changes, or entry into a custom key point.
    Step,
}

fn toggle_type(on: bool) -> HapticFeedbackType {
    if on {
        HapticFeedbackType::ToggleOn
    } else {
        HapticFeedbackType::ToggleOff
    }
}

pub(super) fn toggle(ui: &Ui, source: Id, on: bool) {
    perform_haptic_feedback(ui.ctx(), source, toggle_type(on));
}

pub(super) fn toggle_at(ui: &Ui, source: Id, on: bool, input_index: usize) {
    perform_haptic_feedback_at(ui.ctx(), source, toggle_type(on), input_index);
}

#[derive(Clone, Copy)]
pub(super) struct State {
    thumb: Option<usize>,
    edge: bool,
    last_step: f32,
    at_mark: bool,
}

pub(crate) struct SliderFeedback<'a> {
    pub effect: SliderHapticEffect,
    pub scale: SliderScale,
    pub marks: Option<&'a [f32]>,
}

impl SliderFeedback<'_> {
    // A range thumb only owns its outer edge, never the other thumb.
    fn at_edge(&self, thumb: Option<usize>, value: f32) -> bool {
        (thumb != Some(1) && value == self.scale.min)
            || (thumb != Some(0) && value == self.scale.max)
    }

    fn advance(&self, state: &mut State, value: f32) -> Option<HapticFeedbackType> {
        let edge = self.at_edge(state.thumb, value);
        let entered = edge && !state.edge;
        state.edge = edge;
        let tick = if self.effect != SliderHapticEffect::Step {
            false
        } else if let Some(marks) = self.marks.filter(|marks| !marks.is_empty()) {
            // This threshold is independent of the magnetic snap distance.
            let t = self.scale.fraction(value) as f32;
            let at_mark = marks.iter().any(|&mark| {
                mark.is_finite()
                    && (self.scale.fraction(mark).clamp(0., 1.) as f32 - t).abs() < 0.005
            });
            let tick = at_mark && !state.at_mark;
            state.at_mark = at_mark;
            tick
        } else {
            let tick = state.last_step != value;
            state.last_step = value;
            tick
        };
        if entered {
            Some(HapticFeedbackType::GestureThresholdActivate)
        } else if tick && !edge {
            Some(HapticFeedbackType::TextHandleMove)
        } else {
            None
        }
    }

    /// Sample pointer proposals, including movement that stays on the same
    /// step. Repaints and changes supplied by the caller never advance state.
    pub fn sample(
        &self,
        ui: &Ui,
        id: Id,
        thumb: Option<usize>,
        pointer: &SliderPointer,
        previous: f32,
        next: f32,
    ) {
        if self.effect == SliderHapticEffect::None || !pointer.moved {
            return;
        }
        let prior = if pointer.started {
            None
        } else {
            ui.data(|d| d.get_temp::<State>(id))
        };
        let mut state = prior.filter(|s| s.thumb == thumb).unwrap_or_else(|| {
            // Range drags start at the controlled bound. A handoff resets
            // that bound's edge and step but inherits the key point latch.
            let value = if thumb.is_some() && !pointer.tap {
                previous
            } else {
                next
            };
            State {
                thumb,
                edge: self.at_edge(thumb, value) && (thumb.is_some() || previous == next),
                last_step: value,
                at_mark: prior.is_some_and(|s| s.at_mark),
            }
        });
        // On drag start Compose resets the state. The first subsequent
        // delta can emit. A tap resets and handles the value immediately.
        if (!pointer.started || pointer.tap)
            && let Some(kind) = self.advance(&mut state, next)
        {
            let source = thumb.map_or(id, |i| id.with(i));
            perform_haptic_feedback_at(ui.ctx(), source, kind, pointer.input_index);
        }
        if !pointer.released {
            ui.data_mut(|d| d.insert_temp(id, state));
        }
    }
}
