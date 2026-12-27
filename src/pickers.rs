// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 basic/NumberPicker.kt.

//! A vertical, integer-valued wheel picker with Miuix styling.

use std::ops::RangeInclusive;

use egui::{
    Align2, Color32, CursorIcon, EventFilter, FontId, Key, Modifiers, Rect, Response, Rgba, Sense,
    Ui, Widget, WidgetInfo, vec2,
};

use crate::{geometry::fill_squircle, motion::spring, theme::Palette};

const ROW: f32 = 42.0;

/// An integer picker with an emphasized center selection.
///
/// Click a visible row, scroll, or drag vertically to change the value.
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
/// ui.add(NumberPicker::new(&mut minutes, 0..=59).width(96.0)
///     .visible_item_count(5).wrap_around(true).label(|n| format!("{n:02}")));
/// # }
/// ```
#[must_use = "Add the picker to a Ui with ui.add(...)"]
pub struct NumberPicker<'a> {
    value: &'a mut i32,
    range: RangeInclusive<i32>,
    width: f32,
    count: usize,
    height: f32,
    wrap: bool,
    label: Option<Box<dyn Fn(i32) -> String + 'a>>,
}

impl<'a> NumberPicker<'a> {
    /// Creates a picker with inclusive bounds and a default width of 112 points.
    pub fn new(value: &'a mut i32, range: RangeInclusive<i32>) -> Self {
        Self {
            value,
            range,
            width: 112.0,
            count: 3,
            height: ROW,
            wrap: false,
            label: None,
        }
    }

    /// Sets the requested width in logical points.
    pub fn width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.width = width.max(32.0);
        }
        self
    }

    /// Show an odd number of rows with a single centered selection.
    /// Counts below three become three. Even counts round up.
    pub fn visible_item_count(mut self, count: usize) -> Self {
        self.count = count.max(3) | 1;
        self
    }

    /// Vertical spacing in logical points. The outer rows retain 21 points
    /// of padding from center to edge, as in NumberPickerDefaults.
    pub fn item_height(mut self, height: f32) -> Self {
        if height.is_finite() && height > 0.0 {
            self.height = height.max(1.0);
        }
        self
    }

    /// Continue from the opposite bound for pointer, wheel and arrow input.
    pub fn wrap_around(mut self, enabled: bool) -> Self {
        self.wrap = enabled;
        self
    }

    /// Format each visible value, e.g. for zero-padded dates or day names.
    pub fn label(mut self, format: impl Fn(i32) -> String + 'a) -> Self {
        self.label = Some(Box::new(format));
        self
    }

    fn text(&self, value: i32) -> String {
        self.label
            .as_ref()
            .map_or_else(|| value.to_string(), |format| format(value))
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
    velocity: f64,
    fling_frame: u64,
}

impl PickerState {
    fn settle(&mut self) {
        self.from = -(self.drag as f32);
        self.phase = !self.phase;
        self.drag = 0.0;
        self.velocity = 0.0;
    }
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

#[derive(Clone, Copy)]
struct Wheel {
    lo: i32,
    hi: i32,
    wrap: bool,
}

impl Wheel {
    // i32::MIN..=i32::MAX has 2^32 entries. Use a wider signed type for
    // intermediate differences and Euclidean remainders in both directions.
    fn len(self) -> i64 {
        i64::from(self.hi) - i64::from(self.lo) + 1
    }

    fn wrapped(self, value: i32, delta: i64) -> i32 {
        let start = i64::from(self.lo);
        (start + (i64::from(value) - start + delta).rem_euclid(self.len())) as i32
    }

    fn step(self, value: i32, delta: i32) -> i32 {
        if self.wrap {
            self.wrapped(value, i64::from(delta))
        } else {
            step(value, delta, self.lo, self.hi)
        }
    }

    fn row(self, value: i32, delta: i32) -> Option<i32> {
        if self.wrap {
            Some(self.step(value, delta))
        } else {
            value
                .checked_add(delta)
                .filter(|n| (self.lo..=self.hi).contains(n))
        }
    }

    fn advance(self, value: i32, rows: f64, carry: &mut f64) -> i32 {
        if !self.wrap {
            return advance(value, rows, carry, self.lo, self.hi);
        }
        if !rows.is_finite() {
            return value;
        }
        let distance = *carry + rows % self.len() as f64;
        let whole = distance.round();
        *carry = distance - whole;
        self.wrapped(value, whole as i64)
    }

