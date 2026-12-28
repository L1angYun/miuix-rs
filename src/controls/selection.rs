// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Switch.kt, Checkbox.kt and RadioButton.kt interaction and motion.
use super::*;
use crate::color_space::{OkLab, Rgb};
use crate::{motion::spring_with, nav::mix_oklab};
use egui::{Id, Rgba};

#[derive(Clone, Copy)]
struct Grab {
    start: f32,
    position: f32,
    reverse: bool,
    last_haptic: Option<bool>,
}

// Only a primary press that stayed interactive until release can click.
// A native Touch::Cancel may precede the synthesized release by a frame.
pub(crate) fn cancel_press(ui: &Ui, hit: &mut Response) -> bool {
    use egui::response::Flags;
    if hit.flags.contains(Flags::FAKE_PRIMARY_CLICKED) {
        // Keep one activation per key press, preserving accessibility actions.
        let invalid = ui.input(|i| {
            let mut keys = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key: Key::Space | Key::Enter,
                        pressed: true,
                        repeat,
                        ..
                    } => Some(*repeat),
                    _ => None,
                })
                .peekable();
            !i.focused
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::WindowFocused(false)))
                || (keys.peek().is_some() && keys.all(|repeat| repeat))
        });
        if invalid {
            hit.flags.remove(Flags::FAKE_PRIMARY_CLICKED);
        }
    }
    let pointer =
        Flags::CLICKED | Flags::IS_POINTER_BUTTON_DOWN_ON | Flags::DRAG_STARTED | Flags::DRAGGED;
    if !hit.flags.intersects(pointer) {
        return false;
    }
    let id = hit.id.with("selection-press");
    let frame = ui.ctx().cumulative_frame_nr();
    let (cancel, pressed, primary) = ui.input(|i| {
        (
            pointer_cancelled(i),
            i.pointer.primary_pressed(),
            i.pointer.primary_down() || i.pointer.primary_released(),
        )
    });
    if !primary && !cancel {
        return false;
    }
    let interactive = hit.enabled()
        && hit.sense.senses_click()
        && ui.memory(|m| m.allows_interaction(hit.layer_id));
    let cancelled = ui.data_mut(|data| {
        let held = data
            .get_temp::<u64>(id)
            .is_some_and(|last| frame.saturating_sub(last) <= 1);
        if cancel || !interactive || !(pressed || held) {
            data.remove::<u64>(id);
            true
        } else {
            data.insert_temp(id, frame);
            false
        }
    });
    if cancelled {
        hit.flags.remove(pointer);
    }
    cancelled
}

