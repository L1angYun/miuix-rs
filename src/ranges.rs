// SPDX-License-Identifier: GPL-3.0-only
// Copyright 2025, compose-miuix-ui contributors
// Adapted from Miuix Slider.kt, originally licensed under Apache-2.0.

use std::ops::RangeInclusive;

use crate::{
    Squircle,
    controls::{
        SliderColors, SliderFeedback, SliderGesture, SliderHapticEffect, SliderPoints,
        SliderResponse, SliderScale as Scale, paint_slider_track, reading_rtl, slider_hover,
        slider_pointer,
    },
    egui::{
        EventFilter, Id, Key, Rect, Response, Sense, Stroke, Ui, Widget, WidgetInfo, pos2, vec2,
    },
};

const HEIGHT: f32 = 28.0;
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
    thickness: f32,
    show_key_points: bool,
    points: SliderPoints<'a>,
    haptic_effect: SliderHapticEffect,
    colors: Option<SliderColors>,
}

impl<'a> RangeSlider<'a> {
    /// Creates a continuous slider that fills the available width.
    ///
    /// The first value is the lower endpoint and the second is the upper
    /// endpoint. The lower endpoint is clamped first. An upper endpoint
    /// below it collapses the interval at the lower endpoint for display.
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
            thickness: HEIGHT,
            show_key_points: false,
            points: SliderPoints::default(),
            haptic_effect: SliderHapticEffect::default(),
            colors: None,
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

    /// Track height including the round caps. Defaults to 28 points.
    pub fn thickness(mut self, points: f32) -> Self {
        if points.is_finite() && points > 0. {
            self.thickness = points;
        }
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

    /// Set pointer feedback. Defaults to [`SliderHapticEffect::Edge`].
    pub fn haptic_effect(mut self, effect: SliderHapticEffect) -> Self {
        self.haptic_effect = effect;
        self
    }

    /// Override the track, both thumbs and the key point colors.
    pub fn colors(mut self, colors: SliderColors) -> Self {
        self.colors = Some(colors);
        self
    }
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
        [a, b.max(a)]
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
    fn new(centers: [f32; 2], origin: f32, last: usize, hit_radius: f32) -> Self {
        let [left, right] = centers;
        let thumb = if centers
            .iter()
            .all(|&center| (origin - center).abs() <= hit_radius)
        {
            last
        } else {
            usize::from(origin >= (left + right) * 0.5)
        };
        let offset = origin - centers[thumb];
        Self {
            thumb,
            offset: (offset.abs() <= hit_radius).then_some(offset),
            last_x: origin,
        }
    }

    fn load(
        ui: &Ui,
        id: Id,
        gesture: &SliderGesture,
        down: Rect,
        fractions: [f32; 2],
        direction: f32,
    ) -> Option<Self> {
        let first = gesture.samples().next();
        let origin = gesture
            .pending
            .or_else(|| first.filter(|p| p.started).map(|p| p.origin));
        let Some(origin) = origin else {
            first?;
            return ui.data(|data| data.get_temp(id.with("range-grab")));
        };
        let last = ui
            .data(|d| d.get_temp::<usize>(id.with("last-thumb")))
            .unwrap_or_default();
        // Slider.kt computes the grab in the local, physical track first.
        // Sign the resulting coordinates once to keep handoff direction logical.
        let radius = down.height() * 0.5;
        let travel = down.width() - down.height();
        let centers = fractions.map(|t| {
            let visual = if direction < 0. { 1. - t } else { t };
            direction * (radius + visual * travel)
        });
        Some(Self::new(
            centers,
            direction * (origin.x - down.left()),
            last,
            radius * 0.72 + radius * 0.5,
        ))
    }

    fn handoff(&mut self, x: f32, values: [f32; 2], target: f32) {
        // Slider.kt compares the resolved step or magnet with the other
        // value. A snapped interval can meet before the finger reaches it.
        if values[0] == values[1] {
            if x > self.last_x && target >= values[1] {
                self.thumb = 1;
            } else if x < self.last_x && target <= values[0] {
                self.thumb = 0;
            }
        }
        self.last_x = x;
    }
}

fn lock_arrows(ui: &Ui, id: Id) {
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            id,
            EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        );
    });
}

fn keyboard_edit(
    ui: &Ui,
    response: &Response,
    scale: Scale,
    values: [f32; 2],
    thumb: usize,
    rtl: bool,
) -> Option<f32> {
    let limits = if thumb == 0 {
        [scale.min, values[1]]
    } else {
        [values[0], scale.max]
    };
    #[cfg(feature = "accesskit")]
    if let Some(value) =
        crate::preferences::accessibility::slider_action(ui, response, scale, values[thumb], limits)
    {
        return Some(value);
    }
    if !response.has_focus() {
        return None;
    }
    lock_arrows(ui, response.id);
    let right = if rtl { -1 } else { 1 };
    scale.key_edit(ui, values[thumb], limits, |key| match key {
        Key::ArrowRight => Some(right),
        Key::ArrowLeft => Some(-right),
        Key::ArrowUp => Some(1),
        Key::ArrowDown => Some(-1),
        Key::PageUp => Some(10),
        Key::PageDown => Some(-10),
        _ => None,
    })
}

