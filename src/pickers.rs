// SPDX-License-Identifier: GPL-3.0-only

//! A vertical, integer-valued wheel picker with Miuix styling.

use std::ops::RangeInclusive;

use egui::{
    Align2, Color32, CursorIcon, EventFilter, FontId, Key, Modifiers, Rect, Response, Rgba, Sense,
    Ui, Widget, vec2,
};

use crate::{geometry::fill_squircle, motion::spring, theme::Palette};

const ROW: f32 = 42.0;
const HEIGHT: f32 = ROW * 3.0;

/// A three-row integer picker with an emphasized center selection.
///
/// Click an adjacent row, scroll, or drag vertically to change the value.
/// When focused, use ↑/↓ for single steps, Page Up/Down for ten steps,
/// and Home/End to jump to the bounds.
///
/// Enabled pickers normalize out-of-range values. An empty range displays
/// a dash and leaves the value untouched. Disabled pickers never mutate it.
///
/// ```
/// # fn demo(ui: &mut egui::Ui) {
/// # use miuix::NumberPicker;
/// # let mut minutes = 30;
/// ui.add(NumberPicker::new(&mut minutes, 0..=59).width(96.0));
/// # }
/// ```
#[must_use = "Add the picker to a Ui with ui.add(...)"]
pub struct NumberPicker<'a> {
    value: &'a mut i32,
    range: RangeInclusive<i32>,
    width: f32,
}

impl<'a> NumberPicker<'a> {
    /// Creates a picker with inclusive bounds and a default width of 112 points.
    pub fn new(value: &'a mut i32, range: RangeInclusive<i32>) -> Self {
        Self {
            value,
            range,
            width: 112.0,
        }
    }

    /// Sets the requested width in logical points.
    pub fn width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.width = width.max(32.0);
        }
        self
    }
}

#[derive(Clone, Copy, Default)]
struct PickerState {
    value: i32,
    drag: f64,
    wheel: f64,
    last_wheel: f64,
    last_y: Option<f32>,
    phase: bool,
    from: f32,
}

// Keep fractional movement between frames. Every i32 is exactly
// representable as f64, including both ends of the full integer range.
fn advance(value: i32, rows: f64, carry: &mut f64, lo: i32, hi: i32) -> i32 {
    if !rows.is_finite() {
        return value;
    }
    let position = (f64::from(value) + *carry + rows).clamp(f64::from(lo), f64::from(hi));
    let next = position.round() as i32;
    *carry = position - f64::from(next);
    next
}

fn step(value: i32, delta: i32, lo: i32, hi: i32) -> i32 {
    value.saturating_add(delta).clamp(lo, hi)
}

fn keyboard(ui: &Ui, value: i32, lo: i32, hi: i32) -> Option<i32> {
    ui.input_mut(|input| {
        let mut pressed = |key| input.consume_key(Modifiers::NONE, key);
        if pressed(Key::Home) {
            return Some(lo);
        }
        if pressed(Key::End) {
            return Some(hi);
        }
        for (key, delta) in [
            (Key::ArrowUp, -1),
            (Key::ArrowDown, 1),
            (Key::PageUp, -10),
            (Key::PageDown, 10),
        ] {
            if pressed(key) {
                return Some(step(value, delta, lo, hi));
            }
        }
        None
    })
}

