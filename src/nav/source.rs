// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavTransitionSource.kt in compose-miuix-ui (Apache-2.0).

use super::{NavExpandSourceBounds, NavLifecycle, NavSourceShape};
use egui::{
    Color32, Context, Id, LayerId, Rect, Response, Ui, ViewportId, emath::TSTransform,
    epaint::ClippedShape, layers::ShapeIdx,
};
use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, Weak},
};

/// A retained recording of a navigation trigger, in window coordinates.
/// Clones share the drawing. Only its original pass can hide the source.
#[derive(Clone, Debug)]
pub struct NavTransitionSource {
    pub anchor: Id,
    pub shape: NavSourceShape,
    pub color: Color32,
    pub bounds: NavExpandSourceBounds,
    pub(super) recording: Arc<[ClippedShape]>,
    _textures: crate::icon::RecordedTextures,
    owner: Weak<dyn Send + Sync>,
    layer: LayerId,
    range: Range<usize>,
    viewport: ViewportId,
    pass: u64,
}

// A single request and its optional answer, consumed together by live().
type LiveRequest = (u64, Option<NavTransitionSource>);

#[derive(Default)]
struct LiveRequests {
    pending: HashMap<(ViewportId, Id), LiveRequest>,
    installed: bool,
}

// An egui Memory snapshot can be installed in a different Context. Its
// callbacks and in-flight drawings belong exclusively to the original host.
impl Clone for LiveRequests {
    fn clone(&self) -> Self {
        Self::default()
    }
}

fn requests<R>(ctx: &Context, f: impl FnOnce(&mut LiveRequests) -> R) -> R {
    ctx.data_mut(|data| f(data.get_temp_mut_or_default(Id::NULL)))
}

// Temporary egui data normally lives until the context is destroyed. An
// unanswered request or an abandoned capture must instead expire with its
// pass. An immediate child viewport can finish before the parent calls live.
fn finish_requests(ctx: &Context) {
    let viewport = ctx.viewport_id();
    requests(ctx, |state| {
        state.installed = true;
        state.pending.retain(|(owner, _), _| *owner != viewport);
    });
}

// A restored context may start at the same viewport, pass and texture IDs.
// Keep only the manager's allocation identity. A strong Context here would
// cycle through its own live requests, even for a recording with no textures.
fn texture_owner(ctx: &Context) -> Weak<dyn Send + Sync> {
    let manager: Arc<dyn Send + Sync> = ctx.tex_manager();
    Arc::downgrade(&manager)
}

impl NavTransitionSource {
    pub(super) fn belongs_to(&self, ctx: &Context) -> bool {
        self.owner.ptr_eq(&texture_owner(ctx))
    }

    /// Record just the commands appended to this UI's layer by `content`.
    /// Return the source widget's response with a stable ID so the return
    /// transition can find it again after a scroll or layout change.
    pub fn capture(
        ui: &mut Ui,
        mut shape: NavSourceShape,
        color: Color32,
        content: impl FnOnce(&mut Ui) -> Response,
    ) -> (Response, Self) {
        let layer = ui.layer_id();
        let ancestor = ui.clip_rect();
        let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
        let hit = content(ui);
        let ctx = ui.ctx();
        let transform = ctx.layer_transform_to_global(layer).unwrap_or_default();
        if let NavSourceShape::Corners(radii) = &mut shape {
            for r in radii {
                *r *= transform.scaling;
            }
        }
        let bounds = NavLifecycle::source_bounds(&hit, ctx.screen_rect())
            .filter(|_| ui.is_visible() && ui.opacity() > 0. && hit.layer_id == layer)
            .unwrap_or_else(|| {
                NavExpandSourceBounds::new(transform * hit.rect, Rect::NOTHING)
                    .with_live_visibility(false)
            });
        // A fully clipped trigger cannot supply a live placement. Avoid
        // cloning its path meshes, text and managed textures just to drop it.
        let recording: Arc<[ClippedShape]> = if bounds.is_live_visible {
            ctx.graphics_mut(|graphics| {
                let list = graphics.entry(layer);
                list.all_entries()
                    .skip(start)
                    .cloned()
                    .map(|mut command| {
                        command.clip_rect =
                            transform * source_clip(command.clip_rect, ancestor, hit.rect);
                        if transform != TSTransform::IDENTITY {
                            command.shape.transform(transform);
                        }
                        command
                    })
                    .collect()
            })
        } else {
            Arc::default()
        };
        let source = Self {
            anchor: hit.id,
            shape,
            color,
            bounds,
            layer,
            range: start..start + recording.len(),
            _textures: crate::icon::RecordedTextures::capture(ctx, &recording),
            owner: texture_owner(ctx),
            recording,
            viewport: ctx.viewport_id(),
            pass: ctx.cumulative_pass_nr(),
        };
        if source.bounds.is_live_visible {
            requests(ctx, |state| {
                if let Some((pass, answer)) =
                    state.pending.get_mut(&(source.viewport, source.anchor))
                    && *pass == source.pass
                    && answer.is_none()
                {
                    *answer = Some(source.clone());
                }
            });
        }
        (hit, source)
    }

