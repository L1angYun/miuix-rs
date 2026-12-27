// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust port of the Miuix selection, slider and progress controls.

//! Selection and value controls. Wrap them in `ui.add_enabled(false, …)` to disable.

use std::{f32::consts::TAU, ops::RangeInclusive};

use egui::{
    Color32, CursorIcon, EventFilter, Key, Painter, PointerButton, Pos2, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, Widget, WidgetInfo, WidgetType, pos2, vec2,
};

use crate::{
    geometry::fill_squircle,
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

fn thumb_scale(ui: &Ui, response: &Response, hovered: bool) -> f32 {
    let active = response.enabled() && (hovered || response.is_pointer_button_down_on());
    spring(
        ui,
        response.id.with("thumb_scale"),
        if active { 1.127 } else { 1.0 },
    )
}

fn selection_fill(colors: &Palette, enabled: bool, tint: f32) -> Color32 {
    if enabled {
        colors.unchecked.lerp_to_gamma(colors.checked, tint)
    } else {
        colors.disabled.lerp_to_gamma(colors.disabled_primary, tint)
    }
}

/// A 49 × 28 switch. Dragging previews the position and commits on release.
#[must_use = "add the switch to a Ui"]
pub struct Switch<'a> {
    checked: &'a mut bool,
    reverse: bool,
}

impl<'a> Switch<'a> {
    pub fn new(checked: &'a mut bool) -> Self {
        Self {
            checked,
            reverse: false,
        }
    }

    /// Place the checked position on the left, e.g. in a right-to-left locale.
    pub fn reverse_direction(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }
}

impl Widget for Switch<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        const TRAVEL: f32 = 21.0;
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(49.0, 28.0), Sense::click_and_drag());
        let colors = Palette::of(ui);
        let id = response.id.with("switch_position");
        let grab = response.id.with("switch_grab");
        let old = *self.checked;
        let from = if old { 1.0 } else { 0.0 };
        let direction = if self.reverse { -1.0 } else { 1.0 };
        let mut preview = None;
        let dragging = response.dragged_by(PointerButton::Primary);
        let released = response.drag_stopped_by(PointerButton::Primary);
        if response.clicked() {
            *self.checked = !old;
        } else if (dragging || released)
            && let Some(pos) = response.interact_pointer_pos()
        {
            if response.drag_started() {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                let origin = ui
                    .ctx()
                    .layer_transform_from_global(response.layer_id)
                    .map_or(origin, |transform| transform * origin);
                ui.data_mut(|data| data.insert_temp(grab, origin.x));
            }
            if let Some(x) = ui.data(|data| data.get_temp::<f32>(grab)) {
                let fraction = unit(from + direction * (pos.x - x) / TRAVEL);
                snap(ui, id, fraction);
                if released {
                    *self.checked = fraction >= 0.5;
                } else {
                    preview = Some(fraction);
                }
            }
        }
        if old != *self.checked {
            response.mark_changed();
        }
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, response.enabled(), *self.checked, "")
        });
        let target = if *self.checked { 1.0 } else { 0.0 };
        let position = preview.unwrap_or_else(|| spring(ui, id, target));
        let tint = unit(spring(ui, response.id.with("switch_tint"), target));
        let scale = thumb_scale(ui, &response, response.hovered());
        let track = selection_fill(&colors, response.enabled(), tint);
        let thumb = if response.enabled() {
            colors.on_secondary.lerp_to_gamma(colors.on_primary, tint)
        } else {
            colors
                .disabled_on_secondary
                .lerp_to_gamma(colors.disabled_on_primary, tint)
        };
        let center = rect.center() + vec2(direction * (position - 0.5) * TRAVEL, 0.0);
        fill_squircle(ui.painter(), rect, 14.0, track);
        ui.painter().circle_filled(center, 10.0 * scale, thumb);
        focus(ui, &response, colors.primary);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

/// A circular, animated tick. Set `indeterminate(true)` to represent a mixed selection.
#[must_use = "add the checkbox to a Ui"]
pub struct Checkbox<'a> {
    checked: &'a mut bool,
    mixed: bool,
}

impl<'a> Checkbox<'a> {
    pub fn new(checked: &'a mut bool) -> Self {
        Self {
            checked,
            mixed: false,
        }
    }

    /// Clear this flag in the caller once the checkbox reports `changed()`.
    pub fn indeterminate(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }
}

