// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust port of the Miuix selection, slider and progress controls.

//! Selection and value controls. Wrap them in `ui.add_enabled(false, …)` to disable.

use std::ops::RangeInclusive;

use egui::{
    Color32, CursorIcon, EventFilter, Id, Key, Painter, PointerButton, Pos2, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, Widget, WidgetInfo, WidgetType, pos2, vec2,
};

use crate::{
    Squircle,
    motion::{snap, spring},
    theme::{Colors, Palette},
};

fn unit(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

fn focus(ui: &Ui, response: &Response, color: Color32) {
    if response.enabled() && response.has_focus() {
        let rect = response.rect.expand(3.0);
        ui.painter().rect_stroke(
            rect,
            rect.width().min(rect.height()) / 2.0,
            Stroke::new(1.5_f32, color),
            StrokeKind::Outside,
        );
    }
}

mod colors;
pub use colors::{CheckboxColors, RadioButtonColors, SliderColors, SwitchColors};
mod haptics;
pub(crate) use haptics::SliderFeedback;
pub use haptics::SliderHapticEffect;
mod selection;
pub(crate) use selection::{cancel_press, cancel_press_ctx};

// A right-aligned action slot can pack its children from right to left
// even when the enclosing component reads left to right.
pub(crate) fn reading_rtl(ui: &Ui) -> bool {
    ui.stack()
        .iter()
        .find_map(|s| s.tags().get_downcast::<bool>("miuix.reading.rtl").copied())
        .unwrap_or_else(|| ui.layout().prefer_right_to_left())
}

enum CheckValue<'a> {
    Editable(&'a mut bool),
    ReadOnly(bool),
}

impl<'a> CheckValue<'a> {
    fn split(self) -> (bool, Option<&'a mut bool>) {
        match self {
            Self::Editable(value) => (*value, Some(value)),
            Self::ReadOnly(value) => (value, None),
        }
    }
}

/// A 49 × 28 switch. Dragging previews the position and commits on release.
#[must_use = "add the switch to a Ui"]
pub struct Switch<'a> {
    checked: CheckValue<'a>,
    enabled: Option<bool>,
    reverse: Option<bool>,
    colors: Option<SwitchColors>,
}

impl<'a> Switch<'a> {
    pub fn new(checked: &'a mut bool) -> Self {
        Self {
            checked: CheckValue::Editable(checked),
            enabled: None,
            reverse: None,
            colors: None,
        }
    }

    /// A non-interactive indicator for a row that owns the click.
    /// It keeps the enabled colors and reports its checked state.
    pub fn read_only(checked: bool) -> Self {
        Self {
            checked: CheckValue::ReadOnly(checked),
            enabled: None,
            reverse: None,
            colors: None,
        }
    }

    /// Set the switch's own enabled state. Prefer this to `ui.add_enabled`
    /// if the page can first appear behind a navigation or search overlay.
    /// An ancestor that blocks input still takes precedence.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = Some(enabled);
        self
    }

    /// Override this switch's track and thumb colors.
    pub fn colors(mut self, colors: SwitchColors) -> Self {
        self.colors = Some(colors);
        self
    }

    /// Override the reading direction. True places the checked thumb on the left.
    pub fn reverse_direction(mut self, reverse: bool) -> Self {
        self.reverse = Some(reverse);
        self
    }
}

impl Widget for Switch<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        if self.enabled == Some(false) && ui.is_enabled() {
            return ui.add_enabled(false, self);
        }
        let reverse = self.reverse.unwrap_or_else(|| reading_rtl(ui));
        selection::show_switch(ui, self.checked, reverse, self.colors, self.enabled)
    }
}

/// The caller-supplied state of a [controlled checkbox](Checkbox::controlled).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToggleableState {
    On,
    Off,
    Indeterminate,
}

/// A circular, animated tick. Set `indeterminate(true)` to represent a mixed selection.
#[must_use = "add the checkbox to a Ui"]
pub struct Checkbox<'a> {
    checked: CheckValue<'a>,
    mixed: bool,
    interactive: bool,
    colors: Option<CheckboxColors>,
}

impl<'a> Checkbox<'a> {
    pub fn new(checked: &'a mut bool) -> Self {
        Self {
            checked: CheckValue::Editable(checked),
            mixed: false,
            interactive: true,
            colors: None,
        }
    }

    /// Display a checkbox without handling clicks or taking keyboard focus.
    pub fn read_only(checked: bool) -> Self {
        Self {
            checked: CheckValue::ReadOnly(checked),
            mixed: false,
            interactive: false,
            colors: None,
        }
    }

    /// Let the caller choose the next state on `response.clicked()`.
    /// Activation keeps the supplied state and never sets `response.changed()`.
    pub fn controlled(state: ToggleableState) -> Self {
        Self {
            checked: CheckValue::ReadOnly(state == ToggleableState::On),
            mixed: state == ToggleableState::Indeterminate,
            interactive: true,
            colors: None,
        }
    }

    pub fn colors(mut self, colors: CheckboxColors) -> Self {
        self.colors = Some(colors);
        self
    }

    /// Clear this flag in the caller once the checkbox reports `changed()`.
    pub fn indeterminate(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }
}

impl Widget for Checkbox<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (mut checked, target) = self.checked.split();
        let initial = (checked, self.mixed);
        let mut response = selection::hit(
            ui,
            Vec2::splat(crate::typography::platform_dp(ui, 26.)),
            self.interactive,
        );
        if self.interactive && response.enabled() && response.clicked() {
            if self.mixed {
                crate::haptic::perform_haptic_feedback(
                    ui.ctx(),
                    response.id,
                    crate::haptic::HapticFeedbackType::SegmentTick,
                );
            } else {
                haptics::toggle(ui, response.id, !checked);
            }
            if let Some(value) = target {
                checked = !checked;
                *value = checked;
                response.mark_changed();
            }
        }
        let mixed = self.mixed && !response.changed();
        response.widget_info(|| {
            let mut info =
                WidgetInfo::selected(WidgetType::Checkbox, response.enabled(), checked, "");
            if mixed {
                info.selected = None;
            }
            info
        });
        // onClick commits immediately. updateTransition receives that value on
        // the next composition, just like Checkbox::controlled. Preserve the
        // first pass's input if egui repeats layout in this frame.
        let (checked, mixed) = if ui.style().animation_time > 0.
            && (response.changed() || ui.ctx().current_pass_index() > 0)
        {
            type Clicks = egui::cache::FramePublisher<Id, (u64, (bool, bool))>;
            let frame = ui.ctx().cumulative_frame_nr();
            if response.changed() {
                ui.ctx().request_repaint();
            }
            ui.memory_mut(|m| {
                let cache = m.caches.cache::<Clicks>();
                if let Some(&(at, value)) = cache.get(&response.id)
                    && at == frame
                {
                    return value;
                }
                if response.changed() {
                    cache.set(response.id, (frame, initial));
                }
                initial
            })
        } else {
            (checked, mixed)
        };
        paint_check(
            ui,
            &response,
            checked || mixed,
            mixed,
            self.interactive,
            Mark::Checkbox(self.colors),
        );
        response
    }
}

/// Miuix single-choice indicator. Pair it with a label or row. The unchecked state
/// leaves the indicator area empty. Update the selected value on `clicked()`.
#[must_use = "add the radio button to a Ui"]
pub struct RadioButton {
    selected: bool,
    interactive: bool,
    colors: Option<RadioButtonColors>,
}

impl RadioButton {
    pub fn new(selected: bool) -> Self {
        Self {
            selected,
            interactive: true,
            colors: None,
        }
    }

    /// Report selection without registering a second action on a clickable row.
    pub fn read_only(selected: bool) -> Self {
        Self {
            selected,
            interactive: false,
            colors: None,
        }
    }

    pub fn colors(mut self, colors: RadioButtonColors) -> Self {
        self.colors = Some(colors);
        self
    }
}

impl Widget for RadioButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let response = selection::hit(
            ui,
            Vec2::splat(crate::typography::platform_dp(ui, 26.)),
            self.interactive,
        );
        if self.interactive && response.enabled() && response.clicked() {
            haptics::toggle(ui, response.id, !self.selected);
        }
        response.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::RadioButton,
                response.enabled(),
                self.selected,
                "",
            )
        });
        paint_check(
            ui,
            &response,
            self.selected,
            false,
            false,
            Mark::Radio(self.colors),
        );
        response
    }
}

