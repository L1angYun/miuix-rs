// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 basic/NumberPicker.kt.

//! A vertical, integer-valued wheel picker with Miuix styling.

use std::{borrow::Cow, ops::RangeInclusive};

use egui::{
    Align2, Color32, CursorIcon, EventFilter, FontId, Key, Modifiers, Response, Sense, Ui, Widget,
    WidgetInfo, vec2,
};

use crate::{
    Colors,
    haptic::{HapticFeedbackType, perform_haptic_feedback, perform_haptic_feedback_at},
    typography::{FontWeight, TextStyle, TextStyles},
};

mod labels;

const ROW: f32 = 42.0;

/// Text colors for the selected row and outer rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberPickerColors {
    pub selected: Color32,
    pub unselected: Color32,
    pub disabled_selected: Color32,
    pub disabled_unselected: Color32,
}

impl NumberPickerColors {
    pub fn of(ui: &Ui) -> Self {
        let c = Colors::of(ui);
        Self {
            selected: c.on_surface,
            unselected: c.on_surface_secondary,
            disabled_selected: c.disabled_on_secondary_variant,
            disabled_unselected: c.disabled_on_secondary_variant,
        }
    }

    fn sample(self, enabled: bool, t: f32) -> Color32 {
        let (a, b) = if enabled {
            (self.selected, self.unselected)
        } else {
            (self.disabled_selected, self.disabled_unselected)
        };
        // Kotlin interpolates straight sRGB before applying graphicsLayer alpha.
        let start = a.to_srgba_unmultiplied();
        let end = b.to_srgba_unmultiplied();
        let channel = |i: usize| egui::lerp(start[i] as f32..=end[i] as f32, t);
        let fade = (1. - t) * (1. - 0.5 * t);
        Color32::from_rgba_unmultiplied(
            channel(0).round() as u8,
            channel(1).round() as u8,
            channel(2).round() as u8,
            (channel(3) * fade).round() as u8,
        )
    }
}

/// An integer picker with an emphasized center selection.
///
/// Drag vertically to change the value. A touch tap leaves the wheel alone.
/// With a mouse, you can also scroll or, by default, click a visible row.
/// When focused, use ↑/↓ for single steps, Page Up/Down for ten steps,
/// and Home/End to jump to the bounds.
/// During a drag or its fling, changes of the nearest row request
/// `TextHandleMove` feedback even before the selection is committed.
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
    click_to_select: bool,
    label: Label<'a>,
    colors: Option<NumberPickerColors>,
    style: Option<TextStyle>,
}

enum Label<'a> {
    Number,
    Format(Box<dyn Fn(i32) -> String + 'a>),
    Names(&'a [&'a str]),
}

impl<'a> NumberPicker<'a> {
    /// Five visible rows and inclusive bounds. Fills the available width.
    pub fn new(value: &'a mut i32, range: RangeInclusive<i32>) -> Self {
        Self {
            value,
            range,
            width: f32::INFINITY,
            count: 5,
            height: ROW,
            wrap: false,
            click_to_select: true,
            label: Label::Number,
            colors: None,
            style: None,
        }
    }

    /// Override the four theme colors for enabled and disabled rows.
    pub fn colors(mut self, colors: NumberPickerColors) -> Self {
        self.colors = Some(colors);
        self
    }

    /// Override the theme's title1 style. Outer rows scale with their distance.
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.style = Some(style);
        self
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

    /// Allow clicking a visible row with the mouse. Enabled by default.
    /// Disable this to match Compose's vertical drag gesture. A stationary
    /// press then leaves a moving wheel alone. Scrolling and keys still work.
    pub fn click_to_select(mut self, enabled: bool) -> Self {
        self.click_to_select = enabled;
        self
    }

    /// Format each visible value, e.g. for zero-padded dates or day names.
    pub fn label(mut self, format: impl Fn(i32) -> String + 'a) -> Self {
        self.label = Label::Format(Box::new(format));
        self
    }

    /// Borrow names in range order, starting at the lower bound. Missing
    /// entries fall back to the number. Useful for localized weekdays or
    /// months without allocating a string for each visible row every frame.
    ///
    /// ```
    /// # fn demo(ui: &mut egui::Ui, weekday: &mut i32) {
    /// let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    /// ui.add(miuix::NumberPicker::new(weekday, 1..=7).labels(&days).wrap_around(true));
    /// # }
    /// ```
    pub fn labels(mut self, labels: &'a [&'a str]) -> Self {
        self.label = Label::Names(labels);
        self
    }

    fn caption(&self, value: i32) -> Option<Cow<'a, str>> {
        match &self.label {
            Label::Number => None,
            Label::Format(format) => Some(Cow::Owned(format(value))),
            Label::Names(names) => {
                let index =
                    usize::try_from(i64::from(value) - i64::from(*self.range.start())).ok()?;
                names.get(index).copied().map(Cow::Borrowed)
            }
        }
    }

    fn text(&self, value: i32) -> Cow<'a, str> {
        self.caption(value)
            .unwrap_or_else(|| Cow::Owned(value.to_string()))
    }
}

const FLING_STOP: f64 = 0.1; // rows per second
// NumberPicker.kt uses spring<Float> without overriding the default
// visibility threshold. Its Animatable works in rows, not pixels.
const SNAP_THRESHOLD: f32 = 0.01;
const WHEEL_TIMEOUT: f64 = 0.3;

