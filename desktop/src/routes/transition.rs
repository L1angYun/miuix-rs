// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Shared rendering of AppNavHost's component and settings destinations.

use super::*;
use miuix::nav::{CrossActivitySample, NavDriver};

#[cfg(test)]
mod replay_tests;

// AppContent uses NavCornerClipMode.All for CrossActivity. Both moving
// layers expose their corners, including the page revealed by a back swipe.
fn cross_activity_radius(enabled: bool, relative_depth: f32, scale: f32) -> f32 {
    if enabled && relative_depth != 0. && relative_depth.abs() < 1. {
        32. * scale
    } else {
        0.
    }
}

// The shell uses egui's layer transform for both painting and hit testing.
// It moves mesh vertices, but screen-space glass samples need the same move.
fn align_home_glass(shape: &mut egui::Shape, screen: egui::Rect, transform: TSTransform) {
    match shape {
        egui::Shape::Mesh(mesh)
            if matches!(
                mesh.texture_id,
                crate::demo::BACKDROP
                    | crate::gpu::NAV_BLUR
                    | crate::gpu::NAV_GLASS
                    | crate::gpu::SEARCH_GLASS
                    | crate::gpu::NAV_FLOATING
                    | crate::gpu::NAV_DOCKED
            ) =>
        {
            for vertex in &mut std::sync::Arc::make_mut(mesh).vertices {
                vertex.uv = ((transform * vertex.pos - screen.min) / screen.size()).to_pos2();
            }
        }
        egui::Shape::Vec(shapes) => {
            for child in shapes {
                align_home_glass(child, screen, transform);
            }
        }
        _ => {}
    }
}

pub(super) fn show_cross_activity_home(
    ctx: &Context,
    viewport: egui::Rect,
    depth: f32,
    transform: TSTransform,
    corner_clip: bool,
    squircle: bool,
    shell: impl FnOnce(),
) {
    let radius = cross_activity_radius(corner_clip, depth, transform.scaling);
    let layer = LayerId::background();
    let painter = egui::Painter::new(ctx.clone(), layer, viewport);
    // Leave the stationary backdrop and persistent rail outside this group.
    let start = if radius > 0. {
        painter.add(egui::Shape::Noop)
    } else {
        ctx.graphics_mut(|g| g.entry(layer).next_idx())
    };
    shell();
    let screen = ctx.screen_rect();
    if transform != TSTransform::IDENTITY && screen.is_positive() {
        let clip = viewport.intersect(transform.inverse() * viewport);
        ctx.graphics_mut(|graphics| {
            let list = graphics.entry(layer);
            for i in start.0..list.next_idx().0 {
                list.mutate_shape(egui::layers::ShapeIdx(i), |item| {
                    item.clip_rect = item.clip_rect.intersect(clip);
                    align_home_glass(&mut item.shape, screen, transform);
                });
            }
        });
    }
    if radius > 0. {
        // Navigation masks are in window coordinates. The shell's commands
        // stay on their original layer and render directly into the group.
        let outline = NavSourceShape::Corners([radius; 4]).outline(transform * viewport, squircle);
        crate::gpu::nav_filter(&painter, start, &outline, 1.);
    }
}

pub(crate) struct Transition<'a> {
    pub(crate) screen: egui::Rect,
    pub(crate) palette: Palette,
    pub(crate) upper_id: Option<Id>,
    pub(crate) expansion: Option<&'a NavTransitionSource>,
    pub(crate) cross: Option<CrossActivitySample>,
    pub(crate) driver: &'a NavDriver,
    pub(crate) dim: bool,
    pub(crate) corner_clip: bool,
    pub(crate) squircle: bool,
}

