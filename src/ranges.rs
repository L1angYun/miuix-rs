// SPDX-License-Identifier: GPL-3.0-only
// Copyright 2025, compose-miuix-ui contributors
// Adapted from Miuix Slider.kt, originally licensed under Apache-2.0.

use std::ops::RangeInclusive;

use crate::{
    controls::{SliderPoints, paint_slider_track, slider_pointer},
    egui::{
        EventFilter, Id, Key, Modifiers, Rect, Response, Sense, Stroke, Ui, Widget, WidgetInfo,
        pos2, vec2,
    },
    geometry::fill_squircle,
    motion::spring,
};

const HEIGHT: f32 = 28.0;
const RADIUS: f32 = HEIGHT * 0.5;
const KNOB_RADIUS: f32 = RADIUS * 0.72;
const HIT_RADIUS: f32 = KNOB_RADIUS + RADIUS * 0.5;
const ACTIVE_SCALE: f32 = 1.127;
const POINT_RADIUS: f32 = 3.855;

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
    points: SliderPoints<'a>,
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
            points: SliderPoints::default(),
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

    /// Custom marks in value units. Only the pointer-edited endpoint snaps.
    pub fn key_points(mut self, values: &'a [f32]) -> Self {
        self.points.values = Some(values);
        self
    }

    /// Magnetic distance as a fraction of the range. The default is 0.02.
    pub fn magnet_threshold(mut self, distance: f32) -> Self {
        self.points.threshold = if distance.is_finite() {
            distance.clamp(0., 1.)
        } else {
            0.
        };
        self
    }

    /// Shows custom marks or discrete step indicators.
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
    last_x: f32,
}

impl Grab {
    fn new(centers: [f32; 2], origin: f32, current: f32, last: usize) -> Self {
        let [left, right] = centers;
        let thumb = if left == right && (origin - left).abs() <= HIT_RADIUS && current != origin {
            // A collapsed interval can be reopened in either direction.
            usize::from(current > origin)
        } else if centers
            .iter()
            .all(|&center| (origin - center).abs() <= HIT_RADIUS)
        {
            last
        } else {
            usize::from(origin >= (left + right) * 0.5)
        };
        let offset = origin - centers[thumb];
        Self {
            thumb,
            offset: (offset.abs() <= HIT_RADIUS).then_some(offset),
            last_x: origin,
        }
    }
}

fn pointer_edit(
    ui: &Ui,
    id: Id,
    thumbs: &[Response; 2],
    centers: [f32; 2],
    logical: impl Fn(f32) -> f32,
) -> Option<(usize, f32, bool)> {
    let pointer = thumbs.iter().find_map(|r| slider_pointer(ui, r, false))?;
    let origin = logical(pointer.origin.x);
    let x = if pointer.tap {
        origin
    } else {
        logical(pointer.pos.x)
    };
    let last_id = id.with("last-thumb");
    let grab_id = id.with("range-grab");
    let mut grab = if pointer.started {
        let last = ui
            .data(|d| d.get_temp::<usize>(last_id))
            .unwrap_or_default();
        Grab::new(centers, origin, x, last)
    } else {
        ui.data(|data| data.get_temp::<Grab>(grab_id))?
    };
    let target = x - grab.offset.unwrap_or_default();
    // A continued outward drag transfers ownership only once both ends
    // coincide. Keep the original offset even when focus changes thumbs.
    if centers[0] == centers[1] && !pointer.tap {
        if x > grab.last_x && target >= centers[1] {
            grab.thumb = 1;
        } else if x < grab.last_x && target <= centers[0] {
            grab.thumb = 0;
        }
    }
    grab.last_x = x;
    ui.data_mut(|d| {
        d.insert_temp(last_id, grab.thumb);
        if pointer.released {
            d.remove::<Grab>(grab_id);
        } else {
            d.insert_temp(grab_id, grab);
        }
    });
    thumbs[grab.thumb].request_focus();
    if pointer.tap && grab.offset.is_some() {
        return None;
    }
    Some((grab.thumb, target, !pointer.released))
}

fn keyboard_edit(ui: &Ui, response: &Response, scale: Scale, value: f32, rtl: bool) -> Option<f32> {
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
        let horizontal = presses(Key::ArrowRight) - presses(Key::ArrowLeft);
        let delta = (if rtl { -horizontal } else { horizontal }) + presses(Key::ArrowUp)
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
        let rtl = ui.layout().prefer_right_to_left();
        let mirror = |x| {
            if rtl {
                rect.right() - (x - rect.left())
            } else {
                x
            }
        };

        // Partition the entire track at the nearest-thumb boundary. Stable
        // IDs preserve pointer capture as the boundary moves during a drag.
        let split = mirror((centers[0] + centers[1]) * 0.5);
        let mut regions = [rect; 2];
        regions[usize::from(rtl)].max.x = split;
        regions[usize::from(!rtl)].min.x = split;
        let mut thumbs = [0_usize, 1]
            .map(|i| ui.interact(regions[i], layout.id.with(i), Sense::click_and_drag()));

        let enabled = ui.is_enabled();
        let mut active = None;
        let pointer = pointer_edit(ui, layout.id, &thumbs, centers, mirror);
        if enabled {
            if let Some((i, x, dragging)) = pointer {
                active = dragging.then_some(i);
                if travel > 0.0 {
                    let fraction = f64::from((x - start) / travel);
                    let mut target = scale.value(fraction);
                    if scale.steps == 0 {
                        target = self.points.snap(target, scale.min, scale.max);
                    }
                    move_thumb(&mut values, i, target);
                }
            }
            for (i, response) in thumbs.iter().enumerate() {
                if let Some(value) = keyboard_edit(ui, response, scale, values[i], rtl) {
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
            let painter = ui.painter();
            let physical = values.map(|v| mirror(locate(v)));
            let left = physical[usize::from(rtl)];
            let right = physical[usize::from(!rtl)];
            let y = rect.center().y;
            let (fill, knob, foreground, background) =
                paint_slider_track(ui, &layout, rect, enabled, active.is_some());
            let selected = Rect::from_min_max(
                pos2(left - RADIUS, rect.top()),
                pos2(right + RADIUS, rect.bottom()),
            );
            fill_squircle(painter, selected, RADIUS, fill);

            if self.show_key_points && travel > 0.0 {
                self.points.ticks(
                    scale.min,
                    scale.max,
                    scale.steps,
                    travel * ui.pixels_per_point(),
                    |fraction| {
                        let x = mirror(start + travel * fraction);
                        let color = if (left..=right).contains(&x) {
                            foreground
                        } else {
                            background
                        };
                        painter.circle_filled(pos2(x, y), POINT_RADIUS, color);
                    },
                );
            }

            for i in [1 - top, top] {
                let response = &thumbs[i];
                let center = pos2(physical[i], y);
                let hovered = response
                    .hover_pos()
                    .is_some_and(|p| (p.x - center.x).abs() <= HIT_RADIUS);
                let expanded = enabled && active.map_or(hovered, |owner| owner == i);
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
        let grab = Grab::new([30.0, 90.0], 35.0, 50.0, 0);
        assert_eq!(grab.thumb, 0);
        assert_eq!(grab.offset, Some(5.0));
        assert_eq!(Grab::new([30.0, 90.0], 65.0, 65.0, 0).offset, None);
        assert_eq!(Grab::new([60.0; 2], 60.0, 45.0, 1).thumb, 0);
        assert_eq!(Grab::new([60.0; 2], 60.0, 75.0, 0).thumb, 1);
    }
}