// A picker can disappear with a fling still in progress, e.g. when a
// date/time dialog closes. Evict the preview if it isn't presented again.
type Wheels = egui::cache::FramePublisher<egui::Id, Option<(egui::Id, PickerState)>>;

#[derive(Clone, Copy, Default)]
struct PickerState {
    value: i32,
    drag: f64,
    // Keep the unrounded remainder in points across physical input packets.
    // Only animation and painting use a fractional number of rows.
    input_points: f64,
    last_wheel: f64,
    wheel_tail: bool,
    last_y: Option<f32>,
    // Only the primary press acquired by this picker may finish a drag.
    // egui may keep reporting the same drag after a touch cancellation.
    held: bool,
    drag_only: bool,
    // Changes during touch drags belong to the wheel until fling and snap finish.
    preview: Option<i32>,
    from: f32,
    snap_start: f64,
    painted_offset: f32,
    frame: u64,
    velocity: f64,
    fling_frame: u64,
}

impl PickerState {
    fn snap(&mut self, from: f32, now: f64) {
        self.from = from;
        self.snap_start = now;
        self.drag = 0.;
        self.velocity = 0.;
    }

    fn settle(&mut self, now: f64) {
        self.snap(-(self.drag as f32), now);
    }

    fn coast(&mut self, dt: f64) -> f64 {
        // Match exponentialDecay(frictionMultiplier = 2). Integrate only up
        // to its stopping speed so the last frame cannot change a half-row tie.
        const FRICTION: f64 = 8.4;
        let speed = self.velocity.abs();
        let next = (speed * (-FRICTION * dt.max(0.)).exp()).max(FLING_STOP);
        let rows = (speed - next).copysign(self.velocity) / FRICTION;
        self.velocity = next.copysign(self.velocity);
        rows
    }

    fn hold(&mut self) {
        self.velocity = 0.;
        self.drag = -f64::from(self.painted_offset);
        self.from = 0.;
        self.input_points = 0.;
    }

    fn sample(&mut self, now: f64, animate: bool) -> f32 {
        // FloatSpringSpec samples whole milliseconds of total play time.
        // Unit mass, critical damping and stiffness 400 give omega = 20/s.
        let mut remaining = 0.;
        if animate && self.from != 0. {
            let ns = ((now - self.snap_start) * 1e9).round() as u64;
            let t = (ns / 1_000_000) as f32 * 0.02;
            remaining = self.from * (1. + t) * (-t).exp();
        }
        if remaining.abs() <= SNAP_THRESHOLD {
            self.from = 0.;
            remaining = 0.;
        }
        self.painted_offset = remaining - self.drag as f32;
        self.painted_offset
    }

    fn click_delta(&self, from_center: f32, pitch: f32, half: i32) -> i32 {
        // The painter includes an extra row when a snap moves its center
        // inside the visible span. At exactly half a pitch it is still hidden.
        let first = -half - i32::from(self.painted_offset > 0.5);
        let last = half + i32::from(self.painted_offset < -0.5);
        (nearest_row(f64::from(from_center / pitch - self.painted_offset)) as i32)
            .clamp(first, last)
    }
}

// Compose fastRoundToInt breaks ties toward positive infinity. Keeping
// -0.5 on the current row stabilizes the residual of a +0.5 step.
fn nearest_row(position: f64) -> f64 {
    let floor = position.floor();
    if position - floor >= 0.5 {
        floor + 1.
    } else {
        floor
    }
}

// Record actual pointer events for the release tangent. Repaint-only
// frames and UP have no movement, even though slider_pointer still returns
// a position. A real MOVE can repeat the previous coordinate while braking.
fn drag_velocity(
    ui: &Ui,
    id: egui::Id,
    pressed: bool,
    y: f32,
    drag: Option<&crate::controls::SliderPointer>,
) -> f64 {
    let frame = ui.ctx().cumulative_frame_nr();
    let (now, moved) = ui.input(|i| {
        let moved = drag.is_some_and(|p| {
            matches!(
                i.events.get(p.input_index),
                Some(egui::Event::PointerMoved(_))
            )
        });
        (i.time, moved)
    });
    // PointerInputChange uses whole milliseconds, including at 60 Hz.
    let stamp = ((now * 1e9).round() / 1e6).floor() / 1000.;
    let key = egui::Id::new(("miuix.number_picker.velocity", ui.ctx().viewport_id()));
    ui.data_mut(|data| {
        let (owner, last_frame, history, motion) = data.get_temp_mut_or_insert_with(key, || {
            (
                id,
                frame,
                egui::util::History::<f32>::new(2..1000, 0.1),
                crate::nav::GestureVelocity::default(),
            )
        });
        if pressed || *owner != id {
            *owner = id;
            history.clear();
            *motion = Default::default();
        }
        if *last_frame != frame || history.is_empty() {
            history.add(now, y);
            if pressed || moved {
                motion.add(stamp, y);
            }
            *last_frame = frame;
        }
        if !drag.is_some_and(|p| p.released) {
            return 0.;
        }
        if let Some(velocity) = motion.velocity_before_up(stamp) {
            return f64::from(velocity);
        }
        // A backend may coalesce a flick into one move. Keep the bounded
        // frame average for this case, including the short hold until UP.
        if history.len() >= 3 && history.duration() > 0.01 {
            f64::from(history.velocity().unwrap_or_default())
        } else {
            0.
        }
    })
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
        self.advance_points(value, rows, 1., carry)
    }

    // Sum displacement before dividing by pitch. For example, 21 separate
    // -1/42 row packets would add up to slightly less than -0.5. Work relative
    // to the current row even at the ends of the full integer range.
    fn advance_points(self, value: i32, delta: f64, pitch: f64, carry: &mut f64) -> i32 {
        if !delta.is_finite() {
            return value;
        }
        let distance = if self.wrap {
            *carry + delta % (self.len() as f64 * pitch)
        } else {
            (*carry + delta).clamp(
                (f64::from(self.lo) - f64::from(value)) * pitch,
                (f64::from(self.hi) - f64::from(value)) * pitch,
            )
        };
        let whole = nearest_row(distance / pitch);
        *carry = distance - whole * pitch;
        if self.wrap {
            self.wrapped(value, whole as i64)
        } else {
            (i64::from(value) + whole as i64) as i32
        }
    }

    fn at_edge(self, value: i32, fraction: f64, direction: f64) -> bool {
        // The nearest row may be the endpoint half a pitch before the wheel
        // reaches it. Keep coasting until its center hits the actual bound.
        !self.wrap
            && fraction == 0.
            && ((value == self.lo && direction < 0.) || (value == self.hi && direction > 0.))
    }
}