pub(super) fn hit(ui: &mut Ui, size: Vec2, interactive: bool) -> Response {
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (_, mut response) = ui.allocate_exact_size(size, sense);
    cancel_press(ui, &mut response);
    if interactive {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub(super) fn show_switch(
    ui: &mut Ui,
    value: CheckValue<'_>,
    reverse: bool,
    colors: Option<SwitchColors>,
) -> Response {
    const TRAVEL: f32 = 21.;
    let size = vec2(
        crate::typography::platform_dp(ui, 49.),
        crate::typography::platform_dp(ui, 28.),
    );
    let (old, target) = value.split();
    let interactive = target.is_some();
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut hit) = ui.allocate_exact_size(size, sense);
    let id = hit.id;
    let mut checked = old;
    let position_id = id.with("switch_position");
    let grab_id = id.with("switch_grab");
    let previous = ui.data(|d| d.get_temp::<Grab>(grab_id));
    // While dragging, the finger owns the thumb. Advancing the spring
    // toward the bound value here would schedule another frame forever.
    let mut position = previous.map_or_else(
        || spring(ui, position_id, f32::from(old)),
        |grab| grab.position,
    );
    let density = ui.pixels_per_point();
    let diameter = (20. * density).round() / density;
    let center = |fraction: f32| {
        // ThumbStart and ThumbTravel share a single IntOffset rounding.
        let x = ((4. + fraction * TRAVEL) * density).round() / density + diameter * 0.5;
        pos2(
            if reverse {
                rect.right() - x
            } else {
                rect.left() + x
            },
            rect.center().y,
        )
    };
    // The full track toggles, but only the unscaled 20dp thumb owns drags.
    // Keep one tab stop and one accessible switch for both interactions.
    let drag = if interactive {
        let thumb = ui.interact(
            Rect::from_center_size(center(position), Vec2::splat(diameter)),
            id.with("switch_thumb"),
            Sense::click_and_drag() - Sense::focusable_noninteractive(),
        );
        let drag = slider_pointer(ui, &thumb, false, || id.with(reverse));
        hit = hit.union(thumb);
        drag
    } else {
        SliderGesture::default()
    };
    let cancelled = cancel_press(ui, &mut hit);
    let mut tracking = false;
    if let Some(last) = drag.edit.as_ref().filter(|g| !g.tap) {
        let started = drag.samples().next().is_some_and(|g| g.started);
        let grab = if started {
            let start = unit(position);
            Some(Grab {
                start,
                position: start,
                reverse,
                last_haptic: None,
            })
        } else {
            previous.filter(|g| g.reverse == reverse)
        };
        if let Some(mut grab) = grab {
            // Keep the unclamped displacement so overdrag must be unwound.
            // Record every endpoint but move the painted thumb only once.
            for g in drag.samples().filter(|g| g.moved) {
                let delta = (g.pos.x - g.origin.x) / TRAVEL;
                position = unit(grab.start + if reverse { -delta } else { delta });
                if position != grab.position && (position == 0. || position == 1.) {
                    let on = position == 1.;
                    haptics::toggle_at(ui, id, on, g.input_index);
                    grab.last_haptic = Some(on);
                }
                grab.position = position;
            }
            if last.moved {
                snap(ui, position_id, position);
                if !last.released {
                    ui.data_mut(|d| d.insert_temp(grab_id, grab));
                }
            }
            if last.released {
                checked = position >= 0.5;
                // A released partial drag confirms its target after at least
                // one point of travel, unless the endpoint already did so.
                if grab.last_haptic != Some(checked) && (position - grab.start).abs() >= 1. / TRAVEL
                {
                    haptics::toggle_at(ui, id, checked, last.input_index);
                }
                ui.ctx().request_repaint();
            } else {
                tracking = true;
            }
        }
    } else if interactive && hit.enabled() && hit.clicked() {
        checked = !old;
        haptics::toggle(ui, id, checked);
    }
    if !tracking {
        if previous.is_some() {
            ui.data_mut(|d| d.remove::<Grab>(grab_id));
            position = spring(ui, position_id, f32::from(checked));
        }
        if position != f32::from(checked) && ui.style().animation_time <= 0. {
            position = f32::from(checked);
            snap(ui, position_id, position);
        }
    }
    if let Some(value) = target
        && old != checked
    {
        *value = checked;
        hit.mark_changed();
        ui.ctx().request_repaint();
    }
    hit.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, hit.enabled(), checked, ""));
    if !ui.is_rect_visible(rect) {
        return hit;
    }
    let active = hit.enabled()
        && !cancelled
        && (tracking
            || hit.is_pointer_button_down_on()
            || (hit.hovered() && !ui.input(|i| i.any_touches())));
    let scale = thumb_scale(ui, id.with("thumb_scale"), active);
    let colors = colors.unwrap_or_else(|| SwitchColors::of(ui));
    let (track, thumb) = colors.pair(hit.enabled(), checked);
    let bg = color_spring(ui, id.with("track_color"), track, 0.99, 438.6);
    let fg = color_spring(ui, id.with("thumb_color"), thumb, 1., 1500.);
    fill_squircle(ui.painter(), rect, 14., bg);
    ui.painter()
        .circle_filled(center(position), diameter * 0.5 * scale, fg);
    focus(ui, &hit, colors.checked_track);
    if interactive {
        hit.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        hit
    }
}

#[derive(Clone, Copy)]
struct Tint {
    target: Color32,
    // Only animated colors need the converted Oklab target.
    channels: Option<[f32; 4]>,
}

fn channels(color: Color32) -> [f32; 4] {
    // Like the navigation color interpolator, supply linear RGB to the
    // picker's matrix. Keep straight alpha and normalized Oklab coordinates.
    let [r, g, b, alpha] = Rgba::from(color).to_rgba_unmultiplied();
    let lab = OkLab::from(Rgb::new(r, g, b));
    [lab.l / 100., lab.a / 250., lab.b / 250., alpha]
}

fn color_spring(ui: &Ui, id: Id, target: Color32, damping: f32, stiffness: f32) -> Color32 {
    let rest = Tint {
        target,
        channels: None,
    };
    let tint = ui.data_mut(|data| *data.get_temp_mut_or(id, rest));
    if tint.channels.is_none() && tint.target == target {
        return target;
    }
    if ui.style().animation_time <= 0. {
        ui.data_mut(|data| data.insert_temp(id, rest));
        return target;
    }
    // Retarget moving channels without resetting their velocity. A scalar
    // spring reset to zero on each color change freezes a continuous theme
    // transition until the host stops supplying new colors.
    if tint.channels.is_none() {
        for (i, value) in channels(tint.target).into_iter().enumerate() {
            snap(ui, id.with(i), value);
        }
    }
    let goal = tint
        .channels
        .filter(|_| tint.target == target)
        .unwrap_or_else(|| channels(target));
    let sample = std::array::from_fn(|i| spring_with(ui, id.with(i), goal[i], damping, stiffness));
    if sample == goal {
        ui.data_mut(|data| data.insert_temp(id, rest));
        return target;
    }
    if tint.target != target {
        ui.data_mut(|data| {
            data.insert_temp(
                id,
                Tint {
                    target,
                    channels: Some(goal),
                },
            )
        });
    }
    if tint.channels.is_none() {
        return tint.target;
    }
    let [l, a, b, alpha] = sample;
    let rgb = Rgb::from(OkLab::new(l * 100., a * 250., b * 250.).with_alpha(alpha));
    Rgba::from_rgba_unmultiplied(rgb.r, rgb.g, rgb.b, rgb.alpha).into()
}

