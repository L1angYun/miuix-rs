// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 utils/PressFeedback.kt.

//! Press effects for a surface and its contents. The widget's layout and
//! hit target stay fixed while its graphics move. Focused surfaces respond to
//! Enter and Space, with a keyboard press anchored at the surface center.
//!
//! ```
//! # fn example(ui: &mut egui::Ui) {
//! use miuix::{Card, PressFeedbackType};
//! let card = Card::new().padding(16).press_feedback(PressFeedbackType::Tilt)
//!     .show(ui, |ui| ui.label("Open"));
//! if card.response.clicked() { /* open the item */ }
//! # }
//! ```

use egui::{
    Event, Key, PointerButton, Pos2, Rect, Response, Shape, Ui, Vec2, emath::TSTransform,
    epaint::Primitive, layers::ShapeIdx, pos2, vec2,
};

mod pressable;
pub use pressable::{PressInteraction, PressOrigin, Pressable};

/// Visual feedback on press. The default leaves the paint layer unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PressFeedbackType {
    #[default]
    None,
    /// Scale around the center, down to 94% on compact surfaces.
    Sink,
    /// Tilt toward the initial press with the opposite corner anchored.
    Tilt,
}

/// Combines independently owned holds into one widget's `hold_down` flag.
/// Keep this state alongside the widget and each guard alongside its owner.
/// Dropping the last guard releases the hold, including on an early return.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{Card, press_feedback::HoldDownState};
/// let holds = HoldDownState::default();
/// let menu = holds.hold();
/// let submenu = holds.hold();
/// drop(menu);
/// assert!(holds.is_held());
/// Card::new().clickable(true).show_indication(true)
///     .hold_down(holds.is_held()).show(ui, |ui| ui.label("Options"));
/// drop(submenu);
/// assert!(!holds.is_held());
/// # }
/// ```
#[derive(Debug, Default)]
pub struct HoldDownState(std::sync::Arc<()>);

/// One active hold. Drop this guard to end just this interaction.
#[must_use = "the interaction ends when the guard is dropped"]
#[derive(Debug)]
pub struct HoldDown {
    _owner: std::sync::Arc<()>,
}

impl HoldDownState {
    /// Start a hold without generating a click or claiming pointer input.
    pub fn hold(&self) -> HoldDown {
        HoldDown {
            _owner: self.0.clone(),
        }
    }

    /// Read this during layout. Request a repaint if changing holds outside
    /// the UI's normal input cycle.
    pub fn is_held(&self) -> bool {
        // The state owns one strong reference. Only live guards own others.
        std::sync::Arc::strong_count(&self.0) > 1
    }
}

fn size_ratio(rect: Rect) -> f32 {
    // egui positions are already in density-independent points.
    (rect.size().max_elem() / 160.).max(1.)
}

fn strength(ratio: f32) -> f32 {
    2. / (1. + ratio)
}

fn direction(rect: Rect, press: Pos2) -> Vec2 {
    vec2(
        if press.y < rect.center().y { 1. } else { -1. },
        if press.x < rect.center().x { -1. } else { 1. },
    )
}

#[derive(Default)]
pub(crate) struct PressInput {
    pointer_start: Option<Pos2>,
    pointer_down: bool,
    key_start: [bool; 2],
    key_down: [bool; 2],
    tap: bool,
}