    /// Suppress the original drawing during handoff without changing the
    /// retained commands or the indices of the surrounding UI's shapes.
    pub fn hide(&self, ctx: &Context) {
        if self.range.is_empty()
            || self.viewport != ctx.viewport_id()
            || self.pass != ctx.cumulative_pass_nr()
            || !self.belongs_to(ctx)
        {
            return;
        }
        ctx.graphics_mut(|graphics| {
            if let Some(list) = graphics.get_mut(self.layer) {
                for idx in self.range.start..self.range.end.min(list.next_idx().0) {
                    list.reset_shape(ShapeIdx(idx));
                }
            }
        });
    }

    /// Call immediately before drawing the underlying page. Only a new
    /// capture of this anchor in the same pass may answer the request.
    /// A restored host may request a new recording in its own context.
    pub fn request_live(&self, ctx: &Context) {
        if self.viewport == ctx.viewport_id() {
            let pass = ctx.cumulative_pass_nr();
            let install = requests(ctx, |state| {
                state
                    .pending
                    .insert((self.viewport, self.anchor), (pass, None));
                !std::mem::replace(&mut state.installed, true)
            });
            if install {
                ctx.on_end_pass("miuix::nav::live_sources", Arc::new(finish_requests));
            }
        }
    }

    /// Consume the request after drawing the page. An absent or fully
    /// clipped widget has no live return placement, even if egui remembers
    /// the previous pass's response for hit testing.
    pub fn live(&self, ctx: &Context) -> Option<Self> {
        if self.viewport != ctx.viewport_id() {
            return None;
        }
        let (pass, source) = requests(ctx, |state| {
            state.pending.remove(&(self.viewport, self.anchor))
        })?;
        source.filter(|s| {
            pass == ctx.cumulative_pass_nr() && s.bounds.is_live_visible && s.belongs_to(ctx)
        })
    }
}