enum Mark {
    Radio(Option<RadioButtonColors>),
    Checkbox(Option<CheckboxColors>),
}

// A drag-only scroll owner claims egui hover as soon as the mouse goes
// down. The child can still own a click inside its bounds.
pub(crate) fn hovered_or_captured(hit: &Response) -> bool {
    hit.hovered() || (hit.is_pointer_button_down_on() && hit.contains_pointer())
}

fn toggle_hover(hit: &Response) -> bool {
    // egui retains the last hit for one frame after PointerGone.
    hovered_or_captured(hit)
        && hit
            .ctx
            .input(|i| i.pointer.has_pointer() && !i.any_touches() && !pointer_cancelled(i))
}

fn paint_check(ui: &Ui, response: &Response, on: bool, mixed: bool, toggle: bool, mark: Mark) {
    if !ui.is_rect_visible(response.rect) {
        return;
    }
    let id = response.id;
    let center = response.rect.center();
    // An editable checkbox still needs to finish its sink animation and
    // clear its press indication when disabled. It no longer senses clicks.
    let size = selection::sink_size(ui, response, toggle);
    let opacity = selection::opacity(ui, id, on);
    let (points, stroke, start, end) = match mark {
        Mark::Radio(colors) => {
            let colors = colors.unwrap_or_else(|| RadioButtonColors::of(ui));
            focus(ui, response, colors.selected);
            let color = if response.enabled() {
                colors.selected
            } else {
                colors.disabled_selected
            };
            let point = |x: f32, y: f32| center + vec2(x - 28.0, y - 28.0) * (size / 56.0);
            (
                [point(10.9, 29.0), point(23.1, 40.8), point(44.0, 16.0)],
                Stroke::new(size / 8.0, color.gamma_multiply(opacity)),
                0.0,
                selection::radio_trim(ui, id, on),
            )
        }
        Mark::Checkbox(colors) => {
            let colors = colors.unwrap_or_else(|| CheckboxColors::of(ui));
            focus(ui, response, colors.checked_background);
            let (bg, tick) = selection::check_colors(ui, response, colors, on);
            ui.painter().circle_filled(center, size / 2.0, bg);
            let t = selection::gravitation(ui, id, mixed);
            let point =
                |x: f32, y: f32| center + vec2(x - 11.5, (y - 11.5) * (1.0 - t)) * (size / 23.0);
            let (start, end) = selection::check_trim(ui, id, on);
            (
                [
                    point(5.0, 9.4),
                    point(10.3 + 1.2 * t, 14.9),
                    point(17.9, 5.1),
                ],
                Stroke::new(size * 0.09, tick.gamma_multiply(opacity)),
                start,
                end,
            )
        }
    };
    if opacity > 0.0 && end > start {
        let [a, b, c] = points;
        let split = a.distance(b) / (a.distance(b) + b.distance(c));
        let first = a.lerp(b, start / split);
        let last = if end < split {
            a.lerp(b, end / split)
        } else {
            b.lerp(c, (end - split) / (1.0 - split))
        };
        let line = if end < split {
            vec![first, last]
        } else {
            vec![first, b, last]
        };
        if matches!(mark, Mark::Checkbox(_)) {
            checkbox_line(ui.painter(), line, stroke);
        } else {
            rounded_line(ui.painter(), line, stroke);
        }
    }
    // triStateToggleable is inside both the sink transform and the circle
    // clip, after drawWithCache. Tint the mark and its background together.
    if toggle {
        let overlay = crate::actions::Indication::sample(
            ui,
            response,
            Palette::of(ui),
            crate::actions::IndicationSource::Toggle {
                hovered: toggle_hover(response),
                dragging: false,
            },
        )
        .0;
        if overlay.a() != 0 {
            ui.painter().circle_filled(center, size / 2., overlay);
        }
    }
}

fn checkbox_line(painter: &Painter, mut points: Vec<Pos2>, stroke: Stroke) {
    if stroke.color == Color32::TRANSPARENT {
        return;
    }
    let radius = stroke.width * 0.5;
    let density = painter.pixels_per_point();
    let feather = painter.ctx().tessellation_options(|opts| {
        if opts.feathering {
            opts.feathering_size_in_pixels / density
        } else {
            0.
        }
    });

    if let &[a, b, c] = points.as_slice()
        && (stroke.color.a() < 255 || painter.opacity() < 1.)
    {
        // Trimmed points must advance in x and turn upwards. At the first
        // sample past b, f32 interpolation may send c back by one ulp.
        // Do not normalize that reversed arm into a full-size miter.
        if a.x >= b.x || b.x >= c.x || (b - a).dot((c - b).rot90()) >= 0. {
            points.remove(1);
        } else {
            translucent_checkbox(painter, [a, b, c], stroke, feather.min(stroke.width));
            return;
        }
    }

    // The entering tick is a single capsule. Two full discs would compound
    // its alpha, and shrinking the line at both ends can erase it entirely.
    if let &[a, b] = points.as_slice()
        && (a.distance_sq(b) <= stroke.width * stroke.width
            || stroke.color.a() < 255
            || painter.opacity() < 1.)
    {
        if a == b {
            painter.circle_filled(a, radius, stroke.color);
            return;
        }
        // Explicit radial normals keep the AA tangents parallel, even when
        // the two endpoints are much less than one physical pixel apart.
        let normal = (b - a).normalized().rot90();
        let steps = 2 * (2. * (radius * density).sqrt()).ceil().clamp(2., 32.) as usize;
        let rotate = egui::emath::Rot2::from_angle(std::f32::consts::PI / steps as f32);
        let mut path = egui::epaint::tessellator::Path::default();
        path.reserve(2 * (steps + 1));
        for (center, start) in [(b, normal), (a, -normal)] {
            let mut n = start;
            for _ in 0..steps {
                path.add_point(center + n * radius, n);
                n = rotate * n;
            }
            path.add_point(center - start * radius, -start);
        }
        let mut mesh = egui::Mesh::default();
        path.fill(feather.min(stroke.width), stroke.color, &mut mesh);
        painter.add(Shape::mesh(mesh));
        return;
    }

    // Keep the open path's square fringe inside its round caps.
    let inset = feather.min(radius * 0.5);
    let last = points.len() - 1;
    let caps = [points[0], points[last]];
    if inset > 0. {
        for (i, next) in [(0, points[1]), (last, points[last - 1])] {
            let delta = next - points[i];
            let length = delta.length();
            if length > 0. {
                points[i] += delta / length * inset.min(length * 0.5);
            }
        }
    }
    painter.extend([
        Shape::circle_filled(caps[0], radius, stroke.color),
        Shape::circle_filled(caps[1], radius, stroke.color),
        Shape::line(points, stroke),
    ]);
}