impl Widget for Checkbox<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (_, mut response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
        if response.clicked() {
            *self.checked = !*self.checked;
            response.mark_changed();
        }
        let mixed = self.mixed && !response.changed();
        response.widget_info(|| {
            let mut info =
                WidgetInfo::selected(WidgetType::Checkbox, response.enabled(), *self.checked, "");
            if mixed {
                info.selected = None;
            }
            info
        });
        paint_check(ui, &response, *self.checked || mixed, mixed, false);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

/// Miuix single-choice indicator. Pair it with a label or row. The unchecked state
/// leaves the indicator area empty. Update the selected value on `clicked()`.
#[must_use = "add the radio button to a Ui"]
pub struct RadioButton(bool);

impl RadioButton {
    pub fn new(selected: bool) -> Self {
        Self(selected)
    }
}

impl Widget for RadioButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let (_, response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::RadioButton, response.enabled(), self.0, "")
        });
        paint_check(ui, &response, self.0, false, true);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

pub(crate) fn paint_check(ui: &Ui, response: &Response, on: bool, mixed: bool, radio: bool) {
    let colors = Palette::of(ui);
    let id = response.id;
    let center = response.rect.center();
    let pressed = response.enabled() && response.is_pointer_button_down_on();
    let size = 26.0 * spring(ui, id.with("sink"), if pressed { 0.85 } else { 1.0 });
    let tween = |name, target: bool, duration| {
        if ui.style().animation_time <= 0.0 {
            if target { 1.0 } else { 0.0 }
        } else {
            ui.ctx()
                .animate_bool_with_time(id.with(name), target, duration)
        }
    };
    let trim = tween("trim", on, 0.30);
    let opacity = tween("alpha", on, if on { 0.01 } else { 0.15 });
    focus(ui, response, colors.primary);
    let (points, stroke, start, end) = if radio {
        let color = if response.enabled() {
            colors.primary
        } else {
            colors.disabled_primary
        };
        let point = |x: f32, y: f32| center + vec2(x - 28.0, y - 28.0) * (size / 56.0);
        (
            [point(10.9, 29.0), point(23.1, 40.8), point(44.0, 16.0)],
            Stroke::new(size / 8.0, color.gamma_multiply(opacity)),
            0.0,
            trim,
        )
    } else {
        let bg = selection_fill(&colors, response.enabled(), trim);
        let tick = if response.enabled() {
            colors.on_primary
        } else {
            colors.disabled_on_primary
        };
        ui.painter().circle_filled(center, size / 2.0, bg);
        let t = tween("mixed", mixed, 0.2);
        let point =
            |x: f32, y: f32| center + vec2(x - 11.5, (y - 11.5) * (1.0 - t)) * (size / 23.0);
        // The tick extends slightly beyond its final length at 200 ms.
        let extend = unit(trim * 1.5);
        let settle = unit(trim * 3.0 - 2.0);
        (
            [
                point(5.0, 9.4),
                point(10.3 + 1.2 * t, 14.9),
                point(17.9, 5.1),
            ],
            Stroke::new(size * 0.09, tick.gamma_multiply(opacity)),
            0.1 + 0.086 * extend,
            0.1 + 0.75 * extend - 0.047 * settle,
        )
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
        rounded_line(ui.painter(), line, stroke);
    }
}

