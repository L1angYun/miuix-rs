// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassTransformPopup.kt and GlassMotion.kt (Apache-2.0).

use super::{GlassPopupAnchor, Options, origin, spring};
use crate::{glass_popup::Reveal, list_popup::store_popup_state};
use egui::{
    Id, Rect, Shape, Vec2,
    emath::TSTransform,
    epaint::{ClippedShape, Primitive, tessellator::Tessellator},
    layers::ShapeIdx,
    util::IdTypeMap,
    vec2,
};

// Only two scalar springs survive dismissal. Never retain the panel, its
// event handlers or an old snapshot of the button during the rebound.
#[derive(Clone, Default)]
pub(in crate::glass_popup) struct Rebound {
    factors: Vec2,
    offset: Vec2,
    value: Vec2,
    velocity: Vec2,
    last: f64,
    running: bool,
}

fn key(memory: Id) -> Id {
    memory.with("anchor.rebound")
}

impl<'a> Options<'a> {
    pub(in crate::glass_popup) fn take_rebound(
        &self,
        data: &mut IdTypeMap,
        memory: Id,
    ) -> Option<(&'a GlassPopupAnchor, Rebound)> {
        Some((self.anchor?, data.remove_temp(key(memory))?))
    }

    pub(in crate::glass_popup) fn start_rebound(&self, memory: Id, state: &Reveal) {
        let (Some(anchor), Some(motion), Some(picture), Some(last)) =
            (self.anchor, &state.transform, &state.picture, state.last)
        else {
            return;
        };
        let start = origin(&anchor.response);
        let end = picture.replay;
        if !start.is_positive() || !end.is_positive() || !start.is_finite() || !end.is_finite() {
            return;
        }
        let mut rebound = Rebound {
            factors: (end.size() / start.size() - Vec2::splat(1.)).max(Vec2::ZERO),
            offset: end.center() - start.center(),
            value: vec2(
                state.back.popup_fraction(motion.size),
                state.back.popup_fraction(motion.center),
            ),
            velocity: motion.close_velocity * state.back.rebound_momentum(),
            last,
            running: false,
        };
        // Each axis of motion starts only if the spring has crossed its
        // resting point or still carries closing momentum.
        for (axis, distance) in [rebound.factors, rebound.offset].into_iter().enumerate() {
            if distance == Vec2::ZERO || (rebound.value[axis] >= 0. && rebound.velocity[axis] >= 0.)
            {
                rebound.value[axis] = 0.;
                rebound.velocity[axis] = 0.;
            }
        }
        rebound.paint(anchor, memory);
    }
}

impl Rebound {
    fn advance(&mut self, now: f64) {
        let dt = (now - self.last).clamp(0., 1.) as f32;
        if dt <= 0. {
            return;
        }
        self.last = now;
        // Animatable's first distinct frame after snapTo is play time zero.
        if !std::mem::replace(&mut self.running, true) {
            return;
        }
        spring(&mut self.value.x, &mut self.velocity.x, dt, 0., 0.8, 0.28);
        spring(&mut self.value.y, &mut self.velocity.y, dt, 0., 0.8, 0.4);
    }

    pub(in crate::glass_popup) fn paint(mut self, anchor: &GlassPopupAnchor, memory: Id) {
        let ctx = &anchor.response.ctx;
        if ctx.style().animation_time <= 0. {
            return;
        }
        self.advance(ctx.input(|i| i.time));
        if self.value == Vec2::ZERO && self.velocity == Vec2::ZERO {
            return;
        }
        if !ctx.will_discard() && self.value != Vec2::ZERO {
            let scale = (Vec2::splat(1.) + self.factors * self.value.x).max(Vec2::splat(0.5));
            let offset = self.offset * self.value.y;
            deform(anchor, scale, offset);
        }
        store_popup_state(ctx, key(memory), self, [None; 2]);
        ctx.request_repaint();
    }
}