// The two round-ended arms meet at b. Their union is star-shaped about
// that point, so a single fan covers the ink once, including the elbow.
// Only the outside boundary gets a feather, never the seam between arms.
fn translucent_checkbox(painter: &Painter, [a, b, c]: [Pos2; 3], stroke: Stroke, feather: f32) {
    let radius = stroke.width * 0.5;
    let u = (b - a).normalized();
    let v = (c - b).normalized();
    let (left, right) = (u.rot90(), v.rot90());
    let miter = (left + right) / (1. + left.dot(right));
    let radii = [radius - 0.5 * feather, radius + 0.5 * feather];

    // The first arm always reaches the inside corner. Just after the trim
    // crosses b, the second may end before it. Intersect its cap with the
    // first arm's edge and skip the hidden part of that arc at each radius.
    let corners = radii.map(|r| {
        let join = b + miter * r;
        if r == 0. || (c - join).dot(v) >= 0. {
            (join, 1.)
        } else {
            let h = (1. - (c - b).dot(left) / r).clamp(-1., 1.);
            let normal = left * h - u * (1. - h * h).sqrt();
            (c + normal * r, normal.dot(right))
        }
    });

    let steps = 2
        * (2. * (radius * painter.pixels_per_point()).sqrt())
            .ceil()
            .clamp(2., 32.) as usize;
    let rotate = egui::emath::Rot2::from_angle(std::f32::consts::PI / steps as f32);
    let stride = if feather > 0. { 2 } else { 1 };
    let count = 1 + 3 * (steps + 1);
    let mut mesh = egui::Mesh::default();
    mesh.reserve_vertices(1 + stride * count);
    mesh.reserve_triangles(if feather > 0. { 3 * count } else { count });
    mesh.colored_vertex(b, stroke.color);
    let mut push = |[inner, outer]: [Pos2; 2]| {
        mesh.colored_vertex(inner, stroke.color);
        if feather > 0. {
            mesh.colored_vertex(outer, Color32::TRANSPARENT);
        }
    };

    push(corners.map(|(join, _)| join));
    let mut n = right;
    for i in 0..=steps {
        if i == steps {
            n = -right;
        }
        let cosine = n.dot(right).min(1.);
        if cosine <= corners[0].1.max(corners[1].1) {
            push(std::array::from_fn(|j| {
                let (join, limit) = corners[j];
                if cosine > limit {
                    join
                } else {
                    c + n * radii[j]
                }
            }));
        }
        n = rotate * n;
    }
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let n = (right * (1. - t) + left * t).normalized();
        push(radii.map(|r| b - n * r));
    }
    let mut n = -left;
    for i in 0..=steps {
        if i == steps {
            n = left;
        }
        push(radii.map(|r| a + n * r));
        n = rotate * n;
    }

    let end = mesh.vertices.len() as u32;
    for i in (1..end).step_by(stride) {
        let next = i + stride as u32;
        let j = if next == end { 1 } else { next };
        mesh.add_triangle(0, i, j);
        if feather > 0. {
            mesh.add_triangle(i, i + 1, j + 1);
            mesh.add_triangle(i, j + 1, j);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn rounded_line(painter: &Painter, points: Vec<Pos2>, stroke: Stroke) {
    painter.circle_filled(points[0], stroke.width * 0.5, stroke.color);
    painter.circle_filled(points[points.len() - 1], stroke.width * 0.5, stroke.color);
    painter.add(Shape::line(points, stroke));
}

#[derive(Clone, Copy)]
pub(crate) struct SliderScale {
    pub min: f32,
    pub max: f32,
    pub steps: u16,
}

impl SliderScale {
    // Wider intermediates also support ranges spanning both extremes of f32.
    pub fn fraction(self, value: f32) -> f64 {
        (f64::from(value) - f64::from(self.min)) / (f64::from(self.max) - f64::from(self.min))
    }

    // Slider.kt normalizes the grab and marks in Float. One ULP can
    // change a step tie or a strict magnet comparison.
    pub fn input_fraction(self, value: f32) -> f32 {
        let span = self.max - self.min;
        if span.is_finite() {
            unit((value - self.min) / span)
        } else {
            // Keep extreme ranges on the wide path when the span overflows.
            unit(self.fraction(value) as f32)
        }
    }

    pub fn value(self, fraction: f64) -> f32 {
        let t = fraction.clamp(0.0, 1.0);
        if self.steps != 0 {
            let intervals = f64::from(self.steps) + 1.0;
            return self.step((t * intervals).round());
        }
        (f64::from(self.min) * (1.0 - t) + f64::from(self.max) * t) as f32
    }

    fn step(self, index: f64) -> f32 {
        let intervals = f64::from(self.steps) + 1.0;
        if index <= 0. {
            return self.min;
        }
        if index >= intervals {
            return self.max;
        }
        let start = f64::from(self.min);
        let span = f64::from(self.max) - start;
        (start + span * index / intervals) as f32
    }

    pub fn pointer_value(self, fraction: f32) -> f32 {
        let t = unit(fraction);
        if self.steps == 0 {
            // androidx.compose.ui.util.lerp multiplies both terms in Float.
            // Even a one-ULP change after a tap is visible to the caller.
            let value = (1. - t) * self.min + t * self.max;
            if value.is_finite() && (self.max - self.min).is_finite() {
                return value;
            }
            return self.value(f64::from(t));
        }
        // Slider.kt rounds the index in Float before interpolating in Double.
        // Widening first would round e.g. 0.7 * 5 down to index 3.
        let count = f32::from(self.steps) + 1.;
        self.step(f64::from((t * count).round()))
    }

    pub fn shifted(self, value: f32, delta: i32) -> f32 {
        let t = self.fraction(value).clamp(0.0, 1.0);
        if self.steps == 0 {
            return self.value(t + f64::from(delta) / 100.0);
        }
        let intervals = f64::from(self.steps) + 1.0;
        let position = t * intervals;
        // Externally supplied off-grid values move to the adjacent tick.
        let base = if self.value(t) == value {
            position.round()
        } else if delta > 0 {
            position.floor()
        } else {
            position.ceil()
        };
        self.step(base + f64::from(delta))
    }

    // Process a native key packet in order. Each command sees the previous
    // clamped bound, including after Home/End or contact with another thumb.
    pub fn key_edit(
        self,
        ui: &Ui,
        value: f32,
        limits: [f32; 2],
        delta: impl Fn(Key) -> Option<i32>,
    ) -> Option<f32> {
        let mut edit = None;
        ui.input_mut(|input| {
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
                if modifiers.command || modifiers.ctrl || modifiers.alt || modifiers.mac_cmd {
                    return true;
                }
                let next = match *key {
                    Key::Home => self.min,
                    Key::End => self.max,
                    key => {
                        let Some(step) = delta(key) else { return true };
                        self.shifted(edit.unwrap_or(value), step)
                    }
                };
                edit = Some(next.clamp(limits[0], limits[1]));
                false
            });
        });
        edit
    }
}

/// Custom marks are expressed in the same units as the slider value.
#[derive(Clone, Copy)]
pub(crate) struct SliderPoints<'a> {
    pub values: Option<&'a [f32]>,
    pub threshold: f32,
}

impl Default for SliderPoints<'_> {
    fn default() -> Self {
        Self {
            values: None,
            threshold: 0.02,
        }
    }
}

impl SliderPoints<'_> {
    // These are the keys of Slider.kt's pointerInput block. Changing the
    // controlled value alone must not invalidate a drag or its grab offset.
    pub fn gesture_key(self, scale: SliderScale, reverse: bool) -> Id {
        let mut key = Id::new((
            reverse,
            scale.min.to_bits(),
            scale.max.to_bits(),
            scale.steps,
            self.threshold.to_bits(),
            self.values.is_some(),
        ));
        for mark in self.values.unwrap_or_default() {
            key = key.with(mark.to_bits());
        }
        key
    }

    // Slider.kt compares Float fractions before interpolating the pointer
    // value. Only the winning mark is returned in the original value units.
    pub fn snap(self, scale: SliderScale, fraction: f32) -> Option<f32> {
        let marks = self.values?;
        if scale.steps != 0 || self.threshold <= 0. {
            return None;
        }
        let (a, b) = (scale.min, scale.max);
        let mut nearest = None;
        let mut distance = self.threshold;
        for &mark in marks {
            if mark.is_finite() {
                let mark = mark.clamp(a.min(b), a.max(b));
                let t = scale.input_fraction(mark);
                let d = (t - fraction).abs();
                if d < distance {
                    nearest = Some(mark);
                    distance = d;
                }
            }
        }
        nearest
    }

    pub fn ticks(self, a: f32, b: f32, steps: u16, pixels: f32, mut draw: impl FnMut(f32)) {
        if let Some(marks) = self.values {
            let span = f64::from(b) - f64::from(a);
            for &mark in marks {
                if mark.is_finite() {
                    draw(unit(((f64::from(mark) - f64::from(a)) / span) as f32));
                }
            }
        } else if steps > 0 {
            let n = u32::from(steps) + 1;
            // Avoid thousands of indistinguishable subpixel dots.
            let stride = (n as f32 / pixels.max(1.)).ceil() as usize;
            for i in (0..n).step_by(stride.max(1)) {
                draw(i as f32 / n as f32);
            }
            draw(1.);
        }
    }
}

#[derive(Clone, Copy)]
struct SliderPress {
    origin: Pos2,
    last: Pos2,
    key: Id,
    frame: u64,
    accepted: bool,
}