#[derive(Clone, Copy)]
struct Transition<T> {
    from: T,
    to: T,
    start: f64,
    duration: f32,
}

// Keep independent keyframes, including different enter and exit durations.
// A reversal starts at the last trajectory's sample, not at an endpoint.
fn animate<T: Copy + PartialEq + Send + Sync + 'static>(
    ui: &Ui,
    id: Id,
    target: T,
    duration: f32,
    interpolate: impl Fn(T, T, f32) -> T,
) -> T {
    let now = ui.input(|i| i.time);
    let reduced = ui.style().animation_time <= 0.;
    let (value, running) = ui.data_mut(|d| {
        let rest = Transition {
            from: target,
            to: target,
            start: now,
            duration,
        };
        let state = d.get_temp_mut_or(id, rest);
        if reduced || now < state.start {
            *state = rest;
        }
        let t = unit((now - state.start) as f32 / state.duration);
        let value = if state.from == state.to || t >= 1. {
            state.to
        } else {
            interpolate(state.from, state.to, t)
        };
        if state.to != target {
            *state = Transition {
                from: value,
                ..rest
            };
        } else if t >= 1. {
            state.from = target;
        }
        (value, state.from != state.to)
    });
    if running {
        ui.ctx().request_repaint();
    }
    value
}

// FastOutSlowInEasing, cubic-bezier(0.4,0,0.2,1).
fn ease(x: f32) -> f32 {
    if x <= 0. || x >= 1. {
        return x;
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..12 {
        let t = (lo + hi) * 0.5;
        if ((1.6 * t - 1.8) * t + 1.2) * t < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) * 0.5;
    t * t * (3. - 2. * t)
}

fn tween(ui: &Ui, id: Id, on: bool, duration: f32) -> f32 {
    animate(ui, id, f32::from(on), duration, |a, b, t| {
        egui::lerp(a..=b, ease(t))
    })
}

// Checkbox and RadioButton install pressable even when their parent owns
// the click. Observe that press without adding another tap or focus target.
fn check_pressed(ui: &Ui, hit: &Response) -> bool {
    if !hit.enabled() {
        return false;
    }
    if hit.sense.senses_click() {
        return hit.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    }
    if !hit.contains_pointer() {
        return false;
    }
    let Some(started) = ui.input(|i| {
        (i.pointer.primary_down() && !pointer_cancelled(i)).then(|| i.pointer.primary_pressed())
    }) else {
        return false;
    };
    let id = hit.id.with("passive-press");
    let frame = ui.ctx().cumulative_frame_nr();
    ui.data_mut(|data| {
        let held = started
            || data
                .get_temp::<u64>(id)
                .is_some_and(|last| frame.saturating_sub(last) <= 1);
        if held {
            data.insert_temp(id, frame);
        }
        held
    })
}

pub(super) fn sink_size(ui: &Ui, hit: &Response) -> f32 {
    let pressed = check_pressed(ui, hit);
    crate::typography::platform_dp(ui, 26.)
        * spring_with(
            ui,
            hit.id.with("sink"),
            if pressed { 0.85 } else { 1. },
            0.99,
            986.96,
        )
}

pub(super) fn opacity(ui: &Ui, id: Id, on: bool) -> f32 {
    tween(ui, id.with("alpha"), on, if on { 0.01 } else { 0.15 })
}

pub(super) fn radio_trim(ui: &Ui, id: Id, on: bool) -> f32 {
    tween(ui, id.with("radio_trim"), on, 0.3)
}

pub(super) fn gravitation(ui: &Ui, id: Id, mixed: bool) -> f32 {
    tween(ui, id.with("mixed"), mixed, if mixed { 0.2 } else { 0.15 })
}

pub(super) fn check_colors(
    ui: &Ui,
    hit: &Response,
    colors: CheckboxColors,
    on: bool,
) -> (Color32, Color32) {
    let (bg, fg) = colors.pair(hit.enabled(), on);
    let color = |key: &str, target| {
        animate(ui, hit.id.with(key), target, 0.3, |a, b, t| {
            mix_oklab(a, b, ease(t))
        })
    };
    (color("check_bg", bg), color("check_fg", fg))
}

pub(super) fn check_trim(ui: &Ui, id: Id, on: bool) -> (f32, f32) {
    let start = animate(
        ui,
        id.with("start_trim"),
        if on { 0.186 } else { 0.1 },
        if on { 0.2 } else { 0.3 },
        |a, b, t| egui::lerp(a..=b, if b > 0.1 { ease(t) } else { t }),
    );
    let end = animate(
        ui,
        id.with("end_trim"),
        if on { 0.803 } else { 0.1 },
        0.3,
        |a, b, t| {
            // Enter reaches 0.85 at 200 ms then settles. Exit is linear throughout.
            if b <= 0.1 {
                egui::lerp(a..=b, t)
            } else if t < 2. / 3. {
                egui::lerp(a..=0.85, t * 1.5)
            } else {
                egui::lerp(0.85..=b, ease(t * 3. - 2.))
            }
        },
    );
    (start, end)
}