fn keyboard(ui: &Ui, value: i32, wheel: Wheel) -> Option<(i32, f32)> {
    ui.input_mut(|input| {
        // A backend can batch repeats and different keys in the same frame.
        // Apply them in order since clamping and jumps are not commutative.
        let mut current = value;
        let mut direction = None;
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if !modifiers.matches_logically(Modifiers::NONE) {
                return true;
            }
            let (next, sign) = match key {
                Key::Home => (wheel.lo, -1.),
                Key::End => (wheel.hi, 1.),
                Key::ArrowUp => (wheel.step(current, -1), -1.),
                Key::ArrowDown => (wheel.step(current, 1), 1.),
                Key::PageUp => (wheel.step(current, -10), -1.),
                Key::PageDown => (wheel.step(current, 10), 1.),
                _ => return true,
            };
            current = next;
            direction = Some(sign);
            false
        });
        direction.map(|sign| (current, sign))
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
            wrap: self.wrap && !empty,
        };
        let pitch = self.height;
        let half = (self.count / 2).min((i32::MAX - 2) as usize) as i32;
        // Compose rounds the entire wheel constraint once. The item pitch
        // remains fractional for drawing and for drag/fling calculations.
        let height =
            crate::typography::platform_dp(ui, ROW + 2.0 * half as f32 * pitch).min(f32::MAX);
        let active = ui.is_enabled() && !empty && lo < hi;
        let sense = if active {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let width = self.width.min(ui.available_width().max(0.0));
        let width = if width.is_finite() { width } else { 112. };
        let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), sense);
        // A date picker can change its range every time the month changes.
        // Keep one state slot per wheel, invalidating its preview in place.
        let id = response.id.with("number_picker");
        let config = id.with((lo, hi, wheel.wrap, pitch.to_bits(), half));
        let mut value = if empty {
            *self.value
        } else {
            (*self.value).clamp(lo, hi)
        };
        let bound = value;
        let frame = ui.ctx().cumulative_frame_nr();
        let now = ui.input(|i| i.time);
        let animate = ui.style().animation_time > 0.;
        let previous = ui.memory_mut(|m| m.caches.cache::<Wheels>().get(&id).copied().flatten());
        let mut state = previous
            .filter(|(key, _)| *key == config)
            .map_or_else(PickerState::default, |(_, state)| state);
        // As with Modifier.draggable(Vertical), capture the gesture on the
        // first vertical movement past slop. The helper also preserves the
        // last movement when it and pointer-up arrive in the same packet.
        let gesture = crate::controls::slider_pointer(ui, &response, true, || config);
        gesture.filter_click(&mut response);
        let drag = gesture.edit.as_ref().filter(|p| !p.tap);
        let (pressed, down, cancelled, touch_start) = ui.input(|i| {
            let cancel = !i.focused
                || (state.held && i.key_pressed(Key::Escape))
                || i.events
                    .iter()
                    .any(|event| matches!(event, egui::Event::WindowFocused(false)));
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                cancel,
                i.pointer.primary_pressed()
                    && (i.any_touches()
                        || i.events.iter().any(|event| {
                            matches!(
                                event,
                                egui::Event::Touch {
                                    phase: egui::TouchPhase::Start,
                                    ..
                                }
                            )
                        })),
            )
        });
        // slider_pointer drops its samples on cancellation or lost capture.
        // Only abort an accepted drag. A cancelled touch elsewhere or below
        // slop must not roll back a fling that was already in progress.
        let cancelled = cancelled || (state.last_y.is_some() && drag.is_none());
        if !active || state.value != bound || cancelled || frame.wrapping_sub(state.frame) > 1 {
            state = PickerState::default();
        }
        state.frame = frame;
        let owns_press = state.held || (pressed && response.is_pointer_button_down_on());
        let drag = drag.filter(|_| owns_press);
        let dragging = drag.is_some_and(|p| !p.released);
        // NumberPicker.kt only installs a vertical draggable. Wait for
        // movement past slop before catching a fling in that mode.
        let drag_only = !self.click_to_select
            || if pressed {
                touch_start
            } else {
                state.drag_only
            };
        if drag_only && response.clicked_by(egui::PointerButton::Primary) {
            response.flags.remove(egui::response::Flags::CLICKED);
        }
        let clicked = (owns_press || pressed) && response.clicked_by(egui::PointerButton::Primary);
        state.held =
            active && !cancelled && owns_press && down && (dragging || gesture.pending.is_some());
        state.drag_only = state.held && drag_only;
        value = state.preview.unwrap_or(bound);
        let before = value;
        let mut defer = state.preview.is_some();

        // egui spreads a wheel notch over several frames. Moving from the
        // hour to the minute column must not redirect the remaining points.
        // A new physical event hit-tests again. A layout retry is not a gap.
        let tail = state.wheel_tail && ui.is_rect_visible(rect);
        if state.wheel_tail && ui.ctx().current_pass_index() == 0 {
            state.wheel_tail = false;
        }
        if active && !cancelled {
            response = response.on_hover_cursor(if dragging {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });

            if clicked
                || gesture
                    .samples()
                    .next()
                    .is_some_and(|p| !p.tap && p.started && owns_press)
            {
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

            let velocity = drag
                .map(|p| p.pos)
                .or(gesture.pending.filter(|_| state.held))
                .map_or(0., |pos| drag_velocity(ui, id, pressed, pos.y, drag));
            if let Some(pointer) = drag {
                defer = true;
                let pitch = f64::from(pitch);
                for sample in gesture.samples() {
                    if sample.started || state.last_y.is_none() {
                        state.hold();
                        state.input_points = state.drag * pitch;
                        state.last_y = Some(sample.origin.y);
                    }
                    let previous = state
                        .last_y
                        .replace(sample.pos.y)
                        .unwrap_or(sample.origin.y);
                    let delta = f64::from(previous) - f64::from(sample.pos.y);
                    let next = wheel.advance_points(value, delta, pitch, &mut state.input_points);
                    if next != value {
                        perform_haptic_feedback_at(
                            ui.ctx(),
                            response.id,
                            HapticFeedbackType::TextHandleMove,
                            sample.input_index,
                        );
                        value = next;
                    }
                }
                state.drag = state.input_points / pitch;
                if pointer.released {
                    state.input_points = 0.;
                    let velocity = -velocity / pitch;
                    if ui.style().animation_time > 0.
                        && velocity.is_finite()
                        && velocity.abs() > FLING_STOP
                        && !wheel.at_edge(value, state.drag, velocity)
                    {
                        state.velocity = velocity;
                        state.fling_frame = ui.ctx().cumulative_frame_nr();
                        ui.ctx().request_repaint();
                    } else {
                        state.settle(now);
                    }
                    state.last_y = None;
                }
            } else {
                state.last_y = None;
                let mut direction = 0.;

                if clicked {
                    defer = false;
                    state.input_points = 0.;
                    if let Some(pos) = response.interact_pointer_pos() {
                        let dy = pos.y - rect.center().y;
                        let delta = state.click_delta(dy, pitch, half);
                        if let Some(next) = wheel.row(value, delta) {
                            direction = delta.signum() as f32;
                            value = next;
                        }
                    }
                } else if response.hovered() || tail {
                    let hovered = response.hovered();
                    ui.input_mut(|input| {
                        let delta = input.smooth_scroll_delta.y;
                        let fresh = input.raw_scroll_delta.y != 0.;
                        let target = if fresh { hovered } else { tail };
                        if !target
                            || delta == 0.0
                            || !delta.is_finite()
                            || input.modifiers != Modifiers::NONE
                        {
                            return;
                        }
                        // A fresh wheel gesture supersedes a held tap. Its
                        // later release must not activate the moving label.
                        // egui's smoothing tail has no new physical event.
                        if fresh {
                            state.held = false;
                        }
                        if input.time - state.last_wheel > WHEEL_TIMEOUT {
                            state.input_points = 0.;
                        }
                        if defer || state.velocity != 0. {
                            // Changing input source cancels the old fling even
                            // when this wheel event belongs to the parent.
                            state.input_points =
                                -f64::from(state.painted_offset) * f64::from(pitch);
                            state.snap(0., now);
                            defer = false;
                        }
                        // Let an enclosing scroll area continue at the bounds.
                        if wheel.at_edge(value, state.input_points, -f64::from(delta)) {
                            return;
                        }
                        input.smooth_scroll_delta.y = 0.0;
                        state.last_wheel = input.time;
                        state.wheel_tail = true;
                        direction = -delta.signum();
                        value = wheel.advance_points(
                            value,
                            -f64::from(delta),
                            f64::from(pitch),
                            &mut state.input_points,
                        );
                    });
                }

                if response.has_focus()
                    && let Some((next, sign)) = keyboard(ui, value, wheel)
                {
                    state.held = false;
                    state.input_points = 0.;
                    value = next;
                    direction = sign;
                }

                if direction != 0. || clicked {
                    defer = false;
                    // An animated row moves with the text. A tap on it
                    // must not select the next row as though it were still.
                    // A trackpad packet below the next step leaves an
                    // existing spring running. Restarting it here would
                    // freeze the labels until the scrolling tail ends.
                    if value != before || state.from == 0. {
                        let step = if value == before { 0. } else { direction };
                        state.snap((state.painted_offset + step).clamp(-1., 1.), now);
                    }
                } else if state.held && !drag_only {
                    state.hold();
                } else if state.velocity != 0. {
                    // Integrate the exponential decay once per frame, even during
                    // multiple egui layout passes. The final fraction springs home.
                    let frame = ui.ctx().cumulative_frame_nr();
                    if state.fling_frame != frame {
                        state.fling_frame = frame;
                        let rows = state.coast(f64::from(ui.input(|i| i.stable_dt)));
                        value = wheel.advance(value, rows, &mut state.drag);
                    }
                    if state.velocity.abs() <= FLING_STOP
                        || ui.style().animation_time <= 0.
                        || wheel.at_edge(value, state.drag, state.velocity)
                    {
                        state.settle(now);
                    } else {
                        ui.ctx().request_repaint();
                    }
                } else if state.drag != 0. {
                    // egui can receive motion and release in one frame
                    // without producing either a click or a completed drag.
                    // Resume the snap that the initial press interrupted.
                    state.settle(now);
                }
            }
        }

        // NumberPicker.kt observes the distinct effective index during a
        // user scroll. Only a drag and its fling own a deferred preview.
        // Compare after clamping/wrapping and before the final snap commits.
        if drag.is_none() && defer && value != before {
            perform_haptic_feedback(ui.ctx(), response.id, HapticFeedbackType::TextHandleMove);
        }
        let offset = state.sample(now, animate);
        let settling = state.from != 0. || state.velocity != 0.;
        if settling {
            ui.ctx().request_repaint();
        }
        let pending = defer && ((state.held && (!drag_only || dragging)) || settling);
        state.preview = pending.then_some(value);
        let committed = if pending { bound } else { value };
        if ui.is_enabled() && !empty && committed != *self.value {
            *self.value = committed;
            response.mark_changed();
        }
        if !empty {
            response.widget_info(|| {
                WidgetInfo::slider(
                    active,
                    f64::from(committed),
                    format!("{}, {lo} - {hi}", self.text(committed)),
                )
            });
        }

        let wheel_pending = state.input_points != 0. && now - state.last_wheel <= WHEEL_TIMEOUT;
        if state.held || settling || wheel_pending || state.wheel_tail {
            state.value = committed;
            ui.memory_mut(|m| m.caches.cache::<Wheels>().set(id, Some((config, state))));
        } else if previous.is_some() {
            ui.memory_mut(|m| m.caches.cache::<Wheels>().set(id, None));
        }

        if ui.is_rect_visible(rect) && rect.width() > 0.0 {
            let colors = self.colors.unwrap_or_else(|| NumberPickerColors::of(ui));
            let painter = ui.painter_at(rect);
            let center = rect.center();
            let enabled = ui.is_enabled() && !empty;
            if active && gesture.focus_visible(ui, &response) {
                painter.rect_stroke(
                    rect.shrink(1.),
                    12.,
                    egui::Stroke::new(1_f32, colors.selected),
                    egui::StrokeKind::Inside,
                );
            }

            if empty {
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    "—",
                    FontId::proportional(20.0),
                    colors.disabled_unselected,
                );
                return response;
            }

            let span = half as f32 + 0.5;
            let style = self.style.unwrap_or_else(|| {
                let title = TextStyles::of(ui).title1;
                if title.font_weight == FontWeight::Normal {
                    title.semibold()
                } else {
                    title
                }
            });
            let clip = painter.clip_rect();
            let (first, last) = if clip.top() <= rect.top() && clip.bottom() >= rect.bottom() {
                (-half - 1, half + 1)
            } else {
                // A short pitch or a large themed font lets a label extend
                // across several row centers. Include its unscaled line box
                // without visiting the rest of a long, clipped wheel.
                let extent = style.line_height_for(ui).max(style.font_size) * 0.5;
                let index = |y: f32| (y - center.y) / pitch - offset;
                (
                    (index(clip.top() - extent).floor() as i32).max(-half - 1),
                    (index(clip.bottom() + extent).ceil() as i32).min(half + 1),
                )
            };
            let rows = labels::Rows::new(ui, style, colors.sample(enabled, 0.), width);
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
                let color = colors.sample(enabled, normalized);
                if color.a() == 0 {
                    continue;
                }
                let caption = self.caption(number);
                let pos = center + vec2(0.0, row * pitch);
                rows.paint(&painter, number, caption.as_deref(), pos, normalized, color);
            }
        }

        response
    }
}