pub(crate) struct SliderPointer {
    pub origin: Pos2,
    pub pos: Pos2,
    pub input_index: usize,
    pub started: bool,
    pub moved: bool,
    pub tap: bool,
    pub released: bool,
}

#[derive(Default)]
pub(crate) struct SliderGesture {
    pub pressed: bool,
    pub pending: Option<Pos2>,
    pub cancelled: bool,
    earlier: Vec<SliderPointer>,
    pub edit: Option<SliderPointer>,
    pub finished: bool,
}

impl SliderGesture {
    // Keep the common zero/one-move case allocation-free. The final sample
    // also carries release, so an up event cannot repeat a rejected edit.
    pub fn samples(&self) -> impl DoubleEndedIterator<Item = &SliderPointer> {
        self.earlier.iter().chain(self.edit.iter())
    }

    // Resolve the thumb and offset against the value at pointer down, even
    // when the caller updates it before we exceed touch slop.
    pub fn grabbed<T: Copy + Send + Sync + 'static>(&self, ui: &Ui, id: Id, current: T) -> T {
        self.grabbed_at(ui, id, current, Rect::NOTHING).0
    }

    // Slider.kt captures the hit radius and grab offset once, then uses the
    // current layout for converting the displaced thumb back into a value.
    pub fn grabbed_at<T: Copy + Send + Sync + 'static>(
        &self,
        ui: &Ui,
        id: Id,
        current: T,
        rect: Rect,
    ) -> (T, Rect) {
        let current = (current, rect);
        if self.pending.is_none() && self.edit.is_none() {
            return current;
        }
        let id = id.with("slider-down-value");
        if self.pressed {
            ui.data_mut(|d| d.insert_temp(id, current));
            current
        } else {
            ui.data(|d| d.get_temp(id)).unwrap_or(current)
        }
    }
}

impl SliderPointer {
    // Compose tracks the last value sent during the drag independently of
    // the value supplied by the caller. A rejected edit must not be retried
    // on idle frames, at the same discrete stop, or on pointer release.
    pub fn dispatch<T: Copy + PartialEq + Send + Sync + 'static>(
        &self,
        ui: &Ui,
        id: Id,
        current: T,
        candidate: T,
    ) -> bool {
        if self.tap {
            return current != candidate;
        }
        if !self.moved {
            return false;
        }
        let id = id.with("slider-last-value");
        ui.data_mut(|data| {
            let last = data.get_temp_mut_or(id, current);
            if self.started {
                *last = current;
            }
            let changed = *last != candidate;
            if changed {
                *last = candidate;
            }
            changed
        })
    }
}

impl SliderGesture {
    // Keep keyboard routing on the selected thumb without drawing an extra
    // outline for a pointer press, drag or tap. Only one ID per viewport can
    // have focus. Read raw events since key_edit consumes navigation keys.
    pub fn focus_visible(&self, ui: &Ui, response: &Response) -> bool {
        if !response.has_focus() {
            return false;
        }
        let key = Id::new(("miuix.slider.pointer-focus", ui.ctx().viewport_id()));
        if self.edit.is_some() || self.pending.is_some() {
            ui.data_mut(|data| data.insert_temp(key, response.id));
            return false;
        }
        if response.gained_focus()
            || ui.input(|i| {
                i.raw
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
            })
        {
            ui.data_mut(|data| data.remove::<Id>(key));
            return true;
        }
        ui.data(|data| data.get_temp::<Id>(key) != Some(response.id))
    }

    pub fn clear_values<T: Send + Sync + 'static>(&self, ui: &Ui, id: Id) {
        if self.finished || self.cancelled {
            ui.data_mut(|d| {
                d.remove::<(T, Rect)>(id.with("slider-down-value"));
                d.remove::<T>(id.with("slider-last-value"));
                d.remove::<haptics::State>(id);
            });
        }
    }

    pub fn filter_click(&self, response: &mut Response) {
        // egui can synthesize a click one frame after Touch::Cancel.
        if self.edit.as_ref().is_none_or(|p| !p.tap) && response.clicked_by(PointerButton::Primary)
        {
            response.flags.remove(egui::response::Flags::CLICKED);
        }
    }
}

/// The usual egui response plus the end of an accepted slider edit.
/// Use `response.changed()` to preview intermediate values. Use `finished`
/// for work that should run once, such as saving the final setting.
pub struct SliderResponse {
    pub response: Response,
    /// True on a tap (even on the current value), at the end or cancellation
    /// of an accepted drag, or after a keyboard action changes a value.
    /// A press intercepted before the drag was accepted does not finish an edit.
    pub finished: bool,
}

// The full Miuix scheme animates the track, progress and knob on a common
// frame clock. Preserve the immediate palette-only feedback path.
#[derive(Clone, Copy)]
pub(crate) struct SliderMotion(bool);

impl SliderMotion {
    pub fn fraction(self, ui: &Ui, id: Id, target: f32, dragging: bool) -> f32 {
        if !self.0 {
            return slider_fraction(ui, id, target, dragging);
        }
        let (damping, stiffness) = if dragging { (0.9, 1755.) } else { (0.96, 322.) };
        unit(crate::motion::target_spring(ui, id, target * 10., damping, stiffness) / 10.)
    }

    pub fn scale(self, ui: &Ui, id: Id, expanded: bool) -> f32 {
        let target = if expanded { 1.127 } else { 1. };
        if self.0 {
            crate::motion::target_spring(ui, id, target, 0.6, 987.)
        } else {
            thumb_scale(ui, id, expanded)
        }
    }
}

#[derive(Clone, Copy)]
struct SliderOverlay {
    from: f32,
    to: f32,
    frame: u64,
    start: Option<f64>,
}

// Both tracks use animateFloatAsState(tween(150)). A release in the
// middle of the fade reverses from the sampled opacity.
fn slider_overlay(ui: &Ui, id: Id, dragging: bool) -> u8 {
    let target = if dragging { 1. } else { 0. };
    let frame = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    let reduced = ui.style().animation_time <= 0.;
    let (value, moving) = ui.data_mut(|data| {
        let rest = SliderOverlay {
            from: target,
            to: target,
            frame,
            start: None,
        };
        let state = data.get_temp_mut_or(id, rest);
        if reduced || frame.wrapping_sub(state.frame) > 1 {
            *state = rest;
        }
        let value = if state.from == state.to {
            state.to
        } else if state.frame == frame && state.start.is_none() {
            state.from
        } else {
            let start = *state.start.get_or_insert(now);
            let t = ((now - start) / 0.15).clamp(0., 1.) as f32;
            if t == 1. {
                state.from = state.to;
            }
            egui::lerp(state.from..=state.to, crate::fast_out_slow_in(t))
        };
        if state.to != target {
            *state = SliderOverlay {
                from: value,
                ..rest
            };
        }
        state.frame = frame;
        (value, state.from != state.to)
    });
    if moving {
        ui.ctx().request_repaint();
    }
    (value * 0.044 * 255.).round() as u8
}

pub(crate) fn slider_fraction(ui: &Ui, id: egui::Id, target: f32, dragging: bool) -> f32 {
    // animateFloatAsState chooses its spec when the target changes. Releasing
    // at the last drag value keeps that spring, including its velocity. Moving
    // the same velocity onto the softer spring can overshoot several ticks.
    let dragging = ui.data_mut(|data| {
        let spec = data.get_temp_mut_or(id, (target, dragging));
        if spec.0 != target {
            *spec = (target, dragging);
        }
        spec.1
    });
    // Slider.kt uses a 0.0001 visibility threshold. Our common oscillator
    // uses 0.001, so express the same motion in tenths of the full travel.
    let (damping, stiffness) = if dragging { (0.9, 1755.) } else { (0.96, 322.) };
    unit(crate::motion::spring_with(ui, id, target * 10., damping, stiffness) / 10.)
}

pub(crate) fn thumb_scale(ui: &Ui, id: egui::Id, expanded: bool) -> f32 {
    crate::motion::spring_with(ui, id, if expanded { 1.127 } else { 1. }, 0.6, 987.)
}

