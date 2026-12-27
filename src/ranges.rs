// SPDX-License-Identifier: GPL-3.0-only
// Copyright 2025, compose-miuix-ui contributors
// Adapted from Miuix Slider.kt, originally licensed under Apache-2.0.

use std::ops::RangeInclusive;

use crate::{
    egui::{
        EventFilter, Key, Modifiers, PointerButton, Rect, Response, Sense, Stroke, Ui, Widget,
        WidgetInfo, pos2, vec2,
    },
    geometry::fill_squircle,
    motion::spring,
    theme::Palette,
};

const HEIGHT: f32 = 28.0;
const RADIUS: f32 = HEIGHT * 0.5;
const KNOB_RADIUS: f32 = RADIUS * 0.72;
const HIT_RADIUS: f32 = KNOB_RADIUS + RADIUS * 0.5;
const ACTIVE_SCALE: f32 = 1.127;
const POINT_RADIUS: f32 = 2.0;

/// A horizontal Miuix slider for selecting an inclusive interval.
///
/// Each thumb has its own keyboard focus and pointer interaction. Drag either
/// thumb or click the track to move the nearest endpoint. The thumbs cannot
/// cross, but may occupy the same position.
///
/// Tab moves between thumbs. Arrow keys move one step, or one percent of a
/// continuous range. Page Up and Page Down move ten increments. Home and End
/// move to the limits permitted by the other thumb.
///
/// Use `ui.add_enabled(false, slider)` to disable interaction.
///
/// ```rust
/// # use miuix::RangeSlider;
/// # fn example(ui: &mut egui::Ui) {
/// let mut selection = [20.0, 80.0];
/// let response = ui.add(
///     RangeSlider::new(&mut selection, 0.0..=100.0)
///         .steps(9)
///         .width(280.0)
///         .show_key_points(true),
/// );
/// if response.changed() {
///     // Read the updated endpoints from selection.
/// }
/// # }
/// ```
#[must_use = "add this widget to an egui Ui"]
pub struct RangeSlider<'a> {
    values: &'a mut [f32; 2],
    scale: Scale,
    width: Option<f32>,
    show_key_points: bool,
}

impl<'a> RangeSlider<'a> {
    /// Creates a continuous slider that fills the available width.
    ///
    /// The first value is the lower endpoint and the second is the upper
    /// endpoint. Out-of-range or unordered values are normalized for display.
    /// The backing array is written only when an interaction changes a value.
    ///
    /// # Panics
    ///
    /// Panics if either range limit is non-finite or the range is not increasing.
    pub fn new(values: &'a mut [f32; 2], range: RangeInclusive<f32>) -> Self {
        let (min, max) = range.into_inner();
        assert!(
            min.is_finite() && max.is_finite() && min < max,
            "RangeSlider requires finite, strictly increasing range limits"
        );
        Self {
            values,
            scale: Scale { min, max, steps: 0 },
            width: None,
            show_key_points: false,
        }
    }

    /// Sets the number of discrete values strictly between the range limits.
    ///
    /// For example, four steps over `0.0..=10.0` permit 0, 2, 4, 6, 8 and 10.
    /// Zero restores continuous selection.
    pub fn steps(mut self, steps: u16) -> Self {
        self.scale.steps = steps;
        self
    }

    /// Sets the total width in logical points, including both rounded caps.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Shows discrete step indicators. Has no effect in continuous mode.
    pub fn show_key_points(mut self, show: bool) -> Self {
        self.show_key_points = show;
        self
    }
}

#[derive(Clone, Copy)]
struct Scale {
    min: f32,
    max: f32,
    steps: u16,
}

impl Scale {
    fn normalized(self, [a, b]: [f32; 2]) -> [f32; 2] {
        let a = if a.is_nan() {
            self.min
        } else {
            a.clamp(self.min, self.max)
        };
        let b = if b.is_nan() {
            self.max
        } else {
            b.clamp(self.min, self.max)
        };
        [a.min(b), a.max(b)]
    }

    // Wider intermediates also support ranges spanning both extremes of f32.
    fn fraction(self, value: f32) -> f64 {
        (f64::from(value) - f64::from(self.min)) / (f64::from(self.max) - f64::from(self.min))
    }

    fn value(self, fraction: f64) -> f32 {
        let mut t = fraction.clamp(0.0, 1.0);
        if self.steps != 0 {
            let intervals = f64::from(self.steps) + 1.0;
            t = (t * intervals).round() / intervals;
        }
        (f64::from(self.min) * (1.0 - t) + f64::from(self.max) * t) as f32
    }

    fn shifted(self, value: f32, delta: i32) -> f32 {
        let t = self.fraction(value);
        if self.steps == 0 {
            return self.value(t + f64::from(delta) / 100.0);
        }

        let intervals = f64::from(self.steps) + 1.0;
        let position = t * intervals;
        // An externally supplied off-grid value moves to the next tick in
        // the requested direction, without skipping its nearest neighbor.
        let base = if self.value(t) == value {
            position.round()
        } else if delta > 0 {
            position.floor()
        } else {
            position.ceil()
        };
        self.value((base + f64::from(delta)) / intervals)
    }
}