impl Widget for NumberPicker<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let lo = *self.range.start();
        let hi = *self.range.end();
        let empty = self.range.is_empty();
        let active = ui.is_enabled() && !empty && lo < hi;
        let sense = if active {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let width = self.width.min(ui.available_width().max(0.0));
        let (rect, mut response) = ui.allocate_exact_size(vec2(width, HEIGHT), sense);
        let id = response.id.with("number_picker");
        let mut value = if empty {
            *self.value
        } else {
            (*self.value).clamp(lo, hi)
        };
        let before = value;

        let mut state = ui.data_mut(|data| data.get_temp::<PickerState>(id).unwrap_or_default());
        if !active || state.value != value {
            state = PickerState::default();
        }

        if active {
            let dragging = response.dragged();
            response = response.on_hover_cursor(if dragging {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });

            if response.clicked() || response.drag_started() {
                response.request_focus();
            }
            if response.has_focus() {
                ui.memory_mut(|memory| {
                    memory.set_focus_lock_filter(
                        response.id,
                        EventFilter {
                            vertical_arrows: true,
                            ..Default::default()
                        },
                    );
                });
            }

            if dragging || response.drag_stopped() {
                state.wheel = 0.0;
                state.from = 0.0;
                let (origin, pointer) =
                    ui.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()));
                if response.drag_started() {
                    state.last_y = origin.map(|p| p.y);
                    state.drag = 0.0;
                }
                if let Some(pos) = pointer {
                    let previous = state.last_y.replace(pos.y).unwrap_or(pos.y);
                    let rows = f64::from(previous - pos.y) / f64::from(ROW);
                    value = advance(value, rows, &mut state.drag, lo, hi);
                }
                if response.drag_stopped() {
                    state.from = -(state.drag as f32);
                    state.phase = !state.phase;
                    state.drag = 0.0;
                    state.last_y = None;
                }
            } else {
                state.drag = 0.0;
                state.last_y = None;

                if response.clicked() {
                    state.wheel = 0.0;
                    if let Some(pos) = response.interact_pointer_pos() {
                        let dy = pos.y - rect.center().y;
                        if dy.abs() > ROW * 0.5 {
                            value = step(value, dy.signum() as i32, lo, hi);
                        }
                    }
                } else if response.hovered() {
                    ui.input_mut(|input| {
                        let delta = input.smooth_scroll_delta.y;
                        if delta == 0.0 || !delta.is_finite() || input.modifiers != Modifiers::NONE
                        {
                            return;
                        }
                        if input.time - state.last_wheel > 0.3 {
                            state.wheel = 0.0;
                        }
                        // Let an enclosing scroll area continue at the bounds.
                        if state.wheel == 0.0
                            && ((value == lo && delta > 0.0) || (value == hi && delta < 0.0))
                        {
                            return;
                        }
                        input.smooth_scroll_delta.y = 0.0;
                        state.last_wheel = input.time;
                        let rows = -f64::from(delta) / f64::from(ROW);
                        value = advance(value, rows, &mut state.wheel, lo, hi);
                    });
                }

                if response.has_focus()
                    && let Some(next) = keyboard(ui, value, lo, hi)
                {
                    state.wheel = 0.0;
                    value = next;
                }

                if value != before {
                    state.from = (f64::from(value) - f64::from(before)).clamp(-1.0, 1.0) as f32;
                    state.phase = !state.phase;
                }
            }
        }

        if ui.is_enabled() && !empty && value != *self.value {
            *self.value = value;
            response.mark_changed();
        }

        state.value = value;
        ui.data_mut(|data| data.insert_temp(id, state));

        // Animate a local displacement to preserve precision at large values.
        let target = if state.phase { 1.0 } else { 0.0 };
        let progress = spring(ui, id.with("snap"), target).clamp(0.0, 1.0);
        let offset = state.from * (target - progress).abs() - state.drag as f32;

        if ui.is_rect_visible(rect) && rect.width() > 0.0 {
            let palette = Palette::of(ui);
            let painter = ui.painter_at(rect);
            let center = rect.center();
            let band = Rect::from_center_size(center, vec2((width - 6.0).max(0.0), ROW - 2.0));
            let radius = 13.0_f32.min(band.width() * 0.5);
            let main = if active {
                palette.primary
            } else {
                palette.disabled_text
            };
            let dim = if active {
                palette.foreground_variant
            } else {
                palette.disabled_text
            };
            let fill = if active {
                palette.secondary_variant
            } else {
                palette.disabled
            };

            if active && response.has_focus() {
                fill_squircle(&painter, band.expand(1.5), radius + 1.5, main);
            }
            fill_squircle(&painter, band, radius, fill);

            if active && response.hovered() {
                fill_squircle(&painter, band, radius, main.gamma_multiply(0.06));
            }

            if empty {
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    "—",
                    FontId::proportional(20.0),
                    dim,
                );
                return response;
            }

            for index in -2_i32..=2 {
                let Some(number) = value.checked_add(index) else {
                    continue;
                };
                if number < lo || number > hi {
                    continue;
                }
                let row = index as f32 + offset;
                let distance = row.abs();
                if distance >= 1.5 {
                    continue;
                }

                let emphasis = (1.0 - distance).clamp(0.0, 1.0);
                let opacity = ((1.5 - distance) * 2.0).clamp(0.0, 1.0);
                let color =
                    Color32::from(Rgba::from(dim) * (1.0 - emphasis) + Rgba::from(main) * emphasis);
                let text = number.to_string();
                let fit = (width - 14.0).max(1.0) / (text.len() as f32 * 0.62);
                let font = FontId::proportional((17.0 + 6.0 * emphasis).min(fit));
                let pos = center + vec2(0.0, row * ROW);
                painter.text(
                    pos,
                    Align2::CENTER_CENTER,
                    text,
                    font,
                    color.gamma_multiply(opacity),
                );
            }
        }

        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_saturate_at_integer_and_custom_bounds() {
        assert_eq!(step(i32::MAX, 10, 0, i32::MAX), i32::MAX);
        assert_eq!(step(i32::MIN, -10, i32::MIN, 0), i32::MIN);
        assert_eq!(step(8, 10, -9, 9), 9);
        assert_eq!(step(-8, -10, -9, 9), -9);
    }

    #[test]
    fn fractional_motion_accumulates_and_reverses() {
        let mut carry = 0.0;
        let mut value = advance(5, 0.375, &mut carry, 0, 10);
        assert_eq!(value, 5);
        value = advance(value, 0.375, &mut carry, 0, 10);
        assert_eq!((value, carry), (6, -0.25));
        value = advance(value, -0.75, &mut carry, 0, 10);
        assert_eq!((value, carry), (5, 0.0));
    }

    #[test]
    fn overscroll_does_not_accumulate_at_bounds() {
        let mut carry = 0.0;
        assert_eq!(advance(9, 1000.0, &mut carry, 0, 10), 10);
        assert_eq!(carry, 0.0);
        assert_eq!(advance(10, -1.0, &mut carry, 0, 10), 9);
        assert_eq!(advance(9, -1000.0, &mut carry, 0, 10), 0);
        assert_eq!(carry, 0.0);
    }

    #[test]
    fn full_integer_range_preserves_precision() {
        let (lo, hi) = (i32::MIN, i32::MAX);
        let mut carry = 0.0;
        assert_eq!(advance(lo, 4_294_967_295.0, &mut carry, lo, hi), hi);
        assert_eq!(advance(hi, -1.0, &mut carry, lo, hi), hi - 1);
        assert_eq!(advance(hi, -f64::MAX, &mut carry, lo, hi), lo);
        assert_eq!(advance(lo, f64::NAN, &mut carry, lo, hi), lo);
        assert_eq!(carry, 0.0);
    }
}
