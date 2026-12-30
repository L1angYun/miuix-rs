// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavExpansionPreset.kt and NavDisplay.kt (Apache-2.0).

use super::{NavDisplay, NavLayer, NavTransitionSource, Window};
use crate::nav::{
    NavExpansion, NavFilter, NavLifecycle, NavPhase, nav_expansion_container_color,
    nav_is_returning,
};
use egui::{Color32, Context, Id, Rect, Ui};
use std::collections::HashMap;

/// Retained trigger recordings for one [NavDisplay::show_with_expansion].
/// Keep this alongside its display. A recording follows its entry instance,
/// including an interrupted exit, and is released when that instance unloads.
pub struct NavExpansionHost<K> {
    pub filter: NavFilter,
    pub squircle: bool,
    pending: Option<(K, usize, NavTransitionSource)>,
    anchors: HashMap<Id, (K, NavTransitionSource)>,
    lifecycle: NavLifecycle,
}

impl<K: Clone + PartialEq> NavExpansionHost<K> {
    pub fn new(filter: NavFilter, squircle: bool) -> Self {
        Self {
            filter,
            squircle,
            pending: None,
            anchors: HashMap::new(),
            lifecycle: NavLifecycle::default(),
        }
    }

    pub(super) fn remember(&mut self, target: &K, len: usize, source: NavTransitionSource) {
        self.pending = Some((target.clone(), len, source));
    }

    pub(super) fn prepare(
        &mut self,
        display: &NavDisplay<K>,
        window: Window,
        background: Color32,
    ) -> Option<(usize, Id)> {
        // Content identity may survive replacement of the actual route.
        // Only the old payload owned its recording and return decision.
        self.anchors.retain(|id, (target, _)| {
            display.entry_for(*id).is_some_and(|entry| {
                entry.key == *target
                    && entry
                        .transition
                        .or(display.transition)
                        .is_some_and(super::NavTransitionSpec::needs_source)
            })
        });
        self.lifecycle.retain(|id| self.anchors.contains_key(&id));
        if let Some((target, len, source)) = self.pending.take()
            && display.live == len
            && let Some(entry) = display.entries.get(len - 1)
            && entry.key == target
            && entry
                .transition
                .or(display.transition)
                .is_some_and(super::NavTransitionSpec::needs_source)
            && source.bounds.is_live_visible
        {
            self.anchors.insert(entry.id, (target, source));
        }
        if self.anchors.is_empty() {
            return None;
        }
        let top = display.entries.get(window.end.checked_sub(1)?)?;
        if display.driver().phase() == NavPhase::Idle {
            // A cancelled return must not lock in stale geometry on the
            // next attempt. No live recording is needed behind a resting page.
            self.lifecycle.remove(top.id);
        }
        let preset = display.resolve(top.transition).expansion_preset()?;
        let background = preset.background(display.effects.backdrop_color, background);
        if !self.is_bound(top.id, background) {
            return None;
        }
        Some((top.index, top.id))
    }

    pub(super) fn is_bound(&self, id: Id, background: Color32) -> bool {
        self.anchors.get(&id).is_some_and(|(_, source)| {
            nav_expansion_container_color(Some(background), Some(source.color)).is_some()
        })
    }

    pub(super) fn request_live(&self, ctx: &Context, id: Id, progress: f32) {
        if let Some((_, source)) = self.anchors.get(&id) {
            source.request_live_at(ctx, progress);
        }
    }