fn move_thumb(values: &mut [f32; 2], thumb: usize, value: f32) {
    if thumb == 0 {
        values[0] = value.min(values[1]);
    } else {
        values[1] = value.max(values[0]);
    }
}

#[derive(Clone, Copy)]
struct Grab {
    thumb: usize,
    offset: Option<f32>,
}

impl Grab {
    fn new(centers: [f32; 2], origin: f32, current: f32) -> Self {
        let [left, right] = centers;
        let thumb = if left == right && (origin - left).abs() <= HIT_RADIUS && current != origin {
            // A collapsed interval can be reopened in either direction.
            usize::from(current > origin)
        } else {
            usize::from(origin >= (left + right) * 0.5)
        };
        let offset = origin - centers[thumb];
        Self {
            thumb,
            offset: (offset.abs() <= HIT_RADIUS).then_some(offset),
        }
    }
}

fn pointer_edit(ui: &Ui, thumbs: &[Response; 2], centers: [f32; 2]) -> Option<(usize, f32)> {
    let button = PointerButton::Primary;
    let response = thumbs
        .iter()
        .find(|r| r.clicked_by(button) || r.dragged_by(button) || r.drag_stopped_by(button))?;
    let x = response.interact_pointer_pos()?.x;
    let id = response.id.with("range_grab");
    let clicked = response.clicked_by(button);

    let grab = if clicked || response.drag_started_by(button) {
        let origin = ui.input(|i| i.pointer.press_origin()).map_or(x, |p| p.x);
        let grab = Grab::new(centers, origin, x);
        if !clicked {
            ui.data_mut(|data| data.insert_temp(id, grab));
        }
        grab
    } else {
        ui.data_mut(|data| data.get_temp::<Grab>(id))?
    };

    if response.drag_stopped_by(button) {
        ui.data_mut(|data| data.remove::<Grab>(id));
    }
    thumbs[grab.thumb].request_focus();

    if clicked && grab.offset.is_some() {
        return None;
    }
    Some((grab.thumb, x - grab.offset.unwrap_or(0.0)))
}

fn keyboard_edit(ui: &Ui, response: &Response, scale: Scale, value: f32) -> Option<f32> {
    if !response.has_focus() {
        return None;
    }
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            response.id,
            EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        );
    });

    ui.input_mut(|input| {
        let mut presses = |key| input.count_and_consume_key(Modifiers::NONE, key) as i32;
        let home = presses(Key::Home);
        let end = presses(Key::End);
        let delta = presses(Key::ArrowRight) + presses(Key::ArrowUp)
            - presses(Key::ArrowLeft)
            - presses(Key::ArrowDown)
            + 10 * (presses(Key::PageUp) - presses(Key::PageDown));

        if home > 0 {
            Some(scale.min)
        } else if end > 0 {
            Some(scale.max)
        } else {
            (delta != 0).then(|| scale.shifted(value, delta))
        }
    })
}