// Desktop Compose re-dispatches the last mouse sample on layout. Announce
// the next placement while the animation is live, so content laid out
// before its header still sees the final step. Multiple headers coalesce.
// A plain repaint (e.g. the thumb spring itself) does not cause a move.
fn refresh_id(ui: &Ui) -> Id {
    Id::new(("miuix.pointer-layout", ui.ctx().viewport_id()))
}

pub(crate) fn schedule_pointer_refresh(ui: &Ui) {
    let key = refresh_id(ui);
    let next = ui.ctx().cumulative_frame_nr().wrapping_add(1);
    ui.data_mut(|d| d.insert_temp(key, next));
}

pub(crate) fn pointer_refresh_due(ui: &Ui) -> bool {
    let key = refresh_id(ui);
    let frame = ui.ctx().cumulative_frame_nr();
    ui.data(|d| d.get_temp::<u64>(key))
        .is_some_and(|next| next.wrapping_sub(frame) <= 1)
}

// Slider.kt resets mouse hover on release and ignores touch locations.
// egui retains a hover position after release, even on an idle frame.
pub(crate) fn slider_hover(
    ui: &Ui,
    id: Id,
    pos: Option<Pos2>,
    cancelled: bool,
    approaching: impl FnOnce(Pos2) -> bool,
) -> Option<Pos2> {
    #[derive(Clone, Copy, PartialEq)]
    enum Pause {
        Mouse(Pos2),
        Layout(u64),
        Touch,
    }

    let pos = pos?;
    let key = id.with("slider-release");
    let paused = ui.data(|d| d.get_temp::<Pause>(key));
    let pause = |why| {
        if paused != Some(why) {
            ui.data_mut(|d| d.insert_temp(key, why));
        }
        None
    };
    let (released, cancelled, touch, moved, pressed, down) = ui.input(|i| {
        // A Move before Release cannot restore hover in the same batch.
        let moved = i
            .events
            .iter()
            .rev()
            .find_map(|event| match event {
                egui::Event::PointerMoved(_) => Some(true),
                egui::Event::PointerButton { .. } | egui::Event::PointerGone => Some(false),
                _ => None,
            })
            .unwrap_or(false);
        (
            i.pointer.any_released(),
            cancelled || pointer_cancelled(i),
            i.any_touches()
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Touch { .. })),
            moved,
            i.pointer.primary_pressed(),
            i.pointer.any_down(),
        )
    });
    // Some egui hosts retain the last touch location after TouchEnd.
    // Layout can replay a mouse sample, but cannot turn a touch into one.
    if touch {
        return pause(Pause::Touch);
    }
    if paused == Some(Pause::Touch) && !pressed && !moved {
        return None;
    }
    let refresh = !down && (moved || pointer_refresh_due(ui));
    // A settling thumb can cross the pointer on a paint-only frame. Wait
    // for a real or layout-generated mouse sample before restoring hover.
    if cancelled || (released && !refresh) || (refresh && approaching(pos)) {
        return pause(Pause::Mouse(pos));
    }
    // A layout Move runs during Compose rendering, after the thumb scale
    // target has been read. Re-entry takes effect on the next composition,
    // even when the layout is repeated in this frame. Real moves are earlier.
    if !down && !moved {
        let frame = ui.ctx().cumulative_frame_nr();
        if paused == Some(Pause::Layout(frame)) {
            return None;
        }
        if refresh
            && (released || matches!(paused, Some(Pause::Mouse(_))))
            && ui.style().animation_time > 0.
        {
            ui.ctx().request_repaint();
            return pause(Pause::Layout(frame));
        }
    }
    if let Some(Pause::Mouse(previous)) = paused
        && !pressed
        && !refresh
        && (down || pos == previous)
    {
        return None;
    }
    if paused.is_some() {
        ui.data_mut(|d| d.remove::<Pause>(key));
    }
    Some(pos)
}

pub(crate) fn pointer_cancelled(input: &egui::InputState) -> bool {
    !input.focused
        || input.key_pressed(Key::Escape)
        || input.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::Touch {
                    phase: egui::TouchPhase::Cancel,
                    ..
                } | egui::Event::WindowFocused(false)
            )
        })
}

// egui detects movement by distance alone. Slider.kt waits until one axis
// reaches touch slop, then commits to that direction for the entire press.
pub(crate) fn slider_pointer(
    ui: &Ui,
    response: &Response,
    vertical: bool,
    key: impl FnOnce() -> Id,
) -> SliderGesture {
    slider_pointer_with_slop(ui, response, vertical, key, None)
}

pub(crate) fn slider_pointer_with_slop(
    ui: &Ui,
    response: &Response,
    vertical: bool,
    key: impl FnOnce() -> Id,
    slop: Option<f32>,
) -> SliderGesture {
    let id = response.id.with("slider-press");
    let frame = ui.ctx().cumulative_frame_nr();
    let clicked = response.clicked_by(PointerButton::Primary);
    let captured =
        response.is_pointer_button_down_on() || response.dragged_by(PointerButton::Primary);
    let mut press = ui
        .data(|d| d.get_temp::<SliderPress>(id))
        .filter(|p| frame.saturating_sub(p.frame) <= 1);
    // The first large movement can arrive in the same frame as the up
    // event. egui then reports neither a click nor a stopped drag.
    let released = clicked
        || response.drag_stopped_by(PointerButton::Primary)
        || (press.is_some() && ui.input(|i| i.pointer.primary_released()));
    let interrupt = |press: Option<SliderPress>| {
        if press.is_some() {
            ui.data_mut(|d| d.remove::<SliderPress>(id));
        }
        // The Kotlin drag block invokes onValueChangeFinished in finally.
        // Losing a not-yet-accepted press to a scroll container is different.
        SliderGesture {
            cancelled: press.is_some(),
            finished: press.is_some_and(|press| press.accepted),
            ..Default::default()
        }
    };
    if !response.enabled() || !response.sense.senses_drag() || !(captured || released) {
        return interrupt(press);
    }
    let (cancel, origin) = ui.input(|input| {
        let cancel = pointer_cancelled(input) || (!released && !input.pointer.has_pointer());
        let origin = input
            .events
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, e)| match e {
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                } => Some((i + 1, *pos)),
                _ => None,
            });
        (cancel, origin)
    });
    if cancel || !ui.memory(|m| m.allows_interaction(response.layer_id)) {
        return interrupt(press);
    }
    let transform = ui.ctx().layer_transform_from_global(response.layer_id);
    let local = |at| transform.map_or(at, |t| t * at);
    let key = key().with(vertical);
    let down = origin.map(|(_, at)| local(at));
    if let Some(at) = down {
        press = Some(SliderPress {
            origin: at,
            last: at,
            key,
            frame,
            accepted: false,
        });
    }
    let Some(mut press) = press else {
        return SliderGesture::default();
    };
    if press.key != key {
        return interrupt(Some(press));
    }
    let slop = slop.unwrap_or_else(|| ui.ctx().options(|o| o.input_options.max_click_dist));
    let first = origin.map_or(0, |(index, _)| index);
    let mut gesture = SliderGesture {
        pressed: down.is_some(),
        finished: released,
        ..Default::default()
    };
    let mut last_index = first;
    // Lock the axis on the first movement beyond slop, then process every
    // real delta. Even a trip back to the same coordinate can cross an
    // endpoint, transfer a range thumb or unwind a clamped picker.
    let accepted_axis = ui.input(|input| {
        for (input_index, event) in input.events.iter().enumerate().skip(first) {
            let (at, up) = match event {
                egui::Event::PointerMoved(at) => (*at, false),
                egui::Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } => (*at, true),
                _ => continue,
            };
            last_index = input_index;
            // Once dragging, only moves can propose a new value. Ignore
            // both the up position and any hover events following it.
            if up && press.accepted {
                break;
            }
            let pos = local(at);
            let started = !press.accepted;
            if started {
                let d = (pos - press.origin).abs();
                let (along, cross) = if vertical { (d.y, d.x) } else { (d.x, d.y) };
                if cross >= slop && cross > along {
                    return false;
                }
                press.accepted = along >= slop && along > 0.;
            }
            let moved = if vertical {
                pos.y != press.last.y
            } else {
                pos.x != press.last.x
            };
            press.last = pos;
            if press.accepted && (started || moved) {
                let sample = SliderPointer {
                    origin: press.origin,
                    pos,
                    input_index,
                    started,
                    moved: true,
                    tap: false,
                    released: false,
                };
                if let Some(previous) = gesture.edit.replace(sample) {
                    gesture.earlier.push(previous);
                }
            }
            if up {
                break;
            }
        }
        true
    });
    if !accepted_axis {
        return interrupt(Some(press));
    }
    if let Some(last) = &mut gesture.edit {
        last.released = released;
    } else if press.accepted || released {
        let tap = !press.accepted;
        gesture.edit = Some(SliderPointer {
            origin: press.origin,
            pos: press.last,
            input_index: last_index,
            started: tap,
            moved: tap,
            tap,
            released,
        });
    } else {
        gesture.pending = Some(press.origin);
    }
    press.frame = frame;
    ui.data_mut(|d| {
        if released {
            d.remove::<SliderPress>(id);
        } else {
            d.insert_temp(id, press);
        }
    });
    gesture
}