fn rounded_line(painter: &Painter, points: Vec<Pos2>, stroke: Stroke) {
    painter.circle_filled(points[0], stroke.width * 0.5, stroke.color);
    painter.circle_filled(points[points.len() - 1], stroke.width * 0.5, stroke.color);
    painter.add(Shape::line(points, stroke));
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
    // Only pointer edits are magnetic. Work in value space to preserve
    // exact custom marks and exclude the boundary of a magnetic zone.
    pub fn snap(self, value: f32, a: f32, b: f32) -> f32 {
        let mut nearest = value;
        let mut distance = (f64::from(b) - f64::from(a)).abs() * f64::from(self.threshold);
        for &mark in self.values.unwrap_or_default() {
            if mark.is_finite() {
                let mark = mark.clamp(a.min(b), a.max(b));
                let d = (f64::from(mark) - f64::from(value)).abs();
                if d < distance {
                    nearest = mark;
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
    frame: u64,
    accepted: bool,
}

pub(crate) struct SliderPointer {
    pub origin: Pos2,
    pub pos: Pos2,
    pub started: bool,
    pub tap: bool,
    pub released: bool,
}

// egui detects movement by distance alone. Slider.kt waits until one axis
// reaches touch slop, then commits to that direction for the entire press.
pub(crate) fn slider_pointer(
    ui: &Ui,
    response: &Response,
    vertical: bool,
) -> Option<SliderPointer> {
    let id = response.id.with("slider-press");
    let frame = ui.ctx().cumulative_frame_nr();
    let clicked = response.clicked_by(PointerButton::Primary);
    let released = clicked || response.drag_stopped_by(PointerButton::Primary);
    let captured =
        response.is_pointer_button_down_on() || response.dragged_by(PointerButton::Primary);
    if !response.enabled() || !(captured || released) {
        return None;
    }
    let mut press = ui
        .data(|d| d.get_temp::<SliderPress>(id))
        .filter(|p| frame.saturating_sub(p.frame) <= 1);
    let (cancel, origin) = ui.input(|input| {
        let cancel = !input.focused
            || input.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Touch {
                        phase: egui::TouchPhase::Cancel,
                        ..
                    } | egui::Event::WindowFocused(false)
                )
            });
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
    if cancel {
        if press.is_some() {
            ui.data_mut(|d| d.remove::<SliderPress>(id));
        }
        return None;
    }
    let pos = response.interact_pointer_pos()?;
    let transform = ui.ctx().layer_transform_from_global(response.layer_id);
    let local = |at| transform.map_or(at, |t| t * at);
    if let Some((_, at)) = origin {
        press = Some(SliderPress {
            origin: local(at),
            frame,
            accepted: false,
        });
    }
    let mut press = press?;
    let started = !press.accepted;
    if started {
        // Native backends can batch several moves into one frame. The first
        // move beyond slop decides the axis, even if the pointer turns back.
        let slop = ui.ctx().options(|o| o.input_options.max_click_dist);
        let first = origin.map_or(0, |(index, _)| index);
        let delta = ui
            .input(|input| {
                input.events[first..].iter().find_map(|event| {
                    let egui::Event::PointerMoved(at) = event else {
                        return None;
                    };
                    let d = (local(*at) - press.origin).abs();
                    (d.x.max(d.y) >= slop).then_some(d)
                })
            })
            .unwrap_or_else(|| (pos - press.origin).abs());
        let (along, cross) = if vertical {
            (delta.y, delta.x)
        } else {
            (delta.x, delta.y)
        };
        if cross >= slop && cross > along {
            ui.data_mut(|d| d.remove::<SliderPress>(id));
            return None;
        }
        press.accepted = along >= slop && along > 0.;
    }
    press.frame = frame;
    ui.data_mut(|d| {
        if released {
            d.remove::<SliderPress>(id);
        } else {
            d.insert_temp(id, press);
        }
    });
    (press.accepted || released).then_some(SliderPointer {
        origin: press.origin,
        pos,
        started,
        tap: !press.accepted,
        released,
    })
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

    fn fraction(&self) -> f32 {
        let start = f64::from(*self.range.start());
        let span = f64::from(*self.range.end()) - start;
        unit(((f64::from(*self.value) - start) / span) as f32)
    }

    fn value_at(&self, fraction: f32) -> f32 {
        let mut t = f64::from(unit(fraction));
        if self.steps > 0 {
            let count = f64::from(self.steps) + 1.0;
            t = (t * count).round() / count;
        }
        let start = f64::from(*self.range.start());
        let end = f64::from(*self.range.end());
        ((1.0 - t) * start + t * end) as f32
    }

    fn keyboard(&self, ui: &Ui, response: &Response, reverse: bool) -> Option<f32> {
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
        ui.input(|input| {
            let delta = input.num_presses(inc) as f32 - input.num_presses(dec) as f32;
            if input.key_pressed(Key::Home) {
                Some(0.0)
            } else if input.key_pressed(Key::End) {
                Some(1.0)
            } else if delta != 0.0 {
                let count = if self.steps > 0 {
                    f32::from(self.steps) + 1.0
                } else {
                    100.0
                };
                Some(self.fraction() + delta / count)
            } else {
                None
            }
        })
    }
}

/// The endpoints are the centers of the thumb at 0% and 100%.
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

    fn drag(
        &self,
        ui: &Ui,
        response: &Response,
        current: f32,
        pointer: &SliderPointer,
    ) -> Option<f32> {
        let origin = pointer.origin;
        if pointer.tap {
            // A tap on the knob itself must not move it toward the fingertip.
            return (!self.near(origin, current)).then(|| self.along(origin));
        }
        let id = response.id.with("slider_grab");
        if pointer.started {
            let offset = if self.near(origin, current) {
                self.along(origin) - current
            } else {
                0.0
            };
            ui.data_mut(|d| d.insert_temp(id, offset));
        }
        let offset = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or_default();
        Some(self.along(pointer.pos) - offset)
    }
}

impl Widget for Slider<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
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
        let valid = self.range.start().is_finite()
            && self.range.end().is_finite()
            && self.range.start() != self.range.end();
        let sense = if valid {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, mut response) = ui.allocate_exact_size(size, sense);
        let reverse = self.reverse ^ (!self.vertical && ui.layout().prefer_right_to_left());
        let track = Track::new(rect, self.vertical, reverse);
        let enabled = response.enabled() && valid;
        let pointer = slider_pointer(ui, &response, self.vertical);
        let dragging = pointer.as_ref().is_some_and(|p| !p.tap && !p.released);
        if enabled {
            let edit = if let Some(pointer) = &pointer {
                if pointer.started {
                    response.request_focus();
                }
                track
                    .drag(ui, &response, self.fraction(), pointer)
                    .map(|t| {
                        let value = self.value_at(t);
                        if self.steps == 0 {
                            self.points
                                .snap(value, *self.range.start(), *self.range.end())
                        } else {
                            value
                        }
                    })
            } else {
                self.keyboard(ui, &response, reverse)
                    .map(|t| self.value_at(t))
            };
            if let Some(value) = edit
                && *self.value != value
            {
                *self.value = value;
                response.mark_changed();
            }
        }
        response.widget_info(|| WidgetInfo::slider(enabled, f64::from(*self.value), ""));
        let colors = Palette::of(ui);
        let id = response.id.with("slider_fraction");
        let target = if valid { self.fraction() } else { 0.0 };
        let fraction = if dragging {
            snap(ui, id, target);
            target
        } else {
            unit(spring(ui, id, target))
        };
        let center = track.point(fraction);
        let over_thumb = response
            .hover_pos()
            .is_some_and(|pos| track.near(pos, fraction));
        let scale = spring(
            ui,
            response.id.with("thumb_scale"),
            if enabled && (dragging || over_thumb) {
                1.127
            } else {
                1.
            },
        );
        let (fill, thumb, selected, unselected) =
            paint_slider_track(ui, &response, rect, enabled, dragging);
        let painter = ui.painter();
        fill_squircle(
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
        focus(ui, &response, colors.primary);
        if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        }
    }
}