/// Unclip the source from its ancestor one edge at a time. A child painter
/// (for example the label inside a star) may impose a narrower local clip.
fn source_clip(mut clip: Rect, ancestor: Rect, full: Rect) -> Rect {
    for axis in 0..2 {
        if clip.min[axis] == ancestor.min[axis] {
            clip.min[axis] = full.min[axis];
        }
        if clip.max[axis] == ancestor.max[axis] {
            clip.max[axis] = full.max[axis];
        }
    }
    clip.intersect(full)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{RawInput, Sense, Shape, UiBuilder, pos2, vec2};

    fn pass<R>(ctx: &Context, mut draw: impl FnMut(&mut Ui) -> R) -> R {
        let mut output = None;
        let _ = ctx.run(RawInput::default(), |ctx| {
            let mut ui = Ui::new(ctx.clone(), Id::new("page"), UiBuilder::new());
            output = Some(draw(&mut ui));
        });
        output.unwrap()
    }

    fn rect(y: f32) -> Rect {
        Rect::from_min_size(pos2(40., y), vec2(120., 60.))
    }

    fn card(ui: &mut Ui, id: &str, y: f32) -> NavTransitionSource {
        let (hit, source) = NavTransitionSource::capture(
            ui,
            NavSourceShape::Corners([8.; 4]),
            Color32::RED,
            |ui| {
                let r = rect(y);
                ui.painter().rect_filled(r, 8., Color32::RED);
                ui.painter_at(r.shrink(8.))
                    .circle_filled(r.center(), 4., Color32::BLUE);
                ui.interact(r, Id::new(id), Sense::click())
            },
        );
        assert_eq!(hit.id, source.anchor);
        assert_eq!(hit.rect, rect(y));
        source
    }

    #[test]
    fn window_recording_restores_ancestor_clip_but_preserves_label_clip() {
        pass(&Context::default(), |ui| {
            let transform = TSTransform::new(vec2(20., 40.), 2.);
            ui.ctx().set_transform_layer(ui.layer_id(), transform);
            let full = rect(50.);
            let visible = full.with_min_y(70.);
            ui.set_clip_rect(visible);
            let source = card(ui, "item", 50.);
            assert_eq!(
                source.bounds,
                NavExpandSourceBounds::new(transform * full, transform * visible)
            );
            assert_eq!(source.recording.len(), 2);
            assert_eq!(source.recording[0].clip_rect, transform * full);
            assert_eq!(
                source.recording[1].clip_rect,
                transform * full.shrink(8.).with_min_y(50.)
            );
            let Shape::Rect(body) = &source.recording[0].shape else {
                panic!()
            };
            assert_eq!(body.rect, transform * full);
            let Shape::Circle(icon) = &source.recording[1].shape else {
                panic!()
            };
            assert_eq!(icon.center, transform * full.center());
            assert_eq!(icon.radius, 8.);
            let NavSourceShape::Corners(corners) = source.shape else {
                panic!()
            };
            assert_eq!(corners, [16.; 4]);
        });
    }

    #[test]
    fn hide_only_resets_the_captured_range_in_the_originating_pass() {
        let ctx = Context::default();
        let mut previous: Option<NavTransitionSource> = None;
        for _ in 0..2 {
            let source = pass(&ctx, |ui| {
                let before = ui.painter().rect_filled(rect(10.), 0., Color32::GREEN);
                let source = card(ui, "item", 90.);
                let after = ui.painter().rect_filled(rect(180.), 0., Color32::GREEN);
                assert_eq!(source.range, before.0 + 1..after.0);
                assert_eq!(source.recording.len(), 2);
                let hidden = || {
                    ctx.graphics(|g| {
                        g.get(ui.layer_id())
                            .unwrap()
                            .all_entries()
                            .skip(before.0)
                            .take(4)
                            .map(|s| matches!(s.shape, Shape::Noop))
                            .collect::<Vec<_>>()
                    })
                };
                if let Some(old) = &previous {
                    old.hide(&ctx);
                    assert_eq!(hidden(), [false; 4]);
                }
                source.hide(&ctx);
                assert_eq!(hidden(), [false, true, true, false]);
                assert!(matches!(source.recording[0].shape, Shape::Rect(_)));
                source
            });
            previous = Some(source);
        }
    }

    #[test]
    fn restored_host_with_matching_pass_can_recapture_but_not_hide_an_unrelated_layer() {
        let original = pass(&Context::default(), |ui| card(ui, "item", 10.));
        let restored = Context::default();
        pass(&restored, |ui| {
            assert_eq!(original.viewport, restored.viewport_id());
            assert_eq!(original.pass, restored.cumulative_pass_nr());
            let other = card(ui, "unrelated", 20.);
            assert_eq!(original.range, other.range);
            original.hide(&restored);
            restored.graphics(|graphics| {
                assert!(
                    graphics
                        .get(ui.layer_id())
                        .unwrap()
                        .all_entries()
                        .skip(other.range.start)
                        .take(other.range.len())
                        .all(|s| !matches!(s.shape, Shape::Noop))
                );
            });
            original.request_live(&restored);
            let current = card(ui, "item", 120.);
            let rebound = original.live(&restored).unwrap();
            assert!(rebound.belongs_to(&restored));
            assert!(Arc::ptr_eq(&current.recording, &rebound.recording));
        });
    }

    #[test]
    fn unconsumed_live_recording_and_texture_expire_even_if_the_anchor_disappears() {
        let ctx = Context::default();
        let original = pass(&ctx, |ui| card(ui, "item", 10.));
        let (retained, texture) = pass(&ctx, |ui| {
            original.request_live(&ctx);
            let image = ctx.load_texture(
                "trigger",
                egui::ColorImage::filled([2; 2], Color32::RED),
                egui::TextureOptions::LINEAR,
            );
            let texture = image.id();
            let (_, captured) = NavTransitionSource::capture(
                ui,
                NavSourceShape::Corners([8.; 4]),
                Color32::RED,
                |ui| {
                    let r = rect(120.);
                    ui.painter().image(
                        texture,
                        r,
                        Rect::from_min_max(egui::Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                    ui.interact(r, original.anchor, Sense::click())
                },
            );
            let retained = Arc::downgrade(&captured.recording);
            drop((image, captured));
            assert!(retained.upgrade().is_some());
            assert!(ctx.tex_manager().read().meta(texture).is_some());
            (retained, texture)
        });
        assert!(retained.upgrade().is_none());
        assert!(ctx.tex_manager().read().meta(texture).is_none());
        pass(&ctx, |ui| {
            card(ui, "item", 150.);
            assert!(retained.upgrade().is_none());
            assert!(original.live(&ctx).is_none());
        });
    }

    #[test]
    fn restoring_memory_does_not_copy_a_pending_recording_or_its_cleanup_registration() {
        let ctx = Context::default();
        let original = pass(&ctx, |ui| card(ui, "item", 10.));
        let (memory, held) = pass(&ctx, |ui| {
            original.request_live(&ctx);
            let held = Arc::downgrade(&card(ui, "item", 80.).recording);
            (ctx.memory(Clone::clone), held)
        });
        assert!(held.upgrade().is_none());
        let restored = Context::default();
        restored.memory_mut(|state| *state = memory);
        let held = pass(&restored, |ui| {
            original.request_live(&restored);
            Arc::downgrade(&card(ui, "item", 120.).recording)
        });
        assert!(held.upgrade().is_none());
    }

    #[test]
    fn ending_a_nested_viewport_keeps_the_parent_pass_live() {
        let ctx = Context::default();
        let original = pass(&ctx, |ui| card(ui, "item", 10.));
        pass(&ctx, |ui| {
            original.request_live(&ctx);
            let moved = card(ui, "item", 100.);
            let mut child = RawInput {
                viewport_id: ViewportId::from_hash_of("child"),
                ..Default::default()
            };
            child.viewports.entry(child.viewport_id).or_default().parent = Some(ctx.viewport_id());
            ctx.begin_pass(child);
            assert!(original.live(&ctx).is_none());
            let _ = ctx.end_pass();
            let answer = original.live(&ctx).unwrap();
            assert!(Arc::ptr_eq(&answer.recording, &moved.recording));
        });
    }

    #[test]
    fn live_requires_a_new_matching_capture_and_consumes_it_once() {
        let ctx = Context::default();
        let original = pass(&ctx, |ui| card(ui, "item", 10.));
        pass(&ctx, |ui| {
            original.request_live(&ctx);
            card(ui, "other", 10.);
            ui.disable(); // Underlying page is still drawn while input is blocked.
            let moved = card(ui, "item", 120.);
            let live = original.live(&ctx).unwrap();
            assert_eq!(live.bounds.full, rect(120.));
            assert!(Arc::ptr_eq(&live.recording, &moved.recording));
            assert!(original.live(&ctx).is_none());
            original.request_live(&ctx);
            assert!(original.live(&ctx).is_none());
        });
        pass(&ctx, |ui| {
            original.request_live(&ctx);
            ui.set_clip_rect(rect(10.));
            let clipped = card(ui, "item", 120.);
            assert!(!clipped.bounds.is_live_visible);
            assert!(clipped.recording.is_empty());
            assert!(original.live(&ctx).is_none());
        });
    }

    #[test]
    fn discarded_pass_cannot_supply_a_stale_anchor_to_the_same_frame() {
        let ctx = Context::default();
        let original = pass(&ctx, |ui| card(ui, "item", 10.));
        let mut passes = 0;
        pass(&ctx, |ui| {
            passes += 1;
            if passes == 1 {
                original.request_live(&ctx);
                card(ui, "item", 60.);
                ctx.request_discard("remeasure page");
            } else {
                assert!(original.live(&ctx).is_none());
                original.request_live(&ctx);
                assert!(original.live(&ctx).is_none());
            }
        });
        assert_eq!(passes, 2);
    }
}