/// A capsule slider. Use `Home` / `End` or the arrow keys along its axis.
/// A reversed range runs backwards. Equal or non-finite endpoints disable input.
#[must_use = "add the slider to a Ui"]
pub struct Slider<'a> {
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    length: Option<f32>,
    thickness: f32,
    points: SliderPoints<'a>,
    steps: u16,
    show_points: bool,
    vertical: bool,
    reverse: bool,
    haptic_effect: SliderHapticEffect,
    colors: Option<SliderColors>,
}

impl<'a> Slider<'a> {
    pub fn new(value: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        Self {
            value,
            range,
            length: None,
            thickness: 28.,
            points: SliderPoints::default(),
            steps: 0,
            show_points: false,
            vertical: false,
            reverse: false,
            haptic_effect: SliderHapticEffect::default(),
            colors: None,
        }
    }

    /// Total track length, including both caps. For a vertical slider this sets its height.
    pub fn width(mut self, width: f32) -> Self {
        self.length = Some(width);
        self
    }

    /// Number of *interior* stops. Zero selects continuous mode.
    pub fn steps(mut self, steps: u16) -> Self {
        self.steps = steps;
        self
    }

    /// Set the track diameter, including the round caps. Defaults to 28 points.
    pub fn thickness(mut self, points: f32) -> Self {
        if points.is_finite() && points > 0. {
            self.thickness = points;
        }
        self
    }

    /// Set marks in value units. Continuous pointer edits snap near a mark.
    pub fn key_points(mut self, values: &'a [f32]) -> Self {
        self.points.values = Some(values);
        self
    }

    /// Magnetic distance as a fraction of the range. The default is 0.02.
    pub fn magnet_threshold(mut self, distance: f32) -> Self {
        self.points.threshold = unit(distance);
        self
    }

    /// Show custom marks, or discrete stops if no custom marks were supplied.
    pub fn show_key_points(mut self, show: bool) -> Self {
        self.show_points = show;
        self
    }

    /// Set pointer feedback. Defaults to [`SliderHapticEffect::Edge`].
    pub fn haptic_effect(mut self, effect: SliderHapticEffect) -> Self {
        self.haptic_effect = effect;
        self
    }

    /// Override the track, thumb and key point colors on this slider.
    pub fn colors(mut self, colors: SliderColors) -> Self {
        self.colors = Some(colors);
        self
    }

    /// Place the beginning of the range at the bottom.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }

    /// Swap the physical positions of the endpoints.
    pub fn reverse_direction(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    fn scale(&self) -> SliderScale {
        SliderScale {
            min: *self.range.start(),
            max: *self.range.end(),
            steps: self.steps,
        }
    }

    fn fraction(&self) -> f32 {
        unit(self.scale().fraction(*self.value) as f32)
    }

    fn value_at(&self, fraction: f32) -> f32 {
        self.scale().pointer_value(fraction)
    }

    fn keyboard(&self, ui: &Ui, response: &Response, reverse: bool) -> Option<f32> {
        let scale = self.scale();
        let current = if self.value.is_nan() {
            scale.min
        } else {
            *self.value
        };
        let limits = [scale.min.min(scale.max), scale.min.max(scale.max)];
        #[cfg(feature = "accesskit")]
        if let Some(value) =
            crate::preferences::accessibility::slider_action(ui, response, scale, current, limits)
        {
            return Some(value);
        }
        if !response.has_focus() {
            return None;
        }
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                EventFilter {
                    horizontal_arrows: !self.vertical,
                    vertical_arrows: self.vertical,
                    ..Default::default()
                },
            )
        });
        let (mut dec, mut inc) = if self.vertical {
            (Key::ArrowDown, Key::ArrowUp)
        } else {
            (Key::ArrowLeft, Key::ArrowRight)
        };
        if reverse {
            std::mem::swap(&mut dec, &mut inc);
        }
        scale.key_edit(ui, current, limits, |key| {
            if key == inc {
                Some(1)
            } else if key == dec {
                Some(-1)
            } else {
                None
            }
        })
    }
}

/// The endpoints are the centers of the thumb at 0% and 100%.
#[derive(Clone, Copy, PartialEq)]
struct Track {
    start: Pos2,
    end: Pos2,
    radius: f32,
}

impl Track {
    fn new(rect: Rect, vertical: bool, reverse: bool) -> Self {
        let radius = rect.size().min_elem() * 0.5;
        let caps = rect.shrink(radius);
        let (a, b) = if vertical {
            (caps.center_bottom(), caps.center_top())
        } else {
            (caps.left_center(), caps.right_center())
        };
        if reverse {
            Self {
                start: b,
                end: a,
                radius,
            }
        } else {
            Self {
                start: a,
                end: b,
                radius,
            }
        }
    }

    fn point(&self, fraction: f32) -> Pos2 {
        self.start.lerp(self.end, fraction)
    }

    fn along(&self, point: Pos2) -> f32 {
        let axis = self.end - self.start;
        (point - self.start).dot(axis) / axis.length_sq().max(f32::EPSILON)
    }

    fn near(&self, point: Pos2, current: f32) -> bool {
        (self.along(point) - current).abs() * self.start.distance(self.end) <= self.radius * 1.22
    }

    fn drag(&self, down: &Track, grabbed: f32, pointer: &SliderPointer) -> f32 {
        let origin = pointer.origin;
        let pos = if pointer.tap { origin } else { pointer.pos };
        // Even a tap on a knob goes through the local, physical center.
        // Interpolating absolute endpoints or skipping the inverse mapping
        // changes rounding at step and magnet boundaries.
        let vertical = down.start.x == down.end.x;
        let axis = |p: Pos2| if vertical { p.y } else { p.x };
        let (start, end) = (axis(down.start), axis(down.end));
        let min = start.min(end) - down.radius;
        let mirror = |t: f32| if start > end { 1. - t } else { t };
        let center = down.radius + mirror(grabbed) * (end - start).abs();
        let offset = (axis(origin) - min) - center;
        let on_thumb = offset.abs() <= down.radius * 0.72 + down.radius * 0.5;
        let at = (axis(pos) - min) - if on_thumb { offset } else { 0. };
        let travel = (axis(self.end) - axis(self.start)).abs();
        let visual = unit((at - self.radius) / travel);
        mirror(visual)
    }
}

impl Widget for Slider<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