impl Widget for RangeSlider<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

impl RangeSlider<'_> {
    /// Show both thumbs and report a single edit completion, including a
    /// drag that crosses the other thumb and transfers control to it.
    pub fn show(self, ui: &mut Ui) -> SliderResponse {
        let width = self.width.unwrap_or_else(|| ui.available_width());
        let width = if width.is_finite() {
            width
        } else {
            ui.spacing().slider_width
        };
        let height = self.thickness;
        let radius = height * 0.5;
        let (rect, layout) =
            ui.allocate_exact_size(vec2(width.max(height), height), Sense::hover());

        let scale = self.scale;
        let initial = scale.normalized(*self.values);
        let mut values = initial;
        let start = rect.left() + radius;
        let travel = (rect.width() - height).max(0.0);
        let locate = |v| start + scale.fraction(v) as f32 * travel;
        let centers = values.map(locate);
        let rtl = reading_rtl(ui);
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
        let enabled = ui.is_enabled();
        let sense = if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let mut thumbs = [0_usize, 1].map(|i| ui.interact(regions[i], layout.id.with(i), sense));

        let mut active = None;
        let mut pressing = None;
        let gesture = thumbs
            .iter()
            .map(|r| {
                slider_pointer(ui, r, false, || {
                    self.points.gesture_key(scale, rtl).with(self.haptic_effect)
                })
            })
            .find(|g| g.pending.is_some() || g.edit.is_some() || g.cancelled)
            .unwrap_or_default();
        let pointer = gesture.edit.as_ref();
        if enabled {
            let (grabbed, down) = gesture.grabbed_at(ui, layout.id, initial, rect);
            let direction = if rtl { -1. } else { 1. };
            let fractions = grabbed.map(|v| scale.input_fraction(v));
            if let Some(mut grab) = Grab::load(ui, layout.id, &gesture, down, fractions, direction)
            {
                if gesture.pending.is_some() && grab.offset.is_some() {
                    pressing = Some(grab.thumb);
                }
                let mut last_dragged = grab.thumb;
                for pointer in gesture.samples().filter(|p| p.moved && travel > 0.) {
                    // Slider.kt records the thumb receiving each delta before
                    // handoff. Focus and the active grab may change immediately.
                    last_dragged = grab.thumb;
                    let pos = if pointer.tap {
                        pointer.origin
                    } else {
                        pointer.pos
                    };
                    let x = direction * (pos.x - down.left());
                    // Divide before mirroring. The original Float fraction
                    // determines both step ties and custom key point hits.
                    let offset = direction * (x - grab.offset.unwrap_or_default());
                    let visual = ((offset - radius) / travel).clamp(0., 1.);
                    let fraction = if rtl { 1. - visual } else { visual };
                    let target = self
                        .points
                        .snap(scale, fraction)
                        .unwrap_or_else(|| scale.pointer_value(fraction));
                    // The initial sample belongs to the thumb chosen at
                    // press. Only a subsequent delta can hand off the drag.
                    if pointer.started {
                        grab.last_x = x;
                    } else {
                        grab.handoff(x, values, target);
                    }
                    let i = grab.thumb;
                    let previous = values;
                    move_thumb(&mut values, i, target);
                    SliderFeedback {
                        effect: self.haptic_effect,
                        scale,
                        marks: self.points.values,
                    }
                    .sample(
                        ui,
                        layout.id,
                        Some(i),
                        pointer,
                        previous[i],
                        values[i],
                    );
                    if !pointer.dispatch(ui, layout.id, previous, values) {
                        values = previous;
                    }
                }
                // Only the final thumb owns keyboard focus and the next
                // frame's grab, even when several moves arrived together.
                if let Some(pointer) = pointer {
                    active = (!pointer.released).then_some(grab.thumb);
                    if pointer.moved {
                        ui.data_mut(|d| {
                            d.insert_temp(layout.id.with("last-thumb"), last_dragged);
                            if !pointer.released {
                                d.insert_temp(layout.id.with("range-grab"), grab);
                            }
                        });
                        thumbs[grab.thumb].request_focus();
                    }
                    // egui decides arrow navigation before the next frame's
                    // widgets run. Lock the final thumb on release, including
                    // when pointer capture still belongs to the other region.
                    if pointer.released {
                        lock_arrows(ui, thumbs[grab.thumb].id);
                    }
                }
            }
            if pointer.is_none() {
                for (i, response) in thumbs.iter().enumerate() {
                    if let Some(value) = keyboard_edit(ui, response, scale, values, i, rtl) {
                        values[i] = value;
                    }
                }
            }
        }

        gesture.clear_values::<[f32; 2]>(ui, layout.id);
        if gesture.finished || gesture.cancelled {
            ui.data_mut(|d| d.remove::<Grab>(layout.id.with("range-grab")));
        }
        if values != initial {
            *self.values = values;
        }
        for (i, response) in thumbs.iter_mut().enumerate() {
            gesture.filter_click(response);
            if values[i] != initial[i] {
                response.mark_changed();
            }
            let label = if i == 0 { "Lower bound" } else { "Upper bound" };
            response.widget_info(|| WidgetInfo::slider(enabled, f64::from(values[i]), label));
            #[cfg(feature = "accesskit")]
            crate::preferences::accessibility::slider_node(
                response,
                scale,
                if i == 0 {
                    [scale.min, values[1]]
                } else {
                    [values[0], scale.max]
                },
                false,
            );
        }

        let top = active.unwrap_or_else(|| {
            usize::from(thumbs[1].has_focus() || (!thumbs[0].has_focus() && thumbs[1].hovered()))
        });

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let corners = Squircle::of(ui);
            let ([fill, knob, foreground, background], motion) = paint_slider_track(
                ui,
                &layout,
                rect,
                enabled,
                active.is_some(),
                self.colors,
                corners,
            );
            // The drag owns logical values, while both the fill and circles
            // use the same independently animated pair of display fractions.
            let physical = [0, 1].map(|i| {
                let t = motion.fraction(
                    ui,
                    thumbs[i].id.with("range_fraction"),
                    scale.fraction(values[i]) as f32,
                    active.is_some(),
                );
                mirror(start + travel * t)
            });
            let left = physical[usize::from(rtl)];
            let right = physical[usize::from(!rtl)];
            let y = rect.center().y;
            // Independent springs can cross before both thumbs settle.
            // Slider.kt orders the painted centers for the capsule only.
            let selected = Rect::from_min_max(
                pos2(left.min(right) - radius, rect.top()),
                pos2(left.max(right) + radius, rect.bottom()),
            );
            corners.fill(painter, selected, radius, fill);

            if self.show_key_points && travel > 0.0 {
                // RangeSliderTrack uses fixed-radius marks inside clipCapsule.
                // Only a thin track needs to clip the dots at its sides and caps.
                let clip = (radius < POINT_RADIUS * corners.extension())
                    .then(|| painter.add(egui::Shape::Noop));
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
                if let Some(first) = clip {
                    let contour = corners.points(rect, radius);
                    crate::material::clip::children(ui, first, rect, &contour, false);
                }
            }

            // The two thumb hit regions can overlap. Kotlin evaluates both
            // distances against the same mouse position on the full track.
            let mouse = slider_hover(
                ui,
                layout.id,
                thumbs.iter().find_map(Response::hover_pos),
                gesture.cancelled,
                |p| {
                    let near = |x: f32| (p.x - x).abs() <= radius * 1.22;
                    // Do not suppress a hit on the other thumb when targets overlap.
                    (0..2).any(|i| near(mirror(locate(values[i]))))
                        && !physical.iter().any(|&x| near(x))
                },
            );
            for i in [1 - top, top] {
                let response = &thumbs[i];
                let center = pos2(physical[i], y);
                let hovered = mouse.is_some_and(|p| (p.x - center.x).abs() <= radius * 1.22);
                let expanded = enabled && (active == Some(i) || pressing == Some(i) || hovered);
                let radius = radius * 0.72 * motion.scale(ui, response.id.with("scale"), expanded);

                painter.circle_filled(center, radius, knob);
                if enabled && gesture.focus_visible(ui, response) {
                    painter.circle_stroke(center, radius + 1.5, Stroke::new(1.0_f32, knob));
                }
            }
        }

        let [lower, upper] = thumbs;
        let response = if top == 1 {
            upper | lower
        } else {
            lower | upper
        };
        SliderResponse {
            finished: gesture.finished || (pointer.is_none() && response.changed()),
            response,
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
        assert_eq!(SCALE.normalized([12.0, -3.0]), [10.0, 10.0]);
        assert_eq!(SCALE.normalized([8.0, 2.0]), [8.0, 8.0]);
        assert_eq!(SCALE.normalized([f32::NAN, f32::NAN]), [0.0, 10.0]);
    }

    #[test]
    fn grabbing_preserves_offset_and_resolves_overlap() {
        let hit_radius = HEIGHT * 0.61;
        let grab = Grab::new([30.0, 90.0], 35.0, 0, hit_radius);
        assert_eq!(grab.thumb, 0);
        assert_eq!(grab.offset, Some(5.0));
        assert_eq!(Grab::new([30.0, 90.0], 65.0, 0, hit_radius).offset, None);
        for (last, next, expected) in [(1, 45., 0), (0, 75., 1)] {
            let mut grab = Grab::new([60.; 2], 60., last, hit_radius);
            assert_eq!(grab.thumb, last);
            grab.handoff(next, [60.; 2], next);
            assert_eq!(grab.thumb, expected);
        }
    }
}