    fn at_edge(self, value: i32, direction: f64) -> bool {
        !self.wrap && ((value == self.lo && direction < 0.) || (value == self.hi && direction > 0.))
    }
}

fn keyboard(ui: &Ui, value: i32, wheel: Wheel) -> Option<(i32, f32)> {
    ui.input_mut(|input| {
        let mut pressed = |key| input.consume_key(Modifiers::NONE, key);
        if pressed(Key::Home) {
            return Some((wheel.lo, -1.));
        }
        if pressed(Key::End) {
            return Some((wheel.hi, 1.));
        }
        for (key, delta) in [
            (Key::ArrowUp, -1),
            (Key::ArrowDown, 1),
            (Key::PageUp, -10),
            (Key::PageDown, 10),
        ] {
            if pressed(key) {
                return Some((wheel.step(value, delta), delta.signum() as f32));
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
        let wheel = Wheel {
            lo,
            hi,
            wrap: self.wrap && lo < hi,
        };
        let pitch = self.height;
        let half = (self.count / 2).min((i32::MAX - 2) as usize) as i32;
        let height = (ROW + 2.0 * half as f32 * pitch).min(f32::MAX);
        let active = ui.is_enabled() && !empty && lo < hi;
        let sense = if active {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let width = self.width.min(ui.available_width().max(0.0));
        let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), sense);
        let id = response
            .id
            .with(("number_picker", lo, hi, wheel.wrap, pitch.to_bits(), half));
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
                state.velocity = 0.0;
                let (origin, pointer) =
                    ui.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()));
                if response.drag_started() {
                    state.last_y = origin.map(|p| p.y);
                    state.drag = 0.0;
                }
                if let Some(pos) = pointer {
                    let previous = state.last_y.replace(pos.y).unwrap_or(pos.y);
                    let rows = f64::from(previous - pos.y) / f64::from(pitch);
                    value = wheel.advance(value, rows, &mut state.drag);
                }
                if response.drag_stopped() {
                    let velocity =
                        -f64::from(ui.input(|i| i.pointer.velocity().y)) / f64::from(pitch);
                    if ui.style().animation_time > 0.
                        && velocity.is_finite()
                        && velocity.abs() > 1.
                        && !wheel.at_edge(value, velocity)
                    {
                        state.velocity = velocity;
                        state.fling_frame = ui.ctx().cumulative_frame_nr();
                        ui.ctx().request_repaint();
                    } else {
                        state.settle();
                    }
                    state.last_y = None;
                }
            } else {
                state.last_y = None;
                let mut direction = 0.;

                if response.clicked() {
                    state.wheel = 0.0;
                    if let Some(pos) = response.interact_pointer_pos() {
                        let dy = pos.y - rect.center().y;
                        let delta = ((dy / pitch).round() as i32).clamp(-half, half);
                        if let Some(next) = wheel.row(value, delta) {
                            direction = delta.signum() as f32;
                            value = next;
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
                        if state.wheel == 0.0 && wheel.at_edge(value, -f64::from(delta)) {
                            return;
                        }
                        input.smooth_scroll_delta.y = 0.0;
                        state.last_wheel = input.time;
                        let rows = -f64::from(delta) / f64::from(pitch);
                        direction = rows.signum() as f32;
                        value = wheel.advance(value, rows, &mut state.wheel);
                    });
                }

                if response.has_focus()
                    && let Some((next, sign)) = keyboard(ui, value, wheel)
                {
                    state.wheel = 0.0;
                    value = next;
                    direction = sign;
                }

                if direction != 0. || response.is_pointer_button_down_on() || response.clicked() {
                    state.velocity = 0.;
                    state.drag = 0.;
                    if value != before {
                        // A wrap from the last row to the first still moves forward.
                        state.from = direction;
                        state.phase = !state.phase;
                    }
                } else if state.velocity != 0. {
                    // Integrate the exponential decay once per frame, even during
                    // multiple egui layout passes. The final fraction springs home.
                    const FRICTION: f64 = 8.4;
                    let frame = ui.ctx().cumulative_frame_nr();
                    if state.fling_frame != frame {
                        state.fling_frame = frame;
                        let dt = f64::from(ui.input(|i| i.stable_dt));
                        let decay = (-FRICTION * dt).exp();
                        let rows = state.velocity * (1. - decay) / FRICTION;
                        state.velocity *= decay;
                        value = wheel.advance(value, rows, &mut state.drag);
                    }
                    if state.velocity.abs() < 0.1
                        || ui.style().animation_time <= 0.
                        || (state.drag == 0. && wheel.at_edge(value, state.velocity))
                    {
                        state.settle();
                    } else {
                        ui.ctx().request_repaint();
                    }
                }
            }
        }