impl Slider<'_> {
    /// Show the slider and report when a gesture finishes, independently of value changes.
    pub fn show(self, ui: &mut Ui) -> SliderResponse {
        let default_length = if self.vertical {
            ui.spacing().slider_width
        } else {
            ui.available_width()
        };
        let length = self
            .length
            .filter(|n| n.is_finite())
            .unwrap_or(default_length)
            .max(self.thickness + 1.);
        let size = if self.vertical {
            vec2(self.thickness, length)
        } else {
            vec2(length, self.thickness)
        };
        let (a, b) = (*self.range.start(), *self.range.end());
        let valid = a.is_finite() && b.is_finite() && a != b;
        // A drag sense retains a previously enabled slider in egui's
        // directional focus search, even when it cannot edit the value.
        let sense = if valid && ui.is_enabled() {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, mut response) = ui.allocate_exact_size(size, sense);
        let reverse = self.reverse ^ (!self.vertical && reading_rtl(ui));
        let track = Track::new(rect, self.vertical, reverse);
        let enabled = response.enabled() && valid;
        let gesture = slider_pointer(ui, &response, self.vertical, || {
            self.points
                .gesture_key(self.scale(), reverse)
                .with(self.haptic_effect)
        });
        gesture.filter_click(&mut response);
        let pointer = gesture.edit.as_ref();
        let dragging = pointer.is_some_and(|p| !p.tap && !p.released);
        let mut pressing = false;
        if enabled {
            let current_value = self.value.clamp(a.min(b), a.max(b));
            let (grabbed, down_rect) = gesture.grabbed_at(ui, response.id, current_value, rect);
            let (down, input_track) = if down_rect == rect {
                (track, track)
            } else {
                // Compose accumulates pointer deltas from the local down
                // coordinate. Layout translation alone cannot move a knob.
                let resized = Rect::from_min_size(down_rect.min, rect.size());
                (
                    Track::new(down_rect, self.vertical, reverse),
                    Track::new(resized, self.vertical, reverse),
                )
            };
            let current = self.scale().input_fraction(grabbed);
            pressing = gesture
                .pending
                .is_some_and(|origin| down.near(origin, current));
            let mut edit = if pointer.is_none() {
                self.keyboard(ui, &response, reverse)
            } else {
                None
            };
            for pointer in gesture.samples().filter(|p| p.moved) {
                if pointer.started {
                    response.request_focus();
                }
                let t = input_track.drag(&down, current, pointer);
                let value = self
                    .points
                    .snap(self.scale(), t)
                    .unwrap_or_else(|| self.value_at(t));
                SliderFeedback {
                    effect: self.haptic_effect,
                    scale: self.scale(),
                    marks: self.points.values,
                }
                .sample(ui, response.id, None, pointer, current_value, value);
                if pointer.dispatch(ui, response.id, current_value, value) {
                    edit = Some(value);
                }
            }
            if let Some(value) = edit
                && current_value != value
            {
                *self.value = value;
                response.mark_changed();
            }
        }
        gesture.clear_values::<f32>(ui, response.id);
        // Slider.kt exposes the clamped current value, including off-grid
        // inputs. Announcing it must not edit the caller's controlled value.
        response.widget_info(|| {
            let value = if !valid {
                *self.value
            } else if self.value.is_nan() {
                a
            } else {
                self.value.clamp(a.min(b), a.max(b))
            };
            WidgetInfo::slider(enabled, f64::from(value), "")
        });
        #[cfg(feature = "accesskit")]
        crate::preferences::accessibility::slider_node(
            &response,
            self.scale(),
            [a.min(b), a.max(b)],
            self.vertical,
        );
        let finished = gesture.finished || (pointer.is_none() && response.changed());
        if !ui.is_rect_visible(rect) {
            return SliderResponse { response, finished };
        }
        let corners = Squircle::of(ui);
        let ([fill, thumb, selected, unselected], motion) =
            paint_slider_track(ui, &response, rect, enabled, dragging, self.colors, corners);
        let id = response.id.with("slider_fraction");
        let target = if valid { self.fraction() } else { 0.0 };
        let fraction = motion.fraction(ui, id, target, dragging);
        let center = track.point(fraction);
        let over_thumb = slider_hover(
            ui,
            response.id,
            response.hover_pos(),
            gesture.cancelled,
            |p| track.near(p, target) && !track.near(p, fraction),
        )
        .is_some_and(|pos| track.near(pos, fraction));
        let scale = motion.scale(
            ui,
            response.id.with("thumb_scale"),
            enabled && (pressing || dragging || over_thumb),
        );
        let painter = ui.painter();
        corners.fill(
            painter,
            Rect::from_two_pos(track.start, center).expand(track.radius),
            track.radius,
            fill,
        );
        if self.show_points && valid {
            self.points.ticks(
                *self.range.start(),
                *self.range.end(),
                self.steps,
                track.start.distance(track.end) * ui.pixels_per_point(),
                |t| {
                    let color = if t <= fraction { selected } else { unselected };
                    painter.circle_filled(track.point(t), self.thickness / 7.5, color);
                },
            );
        }
        painter.circle_filled(center, track.radius * 0.72 * scale, thumb);
        if gesture.focus_visible(ui, &response) {
            focus(ui, &response, fill);
        }
        let response = if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        };
        SliderResponse { finished, response }
    }
}

pub(crate) fn paint_slider_track(
    ui: &Ui,
    response: &Response,
    rect: Rect,
    enabled: bool,
    dragging: bool,
    colors: Option<SliderColors>,
    corners: Squircle,
) -> ([Color32; 4], SliderMotion) {
    let scheme = Colors::installed(ui);
    let colors = colors.unwrap_or_else(|| SliderColors::for_scheme(ui, scheme.as_ref()));
    let radius = rect.size().min_elem() * 0.5;
    let (background, fill, thumb) = if enabled {
        (colors.background, colors.foreground, colors.thumb)
    } else {
        (
            colors.disabled_background,
            colors.disabled_foreground,
            colors.disabled_thumb,
        )
    };
    let painter = ui.painter();
    // Miuix adds a 4.4% black overlay behind the selection while dragging.
    let drag_alpha = if scheme.is_some() {
        slider_overlay(ui, response.id.with("slider_track_alpha"), dragging)
    } else {
        11 * u8::from(dragging)
    };
    corners.fill_with_overlay(
        painter,
        rect,
        radius,
        background,
        Color32::from_black_alpha(drag_alpha),
    );
    let (selected, unselected) = if !enabled {
        // SliderColors copies the straight thumb color with a new sRGB
        // alpha byte. Quantize that byte before scaling premultiplied RGB.
        let alpha = u16::from(thumb.a());
        let point = |fraction: f32| {
            if alpha == 0 {
                return thumb.gamma_multiply(fraction); // Additive Color32.
            }
            let scaled = (f32::from(alpha) * fraction).round() as u16;
            let [r, g, b, a] = thumb
                .to_array()
                .map(|c| ((u16::from(c) * scaled + alpha / 2) / alpha) as u8);
            Color32::from_rgba_premultiplied(r, g, b, a)
        };
        (point(0.6), point(0.3))
    } else {
        (colors.key_point_foreground, colors.key_point)
    };
    (
        [fill, thumb, selected, unselected],
        SliderMotion(scheme.is_some()),
    )
}

mod progress;
pub use progress::{InfiniteProgressIndicator, ProgressIndicator};

#[cfg(test)]
mod progress_tests;

#[cfg(test)]
mod selection_tests;