pub(crate) fn paint_slider_track(
    ui: &Ui,
    response: &Response,
    rect: Rect,
    enabled: bool,
    dragging: bool,
) -> (Color32, Color32, Color32, Color32) {
    let colors = Palette::of(ui);
    let scheme = Colors::installed(ui);
    let radius = rect.size().min_elem() * 0.5;
    let (background, fill, thumb) = if enabled {
        (
            scheme
                .as_ref()
                .map_or(colors.track, |c| c.slider_background),
            colors.primary,
            colors.on_primary,
        )
    } else {
        (
            colors.disabled,
            colors.disabled_primary_slider,
            colors.disabled_on_primary,
        )
    };
    let painter = ui.painter();
    fill_squircle(painter, rect, radius, background);
    // Miuix adds a 4.4% black overlay behind the selection while dragging.
    let drag_alpha = if scheme.is_some() && ui.style().animation_time > 0. {
        let progress =
            ui.ctx()
                .animate_bool_with_time(response.id.with("slider_track_alpha"), dragging, 0.15);
        (progress * 0.044 * 255.).round() as u8
    } else {
        11 * u8::from(dragging)
    };
    if drag_alpha > 0 {
        fill_squircle(painter, rect, radius, Color32::from_black_alpha(drag_alpha));
    }
    let (selected, unselected) = if !enabled {
        (thumb.gamma_multiply(0.6), thumb.gamma_multiply(0.3))
    } else if let Some(c) = scheme {
        (c.slider_key_point_foreground, c.slider_key_point)
    } else {
        (
            colors.on_primary.gamma_multiply(0.48),
            colors.foreground_variant.gamma_multiply(0.48),
        )
    };
    (fill, thumb, selected, unselected)
}

