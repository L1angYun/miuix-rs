// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassNavigationBarLayout.kt.

use super::{Bar, GlassBarFilter, Motion, NavigationBackdrop, NavigationLayer};
use egui::{Id, Rect, Sense, TextureId, Ui, UiBuilder, Vec2, vec2};

/// Size and animate a glass navigation capsule and its independent end action.
/// Supply the full measured action size even while hiding it. Each callback
/// receives a child UI at the unscaled size and the button can finish its exit
/// without storing a closure across frames.
#[derive(Clone, Copy)]
pub struct GlassNavigationLayout {
    id: Id,
    size: Vec2,
    gap: f32,
    limit: f32,
    texture: Option<NavigationBackdrop>,
    filter: Option<GlassBarFilter>,
}

struct Layout {
    bar: Rect,
    action: Rect,
    progress: f32,
}

impl GlassNavigationLayout {
    pub fn new(id: impl std::hash::Hash, action_size: Vec2) -> Self {
        Self {
            id: Id::new(id),
            size: action_size.max(Vec2::ZERO),
            gap: 12.,
            limit: f32::INFINITY,
            texture: None,
            filter: None,
        }
    }

    /// Limit the capsule only. The group stays centered in its parent.
    pub fn capsule_max_width(mut self, width: f32) -> Self {
        self.limit = width.max(0.);
        self
    }

    pub fn spacing(mut self, points: f32) -> Self {
        self.gap = points.max(0.);
        self
    }