impl PressInput {
    pub(crate) fn read(response: &Response) -> Self {
        let ctx = &response.ctx;
        let focused = response.has_focus();
        let captured = response.is_pointer_button_down_on();
        let clicked = response.clicked_by(PointerButton::Primary);
        let synthetic = response.clicked() && !clicked;
        let transform = ctx.layer_transform_from_global(response.layer_id);
        ctx.input(|input| {
            if !input.focused
                || input.key_pressed(Key::Escape)
                || input
                    .events
                    .iter()
                    .any(|e| matches!(e, Event::WindowFocused(false)))
            {
                return Self::default();
            }
            let keys = [Key::Enter, Key::Space];
            let key_start = keys.map(|key| {
                focused
                    && input.events.iter().any(|event| {
                        matches!(
                            event,
                            Event::Key { key: pressed, pressed: true, repeat: false, .. }
                                if *pressed == key
                        )
                    })
            });
            let key_down = keys.map(|key| focused && input.key_down(key));
            let mut press = Self {
                key_start,
                key_down,
                tap: (0..2).any(|i| key_start[i] && !key_down[i])
                    || (synthetic && !keys.iter().any(|&k| input.key_pressed(k))),
                ..Default::default()
            };
            let pointer = &input.pointer;
            if input.events.iter().any(|e| {
                matches!(
                    e,
                    Event::Touch {
                        phase: egui::TouchPhase::Cancel,
                        ..
                    }
                )
            }) || (pointer.latest_pos().is_none() && !pointer.primary_released())
            {
                return press;
            }
            // A completed tap has already cleared press_origin(). Recover its
            // original quadrant, even if the finger crossed the center line.
            if pointer.primary_pressed() && (captured || clicked) {
                let origin = pointer.press_origin().or_else(|| {
                    input.events.iter().rev().find_map(|event| {
                        if let Event::PointerButton {
                            pos,
                            pressed: true,
                            button: PointerButton::Primary,
                            ..
                        } = event
                        {
                            Some(*pos)
                        } else {
                            None
                        }
                    })
                });
                press.pointer_start = origin.map(|p| transform.map_or(p, |t| t * p));
                press.tap |= clicked && pointer.primary_released();
            }
            // egui drops a click candidate after its long-click timeout. A
            // stationary finger should keep the surface depressed until lift.
            let stationary = !pointer.primary_pressed()
                && response.contains_pointer()
                && pointer
                    .press_origin()
                    .zip(pointer.interact_pos())
                    .is_some_and(|(a, b)| a.distance(b) <= 6.);
            press.pointer_down = pointer.primary_down() && (captured || stationary);
            press
        })
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Motion {
    pointer: bool,
    keys: [bool; 2],
    pub(crate) tap_frame: Option<u64>,
    direction: Vec2,
    pub(crate) position: Vec2,
    pub(crate) velocity: Vec2,
    pub(crate) frame: Option<u64>,
}

impl Motion {
    // Latch ownership at the start of the press. A key held while tabbing
    // between controls or regaining focus must not depress the new target.
    pub(crate) fn pressed(&mut self, input: PressInput, rect: Rect, frame: u64) -> bool {
        self.pointer = input.pointer_down && (self.pointer || input.pointer_start.is_some());
        for (index, down) in self.keys.iter_mut().enumerate() {
            *down = input.key_down[index] && (*down || input.key_start[index]);
        }
        if input.tap {
            self.tap_frame = Some(frame);
        }
        if let Some(origin) = input.pointer_start {
            self.direction = direction(rect, origin);
        } else if !self.pointer && (input.tap || input.key_start.contains(&true)) {
            self.direction = direction(rect, rect.center());
        }
        self.pointer || self.keys.contains(&true) || self.tap_frame == Some(frame)
    }

    // Exact unit-mass underdamped spring. Retain both axis velocities when
    // releasing early or pressing again during the return stroke.
    pub(crate) fn advance(&mut self, target: Vec2, dt: f32, damping: f32, stiffness: f32) {
        let offset = self.position - target;
        let velocity = self.velocity;
        let decay = damping * stiffness.sqrt();
        let frequency = (stiffness - decay * decay).sqrt();
        let (sin, cos) = (frequency * dt).sin_cos();
        let envelope = (-decay * dt).exp();
        let s = sin / frequency;
        self.position = target + (offset * cos + (velocity + offset * decay) * s) * envelope;
        self.velocity = (velocity * cos - (offset * stiffness + velocity * decay) * s) * envelope;
        if (self.position - target).length_sq() < 1e-6
            && self.velocity.length_sq() < 1e-6 * stiffness
        {
            self.position = target;
            self.velocity = Vec2::ZERO;
        }
    }
}

impl PressFeedbackType {
    pub(crate) fn apply(self, ui: &Ui, response: &Response, first: ShapeIdx, held: bool) {
        let (damping, stiffness) = match self {
            Self::None => return,
            Self::Sink => (0.8, 600.),
            Self::Tilt => (0.6, 400.),
        };
        let rect = response.rect;
        if !rect.is_positive() || !rect.is_finite() {
            return;
        }
        let id = response.id.with(("press_feedback", self));
        if !response.enabled() {
            ui.data_mut(|data| data.remove::<Motion>(id));
            return;
        }
        let frame = ui.ctx().cumulative_frame_nr();
        let dt = ui.input(|i| i.stable_dt);
        let input = PressInput::read(response);
        let animate = ui.style().animation_time > 0.;
        let (state, target) = ui.data_mut(|data| {
            let state = data.get_temp_mut_or_default::<Motion>(id);
            // A remounted surface has no previous press or retained pivot.
            if state
                .frame
                .is_some_and(|last| frame.saturating_sub(last) > 1)
            {
                *state = Motion::default();
            }
            let pressed = state.pressed(input, rect, frame);
            let target = if !pressed && !held {
                Vec2::ZERO
            } else if self == Self::Sink {
                Vec2::X
            } else {
                // HoldDown keeps an established tilt. It cannot choose a
                // corner before the first pointer or keyboard interaction.
                state.direction
            };
            if !animate {
                state.position = target;
                state.velocity = Vec2::ZERO;
            } else if state.frame != Some(frame) {
                state.advance(target, dt, damping, stiffness);
            }
            state.frame = Some(frame);
            (*state, target)
        });
        // Even with reduced motion, a one-frame tap needs a repaint to reset.
        if state.tap_frame == Some(frame)
            || state.position != target
            || state.velocity != Vec2::ZERO
        {
            ui.ctx().request_repaint();
        }
        if state.position == Vec2::ZERO {
            return;
        }
        match self {
            Self::Sink => {
                let scale = 1. - 0.06 * state.position.x * strength(size_ratio(rect));
                sink(ui, first, rect.center(), scale);
            }
            Self::Tilt => Tilt::new(rect, state.direction, state.position).paint(ui, first),
            Self::None => {}
        }
    }
}

pub(crate) fn sink(ui: &Ui, first: ShapeIdx, center: Pos2, scale: f32) {
    let transform = TSTransform::new(center.to_vec2() * (1. - scale), scale);
    let layer = ui.layer_id();
    let clip = ui.clip_rect();
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let end = list.next_idx();
        list.transform_range(first, end, transform);
        // Keep the parent viewport stationary even when the spring overshoots.
        let transformed = transform.mul_rect(clip);
        for i in first.0..end.0 {
            list.mutate_shape(ShapeIdx(i), |entry| {
                entry.clip_rect = if entry.clip_rect == transformed {
                    clip
                } else {
                    entry.clip_rect.intersect(clip)
                };
            });
        }
    });
}