/// A 6-point linear bar or a 30-point ring, with optional indeterminate motion.
#[must_use = "add the progress indicator to a Ui"]
pub struct ProgressIndicator {
    fraction: Option<f32>,
    width: Option<f32>,
    circular: bool,
}

impl ProgressIndicator {
    /// Values outside 0..=1 are clamped. Like Miuix, zero is a single dot.
    pub fn new(fraction: f32) -> Self {
        Self {
            fraction: Some(unit(fraction)),
            width: None,
            circular: false,
        }
    }

    /// A repeating 1.25-second sweep, or a rotating arc in circular mode.
    pub fn indeterminate() -> Self {
        Self {
            fraction: None,
            width: None,
            circular: false,
        }
    }

    /// Width of a linear bar, or diameter of a ring.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn circular(mut self) -> Self {
        self.circular = true;
        self
    }

    fn paint_ring(&self, ui: &Ui, rect: Rect, colors: &Palette, time: f64) {
        let radius = (rect.width() - 4.0) * 0.5;
        let center = rect.center();
        ui.painter()
            .circle_stroke(center, radius, Stroke::new(4.0_f32, colors.track));
        let (start, sweep) = if let Some(fraction) = self.fraction {
            (-TAU * 0.25, (TAU * fraction).max(0.1_f32.to_radians()))
        } else {
            let t = (time / 1.6).fract() as f32;
            let wave = 1.0 - (2.0 * t - 1.0).abs();
            (TAU * time.fract() as f32, (30.0 + wave * 90.0).to_radians())
        };
        let segments = (sweep * radius / 2.0).ceil().clamp(2.0, 256.0) as usize;
        let points = (0..=segments)
            .map(|i| center + Vec2::angled(start + sweep * i as f32 / segments as f32) * radius)
            .collect();
        rounded_line(ui.painter(), points, Stroke::new(4.0_f32, colors.primary));
    }

    fn paint_bar(&self, ui: &Ui, rect: Rect, colors: &Palette, time: f64) {
        fill_squircle(ui.painter(), rect, 3.0, colors.track);
        let segment = |start: f32, width: f32| {
            let min = pos2(rect.left() + start, rect.top());
            fill_squircle(
                ui.painter(),
                Rect::from_min_size(min, vec2(width, 6.0)),
                3.0,
                colors.primary,
            );
        };
        if let Some(fraction) = self.fraction {
            segment(0.0, 6.0 + (rect.width() - 6.0) * fraction);
        } else {
            let start = rect.width() * (time / 1.25).fract() as f32;
            let width = rect.width() * 0.45;
            let remaining = rect.width() - start;
            segment(start, width.min(remaining));
            if width > remaining {
                segment(0.0, width - remaining);
            }
        }
    }
}

impl Widget for ProgressIndicator {
    fn ui(self, ui: &mut Ui) -> Response {
        let width = self.width.filter(|n| n.is_finite());
        let size = if self.circular {
            Vec2::splat(width.unwrap_or(30.0).max(8.0))
        } else {
            vec2(width.unwrap_or(ui.available_width()).max(6.0), 6.0)
        };
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        response.widget_info(|| {
            let mut info = WidgetInfo::new(WidgetType::ProgressIndicator);
            info.value = self.fraction.map(|v| f64::from(v) * 100.0);
            info
        });
        if ui.is_rect_visible(rect) {
            let time = if self.fraction.is_none() && ui.style().animation_time > 0.0 {
                ui.ctx().request_repaint();
                ui.input(|i| i.time)
            } else {
                0.0
            };
            let colors = Palette::of(ui);
            if self.circular {
                self.paint_ring(ui, rect, &colors, time);
            } else {
                self.paint_bar(ui, rect, &colors, time);
            }
        }
        response
    }
}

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
            assert_eq!(selection_fill(&colors, false, 0.0), colors.disabled);
            assert_eq!(selection_fill(&colors, false, 1.0), colors.disabled_primary);
            assert_eq!(selection_fill(&colors, true, 0.0), colors.unchecked);
            assert_eq!(selection_fill(&colors, true, 1.0), colors.checked);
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
                    thumb.gamma_multiply(0.6),
                    thumb.gamma_multiply(0.3),
                    thumb.gamma_multiply(0.3),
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