    /// Keep samples attached to the screen as the action scales.
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.texture = Some(NavigationBackdrop::Screen(texture));
        self
    }

    /// Sample the action's full-size surface at its displayed top-left,
    /// then scale it with the action as in Miuix's LayerBackdrop. Use
    /// [Self::backdrop_texture] for screen-locked sampling instead.
    pub fn layer_backdrop_texture(mut self, texture: TextureId) -> Self {
        self.texture = Some(NavigationBackdrop::Layer(texture));
        self
    }

    /// Apply the host's isolated opacity and blur pass to the action.
    pub fn foreground_filter(mut self, filter: GlassBarFilter) -> Self {
        self.filter = Some(filter);
        self
    }

    fn measure(self, rect: Rect, density: f32, rtl: bool, fraction: f32) -> Layout {
        // Match Compose integer constraints. The two changing dimensions
        // truncate independently, including at fractional pixel densities.
        let width = (rect.width().max(0.) * density).round();
        let height = (rect.height().max(0.) * density).round();
        let ax = (self.size.x * density).round().min(width);
        let ay = (self.size.y * density).round().min(height);
        let spacing = self.gap * density;
        let fraction = fraction.clamp(0., 1.);
        let reserved = (ax * fraction).floor();
        let gap = (spacing * fraction).floor().min(width - reserved);
        let limit = (self.limit * density).round();
        let capsule = limit.min(width - reserved - gap);
        let start = ((width - capsule - gap - reserved) * 0.5).floor();
        let full_gap = spacing.floor().min(width - ax);
        let full_group = (limit + ax + full_gap).min(width);
        let end = ((width + full_group) * 0.5).floor();
        let clearance = end - (start + capsule) - ax * 0.5;
        let reach = ax * 0.5 + full_gap;
        let progress = if reach > 0. && ax > 0. && ay > 0. {
            (clearance / reach).clamp(0., fraction)
        } else {
            0.
        };
        let place = |x: f32, w: f32, h: f32| {
            let left = if rtl { width - x - w } else { x };
            let at = vec2(left, ((height - h) * 0.5).floor());
            Rect::from_min_size(rect.min + at / density, vec2(w, h) / density)
        };
        Layout {
            bar: place(start, capsule, height),
            action: place(end - ax, ax, ay),
            progress,
        }
    }

    /// Retain the last supplied action and its measured size until the exit
    /// spring settles. The value identifies the action, so a press cannot
    /// carry across a replacement. Prefer a small stable key such as an enum.
    /// Read theme colors and other live state from the rendering callback.
    pub fn show_retained_at<T: std::hash::Hash + Send + Sync + 'static, R, A>(
        mut self,
        ui: &mut Ui,
        rect: Rect,
        action: Option<T>,
        capsule: impl FnOnce(&mut Ui) -> R,
        render: impl FnOnce(&mut Ui, &T) -> A,
    ) -> (R, Option<A>) {
        use std::sync::Arc;
        let id = ui.id().with(("glass_navigation_layout", self.id));
        let motion = Motion::sample(ui, id, Bar::Navigation, action.is_some(), 0.);
        let key = id.with("trailing_action");
        let retained = ui.data_mut(|d| {
            if let Some(value) = action {
                let item = (Arc::new(value), self.size);
                d.insert_temp(key, item.clone());
                Some(item)
            } else if motion.opacity > 0. {
                d.get_temp::<(Arc<T>, Vec2)>(key)
            } else {
                d.remove::<(Arc<T>, Vec2)>(key);
                None
            }
        });
        self.size = retained.as_ref().map_or(Vec2::ZERO, |(_, size)| *size);
        let action_id = retained.as_ref().map_or(id, |(value, _)| id.with(value));
        let (bar, button) = self.present(ui, rect, (id, action_id, motion), capsule, |child| {
            retained.as_ref().map(|(value, _)| render(child, value))
        });
        (bar, button.flatten())
    }

    /// Paint in a reserved rectangle. The capsule should fill its child UI
    /// without horizontal margins or bottom insets. The action paints during
    /// exit, but cannot receive focus or return an activation.
    pub fn show_at<R, A>(
        self,
        ui: &mut Ui,
        rect: Rect,
        show_action: bool,
        capsule: impl FnOnce(&mut Ui) -> R,
        action: impl FnOnce(&mut Ui) -> A,
    ) -> (R, Option<A>) {
        let id = ui.id().with(("glass_navigation_layout", self.id));
        let motion = Motion::sample(ui, id, Bar::Navigation, show_action, 0.);
        self.present(ui, rect, (id, id, motion), capsule, action)
    }

    fn present<R, A>(
        self,
        ui: &mut Ui,
        rect: Rect,
        state: (Id, Id, Motion),
        capsule: impl FnOnce(&mut Ui) -> R,
        action: impl FnOnce(&mut Ui) -> A,
    ) -> (R, Option<A>) {
        let (id, action_id, mut motion) = state;
        let show_action = motion.visible;
        let layout = self.measure(
            rect,
            ui.pixels_per_point(),
            crate::controls::reading_rtl(ui),
            motion.opacity,
        );
        let mut bar = ui.new_child(
            UiBuilder::new()
                .id_salt(id.with("capsule"))
                .max_rect(layout.bar),
        );
        let result = capsule(&mut bar);
        let fraction = layout.progress;
        if fraction <= 0. {
            ui.skip_ahead_auto_ids(1);
            return (result, None);
        }
        let full = layout.action;
        let scaled = Rect::from_center_size(full.center(), full.size() * fraction);
        if !show_action {
            ui.interact(scaled, id.with("exit"), Sense::CLICK | Sense::DRAG);
        }
        motion.opacity = fraction;
        let button = NavigationLayer {
            rect: full,
            texture: self.texture,
            filter: self.filter,
            scale: fraction,
        }
        .paint(ui, action_id, motion, |child| {
            let enabled = child.is_enabled();
            // Constrain pointer targets even when a child opts into an expanded
            // touch area. Restore the inherited paint clip for shadows, while
            // preserving explicitly smaller clips chosen by the action itself.
            let inherited = child.clip_rect();
            child.shrink_clip_rect(full);
            let input_clip = child.clip_rect();
            let layer = child.layer_id();
            let start = child.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
            let button = action(child);
            if inherited != input_clip {
                child.ctx().graphics_mut(|g| {
                    let list = g.entry(layer);
                    for i in start..list.next_idx().0 {
                        list.mutate_shape(egui::layers::ShapeIdx(i), |s| {
                            if s.clip_rect == input_clip {
                                s.clip_rect = inherited;
                            }
                        });
                    }
                });
            }
            (show_action && enabled).then_some(button)
        });
        (result, button)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Frame, Pos2, RawInput};

    fn group() -> GlassNavigationLayout {
        GlassNavigationLayout::new("test", Vec2::splat(54.)).capsule_max_width(344.)
    }

    #[test]
    fn the_action_layer_uses_its_moving_origin_and_full_source_span() {
        let ctx = Context::default();
        let texture = TextureId::User(818);
        let screen = Rect::from_min_size(egui::pos2(3., 7.), vec2(400., 200.));
        let panel = Rect::from_min_size(egui::pos2(28., 28.), vec2(300., 54.));
        let sample = |time, visible| {
            let out = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        group().layer_backdrop_texture(texture).show_at(
                            ui,
                            panel,
                            visible,
                            |_| {},
                            |ui| {
                                let uv = Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.));
                                ui.painter().image(
                                    texture,
                                    ui.max_rect(),
                                    uv,
                                    egui::Color32::WHITE,
                                );
                            },
                        );
                    });
                },
            );
            ctx.tessellate(out.shapes, out.pixels_per_point)
                .into_iter()
                .find_map(|job| match job.primitive {
                    egui::epaint::Primitive::Mesh(m) if m.texture_id == texture => Some(m),
                    _ => None,
                })
                .expect("retained trailing texture")
        };
        let full = sample(0., true).calc_bounds();
        sample(0.01, false);
        let mesh = sample(0.06, false);
        let scaled = mesh.calc_bounds();
        assert!(scaled.width() > 0. && scaled.width() < full.width());
        assert!(scaled.center().distance(full.center()) < 0.001);
        for v in mesh.vertices {
            let source = screen.min + v.uv.to_vec2() * screen.size();
            let local = (v.pos - scaled.min) / scaled.size();
            let expected = scaled.min + local * full.size();
            assert!(source.distance(expected) < 0.001);
        }
    }

    #[test]
    fn retained_action_keeps_its_ink_and_backdrop_until_the_layer_fades() {
        use egui::{Color32, epaint::Primitive};
        let ctx = Context::default();
        crate::Palette::LIGHT.apply(&ctx);
        let texture = TextureId::User(91);
        let draw = |time, visible: bool, disabled: bool| {
            let mut ink = None;
            let output = ctx.run(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        if disabled {
                            ui.disable();
                        }
                        let (_, result) = group()
                            .backdrop_texture(texture)
                            .foreground_filter(|_, _, _, _| {})
                            .show_retained_at(
                                ui,
                                Rect::from_min_size(Pos2::ZERO, vec2(300., 54.)),
                                visible.then_some(1u8),
                                |_| {},
                                |ui, _| {
                                    let response = ui.add(
                                        crate::GlassIconButton::custom("Search", |ui| {
                                            ink = ui.visuals().override_text_color;
                                        })
                                        .size(54.)
                                        .content_color(Color32::GREEN)
                                        .backdrop_texture(texture),
                                    );
                                    assert_eq!(response.enabled(), visible && !disabled);
                                },
                            );
                        assert_eq!(result.is_some(), visible && !disabled);
                    });
                },
            );
            let alpha = ctx
                .tessellate(output.shapes, output.pixels_per_point)
                .into_iter()
                .filter_map(|job| match job.primitive {
                    Primitive::Mesh(mesh) if mesh.texture_id == texture => {
                        mesh.vertices.iter().map(|v| v.color.a()).max()
                    }
                    _ => None,
                })
                .max();
            (ink, alpha)
        };
        let regular = (Some(Color32::GREEN), Some(255));
        assert_eq!(draw(0., true, false), regular);
        assert_eq!(draw(0.01, false, false), regular);
        assert_eq!(draw(0.05, false, false), regular);
        let (ink, alpha) = draw(0.06, false, true);
        assert_eq!(ink, Some(crate::Palette::LIGHT.disabled_text));
        assert!(alpha.is_some_and(|a| a < 255));
        assert_eq!(draw(1., false, false), (None, None));
    }

    #[test]
    fn action_keeps_its_center_and_only_exposes_clear_space_during_exit() {
        let panel = Rect::from_min_size(Pos2::ZERO, vec2(300., 54.));
        let full = group().measure(panel, 1., false, 1.);
        assert_eq!(full.bar.width(), 234.);
        assert_eq!(full.action.left(), 246.);
        assert_eq!(full.progress, 1.);
        let half = group().measure(panel, 1., false, 0.5);
        assert_eq!(half.bar.width(), 267.);
        assert_eq!(half.action, full.action);
        assert!((half.progress - 6. / 39.).abs() < 0.0001);
        let hidden = group().measure(panel, 1., false, 0.25);
        assert_eq!(hidden.progress, 0.);
        assert_eq!(hidden.bar.width(), 284.);
        assert_eq!(group().measure(panel, 1., false, 0.).bar, panel);
    }

    #[test]
    fn constrained_row_mirrors_and_centers_in_physical_pixels() {
        for density in [1., 1.25, 1.75, 2.] {
            for width in [40., 60., 277., 371., 410., 421., 801.] {
                let rect = Rect::from_min_size(Pos2::new(10., 15.), vec2(width, 54.));
                let measured = (width * density).round() / density;
                let mut previous = f32::INFINITY;
                for step in 0..=100 {
                    let fraction = step as f32 / 100.;
                    let a = group().measure(rect, density, false, fraction);
                    let b = group().measure(rect, density, true, fraction);
                    assert_eq!(a.progress, b.progress);
                    assert!(a.progress >= 0. && a.progress <= fraction);
                    assert!(a.bar.width() >= 0. && a.bar.width() <= previous + 0.001);
                    assert!(a.bar.width() <= 344. + 0.5 / density);
                    previous = a.bar.width();
                    for (left, right) in [(a.bar, b.bar), (a.action, b.action)] {
                        assert!(
                            (left.left() + right.right() - 2. * rect.left() - measured).abs()
                                < 0.001
                        );
                    }
                    if a.progress > 0. {
                        assert!(
                            a.action.center().x - a.action.width() * a.progress / 2.
                                >= a.bar.right() - 0.001
                        );
                    }
                }
            }
        }
    }

    fn render(ctx: &Context, now: f64, visible: bool) -> (f32, Option<bool>, Option<bool>) {
        let mut frame = (0., None, None);
        let _ = ctx.run(
            RawInput {
                time: Some(now),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let rect = Rect::from_min_size(Pos2::ZERO, vec2(300., 54.));
                    let mut enabled = None;
                    let (width, result) = group().show_at(
                        ui,
                        rect,
                        visible,
                        |bar| bar.available_width(),
                        |button| {
                            enabled = Some(button.is_enabled());
                            true
                        },
                    );
                    frame = (width, enabled, result);
                });
            },
        );
        frame
    }

    #[test]
    fn the_trailing_slot_follows_the_same_reading_direction_as_the_capsule() {
        use egui::{Align, Layout};
        for rtl in [false, true] {
            // A row can pack its children against the ambient direction.
            let horizontal = if rtl {
                Layout::left_to_right(Align::Min)
            } else {
                Layout::right_to_left(Align::Min)
            };
            let vertical = Layout::top_down(if rtl { Align::Min } else { Align::Max });
            for packing in [horizontal, vertical] {
                let ctx = Context::default();
                let panel = Rect::from_min_size(Pos2::ZERO, vec2(300., 54.));
                for (time, visible) in [(0., true), (0.01, false), (0.05, false), (0.05, true)] {
                    let _ = ctx.run(
                        RawInput {
                            time: Some(time),
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                                let mut parent = ui.new_child(
                                    UiBuilder::new()
                                        .max_rect(panel)
                                        .layout(packing)
                                        .ui_stack_info(crate::menus::direction_info(rtl)),
                                );
                                let mut action = None;
                                let (bar, result) = group().show_at(
                                    &mut parent,
                                    panel,
                                    visible,
                                    |bar| bar.max_rect(),
                                    |button| action = Some(button.max_rect()),
                                );
                                assert_eq!(result.is_some(), visible);
                                let button = action.unwrap();
                                assert_eq!(button.center().x, if rtl { 27. } else { 273. });
                                assert_eq!(
                                    if rtl { bar.right() } else { bar.left() },
                                    if rtl { 300. } else { 0. }
                                );
                                assert_eq!(button.center().y, bar.center().y);
                            });
                        },
                    );
                }
            }
        }
    }

    #[test]
    fn retained_action_cannot_fire_and_reverses_without_a_position_jump() {
        let ctx = Context::default();
        assert_eq!(render(&ctx, 0., true), (234., Some(true), Some(true)));
        assert_eq!(render(&ctx, 0.01, false), (234., Some(false), None));
        let (width, enabled, result) = render(&ctx, 0.05, false);
        assert!(width > 234. && width < 300.);
        assert_eq!((enabled, result), (Some(false), None));
        assert_eq!(render(&ctx, 0.05, true), (width, Some(true), Some(true)));
        assert_eq!(render(&ctx, 1., true), (234., Some(true), Some(true)));
        render(&ctx, 1.01, false);
        assert_eq!(render(&ctx, 2., false), (300., None, None));
    }

    #[test]
    fn the_scaling_action_cannot_steal_a_tap_from_the_visible_capsule() {
        use egui::{Event, PointerButton, pos2};
        for x in [255., 268., 273.] {
            let ctx = Context::default();
            let run = |time, visible, pressed: Option<bool>| {
                let mut result = (false, None);
                let pos = pos2(x, 27.);
                let events = pressed.map_or_else(Vec::new, |pressed| {
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ]
                });
                let _ = ctx.run(
                    RawInput {
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            let rect = Rect::from_min_size(Pos2::ZERO, vec2(300., 54.));
                            let hit = |ui: &mut Ui| {
                                ui.interact(ui.max_rect(), ui.id().with("hit"), Sense::click())
                                    .clicked()
                            };
                            result = group().show_at(ui, rect, visible, hit, |ui| {
                                ui.interact(
                                    ui.max_rect().expand(32.),
                                    ui.id().with("hit"),
                                    Sense::click(),
                                )
                                .clicked()
                            });
                        });
                    },
                );
                result
            };
            run(0., false, None);
            run(0.01, true, None);
            // At 80 ms roughly half of the action width is reserved.
            run(0.09, true, None);
            run(0.09, true, Some(true));
            assert_eq!(
                run(0.09, true, Some(false)),
                (x != 273., Some(x == 273.)),
                "x={x}"
            );
        }
    }

    fn action_frame(
        ctx: &Context,
        t: f64,
        choice: Option<u8>,
        events: Vec<egui::Event>,
    ) -> (Option<(u8, f32)>, Option<bool>, bool) {
        let mut painted = None;
        let mut button = None;
        let mut next = false;
        let _ = ctx.run(
            RawInput {
                time: Some(t),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let rect = Rect::from_min_size(Pos2::ZERO, vec2(300., 54.));
                    let size = if choice.is_none() {
                        Vec2::ZERO
                    } else {
                        Vec2::splat(54.)
                    };
                    let (_, result) = GlassNavigationLayout::new("test", size).show_retained_at(
                        ui,
                        rect,
                        choice,
                        |_| {},
                        |ui, code| {
                            painted = Some((*code, ui.max_rect().width()));
                            ui.interact(ui.max_rect(), ui.id().with("hit"), Sense::click())
                                .clicked()
                        },
                    );
                    button = result;
                    let after = rect.translate(vec2(0., 60.));
                    next = ui
                        .interact(after, Id::new("next"), Sense::click())
                        .has_focus();
                });
            },
        );
        (painted, button, next)
    }

    #[test]
    fn replacing_a_pressed_action_does_not_activate_its_successor() {
        use egui::{Event, PointerButton, pos2};
        let ctx = Context::default();
        let touch = |pressed| {
            let pos = pos2(273., 27.);
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        action_frame(&ctx, 0., Some(1), vec![]);
        action_frame(&ctx, 0.1, Some(1), touch(true));
        assert_eq!(
            action_frame(&ctx, 0.2, Some(2), touch(false)).1,
            Some(false)
        );
        action_frame(&ctx, 0.3, Some(2), touch(true));
        assert_eq!(action_frame(&ctx, 0.4, Some(2), touch(false)).1, Some(true));
    }

    #[test]
    fn retained_content_uses_its_original_size_and_does_not_trap_tab() {
        use egui::{Event, Key};
        let ctx = Context::default();
        action_frame(&ctx, 0., Some(3), vec![]);
        action_frame(&ctx, 0.01, None, vec![]);
        let key = Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let (painted, button, next) = action_frame(&ctx, 0.03, None, vec![key]);
        assert_eq!(painted, Some((3, 54.)));
        assert_eq!(button, None);
        assert!(next, "tab must skip the exiting input barrier");
        assert_eq!(action_frame(&ctx, 1., None, vec![]).0, None);
    }

    #[test]
    fn reduced_motion_collapses_the_reserved_width_immediately() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        assert_eq!(render(&ctx, 0., false), (300., None, None));
        assert_eq!(render(&ctx, 0.01, true), (234., Some(true), Some(true)));
        assert_eq!(render(&ctx, 0.02, false), (300., None, None));
    }
}
