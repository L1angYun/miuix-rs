// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Switch.kt, Checkbox.kt and RadioButton.kt interaction and motion.
use super::*;
use crate::color_space::{OkLab, Rgb};
use crate::{fast_out_slow_in, motion::spring_with, nav::mix_oklab};
use egui::{Id, Rgba};
use std::sync::Arc;

#[derive(Clone, Copy)]
struct Grab {
    start: f32,
    position: f32,
    consumed: f32,
    reverse: bool,
    last_haptic: Option<bool>,
}

// Only a primary press that stayed interactive until release can click.
// A native Touch::Cancel may precede the synthesized release by a frame.
pub(crate) fn cancel_press(ui: &Ui, hit: &mut Response) -> bool {
    cancel_press_ctx(ui.ctx(), hit)
}

// A viewport modal exposes its backdrop after the content Ui has been dropped.
pub(crate) fn cancel_press_ctx(ctx: &egui::Context, hit: &mut Response) -> bool {
    use egui::response::Flags;
    if hit.flags.contains(Flags::FAKE_PRIMARY_CLICKED) {
        // Keep one activation per key press, preserving accessibility actions.
        let invalid = ctx.input(|i| {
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
            // UIA Invoke can activate a hidden, unfocused window. The flag is
            // shared with Space/Enter, but an AccessKit request for this id is
            // not a stale keyboard activation.
            #[cfg(feature = "accesskit")]
            let accessibility = i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::AccessKitActionRequest(request)
                        if request.action == egui::accesskit::Action::Click
                            && request.target == hit.id.value().into()
                )
            });
            #[cfg(not(feature = "accesskit"))]
            let accessibility = false;
            !accessibility
                && (!i.focused
                    || i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::WindowFocused(false)))
                    || (keys.peek().is_some() && keys.all(|repeat| repeat)))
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
    let frame = ctx.cumulative_frame_nr();
    let (cancel, pressed, primary) = ctx.input(|i| {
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
        && ctx.memory(|m| m.allows_interaction(hit.layer_id));
    let cancelled = ctx.data_mut(|data| {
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
    let sense = if interactive && ui.is_enabled() {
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

// The interaction collector feeds the next composition. LaunchedEffect
// and animateFloatAsState then sample their new targets at play time zero,
// before integrating elapsed time. Keep those stages distinct from the
// immediate value callback and from direct manipulation during a drag.
#[derive(Clone, Copy, Default)]
struct SwitchEffects {
    updated: Option<u64>,
    checked: bool,
    interaction: bool,
    expanded: bool,
    paint_disabled: bool,
}

pub(super) fn show_switch(
    ui: &mut Ui,
    value: CheckValue<'_>,
    reverse: bool,
    colors: Option<SwitchColors>,
    enabled: Option<bool>,
) -> Response {
    const TRAVEL: f32 = 21.;
    let size = vec2(
        crate::typography::platform_dp(ui, 49.),
        crate::typography::platform_dp(ui, 28.),
    );
    let (old, target) = value.split();
    let interactive = target.is_some();
    let sense = if interactive && ui.is_enabled() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut hit) = ui.allocate_exact_size(size, sense);
    let id = hit.id;
    let mut checked = old;
    let position_id = id.with("switch_position");
    let grab_id = id.with("switch_grab");
    let effects_id = id.with("switch_effects");
    let covered = !ui.is_enabled() && crate::nav::paint_enabled(ui);
    let frame = ui.ctx().cumulative_frame_nr();
    let (previous, effects, release) = ui.data_mut(|d| {
        let previous = d.get_temp::<Grab>(grab_id);
        let initial = SwitchEffects {
            checked: old,
            ..Default::default()
        };
        let effects = d.get_temp_mut_or(effects_id, initial);
        // A disabled Ui ignores the flag passed to add_enabled. On a covered
        // page, use the explicit local flag even on the first frame. Legacy
        // add_enabled callers keep the last state we could observe.
        if !covered {
            effects.paint_disabled = !hit.enabled();
        } else if let Some(enabled) = enabled {
            effects.paint_disabled = !enabled;
        }
        (previous, *effects, d.get_temp::<(u64, f32)>(position_id))
    });
    let animated = ui.style().animation_time > 0.;
    let target_position = if animated { effects.checked } else { old };
    // Switch.kt snaps to the last drag position, then animateTo starts
    // at play time zero on the next frame clock sample.
    if animated
        && let Some((released, held)) = release
        && frame == released + 1
    {
        snap(ui, position_id, held);
    }
    // While dragging, the finger owns the thumb. Advancing the spring
    // toward the bound value here would schedule another frame forever.
    let mut position = previous.map_or_else(
        || spring(ui, position_id, f32::from(target_position)),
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
    let (drag, slop) = if interactive {
        let thumb = ui.interact(
            Rect::from_center_size(center(position), Vec2::splat(diameter)),
            id.with("switch_thumb"),
            if ui.is_enabled() {
                Sense::click_and_drag() - Sense::focusable_noninteractive()
            } else {
                Sense::hover()
            },
        );
        // Desktop draggable consumes 1/8 physical pixel on mouse drag start.
        // Keep the host's touch slop, including on a touch-up frame.
        let mouse_slop = ui
            .input(|i| {
                !i.any_touches()
                    && !i
                        .events
                        .iter()
                        .any(|e| matches!(e, egui::Event::Touch { .. }))
            })
            .then_some(0.125 / density);
        let drag = slider_pointer_with_slop(ui, &thumb, false, || id.with(reverse), mouse_slop);
        hit = hit.union(thumb);
        (drag, mouse_slop.unwrap_or(0.))
    } else {
        (SliderGesture::default(), 0.)
    };
    let cancelled = cancel_press(ui, &mut hit);
    let mut tracking = false;
    if let Some(last) = drag.edit.as_ref().filter(|g| !g.tap) {
        drag.filter_click(&mut hit);
        let started = drag.samples().next().is_some_and(|g| g.started);
        let grab = if started {
            let start = unit(position);
            Some(Grab {
                start,
                position: start,
                consumed: 0.,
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
                let delta = if reverse { -delta } else { delta };
                if g.started {
                    grab.consumed = delta.signum() * slop / TRAVEL;
                }
                // Keep exact endpoint hits (and their feedback). Inside
                // the track consume the initial slop just once, even on reversal.
                let raw = grab.start + delta;
                position = if raw <= 0. || raw >= 1. {
                    unit(raw)
                } else {
                    unit(raw - grab.consumed)
                };
                if position != grab.position && (position == 0. || position == 1.) {
                    let on = position == 1.;
                    haptics::toggle_at(ui, id, on, g.input_index);
                    grab.last_haptic = Some(on);
                }
                grab.position = position;
            }
            if last.moved || last.released {
                snap(ui, position_id, position);
                if !last.released {
                    ui.data_mut(|d| d.insert_temp(grab_id, grab));
                }
            }
            if last.released {
                if animated {
                    ui.data_mut(|d| d.insert_temp(position_id, (frame, position)));
                }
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
        if position != f32::from(checked) && !animated {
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
    let hover = !cancelled && toggle_hover(&hit);
    let palette = Palette::of(ui);
    let (overlay, pressed) = if interactive {
        use crate::actions::{Indication, IndicationSource};
        let source = IndicationSource::Toggle {
            hovered: hover,
            dragging: tracking,
        };
        Indication::sample(ui, &hit, palette, source)
    } else {
        // A read-only switch only installs hoverable. Its row owns the indication.
        (Color32::TRANSPARENT, false)
    };
    let active = hit.enabled() && !cancelled && (tracking || pressed || hover);
    // A drag snaps directly to the user's position. On release keep
    // springing towards the chosen endpoint even if the binding just changed.
    let selected = if animated && drag.edit.as_ref().is_none_or(|g| g.tap) {
        old
    } else {
        checked
    };
    if effects.updated != Some(frame)
        && (effects.checked != selected
            || effects.interaction != active
            || effects.expanded != active)
    {
        let expanded = if animated {
            effects.interaction
        } else {
            active
        };
        let next = SwitchEffects {
            updated: Some(frame),
            checked: selected,
            interaction: active,
            expanded,
            ..effects
        };
        ui.data_mut(|d| d.insert_temp(effects_id, next));
        if animated {
            ui.ctx().request_repaint();
        }
    }
    let expanded = if animated { effects.expanded } else { active };
    let scale = thumb_scale(ui, id.with("thumb_scale"), expanded);
    let default_track = colors.is_none() && hit.enabled();
    let colors = colors.unwrap_or_else(|| SwitchColors::from_palette(palette));
    // Switch.kt animates both colors from the same composed binding. A drag
    // commits immediately, but the new colors arrive on the next composition.
    let (track, thumb) = colors.pair(
        !effects.paint_disabled,
        if animated { old } else { checked },
    );
    let bg = color_spring(ui, id.with("track_color"), track, 0.99, 438.6);
    let fg = color_spring(ui, id.with("thumb_color"), thumb, 1., 1500.);
    paint_switch_track(ui, rect, bg, overlay, default_track);
    ui.painter()
        .circle_filled(center(position), diameter * 0.5 * scale, fg);
    focus(ui, &hit, colors.checked_track);
    if interactive {
        hit.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        hit
    }
}

// Compose Desktop's observed integer SrcOver for a fully covered, opaque
// switch track. The indication has already been premultiplied and rounded.
fn track_interior(base: Color32, tint: Color32) -> Color32 {
    let scale = 256 - u16::from(tint.a());
    let over = |c: u8, p: u8| p + (u16::from(c) * scale / 256) as u8;
    Color32::from_rgb(
        over(base.r(), tint.r()),
        over(base.g(), tint.g()),
        over(base.b(), tint.b()),
    )
}

pub(super) fn paint_switch_track(
    ui: &Ui,
    rect: Rect,
    base: Color32,
    tint: Color32,
    default_track: bool,
) {
    let painter = ui.painter();
    let corners = Squircle::of(ui);
    let a = tint.a();
    // Keep custom colors, partially transparent tracks and fading subtrees
    // on the existing independent-layer path, including additive tints.
    if !default_track
        || base.a() != 255
        || painter.opacity() != 1.
        || a == 0
        || (tint != Color32::from_black_alpha(a) && tint != Color32::from_white_alpha(a))
    {
        corners.fill_with_overlay(painter, rect, 14., base, tint);
        return;
    }
    // Rect::intersects also accepts a zero-width or zero-height clip through
    // a visible row. Never build or keep an AA mesh alive in an empty viewport.
    let clip = painter.clip_rect();
    if !clip.is_positive() || !clip.intersects(rect) {
        return;
    }
    let feather = ui.ctx().tessellation_options(|opts| {
        if opts.feathering {
            opts.feathering_size_in_pixels * (1. / painter.pixels_per_point())
        } else {
            0.
        }
    });
    if feather <= 0. {
        corners.fill(painter, rect, 14., track_interior(base, tint));
        return;
    }

    let mesh = crate::presented::with_cache(
        ui.ctx(),
        |_| (rect, corners, feather),
        |cache: &mut SwitchTrackCache, geometry| cache.paint(geometry, base, tint),
    );
    if let Some(mesh) = mesh {
        painter.add(Shape::mesh(mesh));
    } else {
        corners.fill_with_overlay(painter, rect, 14., base, tint);
    }
}

// One active track per context, independent of list length and animation
// duration. Drop its buffers after the first unused presented frame.
#[derive(Default)]
struct SwitchTrackCache {
    last: Option<SwitchTrack>,
    used: bool,
}

impl egui::cache::CacheTrait for SwitchTrackCache {
    fn update(&mut self) {
        if !std::mem::take(&mut self.used) {
            self.last = None;
        }
    }

    fn len(&self) -> usize {
        usize::from(self.last.is_some())
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

struct SwitchTrack {
    geometry: (Rect, Squircle, f32),
    colors: (Color32, Color32),
    edge_start: usize,
    mesh: Arc<egui::Mesh>,
}

impl SwitchTrackCache {
    fn paint(
        &mut self,
        geometry: (Rect, Squircle, f32),
        base: Color32,
        tint: Color32,
    ) -> Option<Arc<egui::Mesh>> {
        self.used = true;
        if let Some(track) = &mut self.last
            && track.geometry == geometry
        {
            if track.colors != (base, tint) {
                // Retained transition snapshots must keep their original colors.
                // split_switch_fringe appends exactly one base/tint pair per
                // solid endpoint. The original transparent vertices stay shared.
                let mesh = Arc::make_mut(&mut track.mesh);
                let (original, edges) = mesh.vertices.split_at_mut(track.edge_start);
                let center = track_interior(base, tint);
                for v in original {
                    if v.color != Color32::TRANSPARENT {
                        v.color = center;
                    }
                }
                for pair in edges.as_chunks_mut::<2>().0 {
                    pair[0].color = base;
                    pair[1].color = tint;
                }
                track.colors = (base, tint);
            }
            return Some(Arc::clone(&track.mesh));
        }

        self.last = None;
        let (rect, corners, feather) = geometry;
        let points = corners.points(rect, 14.);
        if points.len() < 3 {
            return None;
        }
        let mut path = egui::epaint::tessellator::Path::default();
        path.add_line_loop(&points);
        let mut mesh = egui::Mesh::default();
        mesh.reserve_vertices(4 * points.len());
        mesh.reserve_triangles(5 * points.len());
        path.fill(feather, track_interior(base, tint), &mut mesh);
        let edge_start = mesh.vertices.len();
        let mesh = Arc::new(split_switch_fringe(mesh, base, tint)?);
        self.last = Some(SwitchTrack {
            geometry,
            colors: (base, tint),
            edge_start,
            mesh: Arc::clone(&mesh),
        });
        Some(mesh)
    }
}

// Only the presence of transparent endpoints identifies the fringe. The
// tessellator may reorder vertices or interleave edge and fill triangles.
pub(super) fn split_switch_fringe(
    mut mesh: egui::Mesh,
    base: Color32,
    tint: Color32,
) -> Option<egui::Mesh> {
    // At radius 14 both corner profiles currently use <= 104 AA vertices.
    // Bound the stack map and fall back for a more detailed future profile.
    // Zero denotes a transparent endpoint shared by both passes.
    let mut edge = [0_u32; 128];
    let n = mesh.vertices.len();
    let len = mesh.indices.len();
    if n > edge.len() || !len.is_multiple_of(3) || !mesh.is_valid() {
        return None;
    }
    for (i, copy) in edge[..n].iter_mut().enumerate() {
        let v = mesh.vertices[i];
        if v.color == Color32::TRANSPARENT {
            continue;
        }
        if v.color.a() != 255 {
            return None;
        }
        *copy = mesh.vertices.len() as u32;
        mesh.vertices
            .push(egui::epaint::Vertex { color: base, ..v });
        mesh.vertices
            .push(egui::epaint::Vertex { color: tint, ..v });
    }
    let mut has_fill = false;
    for i in (0..len).step_by(3) {
        let tri = [mesh.indices[i], mesh.indices[i + 1], mesh.indices[i + 2]];
        let copies = tri.map(|v| edge[v as usize]);
        if !copies.contains(&0) {
            has_fill = true;
            continue;
        }
        if copies == [0; 3] {
            return None;
        }
        // Replace base triangles in place, append the second layer in order.
        for (j, copy) in copies.into_iter().enumerate() {
            if copy == 0 {
                mesh.indices.push(tri[j]);
            } else {
                mesh.indices[i + j] = copy;
                mesh.indices.push(copy + 1);
            }
        }
    }
    (has_fill && mesh.indices.len() > len).then_some(mesh)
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

fn tween(ui: &Ui, id: Id, on: bool, duration: f32) -> f32 {
    animate(ui, id, f32::from(on), duration, |a, b, t| {
        egui::lerp(a..=b, fast_out_slow_in(t))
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

pub(super) fn sink_size(ui: &Ui, hit: &Response, toggle: bool) -> f32 {
    let mut pressed = check_pressed(ui, hit);
    let sink = hit.id.with("sink");
    let scale = |down| if down { 0.85 } else { 1. };
    if toggle && ui.style().animation_time > 0. {
        // An idle Animatable starts at play time zero. Interrupting it instead
        // carries the last painted sample and its velocity into the new spring.
        let id = hit.id.with("checkbox.down");
        let starting = ui.memory_mut(|m| {
            let cache = m.caches.cache::<egui::cache::FramePublisher<Id, ()>>();
            let down = cache.get(&id).is_some();
            if pressed {
                cache.set(id, ());
            }
            (pressed != down && crate::motion::spring_at_rest(m, sink, scale(down))).then_some(down)
        });
        if let Some(previous) = starting {
            ui.ctx().request_repaint();
            pressed = previous;
        }
    }
    crate::typography::platform_dp(ui, 26.) * spring_with(ui, sink, scale(pressed), 0.99, 986.96)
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
            mix_oklab(a, b, fast_out_slow_in(t))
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
        |a, b, t| egui::lerp(a..=b, if b > 0.1 { fast_out_slow_in(t) } else { t }),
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
                egui::lerp(0.85..=b, fast_out_slow_in(t * 3. - 2.))
            }
        },
    );
    (start, end)
}