#[cfg(test)]
mod input_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, PointerButton, Pos2, RawInput, Rect};

    fn advance(value: i32, rows: f64, carry: &mut f64, lo: i32, hi: i32) -> i32 {
        Wheel {
            lo,
            hi,
            wrap: false,
        }
        .advance(value, rows, carry)
    }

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
    fn half_row_drag_stays_put_while_the_pointer_is_stationary() {
        for (lo, hi, start, rows, expected) in [
            (0, 23, 16, 0.5, 17),
            (0, 23, 16, -0.5, 16),
            (0, 23, 23, 0.5, 0),
            (0, 23, 0, -1.5, 23),
            (-2, 2, 2, 5.5, -2),
        ] {
            let wheel = Wheel { lo, hi, wrap: true };
            let mut carry = 0.;
            let value = wheel.advance(start, rows, &mut carry);
            assert_eq!(value, expected);
            for _ in 0..10 {
                assert_eq!(wheel.advance(value, 0., &mut carry), expected);
                assert_eq!(carry, -0.5);
            }
            assert_eq!(
                wheel.advance(value, -0.01, &mut carry),
                wheel.step(value, -1)
            );
        }
        let mut fraction = 0.;
        assert_eq!(advance(-2, 0.5, &mut fraction, -3, 0), -1);
        assert_eq!(advance(-1, 0.0, &mut fraction, -3, 0), -1);
    }

    #[test]
    fn wheel_paints_only_scaled_centered_text_in_theme_colors() {
        let ctx = Context::default();
        let mut value = 5;
        let colors = NumberPickerColors {
            selected: Color32::from_rgb(50, 100, 150),
            unselected: Color32::from_rgb(150, 200, 250),
            disabled_selected: Color32::GRAY,
            disabled_unselected: Color32::LIGHT_GRAY,
        };
        assert_eq!(colors.sample(true, 0.), colors.selected);
        assert_eq!(colors.sample(false, 0.), colors.disabled_selected);
        assert_eq!(colors.sample(true, 1.), Color32::TRANSPARENT);
        assert_eq!(colors.sample(true, 0.4).a(), 122);
        for count in [3, 5, 7] {
            let mut rect = Rect::NOTHING;
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let width = ui.available_width();
                    let picker = NumberPicker::new(&mut value, 0..=10)
                        .colors(colors)
                        .visible_item_count(count);
                    rect = ui.add(picker).rect;
                    assert_eq!(rect.width(), width);
                });
            });
            let texts = out
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some(text),
                    egui::Shape::Path(_) => panic!("unexpected filled selection band"),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(texts.len(), count);
            let center = texts[count / 2];
            assert_eq!(center.galley.text(), "5");
            assert_eq!(center.galley.job.sections[0].format.font_id.size, 32.);
            assert_eq!(center.galley.job.sections[0].format.color, colors.selected);
            for (i, text) in texts.iter().enumerate() {
                let offset = i as f32 - (count / 2) as f32;
                let t = offset.abs() / (count as f32 * 0.5);
                assert_eq!(text.override_text_color, Some(colors.sample(true, t)));
                let scale = text.galley.rect.height() / center.galley.rect.height();
                assert!((scale - (1. - t * 0.2)).abs() < 0.001);
                let origin = text.pos + text.galley.rect.center().to_vec2();
                assert!(origin.distance(rect.center() + vec2(0., offset * ROW)) < 0.01);
            }
        }
    }

    #[test]
    fn centered_platform_labels_use_the_measured_column_and_selected_ink() {
        let ctx = Context::default();
        // A registered fallback face keeps the galley visible in the output,
        // so its desktop alignment anchor can be checked without a GPU.
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        crate::typography::set_platform_metrics(&ctx, true);
        let density = 1.75;
        let style = TextStyle::new(32.).semibold();
        for (value, extra, enabled) in [(16, 101., true), (30, 100., false), (16, 101., false)] {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut expected = Pos2::ZERO;
            let mut ink = Color32::TRANSPARENT;
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let colors = NumberPickerColors::of(ui);
                    ink = colors.sample(enabled, 0.);
                    let width = style.single_line_width(ui, &value.to_string()).unwrap();
                    let mut current = value;
                    let rect = ui
                        .add_enabled(
                            enabled,
                            NumberPicker::new(&mut current, 0..=59)
                                .width(width + extra / density)
                                .text_style(style)
                                .colors(colors),
                        )
                        .rect;
                    expected = egui::pos2(
                        rect.left() + (extra * 0.5).round() / density + width * 0.5,
                        rect.center().y,
                    );
                });
            });
            let label = value.to_string();
            let selected = out
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => Some(t),
                    _ => None,
                })
                .unwrap();
            assert!((selected.pos.x - expected.x).abs() * density < 0.01);
            assert!((selected.pos.y + selected.galley.rect.center().y - expected.y).abs() < 0.01);
            assert_eq!(selected.galley.job.sections[0].format.color, ink);
        }
    }

    #[test]
    fn fractional_density_rounds_the_wheel_once_and_preserves_row_pitch() {
        let ctx = Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        for (platform, count, pitch) in [(true, 5, 42.), (true, 3, 37.25), (false, 5, 42.)] {
            crate::typography::set_platform_metrics(&ctx, platform);
            let scale = 1.75;
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut wheel = Rect::NOTHING;
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut value = 5;
                    wheel = ui
                        .add(
                            NumberPicker::new(&mut value, 0..=10)
                                .visible_item_count(count)
                                .item_height(pitch),
                        )
                        .rect;
                });
            });
            let pixels = (ROW + (count - 1) as f32 * pitch) * scale;
            let expected = if platform { pixels.round() } else { pixels };
            assert!((wheel.height() * scale - expected).abs() < 0.1);
            let rows = out
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(t) => Some(t.pos.y + t.galley.rect.center().y),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(rows.len(), count);
            assert!((rows[count / 2] - wheel.center().y).abs() < 0.01);
            assert!(
                rows.windows(2)
                    .all(|pair| (pair[1] - pair[0] - pitch).abs() < 0.01)
            );
        }
    }

    #[test]
    fn upstream_defaults_and_custom_labels() {
        let mut value = 7;
        let picker = NumberPicker::new(&mut value, 0..=59);
        assert_eq!((picker.count, picker.height, picker.wrap), (5, 42., false));
        assert_eq!(picker.text(7), "7");
        let picker = picker
            .visible_item_count(4)
            .item_height(36.)
            .label(|v| format!("{v:02}"));
        assert_eq!((picker.count, picker.height), (5, 36.));
        assert_eq!(picker.text(7), "07");
        assert_eq!(picker.visible_item_count(0).item_height(f32::NAN).count, 3);
    }

    #[test]
    fn borrowed_names_follow_the_range_and_wrap_without_formatting() {
        let names = ["Mon", "Tue", "Wed"];
        let mut extreme = i32::MIN;
        let picker = NumberPicker::new(&mut extreme, i32::MIN..=i32::MAX).labels(&names);
        assert!(matches!(picker.text(i32::MIN + 1), Cow::Borrowed("Tue")));
        assert_eq!(picker.text(i32::MAX), i32::MAX.to_string());
        let mut value = 1;
        let ctx = Context::default();
        let out = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.add(
                    NumberPicker::new(&mut value, 1..=3)
                        .wrap_around(true)
                        .labels(&names),
                );
            });
        });
        let labels = out
            .shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(labels, ["Tue", "Wed", "Mon", "Tue", "Wed"]);
    }

    #[test]
    fn stable_rows_share_scaled_galleys_but_dynamic_labels_and_atlases_stay_live() {
        use std::sync::Arc;
        let ctx = Context::default();
        let draw = |prefix: &str, width: f32, density: f32| {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut value = 6;
                    ui.add(
                        NumberPicker::new(&mut value, 0..=59)
                            .label(|v| format!("{prefix}{v:02}"))
                            .width(width),
                    );
                });
            });
            out.shapes
                .into_iter()
                .filter_map(|item| match item.shape {
                    egui::Shape::Text(t) => Some(t.galley),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let first = draw("", 128., 1.);
        let again = draw("", 128., 1.);
        assert_eq!(first.len(), 5);
        assert_eq!(again.len(), first.len());
        assert!(first.iter().zip(&again).all(|(a, b)| Arc::ptr_eq(a, b)));
        let old_outer = Arc::downgrade(&first[0]);
        drop(first);
        drop(again);
        let renamed = draw("Minute ", 128., 1.);
        assert_eq!(renamed[2].text(), "Minute 06");
        assert!(old_outer.upgrade().is_none());
        let narrow = draw("Minute ", 32., 1.);
        assert!(narrow[2].elided);
        let dense = draw("Minute ", 32., 2.);
        assert_eq!(dense[2].pixels_per_point, 2.);
        assert!(!Arc::ptr_eq(&narrow[2], &dense[2]));
    }

    #[test]
    fn clipped_long_wheels_format_only_nearby_labels_including_overlapping_lines() {
        use std::cell::Cell;
        let ctx = Context::default();
        let calls = Cell::new(0);
        let pitch = 4.;
        let count = 10_001;
        let height = ROW + (count - 1) as f32 * pitch;
        let clip = Rect::from_center_size(egui::pos2(100., height * 0.5), vec2(200., 12.));
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200., height))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        ui.set_clip_rect(clip);
                        calls.set(0);
                        let mut value = 5000;
                        ui.add(
                            NumberPicker::new(&mut value, 0..=10_000)
                                .visible_item_count(count)
                                .item_height(pitch)
                                .text_style(TextStyle::new(64.).line_height(1.))
                                .label(|v| {
                                    calls.set(calls.get() + 1);
                                    v.to_string()
                                }),
                        );
                    });
            },
        );
        // The center of the fifth adjacent row is outside the viewport,
        // but its 64-point line still intersects it at this pitch.
        assert!(out.shapes.iter().any(|item| matches!(&item.shape,
            egui::Shape::Text(t) if t.galley.text() == "5005"
                && t.galley.rect.translate(t.pos.to_vec2()).intersects(clip)
        )));
        let visible = ((clip.height() + 64.) / pitch).ceil() as usize;
        assert!(calls.get() <= visible + 3);
    }

    #[test]
    fn theme_title_and_explicit_style_apply_to_wrapped_singletons_too() {
        let ctx = Context::default();
        let mut value = 3;
        for (wrap, custom, size, rows) in [
            (false, None, 26., 1),
            (true, None, 26., 5),
            (true, Some(TextStyle::new(22.)), 22., 5),
        ] {
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let styles = TextStyles {
                        title1: TextStyle::new(26.).bold(),
                        ..TextStyles::default()
                    };
                    styles.scope(ui, |ui| {
                        let mut picker = NumberPicker::new(&mut value, 3..=3).wrap_around(wrap);
                        if let Some(style) = custom {
                            picker = picker.text_style(style);
                        }
                        let response = ui.add(picker);
                        assert!(!response.changed());
                        assert!(!response.sense.senses_drag());
                    });
                });
            });
            let mut count = 0;
            for item in out.shapes {
                if let egui::Shape::Text(text) = item.shape {
                    count += 1;
                    assert_eq!(text.galley.text(), "3");
                    assert_eq!(text.galley.job.sections[0].format.font_id.size, size);
                }
            }
            assert_eq!(count, rows);
        }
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
                // Each supplied scroll is a new unsmoothed wheel packet.
                ui.input_mut(|i| {
                    i.raw_scroll_delta.y = scroll;
                    i.smooth_scroll_delta.y = scroll;
                });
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

    fn key_press(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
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
            frame(&ctx, &mut value, vec![key_press(key)], 0., true);
            assert_eq!(value, expected);
        }
    }

    #[test]
    fn keyboard_repeats_and_mixed_keys_follow_input_order_in_a_single_frame() {
        for wrap in [false, true] {
            let ctx = Context::default();
            let mut value = 22;
            let pos = frame(&ctx, &mut value, vec![], 0., wrap).0.center();
            frame(
                &ctx,
                &mut value,
                vec![
                    Event::PointerMoved(pos),
                    button(pos, true),
                    button(pos, false),
                ],
                0.,
                wrap,
            );
            for (keys, expected) in [
                (
                    [Key::ArrowDown, Key::ArrowDown, Key::ArrowDown],
                    if wrap { 1 } else { 23 },
                ),
                ([Key::End, Key::ArrowUp, Key::ArrowUp], 21),
                (
                    [Key::Home, Key::ArrowUp, Key::ArrowDown],
                    if wrap { 0 } else { 1 },
                ),
                (
                    [Key::PageDown, Key::PageDown, Key::PageUp],
                    if wrap { 10 } else { 11 },
                ),
            ] {
                let events = keys.into_iter().map(key_press).collect();
                frame(&ctx, &mut value, events, 0., wrap);
                assert_eq!(value, expected);
            }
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
    fn steady_half_pitch_is_independent_of_wheel_packet_size() {
        for start in [5, 2_100_000_000, -2_100_000_000] {
            for wrap in [false, true] {
                let wheel = Wheel {
                    lo: i32::MIN,
                    hi: i32::MAX,
                    wrap,
                };
                let mut carry = 0.;
                let mut value = start;
                for _ in 0..3 {
                    value = wheel.advance(value, -7. / 42., &mut carry);
                }
                assert_eq!(value, start);
                assert_eq!(carry, -0.5);
                assert_eq!(wheel.advance(start, -0.5, &mut 0.), value);
            }
        }
    }

    #[test]
    fn interrupted_wheel_motion_preserves_visible_rows_and_cancels_velocity() {
        let wheel = Wheel {
            lo: 0,
            hi: 10,
            wrap: false,
        };
        let mut s = PickerState {
            drag: 0.4,
            velocity: 2.,
            ..Default::default()
        };
        assert_eq!(s.sample(0., true), -0.4);
        s.hold();
        assert_eq!(s.velocity, 0.);
        assert_eq!(wheel.advance(5, 12. / 40., &mut s.drag), 6);
        s.snap(0.75, 1.);
        assert_eq!(s.sample(1., true), 0.75);
        assert_eq!(s.click_delta(30., 40., 2), 0);
        assert_eq!(s.click_delta(-10., 40., 2), -1);
        let mid = s.sample(1.05, true);
        assert!((mid - 1.5 / std::f32::consts::E).abs() < 0.0001);
        s.hold();
        assert_eq!(s.sample(2., true), mid);
        s.settle(2.);
        assert_eq!(s.sample(3., true), 0.);
    }

    #[test]
    fn decay_stops_at_the_same_fraction_after_a_slow_frame() {
        for velocity in [-4.25, 4.25] {
            for dt in [1. / 120., 1. / 30., 1.] {
                let mut state = PickerState {
                    velocity,
                    ..Default::default()
                };
                let mut distance = 0.;
                for _ in 0..120 {
                    if state.velocity.abs() <= FLING_STOP {
                        break;
                    }
                    distance += state.coast(dt);
                }
                assert_eq!(state.velocity.abs(), FLING_STOP);
                assert!((distance.abs() - 4.15 / 8.4).abs() < 1e-12);
                assert_eq!(nearest_row(distance), 0.);
            }
        }
    }

    #[test]
    fn dragging_sends_only_the_final_selection_to_the_caller() {
        let ctx = Context::default();
        let mut value = 12;
        let center = frame(&ctx, &mut value, vec![], 0., false).0.center();
        for end_rows in [0., -1.] {
            frame(
                &ctx,
                &mut value,
                vec![Event::PointerMoved(center)],
                0.,
                false,
            );
            frame(&ctx, &mut value, vec![button(center, true)], 0., false);
            let end = center + vec2(0., 36. * end_rows);
            for pos in [center - vec2(0., 72.), end] {
                frame(&ctx, &mut value, vec![Event::PointerMoved(pos)], 0., false);
                assert_eq!(value, 12, "drag is still a preview");
            }
            frame(&ctx, &mut value, vec![button(end, false)], 0., false);
            assert_eq!(value, 12 - end_rows as i32);
        }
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