        if ui.is_enabled() && !empty && value != *self.value {
            *self.value = value;
            response.mark_changed();
        }
        if !empty {
            response.widget_info(|| {
                WidgetInfo::slider(
                    active,
                    f64::from(value),
                    format!("{} ({lo}–{hi})", self.text(value)),
                )
            });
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
            let band =
                Rect::from_center_size(center, vec2((width - 6.0).max(0.0), (pitch - 2.0).max(1.)));
            let radius = 13.0_f32.min(band.width().min(band.height()) * 0.5);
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

            let span = half as f32 + 0.5;
            let clip = painter.clip_rect();
            let first =
                (((clip.top() - center.y) / pitch - offset - 1.).floor() as i32).max(-half - 1);
            let last =
                (((clip.bottom() - center.y) / pitch - offset + 1.).ceil() as i32).min(half + 1);
            for index in first..=last {
                let Some(number) = wheel.row(value, index) else {
                    continue;
                };
                let row = index as f32 + offset;
                let distance = row.abs();
                if distance >= span {
                    continue;
                }

                let normalized = distance / span;
                let (emphasis, opacity, size) = if half == 1 {
                    let focus = (1.0 - distance).clamp(0.0, 1.0);
                    (
                        focus,
                        ((1.5 - distance) * 2.0).clamp(0.0, 1.0),
                        17. + 6. * focus,
                    )
                } else {
                    (
                        1. - normalized,
                        (1. - normalized) * (1. - normalized * 0.5),
                        23. * (1. - normalized * 0.2),
                    )
                };
                let color =
                    Color32::from(Rgba::from(dim) * (1.0 - emphasis) + Rgba::from(main) * emphasis);
                let text = self.text(number);
                let fit = (width - 14.0).max(1.0) / (text.chars().count().max(1) as f32 * 0.62);
                let font = FontId::proportional(size.min(fit).min(pitch));
                let pos = center + vec2(0.0, row * pitch);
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
    use egui::{CentralPanel, Context, Event, PointerButton, Pos2, RawInput};

    #[test]
    fn cyclic_motion_crosses_negative_and_full_integer_bounds() {
        let wheel = Wheel {
            lo: -2,
            hi: 2,
            wrap: true,
        };
        assert_eq!(wheel.row(-2, -1), Some(2));
        assert_eq!(wheel.step(2, 11), -2);
        assert_eq!(wheel.step(-2, -11), 2);
        let mut carry = 0.;
        let value = wheel.advance(2, 5.75, &mut carry);
        assert_eq!((value, carry), (-2, -0.25));
        assert_eq!(wheel.advance(value, -0.75, &mut carry), 2);
        assert_eq!(carry, 0.);
        let full = Wheel {
            lo: i32::MIN,
            hi: i32::MAX,
            wrap: true,
        };
        assert_eq!(full.step(i32::MAX, 1), i32::MIN);
        assert_eq!(full.step(i32::MIN, -1), i32::MAX);
        assert_eq!(full.advance(42, 4_294_967_296., &mut carry), 42);
    }

    #[test]
    fn legacy_defaults_and_custom_labels() {
        let mut value = 7;
        let picker = NumberPicker::new(&mut value, 0..=59);
        assert_eq!((picker.count, picker.height, picker.wrap), (3, 42., false));
        assert_eq!(picker.text(7), "7");
        let picker = picker
            .visible_item_count(4)
            .item_height(36.)
            .label(|v| format!("{v:02}"));
        assert_eq!((picker.count, picker.height), (5, 36.));
        assert_eq!(picker.text(7), "07");
        assert_eq!(picker.visible_item_count(0).item_height(f32::NAN).count, 3);
    }

    fn frame(
        ctx: &Context,
        value: &mut i32,
        events: Vec<Event>,
        scroll: f32,
        wrap: bool,
    ) -> (Rect, f32) {
        let mut result = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 480.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.style_mut().animation_time = 0.;
                ui.input_mut(|i| i.smooth_scroll_delta.y = scroll);
                let response = ui.add(
                    NumberPicker::new(value, 0..=23)
                        .visible_item_count(7)
                        .item_height(36.)
                        .wrap_around(wrap),
                );
                result = Some((response.rect, ui.input(|i| i.smooth_scroll_delta.y)));
            });
        });
        result.unwrap()
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn outer_rows_and_keyboard_share_wrapping_and_bounds() {
        let ctx = Context::default();
        let mut value = 22;
        let (rect, _) = frame(&ctx, &mut value, vec![], 0., true);
        assert_eq!(rect.height(), 6. * 36. + 42.);
        let pos = rect.center() + vec2(0., 3. * 36.);
        frame(
            &ctx,
            &mut value,
            vec![
                Event::PointerMoved(pos),
                button(pos, true),
                button(pos, false),
            ],
            0.,
            true,
        );
        assert_eq!(value, 1);
        for (key, expected) in [
            (Key::Home, 0),
            (Key::ArrowUp, 23),
            (Key::ArrowDown, 0),
            (Key::PageUp, 14),
            (Key::End, 23),
        ] {
            let event = Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            frame(&ctx, &mut value, vec![event], 0., true);
            assert_eq!(value, expected);
        }
    }

    #[test]
    fn wheel_hands_off_at_a_fixed_edge_and_drag_respects_row_pitch() {
        let ctx = Context::default();
        let mut value = 23;
        let start = frame(&ctx, &mut value, vec![], 0., false).0.center();
        let (_, remaining) = frame(
            &ctx,
            &mut value,
            vec![Event::PointerMoved(start)],
            -36.,
            false,
        );
        assert_eq!((value, remaining), (23, -36.));
        let (_, remaining) = frame(&ctx, &mut value, vec![], -36., true);
        assert_eq!((value, remaining), (0, 0.));
        frame(&ctx, &mut value, vec![button(start, true)], 0., true);
        let end = start + vec2(0., 72.);
        frame(&ctx, &mut value, vec![Event::PointerMoved(end)], 0., true);
        frame(&ctx, &mut value, vec![button(end, false)], 0., true);
        assert_eq!(value, 22);
    }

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