impl Transition<'_> {
    // The compositor transforms recorded paint commands after layout.
    // Give egui the same transform for hit testing, without transforming
    // the other page, the stationary backdrop or the navigation rail.
    fn show_moving_page<K>(
        &self,
        host: &mut Ui,
        layer: &NavLayer<'_, K>,
        transform: TSTransform,
        content: impl FnOnce(&mut Ui),
    ) {
        let surface = self.palette.page_surface;
        if !layer.interactive || !host.is_enabled() || transform == TSTransform::IDENTITY {
            layer.show(host, self.screen, surface, content);
            return;
        }
        let ctx = host.ctx().clone();
        let parent = host.layer_id();
        let hits = LayerId::new(
            parent.order,
            host.id()
                .with(("moving-page-input", parent, ctx.viewport_id())),
        );
        let outer = ctx.layer_transform_to_global(parent).unwrap_or_default();
        ctx.set_transform_layer(hits, outer * transform);
        let clip = host.clip_rect().intersect(self.screen);
        let local = clip.intersect(transform.inverse() * clip);
        if local.is_positive() {
            // rect_contains_pointer (used by wheel scrolling) also checks
            // the area stack. Register just the visible part of this page.
            egui::Area::new(hits.id)
                .order(hits.order)
                .fixed_pos(local.min)
                .default_size(local.size())
                .constrain(false)
                .fade_in(false)
                .sense(Sense::hover())
                .show(&ctx, |ui| ui.set_min_size(local.size()));
            ctx.set_sublayer(parent, hits);
        }
        // Move the paint list handles, not their contents. This keeps the
        // original group order, UVs and mask coordinates. The input layer
        // is empty again before egui applies its transforms at end of pass.
        let swap_paint = || {
            ctx.graphics_mut(|graphics| {
                let previous = std::mem::take(graphics.entry(parent));
                let other = std::mem::replace(graphics.entry(hits), previous);
                *graphics.entry(parent) = other;
            })
        };
        swap_paint();
        layer.show_on_layer(host, self.screen, surface, hits, content);
        swap_paint();
    }

    pub(crate) fn show<K>(
        &self,
        host: &mut Ui,
        lifecycle: &mut NavLifecycle,
        mut layer: NavLayer<'_, K>,
        content: impl FnOnce(&mut Ui, &NavLayer<'_, K>),
    ) {
        let screen = self.screen;
        let p = self.palette;
        let depth = self.driver.depth();
        let is_upper = Some(layer.id) == self.upper_id;
        let returning = nav_is_returning(
            layer.removing,
            self.driver.phase(),
            self.upper_id.is_some() && !is_upper,
        );
        // At rest the desktop only paints the top page, so source.frame()
        // never receives the end of a cancelled return. Retire its landing
        // decision here, also when a new push covers the original page.
        // Keep the recording itself for the next Back.
        if !is_upper && !returning {
            lifecycle.remove(layer.id);
        }
        if !self.dim {
            layer.scrim = 0.;
        }
        if let Some(source) = self.expansion.filter(|_| is_upper) {
            let live = source.live(host.ctx());
            if let Some(frame) = source.frame(
                lifecycle,
                layer.id,
                screen,
                1. + depth - layer.index as f32,
                returning,
                live.as_ref(),
            ) {
                if !frame.source_in_place()
                    && let Some(active) = &live
                {
                    active.hide(host.ctx());
                }
                let effect = NavExpansion {
                    source: live.as_ref().unwrap_or(source),
                    frame,
                    squircle: self.squircle,
                    filter: crate::gpu::nav_filter,
                };
                effect.show(&layer, host, p.page_surface, |ui| content(ui, &layer));
            }
        } else if let Some(sample) = self.cross {
            let relative_depth = depth - layer.index as f32;
            let frame = sample.frame_at_depth(relative_depth, layer.removing);
            if is_upper && self.dim {
                let amount = if p.dark { 0.8 } else { 0.2 };
                let alpha = sample.frame_at_depth(depth.fract(), false).scrim * amount;
                let alpha = (alpha * 255.).round() as u8;
                if alpha > 0 {
                    host.painter()
                        .rect_filled(screen, 0., egui::Color32::from_black_alpha(alpha));
                }
            }
            // Both close tracks finish fading well before the movement ends.
            // Keep the entry in the display for reentry, but a fully faded
            // outgoing surface has no pixels or hit targets. The predictive
            // scrim above still runs on its own clock.
            if frame.opacity <= 0. && layer.removing && !layer.interactive {
                return;
            }
            layer.translation = 0.;
            layer.opacity = 1.;
            layer.scrim = 0.;
            let start = host.painter().add(egui::Shape::Noop);
            let transform = frame.transform(screen);
            self.show_moving_page(host, &layer, transform, |ui| content(ui, &layer));
            if frame.opacity <= 0. {
                // The incoming page can already receive input during its
                // opening delay. Discard its paint without copying shared
                // glyph meshes into a transform that cannot be seen.
                crate::gpu::nav_filter(host.painter(), start, &[], 0.);
                return;
            }
            if transform != TSTransform::IDENTITY {
                // The Settings host paints Main inside the moving group.
                // transform_range moves its vertices but leaves window-space
                // material coordinates unchanged, just like a layer transform.
                if !is_upper && layer.index == 0 {
                    let window = host.ctx().screen_rect();
                    let id = host.layer_id();
                    if window.is_positive() {
                        host.ctx().graphics_mut(|graphics| {
                            let list = graphics.entry(id);
                            for i in start.0..list.next_idx().0 {
                                list.mutate_shape(egui::layers::ShapeIdx(i), |item| {
                                    align_home_glass(&mut item.shape, window, transform);
                                });
                            }
                        });
                    }
                }
                nav_transform_group(host.painter(), start, transform);
            }
            let radius = cross_activity_radius(self.corner_clip, relative_depth, frame.scale);
            let bounds = transform * screen;
            let contour;
            let corners;
            let outline: &[egui::Pos2] = if radius > 0. {
                contour = NavSourceShape::Corners([radius; 4]).outline(bounds, self.squircle);
                &contour
            } else {
                corners = [
                    bounds.left_top(),
                    bounds.right_top(),
                    bounds.right_bottom(),
                    bounds.left_bottom(),
                ];
                &corners
            };
            crate::gpu::nav_filter(host.painter(), start, outline, frame.opacity);
        } else {
            if self.expansion.is_some() {
                layer.translation = 0.;
                layer.opacity = 1.;
            }
            layer.show(host, screen, p.page_surface, |ui| content(ui, &layer));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_activity_hit_bounds_follow_the_painted_button_without_covering_the_rail() {
        use egui::{Color32, Event, Modifiers, PointerButton, Pos2, RawInput, Shape, pos2};
        for predictive in [false, true] {
            let ctx = Context::default();
            let window = Rect::from_min_size(Pos2::ZERO, vec2(640., 620.));
            let screen = Rect::from_min_max(pos2(140., 60.), pos2(580., 540.));
            let outer = if predictive {
                TSTransform::new(vec2(10., 12.), 0.95)
            } else {
                TSTransform::IDENTITY
            };
            let mut driver = NavDriver::new(1);
            driver.set_cross_activity(true);
            if predictive {
                assert!(driver.begin_back(0.));
                driver.predict_back(0.35);
                driver.release_back(0., true, 1.2);
            } else {
                driver.animate_to(0, 0.);
            }
            let t = 0.075;
            driver.advance(t);
            let sample = driver.cross_activity_sample(screen.size(), 1., t);
            let transform = sample
                .frame_at_depth(driver.depth(), false)
                .transform(screen);
            let button = Rect::from_center_size(screen.center(), Vec2::splat(24.));
            let visual = outer * (transform * button);
            let rail = pos2(screen.left() - 12., screen.center().y);
            let host_layer = LayerId::background();
            let draw = |events| {
                let mut result = (false, false, false);
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(window),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        ctx.set_transform_layer(host_layer, outer);
                        let mut host = Ui::new(
                            ctx.clone(),
                            Id::new("pane"),
                            UiBuilder::new().max_rect(window),
                        );
                        result.1 = host
                            .interact(
                                Rect::from_center_size(rail, Vec2::splat(20.)),
                                Id::new("rail-control"),
                                Sense::click(),
                            )
                            .clicked();
                        let effect = Transition {
                            screen,
                            palette: Palette::LIGHT,
                            upper_id: Some(Id::new("closing")),
                            expansion: None,
                            cross: Some(sample),
                            driver: &driver,
                            dim: true,
                            corner_clip: true,
                            squircle: true,
                        };
                        let layer = NavLayer {
                            key: &1,
                            id: Id::new("open"),
                            index: 0,
                            translation: 0.,
                            translation_y: 0.,
                            opacity: 1.,
                            scrim: 0.,
                            interactive: true,
                            resumed: false,
                            removing: false,
                        };
                        effect.show(&mut host, &mut NavLifecycle::default(), layer, |ui, _| {
                            ui.painter().rect_filled(button, 0., Color32::RED);
                            result.0 = ui
                                .interact(button, Id::new("button"), Sense::click())
                                .clicked();
                            result.2 = ui.rect_contains_pointer(button);
                            // This would overlap the rail after translation without
                            // a clip in the moving layer's own coordinate space.
                            ui.interact(
                                Rect::from_center_size(
                                    transform.inverse() * rail,
                                    Vec2::splat(20.),
                                ),
                                Id::new("edge"),
                                Sense::click(),
                            );
                        });
                    },
                );
                let painted = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Rect(r) if r.fill == Color32::RED => Some(r.rect),
                        _ => None,
                    })
                    .unwrap();
                assert!(visual.min.distance(painted.min) < 0.001);
                assert!(visual.max.distance(painted.max) < 0.001);
                result
            };
            draw(vec![]);
            let click = |pos| {
                let button = |pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                draw(vec![Event::PointerMoved(pos), button(true)]);
                draw(vec![button(false)])
            };
            assert_eq!(click(visual.center()), (true, false, true));
            assert_eq!(click(outer * rail), (false, true, false));
            assert_eq!(click(outer * button.center()), (false, false, false));
        }
    }

    #[test]
    fn home_scale_moves_backdrop_samples_but_preserves_icon_uvs() {
        use egui::{Rect, Shape, TextureId, pos2};
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(960., 640.));
        let pane = Rect::from_min_max(pos2(180., 0.), screen.max);
        let transform = miuix::nav::CrossActivityFrame {
            scale: 0.9,
            translation: vec2(-48., 6.),
            ..Default::default()
        }
        .transform(pane);
        let mut shapes = Shape::Vec(
            [
                crate::demo::BACKDROP,
                crate::gpu::NAV_BLUR,
                crate::gpu::NAV_FLOATING,
                crate::gpu::NAV_DOCKED,
                TextureId::Managed(1),
            ]
            .map(|id| {
                Shape::image(
                    id,
                    pane,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    egui::Color32::WHITE,
                )
            })
            .into(),
        );
        align_home_glass(&mut shapes, screen, transform);
        let Shape::Vec(items) = shapes else {
            unreachable!()
        };
        for shape in items {
            let Shape::Mesh(mesh) = shape else {
                panic!("expected image")
            };
            for vertex in &mesh.vertices {
                if mesh.texture_id == TextureId::Managed(1) {
                    assert_eq!(pane.min + vertex.uv.to_vec2() * pane.size(), vertex.pos);
                } else {
                    let sample = screen.min + vertex.uv.to_vec2() * screen.size();
                    assert!(sample.distance(transform * vertex.pos) < 0.001);
                }
            }
        }
    }

    #[test]
    fn cross_activity_rounds_both_moving_layers_but_neither_settled_layer() {
        let mut driver = NavDriver::new(2);
        driver.set_cross_activity(true);
        assert!(driver.begin_back(0.));
        for progress in [0.125, 0.5, 0.875] {
            driver.predict_back(progress);
            for index in [1., 2.] {
                let d = driver.depth() - index;
                assert_eq!(cross_activity_radius(true, d, 0.9375), 30.);
                assert_eq!(cross_activity_radius(false, d, 0.9375), 0.);
            }
        }
        for d in [-2., -1., 0., 1., 2.] {
            assert_eq!(cross_activity_radius(true, d, 1.), 0.);
        }
    }
}