struct Tilt {
    pivot: Pos2,
    x: (f32, f32),
    y: (f32, f32),
    distance: f32,
}

impl Tilt {
    fn new(rect: Rect, direction: Vec2, angles: Vec2) -> Self {
        let ratio = size_ratio(rect);
        let radians = 8_f32.to_radians() * strength(ratio);
        Self {
            pivot: pos2(
                if direction.y < 0. {
                    rect.right()
                } else {
                    rect.left()
                },
                if direction.x > 0. {
                    rect.bottom()
                } else {
                    rect.top()
                },
            ),
            x: (angles.x * radians).sin_cos(),
            y: (angles.y * radians).sin_cos(),
            // Convert the graphics layer's 12 camera units to logical points
            // using the Skia camera's 72 points per unit.
            distance: 12. * 72. * ratio,
        }
    }

    fn project(&self, point: Pos2) -> Pos2 {
        let p = point - self.pivot;
        let (sx, cx) = self.x;
        let (sy, cy) = self.y;
        let z = p.y * sx * cy - p.x * sy;
        let perspective = self.distance / (self.distance - z).max(1.);
        self.pivot + vec2(p.x * cy + p.y * sx * sy, p.y * cx) * perspective
    }

    fn paint(&self, ui: &Ui, first: ShapeIdx) {
        let layer = ui.layer_id();
        let shapes = ui.ctx().graphics(|g| {
            g.get(layer)
                .map(|list| list.all_entries().skip(first.0).cloned().collect())
                .unwrap_or_default()
        });
        // Tessellation uses the context's font atlas. It must run outside either
        // graphics lock, and it converts text as well as paths into triangles.
        let mut primitives = ui.ctx().tessellate(shapes, ui.pixels_per_point());
        for item in &mut primitives {
            if let Primitive::Mesh(mesh) = &mut item.primitive {
                for vertex in &mut mesh.vertices {
                    vertex.pos = self.project(vertex.pos);
                }
            }
        }
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(layer);
            let end = list.next_idx().0;
            // Texture changes or a nested Shape::Vec can split one source
            // shape into several draws. Preserve the original order and clips.
            let mut index = first.0;
            for item in primitives {
                let shape = match item.primitive {
                    Primitive::Mesh(mesh) => Shape::mesh(mesh),
                    // Renderer-specific callbacks have no accessible vertices.
                    Primitive::Callback(callback) => Shape::Callback(callback),
                };
                if index < end {
                    list.set(ShapeIdx(index), item.clip_rect, shape);
                } else {
                    list.add(item.clip_rect, shape);
                }
                index += 1;
            }
            for i in index..end {
                list.reset_shape(ShapeIdx(i));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Card, Surface};
    use egui::{CentralPanel, Color32, Context, Modifiers, PaintCallback, RawInput, TextureId};
    use std::sync::Arc;

    fn sample(
        ctx: &Context,
        feedback: PressFeedbackType,
        events: Vec<Event>,
    ) -> (Response, Motion) {
        let mut rendered = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(240., 160.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let response = Card::new()
                    .press_feedback(feedback)
                    .show(ui, |ui| {
                        ui.allocate_space(vec2(120., 80.));
                    })
                    .response;
                let id = response.id.with(("press_feedback", feedback));
                let state = ui.data(|data| data.get_temp::<Motion>(id)).unwrap();
                rendered = Some((response, state));
            });
        });
        rendered.unwrap()
    }

    fn key(key: Key, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn pointer(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn external_hold_retains_only_a_live_tilt_direction() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |events| {
            let mut result = None;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let kind = PressFeedbackType::Tilt;
                        let hit = Card::new()
                            .press_feedback(kind)
                            .hold_down(true)
                            .show(ui, |ui| {
                                ui.allocate_space(vec2(120., 80.));
                            })
                            .response;
                        let id = hit.id.with(("press_feedback", kind));
                        let state = ui.data(|d| d.get_temp::<Motion>(id)).unwrap();
                        result = Some((hit.rect, state.position));
                    });
                },
            );
            result.unwrap()
        };
        let (rect, initial) = draw(vec![]);
        assert_eq!(initial, Vec2::ZERO);
        let pos = rect.left_top() + vec2(20., 20.);
        let tilt = vec2(1., -1.);
        assert_eq!(
            draw(vec![Event::PointerMoved(pos), pointer(pos, true)]).1,
            tilt
        );
        assert_eq!(draw(vec![pointer(pos, false)]).1, tilt);
        assert_eq!(draw(vec![]).1, tilt);
        let _ = ctx.run(Default::default(), |_| {});
        assert_eq!(draw(vec![]).1, Vec2::ZERO);
    }

    #[test]
    fn focused_enter_and_space_hold_then_release_without_moving_hit_bounds() {
        for (kind, target) in [
            (PressFeedbackType::Sink, Vec2::X),
            (PressFeedbackType::Tilt, vec2(-1., 1.)),
        ] {
            for button in [Key::Enter, Key::Space] {
                let ctx = Context::default();
                ctx.style_mut(|style| style.animation_time = 0.);
                let (initial, _) = sample(&ctx, kind, vec![]);
                initial.request_focus();
                let (response, down) = sample(&ctx, kind, vec![key(button, true)]);
                assert_eq!(response.rect, initial.rect);
                assert!(response.clicked());
                assert_eq!(down.position, target);
                assert_eq!(sample(&ctx, kind, vec![]).1.position, target);
                let (response, up) = sample(&ctx, kind, vec![key(button, false)]);
                assert!(!response.clicked());
                assert_eq!(up.position, Vec2::ZERO);
            }
        }
    }

    #[test]
    fn a_tap_with_both_events_in_one_frame_still_has_a_release_frame() {
        for kind in [PressFeedbackType::Sink, PressFeedbackType::Tilt] {
            let ctx = Context::default();
            ctx.style_mut(|style| style.animation_time = 0.);
            let (initial, _) = sample(&ctx, kind, vec![]);
            let start = initial.rect.center() - Vec2::splat(1.);
            let end = initial.rect.center() + Vec2::splat(1.);
            let (response, tap) = sample(
                &ctx,
                kind,
                vec![
                    Event::PointerMoved(start),
                    pointer(start, true),
                    pointer(end, false),
                    Event::PointerGone,
                ],
            );
            assert!(response.clicked());
            assert_eq!(tap.direction, vec2(1., -1.));
            assert_ne!(tap.position, Vec2::ZERO);
            assert_eq!(sample(&ctx, kind, vec![]).1.position, Vec2::ZERO);
            response.request_focus();
            let (_, tap) = sample(
                &ctx,
                kind,
                vec![key(Key::Space, true), key(Key::Space, false)],
            );
            assert_eq!(tap.direction, vec2(-1., 1.));
            assert_ne!(tap.position, Vec2::ZERO);
            assert_eq!(sample(&ctx, kind, vec![]).1.position, Vec2::ZERO);
        }
    }

    #[test]
    fn losing_focus_cancels_keyboard_ownership_until_a_new_press() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let run = |events| sample(&ctx, PressFeedbackType::Sink, events);
        let (response, _) = run(vec![]);
        response.request_focus();
        assert_eq!(run(vec![key(Key::Space, true)]).1.position, Vec2::X);
        response.surrender_focus();
        assert_eq!(run(vec![]).1.position, Vec2::ZERO);
        response.request_focus();
        assert_eq!(run(vec![key(Key::Space, true)]).1.position, Vec2::ZERO);
        run(vec![key(Key::Space, false)]);
        assert_eq!(run(vec![key(Key::Space, true)]).1.position, Vec2::X);
        assert_eq!(
            run(vec![Event::WindowFocused(false)]).1.position,
            Vec2::ZERO
        );
    }

    #[test]
    fn pointer_cancel_cannot_restart_while_the_button_stays_down() {
        for kind in [PressFeedbackType::Sink, PressFeedbackType::Tilt] {
            let ctx = Context::default();
            ctx.style_mut(|style| style.animation_time = 0.);
            let run = |events| sample(&ctx, kind, events);
            let pos = run(vec![]).0.rect.center();
            let (_, down) = run(vec![Event::PointerMoved(pos), pointer(pos, true)]);
            assert_ne!(down.position, Vec2::ZERO);
            let cancel = Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase: egui::TouchPhase::Cancel,
                pos,
                force: None,
            };
            assert_eq!(run(vec![cancel]).1.position, Vec2::ZERO);
            assert_eq!(run(vec![]).1.position, Vec2::ZERO);
            assert_eq!(run(vec![pointer(pos, false)]).1.position, Vec2::ZERO);
        }
    }

    #[test]
    fn independent_holds_release_on_drop_in_any_order() {
        let row = HoldDownState::default();
        let other = HoldDownState::default();
        assert!(!row.is_held());
        let first = row.hold();
        {
            let _second = row.hold();
            drop(first);
            assert!(row.is_held());
            assert!(!other.is_held());
        }
        assert!(!row.is_held());
        let replacement = row.hold();
        drop(row.hold());
        assert!(row.is_held());
        drop(replacement);
        assert!(!row.is_held());
    }

    #[test]
    fn strength_uses_the_longest_side_in_logical_points() {
        let scale = |w, h| {
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
            1. - 0.06 * strength(size_ratio(rect))
        };
        assert_eq!(scale(80., 160.), 0.94);
        assert_eq!(scale(320., 100.), 0.96);
        assert_eq!(scale(100., 320.), 0.96);
        assert_eq!(scale(480., 480.), 0.97);
    }

    #[test]
    fn tilt_preserves_the_diagonally_opposite_corner() {
        let rect = Rect::from_min_size(pos2(10., 40.), vec2(160., 80.));
        for (press, pivot, axes) in [
            (rect.left_top(), rect.right_bottom(), vec2(1., -1.)),
            (rect.left_bottom(), rect.right_top(), vec2(-1., -1.)),
            (rect.right_top(), rect.left_bottom(), vec2(1., 1.)),
            (rect.right_bottom(), rect.left_top(), vec2(-1., 1.)),
        ] {
            assert_eq!(direction(rect, press), axes);
            let tilt = Tilt::new(rect, axes, axes);
            assert_eq!(tilt.project(pivot), pivot);
            let moved = tilt.project(press);
            assert!(rect.contains(moved));
            assert!(moved.distance(pivot) < press.distance(pivot));
        }
        assert_eq!(direction(rect, rect.center()), vec2(-1., 1.));
        let large = Tilt::new(rect.expand(80.), Vec2::X, Vec2::X);
        assert_eq!(large.distance, 2. * 12. * 72.);
        assert!(large.x.0 < 8_f32.to_radians().sin());
    }

    #[test]
    fn springs_retarget_without_losing_velocity_and_settle() {
        for (damping, stiffness) in [(0.8, 600.), (0.6, 400.)] {
            let mut motion = Motion::default();
            motion.advance(Vec2::X, 0.04, damping, stiffness);
            let initial = motion.position.x;
            motion.advance(Vec2::ZERO, 0.001, damping, stiffness);
            assert!(motion.position.x > initial && initial > 0.);
            motion.advance(Vec2::ZERO, 1., damping, stiffness);
            assert_eq!(motion.position, Vec2::ZERO);
            assert_eq!(motion.velocity, Vec2::ZERO);
        }
    }

    #[test]
    fn held_sink_scales_content_and_keeps_layout_and_clip_stable() {
        let _ = Context::default().run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.style_mut().animation_time = 0.;
                for enabled in [true, false] {
                    let card = Surface::new()
                        .enabled(enabled)
                        .hold_down(true)
                        .press_feedback(PressFeedbackType::Sink)
                        .show(ui, |ui| {
                            let (_, rect) = ui.allocate_space(vec2(120., 80.));
                            ui.painter().rect_filled(rect, 0., Color32::RED)
                        });
                    let rect = card.response.rect;
                    let layer = ui.layer_id();
                    let clip = ui.clip_rect();
                    assert_eq!(rect.size(), vec2(120., 80.));
                    ctx.graphics(|g| {
                        let item = g
                            .get(layer)
                            .unwrap()
                            .all_entries()
                            .nth(card.inner.0)
                            .unwrap();
                        assert_eq!(item.clip_rect, clip);
                        let painted = item.shape.visual_bounding_rect();
                        let factor = if enabled { 0.94 } else { 1. };
                        assert!(painted.center().distance(rect.center()) < 0.001);
                        assert!((painted.size() - rect.size() * factor).length() < 0.001);
                    });
                }
            });
        });
    }

    #[test]
    fn pointer_tilt_projects_text_until_release_and_keeps_callbacks() {
        let ctx = Context::default();
        let mut initial = Rect::NOTHING;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(260., 180.));
        for step in 0..3 {
            let mut input = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            if step > 0 {
                let pos = initial.min + Vec2::splat(5.);
                input.events.push(Event::PointerMoved(pos));
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: step == 1,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.style_mut().animation_time = 0.;
                    let layer = ui.layer_id();
                    let before = ui.painter().add(Shape::Noop);
                    let out = Card::new()
                        .padding(16)
                        .press_feedback(PressFeedbackType::Tilt)
                        .show(ui, |ui| {
                            let rect = ui.label("Tilt").rect;
                            ui.painter().add(Shape::Vec(vec![
                                Shape::Callback(PaintCallback {
                                    rect,
                                    callback: Arc::new(42_u32),
                                }),
                                Shape::image(
                                    TextureId::User(7),
                                    rect,
                                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                    Color32::WHITE,
                                ),
                            ]));
                        });
                    if step == 0 {
                        initial = out.response.rect;
                    }
                    assert_eq!(initial, out.response.rect);
                    assert_eq!(out.response.is_pointer_button_down_on(), step == 1);
                    assert_eq!(out.response.clicked(), step == 2);
                    ctx.graphics(|g| {
                        let list = g.get(layer).unwrap();
                        let mut items = list.all_entries().skip(before.0);
                        assert!(matches!(items.next().unwrap().shape, Shape::Noop));
                        let shapes = items.map(|entry| &entry.shape).collect::<Vec<_>>();
                        assert_eq!(
                            shapes.iter().any(|s| matches!(s, Shape::Text(_))),
                            step != 1
                        );
                        if step == 1 {
                            assert!(shapes.iter().any(|s| matches!(s, Shape::Callback(_))));
                            assert!(shapes.iter().any(|s| matches!(s, Shape::Mesh(m) if
                                m.texture_id == TextureId::User(7) && m.is_valid())));
                        }
                    });
                });
            });
        }
    }
}