#[cfg(test)]
mod slider_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, Modifiers, RawInput};

    fn frame(
        ctx: &Context,
        events: Vec<Event>,
        mut add: impl FnMut(&mut Ui) -> Response,
    ) -> Response {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320.0, 320.0))),
            events,
            ..Default::default()
        };
        let mut response = None;
        let output = ctx.run(input, |ctx| {
            response = Some(CentralPanel::default().show(ctx, &mut add).inner);
        });
        for clipped in ctx.tessellate(output.shapes, output.pixels_per_point) {
            if let egui::epaint::Primitive::Mesh(mesh) = clipped.primitive {
                assert!(mesh.is_valid());
                assert!(mesh.vertices.iter().all(|v| v.pos.is_finite()));
            }
        }
        response.unwrap()
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn click(pos: Pos2) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            button(pos, true),
            button(pos, false),
        ]
    }

    fn key(key: Key) -> Vec<Event> {
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    }

    #[test]
    fn switch_drag_commits_on_release_and_respects_reverse() {
        for reverse in [false, true] {
            let ctx = Context::default();
            let mut checked = false;
            let mut draw = |events| {
                frame(&ctx, events, |ui| {
                    ui.add(Switch::new(&mut checked).reverse_direction(reverse))
                })
            };
            let rect = draw(vec![]).rect;
            assert_eq!(rect.size(), vec2(49.0, 28.0));
            let delta = vec2(if reverse { -10.5 } else { 10.5 }, 0.0);
            let start = rect.center() - delta;
            let end = rect.center() + delta;
            draw(vec![Event::PointerMoved(start), button(start, true)]);
            assert!(!draw(vec![Event::PointerMoved(end)]).changed());
            assert!(draw(vec![button(end, false)]).changed());
            assert!(checked);
        }
    }

    #[test]
    fn selection_track_preserves_disabled_colors_in_both_themes() {
        for colors in [Palette::LIGHT, Palette::DARK] {
            let switch = SwitchColors::from_palette(colors);
            assert_eq!(
                switch.pair(false, false),
                (colors.disabled, colors.disabled_on_secondary)
            );
            assert_eq!(
                switch.pair(false, true),
                (colors.disabled_primary, colors.disabled_on_primary)
            );
            assert_eq!(
                switch.pair(true, false),
                (colors.unchecked, colors.on_secondary)
            );
            assert_eq!(switch.pair(true, true), (colors.checked, colors.on_primary));
        }
    }

    #[test]
    fn switch_click_disabled_and_keyboard() {
        let ctx = Context::default();
        let mut checked = false;
        let mut draw = |events, enabled| {
            frame(&ctx, events, |ui| {
                ui.add_enabled(enabled, Switch::new(&mut checked))
            })
        };
        let pos = draw(vec![], true).rect.center();
        assert!(!draw(click(pos), false).changed());
        draw(vec![], true).request_focus();
        assert!(draw(key(Key::Space), true).changed());
        assert!(draw(click(pos), true).changed());
        assert!(!checked);
    }

    #[test]
    fn checkbox_mixed_and_radio_keyboard_activation() {
        let ctx = Context::default();
        let mut checked = false;
        let mut checkbox = |events| {
            frame(&ctx, events, |ui| {
                ui.add(Checkbox::new(&mut checked).indeterminate(true))
            })
        };
        let rect = checkbox(vec![]).rect;
        assert_eq!(rect.size(), Vec2::splat(26.0));
        assert!(checkbox(click(rect.center())).changed());
        assert!(checked);
        let radio = |events| frame(&ctx, events, |ui| ui.add(RadioButton::new(false)));
        radio(vec![]).request_focus();
        assert!(radio(key(Key::Enter)).clicked());
    }

    #[test]
    fn slider_paints_scheme_roles_and_honors_legacy_tracks() {
        let ctx = Context::default();
        let paint = |enabled: bool, vertical: bool| {
            let mut drawn = Vec::new();
            frame(&ctx, vec![], |ui| {
                let layer = ui.layer_id();
                let first = ctx.graphics_mut(|g| g.entry(layer).next_idx());
                let mut value = 0.25;
                let slider = Slider::new(&mut value, 0.0..=1.0)
                    .width(180.)
                    .steps(1)
                    .show_key_points(true);
                let response =
                    ui.add_enabled(enabled, if vertical { slider.vertical() } else { slider });
                drawn = ctx.graphics(|g| {
                    g.get(layer)
                        .unwrap()
                        .all_entries()
                        .skip(first.0)
                        .filter_map(|item| match &item.shape {
                            Shape::Path(path) => Some(path.fill),
                            Shape::Circle(circle) => Some(circle.fill),
                            _ => None,
                        })
                        .collect()
                });
                response
            });
            drawn
        };

        let mut scheme = Colors::fixed(false);
        scheme.slider_background = Color32::from_black_alpha(37);
        scheme.slider_key_point = Color32::RED;
        scheme.slider_key_point_foreground = Color32::GREEN;
        scheme.apply(&ctx);
        for vertical in [false, true] {
            assert_eq!(
                paint(true, vertical),
                [
                    scheme.slider_background,
                    scheme.primary,
                    scheme.slider_key_point_foreground,
                    scheme.slider_key_point,
                    scheme.slider_key_point,
                    scheme.on_primary,
                ]
            );
            let thumb = scheme.disabled_on_primary;
            assert_eq!(
                paint(false, vertical),
                [
                    scheme.disabled_secondary,
                    scheme.disabled_primary_slider,
                    thumb.gamma_multiply_u8(153),
                    thumb.gamma_multiply_u8(77),
                    thumb.gamma_multiply_u8(77),
                    thumb,
                ]
            );
        }
        let custom = Palette {
            track: Color32::BLUE,
            foreground_variant: Color32::GREEN,
            ..Palette::DARK
        };
        custom.apply(&ctx);
        let legacy = paint(true, false);
        assert_eq!(legacy[0], custom.track);
        assert_eq!(legacy[2], custom.on_primary.gamma_multiply(0.48));
        assert_eq!(legacy[3], custom.foreground_variant.gamma_multiply(0.48));
    }

    #[test]
    fn stepped_slider_taps_and_keyboard_stop_at_bounds() {
        let ctx = Context::default();
        let mut value = 0.0;
        let draw = |events, value: &mut f32| {
            frame(&ctx, events, |ui| {
                ui.add(
                    Slider::new(value, 0.0..=100.0)
                        .width(228.0)
                        .steps(3)
                        .show_key_points(true),
                )
            })
        };
        let rect = draw(vec![], &mut value).rect;
        assert_eq!(rect.size(), vec2(228.0, 28.0));
        let r = draw(click(rect.center() + vec2(20.0, 0.0)), &mut value);
        assert!(r.changed());
        assert_eq!(value, 50.0);
        assert!(r.has_focus());
        draw(key(Key::ArrowRight), &mut value);
        assert_eq!(value, 75.0);
        draw(key(Key::End), &mut value);
        assert_eq!(value, 100.0);
        assert!(!draw(key(Key::ArrowRight), &mut value).changed());
        draw(key(Key::Home), &mut value);
        assert_eq!(value, 0.0);
    }

    #[test]
    fn vertical_slider_keeps_grab_offset_and_clamps_outside_track() {
        let ctx = Context::default();
        let mut value = 50.0;
        let draw = |events, value: &mut f32| {
            frame(&ctx, events, |ui| {
                ui.add(Slider::new(value, 0.0..=100.0).width(228.0).vertical())
            })
        };
        let rect = draw(vec![], &mut value).rect;
        let start = rect.center() + vec2(0.0, 6.0);
        assert!(!draw(click(start), &mut value).changed());
        draw(
            vec![Event::PointerMoved(start), button(start, true)],
            &mut value,
        );
        draw(
            vec![Event::PointerMoved(start - vec2(0.0, 50.0))],
            &mut value,
        );
        assert_eq!(value, 75.0);
        let outside = rect.center_bottom() + vec2(0.0, 15.0);
        draw(
            vec![Event::PointerMoved(outside), button(outside, false)],
            &mut value,
        );
        assert_eq!(value, 0.0);
    }

    #[test]
    fn slider_handles_extreme_and_empty_ranges_without_invalid_geometry() {
        let ctx = Context::default();
        let mut value = f32::NAN;
        let limit = f32::MAX;
        let slider = Slider::new(&mut value, -limit..=limit);
        assert_eq!(slider.fraction(), 0.0);
        assert_eq!(slider.value_at(0.5), 0.0);
        assert_eq!(slider.value_at(2.0), limit);
        let backwards = Slider::new(&mut value, RangeInclusive::new(40.0, -60.0));
        assert_eq!(backwards.value_at(0.5), -10.0);
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                ui.add(Slider::new(&mut value, 1.0..=1.0).width(0.0))
            })
        };
        let center = draw(vec![]).rect.center();
        assert!(!draw(click(center)).changed());
        assert!(value.is_nan());
    }

    #[test]
    fn progress_sizes_and_non_finite_input() {
        let ctx = Context::default();
        for progress in [f32::NAN, -0.1, 0.0, 0.5, 1.0, f32::INFINITY] {
            let bar = frame(&ctx, vec![], |ui| {
                ui.add(ProgressIndicator::new(progress).width(132.0))
            });
            assert_eq!(bar.rect.size(), vec2(132.0, 6.0));
            let ring = frame(&ctx, vec![], |ui| {
                ui.add(ProgressIndicator::new(progress).circular())
            });
            assert_eq!(ring.rect.size(), Vec2::splat(30.0));
        }
        frame(&ctx, vec![], |ui| {
            ui.add(ProgressIndicator::indeterminate().width(200.0));
            ui.add(ProgressIndicator::indeterminate().circular())
        });
    }
}