    pub(super) fn show<R>(
        &mut self,
        layer: &NavLayer<'_, K>,
        display: &NavDisplay<K>,
        ui: &mut Ui,
        bounds: Rect,
        background: Color32,
        content: impl FnOnce(&mut Ui) -> Option<R>,
    ) -> Option<R> {
        let driver = display.driver();
        if driver.phase() == NavPhase::Idle {
            return layer.show(ui, bounds, background, content);
        }
        let preset = display.transition_for(layer.id)?.expansion_preset()?;
        let background = preset.background(display.effects.backdrop_color, background);
        let (_, source) = self.anchors.get(&layer.id)?;
        let live = source.live(ui.ctx());
        let local = crate::nav::transition::window_to_host(display.bounds, display.host_scale)?;
        let frame = source.frame_for_surface(
            &mut self.lifecycle,
            layer.id,
            (
                bounds,
                preset.options(display.effects.target_radius()),
                Some(local),
            ),
            1. + driver.depth() - layer.index as f32,
            nav_is_returning(layer.removing, driver.phase(), false),
            live.as_ref(),
        )?;
        if !frame.source_in_place()
            && let Some(active) = &live
        {
            active.hide(ui.ctx());
        }
        // Progress can snap to one before the programmatic clock settles.
        // Preserve the morph's target outline in that tail, except during a grab.
        if frame.progress >= 1.
            && frame.corner_radius > 0.
            && frame.clips_entry(true, driver.phase() == NavPhase::Gesture, false)
        {
            let path = crate::nav::NavSourceShape::Corners([frame.corner_radius; 4])
                .outline(bounds, self.squircle);
            let color = nav_expansion_container_color(Some(background), Some(source.color))?;
            return layer.show_masked(ui, bounds, color, &path, Some(self.filter), content);
        }
        NavExpansion {
            source: live.as_ref().unwrap_or(source),
            frame,
            squircle: self.squircle,
            filter: self.filter,
        }
        .show_with_scale(layer, ui, background, local.scaling, content)
        .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::{NavController, NavSourceShape, NavTransition};
    use egui::{RawInput, Sense, UiBuilder, pos2, vec2};

    #[test]
    fn expansion_preset_binds_per_branch_and_keeps_the_host_target_radius() {
        use crate::nav::{NavExpansionPreset, NavMotion, NavSettleSpec, NavTransitionSpec};
        use std::time::Duration;
        static TILE: NavExpansionPreset = NavExpansionPreset::new(
            Some(Color32::RED),
            36.,
            NavMotion {
                programmatic: NavSettleSpec::linear(Duration::from_millis(200)),
                ..NavMotion::DEFAULT
            },
        );
        let tile = NavTransition::ExpansionWith(&TILE);
        let policy = NavTransitionSpec::directional(tile, tile, NavTransition::Modal);
        assert!(policy.needs_source());
        assert_eq!(policy.opaque_depth(), 2);
        let mut display = NavDisplay::new("tile");
        display.transition = Some(policy);
        display.reconcile(&[0], 0.);
        display.reconcile(&[0, 1], 0.);
        let id = display.current_id().unwrap();
        display.driver.advance(0.1);
        assert_eq!(display.driver.depth(), 0.5);
        // Without a source both sides must still fall back to the slide.
        assert_eq!(display.layers().last().unwrap().translation, 0.5);

        let mut host = NavExpansionHost::new(|_, _, _, _| {}, true);
        let ctx = Context::default();
        let _ = ctx.run(RawInput::default(), |ctx| {
            let mut ui = Ui::new(ctx.clone(), Id::new("list"), UiBuilder::new());
            let (_, source) = NavTransitionSource::capture(
                &mut ui,
                NavSourceShape::Corners([0.; 4]),
                Color32::TRANSPARENT,
                |ui| {
                    let r = Rect::from_min_size(pos2(20., 50.), vec2(140., 36.));
                    ui.painter().rect_filled(r, 0., Color32::WHITE);
                    ui.interact(r, Id::new("details"), Sense::click())
                },
            );
            host.remember(&1, 2, source);
            assert_eq!(
                host.prepare(&display, display.window(true), Color32::TRANSPARENT),
                Some((1, id))
            );
            let preset = display
                .transition_for(id)
                .unwrap()
                .expansion_preset()
                .unwrap();
            assert_eq!(
                preset.background(Some(Color32::BLUE), Color32::WHITE),
                Color32::RED
            );
            let options = preset.options(12.);
            let bounds = Rect::from_min_size(pos2(0., 0.), vec2(400., 640.));
            let source = &host.anchors[&id].1;
            let mut radius = |p| {
                source
                    .frame_for_surface(
                        &mut host.lifecycle,
                        id,
                        (bounds, options, None),
                        p,
                        false,
                        None,
                    )
                    .unwrap()
                    .corner_radius
            };
            assert_eq!(radius(0.5), 36.);
            assert_eq!(radius(1.), 12.);
        });
        display.driver.advance(1.);
        assert!(display.driver.begin_back(1.));
        display.driver.predict_back(0.25);
        assert_eq!(display.transition_for(id), Some(NavTransition::Modal));
        assert_eq!(
            host.prepare(&display, display.window(true), Color32::WHITE),
            None
        );
        assert!(host.anchors.contains_key(&id));

        // The predictive branch changed, but the route can still expand.
        // The opaque backdrop now supplies the only usable fill.
        display.transition = Some(NavTransition::Expansion.into());
        assert_eq!(
            host.prepare(&display, display.window(true), Color32::TRANSPARENT),
            None
        );
        display.effects.backdrop_color = Some(Color32::BLUE);
        assert_eq!(
            host.prepare(&display, display.window(true), Color32::TRANSPARENT),
            Some((1, id))
        );
        let (anchor, bounds) = {
            let source = &host.anchors[&id].1;
            (source.anchor, source.bounds)
        };
        assert!(
            host.lifecycle
                .return_bounds(id, anchor, true, Some(bounds))
                .is_some()
        );

        // Dropping every expansion branch must release the recording and
        // the cached landing decision without waiting for the page to pop.
        display.transition = Some(NavTransition::Modal.into());
        assert_eq!(
            host.prepare(&display, display.window(true), Color32::WHITE),
            None
        );
        assert!(host.anchors.is_empty());
        assert!(host.lifecycle.state(id).is_none());
    }

    #[test]
    #[should_panic]
    fn rejects_nonfinite_expansion_radius() {
        let _ = crate::nav::NavExpansionPreset::new(None, f32::NAN, crate::nav::NavMotion::DEFAULT);
    }

    #[test]
    fn adopted_route_arguments_release_the_previous_recording() {
        let ctx = Context::default();
        let mut display =
            NavDisplay::new_with_content_identity("adopt", |a: &(usize, &str), b| a.0 == b.0);
        display.transition = Some(NavTransition::Expansion.into());
        let mut host = NavExpansionHost::new(|_, _, _, _| {}, true);
        let _ = ctx.run(RawInput::default(), |ctx| {
            let mut ui = Ui::new(ctx.clone(), Id::new("list"), UiBuilder::new());
            let (_, source) =
                NavTransitionSource::capture(&mut ui, NavSourceShape::Circle, Color32::RED, |ui| {
                    let r = Rect::from_min_size(pos2(20., 50.), vec2(140., 36.));
                    ui.painter().rect_filled(r, 18., Color32::RED);
                    ui.interact(r, Id::new("details"), Sense::click())
                });
            let root = (0, "root");
            let old = (1, "old");
            display.reconcile(&[root, old], 0.);
            let id = display.current_id().unwrap();
            host.remember(&old, 2, source);
            assert_eq!(
                host.prepare(&display, display.window(true), Color32::WHITE),
                Some((1, id))
            );
            display.reconcile(&[root, (1, "new")], 0.1);
            assert_eq!(display.current_id(), Some(id));
            assert_eq!(
                host.prepare(&display, display.window(true), Color32::WHITE),
                None
            );
            assert!(host.anchors.is_empty());
        });
    }

    #[test]
    fn expansion_consumes_the_target_radius_without_an_extra_clip_on_either_page() {
        use crate::nav::{NavCornerClipMode, NavExpandFrame};
        use egui::Pos2;

        let ctx = Context::default();
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(400., 640.));
        let rect = Rect::from_center_size(bounds.center(), vec2(80., 40.));
        let shape = NavSourceShape::Corners([0.; 4]);
        let mut display = NavDisplay::new("radius");
        display.transition = Some(NavTransition::Expansion.into());
        display.effects.corner_clip_mode = NavCornerClipMode::All;
        display.effects.corner_clip_radius = 48.;
        display.reconcile(&[0], 0.);
        display.reconcile(&[0, 1], 0.);
        let mut nav = NavController {
            back_stack: vec![0, 1],
        };
        let mut host = NavExpansionHost::new(
            |painter, _, path, _| {
                // Ignore the rectangular alpha group inside the moving outline.
                if path.len() > 4 {
                    painter.ctx().data_mut(|d| {
                        d.get_temp_mut_or_default::<Vec<Vec<Pos2>>>(Id::new("outlines"))
                            .push(path.to_vec());
                    });
                }
            },
            true,
        );
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(bounds),
                time: Some(0.2),
                ..Default::default()
            },
            |ctx| {
                let mut ui = Ui::new(
                    ctx.clone(),
                    Id::new("nav"),
                    UiBuilder::new().max_rect(bounds),
                );
                let (_, source) =
                    NavTransitionSource::capture(&mut ui, shape.clone(), Color32::RED, |ui| {
                        ui.interact(rect, Id::new("trigger"), Sense::click())
                    });
                host.remember(&1, 2, source);
                display.show_with_expansion(
                    &mut ui,
                    &mut nav,
                    Color32::WHITE,
                    &mut host,
                    |_, _, _| None,
                );
            },
        );
        let progress = 1. + display.driver().depth() - 1.;
        assert!(progress > 0.5 && progress < 1.);
        let frame = NavExpandFrame::resolve(bounds, rect, rect, progress, 0., 48.).unwrap();
        let clips = ctx
            .data(|d| d.get_temp::<Vec<Vec<Pos2>>>(Id::new("outlines")))
            .unwrap();
        assert_eq!(clips, [shape.morph(&frame, true, ctx.pixels_per_point())]);
    }

    #[test]
    fn nested_expansion_draws_live_local_corners_and_caches_a_host_relative_landing() {
        use crate::nav::{NavExpandFrame, NavExpansionPreset, NavMotion, NavSettleSpec};
        use egui::{Pos2, emath::TSTransform};
        use std::time::Duration;

        static TILE: NavExpansionPreset = NavExpansionPreset::new(
            None,
            28.,
            NavMotion {
                programmatic: NavSettleSpec::linear(Duration::from_millis(200)),
                ..NavMotion::DEFAULT
            },
        );
        let ctx = Context::default();
        let mut nav = NavController::new(0);
        let mut display = NavDisplay::new("scaled-expansion");
        display.transition = Some(NavTransition::ExpansionWith(&TILE).into());
        let mut host = NavExpansionHost::new(
            |painter, _, path, _| {
                painter
                    .ctx()
                    .data_mut(|d| d.insert_temp(Id::new("outline"), path.to_vec()));
            },
            true,
        );
        let bounds = Rect::from_min_size(pos2(20., 50.), vec2(400., 640.));
        let tile = Rect::from_min_size(pos2(60., 130.), vec2(140., 80.));
        let shape = NavSourceShape::Corners([8., 32., 16., 0.]);
        let anchor = Id::new("live-tile");
        for time in [0., 1., 1.05, 2., 2.15] {
            if time == 2. {
                assert!(nav.pop());
            }
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    let mut ui = Ui::new(
                        ctx.clone(),
                        Id::new("nested"),
                        UiBuilder::new().max_rect(bounds),
                    );
                    if time > 0. {
                        // The moving parent now puts the entire window-space
                        // recording outside the untransformed host rectangle.
                        ctx.set_transform_layer(
                            ui.layer_id(),
                            TSTransform::new(vec2(600., 35.), 2.),
                        );
                    }
                    ui.set_clip_rect(bounds.with_min_y(150.));
                    display.show_with_expansion_context(
                        &mut ui,
                        &mut nav,
                        Color32::WHITE,
                        &mut host,
                        |ui, page, nav| {
                            if *page.route_key != 0 {
                                return None;
                            }
                            let (_, source) = NavTransitionSource::capture(
                                ui,
                                shape.clone(),
                                Color32::RED,
                                |ui| ui.interact(tile, anchor, Sense::click()),
                            );
                            if time == 0. && nav.current() == Some(&0) {
                                nav.push(1);
                                return Some(source);
                            }
                            None
                        },
                    );
                },
            );
            if time == 1.05 || time == 2.15 {
                let visible = if time == 1.05 {
                    tile
                } else {
                    tile.with_min_y(150.)
                };
                let progress = 1. + display.driver().depth() - 1.;
                let expected =
                    NavExpandFrame::resolve(bounds, tile, visible, progress, 32., 0.).unwrap();
                let actual = ctx
                    .data(|d| d.get_temp::<Vec<Pos2>>(Id::new("outline")))
                    .unwrap();
                assert_eq!(actual, shape.morph(&expected, true, ctx.pixels_per_point()));
            }
        }
        let id = display.entries.last().unwrap().id;
        let retained = host
            .lifecycle
            .return_bounds(id, anchor, true, None)
            .unwrap();
        assert_eq!(retained.full, tile.translate(-bounds.min.to_vec2()));
        assert_eq!(retained.visible.top(), 100.);
        assert!(!retained.is_live_visible);
    }

    #[test]
    fn bound_source_stays_with_its_entry_uses_live_return_bounds_and_unloads() {
        let ctx = Context::default();
        let mut display = NavDisplay::new("bound-expansion");
        display.transition = Some(NavTransition::Expansion.into());
        let mut host = NavExpansionHost::new(|_, _, _, _| {}, true);
        let mut nav = NavController::new(0);
        let viewport = Rect::from_min_size(pos2(0., 0.), vec2(400., 760.));
        let run = |time,
                   target_y,
                   display: &mut NavDisplay<i32>,
                   host: &mut NavExpansionHost<i32>,
                   nav: &mut NavController<i32>| {
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(viewport),
                    ..Default::default()
                },
                |ctx| {
                    let mut ui = Ui::new(
                        ctx.clone(),
                        Id::new("panel"),
                        UiBuilder::new().max_rect(viewport),
                    );
                    display.show_with_expansion(
                        &mut ui,
                        nav,
                        Color32::WHITE,
                        host,
                        |ui, key, nav| {
                            if *key != 0 {
                                return None;
                            }
                            // With expansion bound, the covered page never parallaxes.
                            assert_eq!(ui.max_rect().min, viewport.min);
                            let rect = Rect::from_min_size(pos2(55., target_y), vec2(200., 50.));
                            let (_, source) = NavTransitionSource::capture(
                                ui,
                                NavSourceShape::Circle,
                                Color32::RED,
                                |ui| {
                                    ui.painter().rect_filled(rect, 0., Color32::RED);
                                    ui.interact(rect, Id::new("source"), Sense::click())
                                },
                            );
                            if time == 0. && nav.current() == Some(&0) {
                                nav.push(1);
                                return Some(source);
                            }
                            None
                        },
                    );
                },
            );
        };
        run(0., 120., &mut display, &mut host, &mut nav);
        run(0.01, 120., &mut display, &mut host, &mut nav);
        run(0.1, 120., &mut display, &mut host, &mut nav);
        let id = display.current_id().unwrap();
        assert_eq!(host.anchors[&id].1.bounds.full.top(), 120.);
        run(0.7, 120., &mut display, &mut host, &mut nav);
        assert!(nav.pop());
        run(0.8, 240., &mut display, &mut host, &mut nav);
        run(0.9, 310., &mut display, &mut host, &mut nav);
        let anchor = host.anchors[&id].1.anchor;
        let last = host
            .lifecycle
            .return_bounds(id, anchor, true, None)
            .unwrap();
        assert_eq!(last.full.top(), 310.);
        run(1.5, 310., &mut display, &mut host, &mut nav);
        assert!(host.anchors.is_empty());
        assert!(host.lifecycle.state(id).is_none());
    }
}