impl Widget for RangeSlider<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let width = self.width.unwrap_or_else(|| ui.available_width());
        let width = if width.is_finite() {
            width
        } else {
            ui.spacing().slider_width
        };
        let (rect, layout) =
            ui.allocate_exact_size(vec2(width.max(HEIGHT), HEIGHT), Sense::hover());

        let scale = self.scale;
        let initial = scale.normalized(*self.values);
        let mut values = initial;
        let start = rect.left() + RADIUS;
        let travel = (rect.width() - HEIGHT).max(0.0);
        let locate = |v| start + scale.fraction(v) as f32 * travel;
        let centers = values.map(locate);

        // Partition the entire track at the nearest-thumb boundary. Stable
        // IDs preserve pointer capture as the boundary moves during a drag.
        let split = (centers[0] + centers[1]) * 0.5;
        let mut regions = [rect; 2];
        regions[0].max.x = split;
        regions[1].min.x = split;
        let mut thumbs = [0_usize, 1]
            .map(|i| ui.interact(regions[i], layout.id.with(i), Sense::click_and_drag()));

        let enabled = ui.is_enabled();
        let mut active = None;
        if enabled {
            if let Some((i, x)) = pointer_edit(ui, &thumbs, centers) {
                active = Some(i);
                if travel > 0.0 {
                    let fraction = f64::from((x - start) / travel);
                    move_thumb(&mut values, i, scale.value(fraction));
                }
            }
            for (i, response) in thumbs.iter().enumerate() {
                if let Some(value) = keyboard_edit(ui, response, scale, values[i]) {
                    move_thumb(&mut values, i, value);
                }
            }
        }

        if values != initial {
            *self.values = values;
        }
        for (i, response) in thumbs.iter_mut().enumerate() {
            if values[i] != initial[i] {
                response.mark_changed();
            }
            let label = if i == 0 { "Lower bound" } else { "Upper bound" };
            response.widget_info(|| WidgetInfo::slider(enabled, f64::from(values[i]), label));
        }

        let top = active.unwrap_or_else(|| {
            usize::from(thumbs[1].has_focus() || (!thumbs[0].has_focus() && thumbs[1].hovered()))
        });

        if ui.is_rect_visible(rect) {
            let palette = Palette::of(ui);
            let painter = ui.painter();
            let [left, right] = values.map(locate);
            let y = rect.center().y;
            let fill = if enabled {
                palette.primary
            } else {
                palette.disabled
            };
            let knob = if enabled {
                palette.on_primary
            } else {
                palette.disabled_text
            };

            fill_squircle(painter, rect, RADIUS, palette.track);
            let selected = Rect::from_min_max(
                pos2(left - RADIUS, rect.top()),
                pos2(right + RADIUS, rect.bottom()),
            );
            fill_squircle(painter, selected, RADIUS, fill);

            if self.show_key_points && scale.steps > 0 && travel > 0.0 {
                let intervals = u32::from(scale.steps) + 1;
                // Avoid submitting thousands of indistinguishable subpixel dots.
                let pixels = (travel * ui.pixels_per_point()).max(1.0);
                let stride = (intervals as f32 / pixels).ceil() as usize;
                for tick in (0..=intervals).step_by(stride.max(1)) {
                    let x = start + travel * (tick as f32 / intervals as f32);
                    let color = if (left..=right).contains(&x) {
                        knob
                    } else {
                        palette.foreground_variant
                    };
                    painter.circle_filled(pos2(x, y), POINT_RADIUS, color.gamma_multiply(0.55));
                }
            }

            let pointer = ui.input(|i| i.pointer.hover_pos());
            for i in [1 - top, top] {
                let response = &thumbs[i];
                let center = pos2([left, right][i], y);
                let hovered = response.hovered()
                    && pointer.is_some_and(|p| (p.x - center.x).abs() <= HIT_RADIUS);
                let pressed = response.is_pointer_button_down_on()
                    && ui.input(|input| input.pointer.primary_down());
                let expanded =
                    enabled && (hovered || active == Some(i) || (pressed && active.is_none()));
                let target = if expanded { ACTIVE_SCALE } else { 1.0 };
                let radius = KNOB_RADIUS * spring(ui, response.id.with("scale"), target);

                painter.circle_filled(center, radius, knob);
                if enabled && response.has_focus() {
                    painter.circle_stroke(center, radius + 1.5, Stroke::new(1.0_f32, knob));
                }
            }
        }

        let [lower, upper] = thumbs;
        if top == 1 {
            upper | lower
        } else {
            lower | upper
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALE: Scale = Scale {
        min: 0.0,
        max: 10.0,
        steps: 4,
    };

    #[test]
    fn steps_count_interior_values() {
        assert_eq!(SCALE.value(-1.0), 0.0);
        assert_eq!(SCALE.value(0.29), 2.0);
        assert_eq!(SCALE.value(0.31), 4.0);
        assert_eq!(SCALE.value(1.5), 10.0);
        let dense = Scale {
            steps: u16::MAX,
            ..SCALE
        };
        assert_eq!(dense.value(0.5), 5.0);
    }

    #[test]
    fn keyboard_handles_off_grid_values_and_limits() {
        assert_eq!(SCALE.shifted(3.5, 1), 4.0);
        assert_eq!(SCALE.shifted(3.5, -1), 2.0);
        assert_eq!(SCALE.shifted(8.0, 10), 10.0);
        let continuous = Scale { steps: 0, ..SCALE };
        assert!((continuous.shifted(5.0, 1) - 5.1).abs() < 1e-5);
    }

    #[test]
    fn endpoints_cannot_cross() {
        let mut values = [2.0, 8.0];
        move_thumb(&mut values, 0, 10.0);
        assert_eq!(values, [8.0, 8.0]);
        move_thumb(&mut values, 1, 0.0);
        assert_eq!(values, [8.0, 8.0]);
        assert_eq!(SCALE.normalized([12.0, -3.0]), [0.0, 10.0]);
        assert_eq!(SCALE.normalized([f32::NAN, f32::NAN]), [0.0, 10.0]);
    }

    #[test]
    fn grabbing_preserves_offset_and_resolves_overlap() {
        let grab = Grab::new([30.0, 90.0], 35.0, 50.0);
        assert_eq!(grab.thumb, 0);
        assert_eq!(grab.offset, Some(5.0));
        assert_eq!(Grab::new([30.0, 90.0], 65.0, 65.0).offset, None);
        assert_eq!(Grab::new([60.0; 2], 60.0, 45.0).thumb, 0);
        assert_eq!(Grab::new([60.0; 2], 60.0, 75.0).thumb, 1);
    }
}