// Apply the layer transform to this frame's captured commands in place.
// The hit box, neighboring controls and their clips stay at rest.
fn deform(anchor: &GlassPopupAnchor, scale: Vec2, offset: Vec2) {
    let ctx = &anchor.response.ctx;
    let pivot = anchor.response.rect.center();
    let parent = ctx
        .layer_transform_to_global(anchor.layer)
        .unwrap_or_default();
    if parent.scaling <= 0. {
        return;
    }
    let center = pivot + offset / parent.scaling;
    let project = |p: egui::Pos2| center + (p - pivot) * scale;
    let mut commands = ctx.graphics_mut(|graphics| {
        let list = graphics.entry(anchor.layer);
        let mut commands = Vec::new();
        for i in anchor.shapes.clone() {
            list.mutate_shape(ShapeIdx(i), |entry| {
                if matches!(entry.shape, Shape::Noop) {
                    return;
                }
                if scale.x == scale.y {
                    entry.shape.transform(TSTransform::new(
                        center.to_vec2() - pivot.to_vec2() * scale.x,
                        scale.x,
                    ));
                } else if let Shape::Mesh(mesh) = &mut entry.shape {
                    for vertex in &mut std::sync::Arc::make_mut(mesh).vertices {
                        vertex.pos = project(vertex.pos);
                    }
                } else {
                    let shape = std::mem::replace(&mut entry.shape, Shape::Noop);
                    commands.push((
                        ShapeIdx(i),
                        ClippedShape {
                            clip_rect: entry.clip_rect,
                            shape,
                        },
                    ));
                }
            });
        }
        commands
    });
    if commands.is_empty() {
        return;
    }

    // egui's Shape::transform only supports uniform scale. Tessellate the
    // button outside the graphics lock when the two growth factors differ.
    let (tex_size, discs) = ctx.fonts(|fonts| {
        let atlas = fonts.texture_atlas();
        let atlas = atlas.lock();
        (atlas.size(), atlas.prepared_discs())
    });
    let mut tess = Tessellator::new(
        ctx.pixels_per_point(),
        ctx.tessellation_options(|o| *o),
        tex_size,
        discs,
    );
    let mut pieces = Vec::new();
    for (_, entry) in &mut commands {
        let shape = std::mem::replace(&mut entry.shape, Shape::Noop);
        tess.tessellate_clipped_shape(
            ClippedShape {
                clip_rect: entry.clip_rect,
                shape,
            },
            &mut pieces,
        );
        entry.shape = Shape::Vec(
            pieces
                .drain(..)
                .map(|piece| match piece.primitive {
                    Primitive::Mesh(mut mesh) => {
                        for vertex in &mut mesh.vertices {
                            vertex.pos = project(vertex.pos);
                        }
                        Shape::mesh(mesh)
                    }
                    Primitive::Callback(mut callback) => {
                        callback.rect = Rect::from_min_max(
                            project(callback.rect.min),
                            project(callback.rect.max),
                        );
                        Shape::Callback(callback)
                    }
                })
                .collect(),
        );
    }
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(anchor.layer);
        for (idx, entry) in commands {
            list.set(idx, entry.clip_rect, entry.shape);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glass_popup::{GlassTransformPopup, MenuOptions, reveal_key};
    use egui::{CentralPanel, Color32, Context, Mesh, Popup, Pos2, RawInput, Sense};
    use std::cell::Cell;

    #[test]
    fn anchor_inherits_visible_motion_without_retaining_the_popup() {
        // egui may draw discarded-pass diagnostics in red. Measure only
        // the four vertices emitted by this test's anchor.
        const BUTTON_INK: Color32 = Color32::from_rgb(137, 23, 151);
        let tick = 1. / 60.;
        for preview in [0., 0.5, 0.75, 1.] {
            let ctx = Context::default();
            let finished = Cell::new(0);
            let frame = |time, open, back| {
                let mut button = Rect::NOTHING;
                let mut id = Id::NULL;
                let output = ctx.run(
                    RawInput {
                        time: Some(time),
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 720.))),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            let anchor = GlassPopupAnchor::show(ui, |ui| {
                                let hit = ui.allocate_response(vec2(40., 40.), Sense::click());
                                let mut mesh = Mesh::default();
                                mesh.add_colored_rect(hit.rect, BUTTON_INK);
                                ui.painter().add(Shape::Vec(vec![Shape::mesh(mesh)]));
                                hit
                            });
                            button = anchor.response.rect;
                            id = Popup::default_response_id(&anchor.response);
                            GlassTransformPopup::anchored(&anchor)
                                .width(200.)
                                .back_progress(back)
                                .show_with(
                                    MenuOptions {
                                        open: Some(open),
                                        finished: Some(Box::new(|| {
                                            finished.set(finished.get() + 1)
                                        })),
                                        ..Default::default()
                                    },
                                    |_, _| vec2(200., 100.),
                                    |ui| {
                                        assert!(open, "the closing panel must stay inert");
                                        ui.allocate_space(vec2(200., 100.));
                                    },
                                );
                            if ctx.current_pass_index() == 0 {
                                ctx.request_discard("repeat the same clock sample");
                            }
                        });
                    },
                );
                let mut painted = Rect::NOTHING;
                let mut vertices = 0;
                for item in ctx.tessellate(output.shapes, output.pixels_per_point) {
                    if let Primitive::Mesh(mesh) = item.primitive {
                        for v in mesh.vertices {
                            if v.color == BUTTON_INK {
                                vertices += 1;
                                painted.extend_with(v.pos);
                            }
                        }
                    }
                }
                if !open && time >= 2. + 16. * tick {
                    assert_eq!(vertices, 4);
                }
                let memory = reveal_key(&ctx, id);
                let state = ctx.data(|d| d.get_temp::<Reveal>(memory));
                let rebound = ctx.data(|d| d.get_temp::<Rebound>(key(memory)));
                (button, painted, state, rebound)
            };
            frame(0., true, 0.);
            let (button, _, open, _) = frame(1., true, preview);
            let panel = open.unwrap().picture.unwrap().replay;
            frame(2., false, 0.);
            let prior = frame(2. + 15. * tick, false, 0.)
                .2
                .unwrap()
                .transform
                .unwrap();
            let (hit, painted, state, rebound) = frame(2. + 16. * tick, false, 0.);
            assert_eq!(button, hit);
            assert!(state.is_none() && !Popup::is_any_open(&ctx));
            assert_eq!(finished.get(), 1);
            if preview == 1. {
                assert!(rebound.is_none());
                assert_eq!(painted, button);
                continue;
            }
            let mut value = vec2(prior.size, prior.center);
            // FloatSpringSpec samples at 250 and 266 whole milliseconds.
            // Velocity is still measured against the actual elapsed time.
            let bounds_step = 0.016;
            let mut bounds_velocity = prior.velocity;
            let mut center_velocity = prior.travel;
            spring(
                &mut value.x,
                &mut bounds_velocity,
                bounds_step,
                0.,
                0.8,
                0.28,
            );
            spring(
                &mut value.y,
                &mut center_velocity,
                bounds_step,
                0.,
                0.8,
                0.4,
            );
            let mut velocity =
                (value - vec2(prior.size, prior.center)) / tick as f32 * (1. - preview).sqrt();
            value *= 1. - preview;
            let live = rebound.unwrap();
            assert!(
                (live.velocity - velocity).length() < 1e-5,
                "v {:?} expected {:?} elapsed_ms={} actual value {:?} expected {:?} preview={}",
                live.velocity,
                velocity,
                prior.bounds_ms,
                live.value,
                value,
                preview
            );
            let check = |actual: Rect, progress: Vec2| {
                let size = button.size() + (panel.size() - button.size()) * progress.x;
                let center = button.center().lerp(panel.center(), progress.y);
                assert!(
                    (actual.size() - size).length() < 0.001,
                    "preview={preview} actual={actual:?} size={size:?} progress={progress:?} button={button:?} panel={panel:?}"
                );
                assert!(actual.center().distance(center) < 0.001);
            };
            check(painted, value);
            check(frame(2. + 17. * tick, false, 0.).1, value);
            spring(&mut value.x, &mut velocity.x, tick as f32, 0., 0.8, 0.28);
            spring(&mut value.y, &mut velocity.y, tick as f32, 0., 0.8, 0.4);
            check(frame(2. + 18. * tick, false, 0.).1, value);
            let reopen = preview == 0.;
            if preview == 0.5 {
                ctx.style_mut(|style| style.animation_time = 0.);
            }
            let (_, restored, state, rebound) =
                frame(if preview == 0.75 { 3.5 } else { 2.31 }, reopen, 0.);
            assert!(rebound.is_none());
            assert_eq!(state.is_some(), reopen);
            assert_eq!(restored, button);
            assert_eq!(finished.get(), 1);
        }
    }
}
