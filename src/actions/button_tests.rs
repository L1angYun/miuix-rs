// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Event, Frame, Modifiers, PointerButton, RawInput, Shape};

#[test]
fn a_held_overlay_stops_at_the_float_spring_visibility_threshold() {
    let mut motion = Motion::default();
    motion.position = vec2(20. / 255., 0.);
    let stiffness = folme_spring::<f32>(0.99, 0.3, None).stiffness;
    let done = |m: &Motion| indication_settled(m.position.x, m.velocity.x, 0.99, stiffness);
    for _ in 0..11 {
        motion.advance(Vec2::ZERO, 1. / 60., 0.99, stiffness);
        assert!(!done(&motion));
    }
    motion.advance(Vec2::ZERO, 1. / 60., 0.99, stiffness);
    assert!(done(&motion));
    assert!(!indication_settled(0., 1., 0.99, stiffness));
}

#[test]
fn custom_content_is_centered_and_inherits_the_local_tint_and_enabled_state() {
    for floating in [false, true] {
        let ctx = Context::default();
        Palette::LIGHT.apply(&ctx);
        for enabled in [true, false] {
            let mut painted = None;
            let _ = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let outer = ui.visuals().override_text_color;
                    let ink = if enabled {
                        Color32::GREEN
                    } else {
                        Palette::LIGHT.disabled_text
                    };
                    let body = |ui: &mut Ui| {
                        assert_eq!(ui.is_enabled(), enabled);
                        assert_eq!(ui.visuals().text_color(), ink);
                        ui.add(crate::Icon::from_painter(None, |_, rect, tint| {
                            painted = Some((rect, tint));
                        }));
                    };
                    let response = if floating {
                        ui.add_enabled(
                            enabled,
                            FloatingActionButton::custom("Save", body)
                                .content_color(Color32::GREEN),
                        )
                    } else {
                        ui.add_enabled(
                            enabled,
                            IconButton::custom("Save", body).content_color(Color32::GREEN),
                        )
                    };
                    let rect = response.rect;
                    assert_eq!(rect.size(), Vec2::splat(if floating { 60. } else { 40. }));
                    assert_eq!(response.enabled(), enabled);
                    assert_eq!(
                        painted,
                        Some((
                            Rect::from_center_size(rect.center(), Vec2::splat(24.)),
                            Some(ink)
                        ))
                    );
                    assert_eq!(ui.visuals().override_text_color, outer);
                });
            });
        }
    }
}

#[test]
fn custom_fab_clips_oversized_art_to_its_face_without_clipping_the_shadow() {
    let mut face = Rect::NOTHING;
    let out = Context::default().run(Default::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let button = FloatingActionButton::custom("Open", |ui| {
                ui.painter()
                    .rect_filled(ui.max_rect().expand(10.), 0., Color32::RED);
            })
            .min_width(84.)
            .min_height(48.)
            .corner_radius(12.)
            .shadow_elevation(8.);
            face = ui.add(button).rect;
        });
    });
    assert_eq!(face.size(), vec2(84., 48.));
    assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r)
        if r.blur_width == 20. && r.rect == face)));
    let outline = crate::geometry::squircle_points(face, 12.);
    let mut painted = false;
    for entry in out.shapes {
        let Shape::Vec(parts) = entry.shape else {
            continue;
        };
        for part in parts {
            let Shape::Mesh(mesh) = part else { continue };
            assert!(mesh.is_valid());
            for vertex in &mesh.vertices {
                painted |= vertex.color == Color32::RED;
                for (&a, &b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
                    assert!((vertex.pos - a).dot((b - a).rot90()) < 0.001);
                }
            }
        }
    }
    assert!(painted);
}

#[test]
fn hidden_and_tiny_slots_skip_content_and_preserve_sibling_ids() {
    let ctx = Context::default();
    let mut sibling = None;
    for (visible, side) in [(true, 40.), (false, 40.), (true, 3.), (true, 40.)] {
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let clip = ui.clip_rect();
                if !visible {
                    ui.set_clip_rect(Rect::from_min_size(pos2(100., 100.), Vec2::splat(20.)));
                }
                let mut called = false;
                let first = ui.add(
                    IconButton::custom("Loading", |ui| {
                        called = true;
                        ui.add(crate::InfiniteProgressIndicator::new());
                    })
                    .size(side),
                );
                assert_eq!(called, visible && side >= 4.);
                assert_eq!(first.sense.senses_click(), side >= 4.);
                ui.set_clip_rect(clip);
                let next = ui.add(IconButton::new("+", "Add"));
                if let Some(id) = sibling.replace(next.id) {
                    assert_eq!(id, next.id);
                }
            });
        });
    }
}

#[test]
fn custom_buttons_own_activation_and_report_their_accessible_name() {
    let pos = pos2(20., 20.);
    let pointer = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for floating in [false, true] {
        let ctx = Context::default();
        let draw = |events, enabled| {
            let mut clicked = false;
            let out = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let body = |ui: &mut Ui| {
                            ui.add(crate::Icon::new(Symbol::Edit));
                        };
                        let hit = if floating {
                            ui.add_enabled(enabled, FloatingActionButton::custom("Edit note", body))
                        } else {
                            ui.add_enabled(enabled, IconButton::custom("Edit note", body))
                        };
                        clicked |= hit.clicked();
                        if enabled {
                            hit.request_focus();
                        }
                    });
                },
            );
            let mut count = 0;
            for event in out.platform_output.events {
                if let egui::output::OutputEvent::Clicked(info) = event {
                    assert_eq!(info.typ, WidgetType::Button);
                    assert_eq!(info.label.as_deref(), Some("Edit note"));
                    assert!(info.enabled);
                    count += 1;
                }
            }
            assert_eq!(count, usize::from(clicked));
            clicked
        };
        draw(vec![], true);
        assert!(!draw(vec![Event::PointerMoved(pos), pointer(true)], true));
        assert!(!draw(
            vec![Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase: egui::TouchPhase::Cancel,
                pos,
                force: None,
            }],
            true
        ));
        assert!(!draw(vec![pointer(false)], true));
        assert!(draw(vec![pointer(true), pointer(false)], true));
        assert!(draw(
            vec![Event::Key {
                key: egui::Key::Space,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            true
        ));
        assert!(!draw(vec![pointer(true), pointer(false)], false));
    }
}

#[test]
fn native_horizontal_row_grows_for_the_icon_but_tiny_faces_are_inert() {
    let _ = Context::default().run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            ui.spacing_mut().interact_size.y = 18.;
            ui.horizontal(|ui| {
                let r = ui.add(IconButton::symbol(Symbol::Edit, "Edit"));
                assert_eq!(r.interact_rect.size(), Vec2::splat(40.));
            });
            for size in [0., 3., -1.] {
                let icon = ui.add(IconButton::symbol(Symbol::Edit, "Edit").size(size));
                let fab = ui.add(FloatingActionButton::new("+", "Add").size(size));
                for button in [icon, fab] {
                    assert_eq!(button.sense, Sense::hover());
                }
            }
            let small = ui.add(IconButton::new("+", "Add").min_height(3.).min_width(42.));
            assert_eq!(small.rect.size(), vec2(42., 3.));
            assert_eq!(small.sense, Sense::hover());
        });
    });
}

#[test]
fn fab_uses_a_blurred_shadow_and_honors_custom_geometry_and_transparency() {
    for (elevation, blur) in [(None, 10.), (Some(0.), 0.), (Some(8.), 20.)] {
        let out = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut fab = FloatingActionButton::symbol(Symbol::Link, "Link")
                    .min_width(84.)
                    .min_height(48.)
                    .corner_radius(12.)
                    .container_color(Color32::TRANSPARENT);
                if let Some(elevation) = elevation {
                    fab = fab.shadow_elevation(elevation);
                }
                let r = ui.add(fab);
                assert_eq!(r.interact_rect.size(), vec2(84., 48.));
            });
        });
        let shadows: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                Shape::Rect(r) if r.blur_width > 0. => Some(r),
                Shape::Circle(_) => panic!("transparent face painted a solid circle"),
                _ => None,
            })
            .collect();
        if blur == 0. {
            assert!(shadows.is_empty());
        } else {
            assert_eq!(shadows.len(), 1);
            assert_eq!(shadows[0].blur_width, blur);
            assert_eq!(shadows[0].corner_radius.nw, 12);
            assert_eq!(shadows[0].rect.size(), vec2(84., 48.));
        }
    }
}

#[test]
fn held_indication_uses_theme_ink_without_scaling_the_face_or_triggering_a_click() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        let ctx = Context::default();
        palette.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        for (held, enabled) in [(false, true), (true, true), (true, false), (false, true)] {
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let r = ui.add_enabled(
                        enabled,
                        IconButton::new("+", "Add")
                            .content_color(Color32::GREEN)
                            .hold_down(held),
                    );
                    assert!(!r.clicked());
                });
            });
            let faces: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|entry| match &entry.shape {
                    Shape::Circle(c) => Some((c.radius, c.fill)),
                    _ => None,
                })
                .collect();
            if held && enabled {
                assert_eq!(
                    faces,
                    [(20., palette.on_background.gamma_multiply(20. / 255.))]
                );
            } else {
                assert!(faces.is_empty());
            }
        }
    }
}

#[test]
fn indication_uses_linear_background_luminance_and_keeps_focus_across_holds() {
    let mut colors = crate::Colors::fixed(false);
    colors.background = Color32::from_gray(187);
    colors.on_background = Color32::from_rgba_unmultiplied(40, 180, 240, 180);
    let dark = MiuixIndication::from_colors(colors);
    assert_eq!(
        dark.alpha([true, false, true, true]),
        36. / 255. + 0.06 + 0.12
    );
    let light = MiuixIndication::from_palette(Palette {
        surface: Color32::from_gray(188),
        ..Palette::DARK
    });
    assert_eq!(
        light.alpha([true, false, true, true]),
        20. / 255. + 0.08 + 0.08
    );

    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let holds = crate::press_feedback::HoldDownState::default();
    let frame = |alpha| {
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                colors.scope(ui, |ui| {
                    let (_, hit) = ui.allocate_exact_size(vec2(60., 40.), Sense::click());
                    hit.request_focus();
                    let tint = Indication::overlay(ui, &hit, holds.is_held(), Palette::of(ui));
                    assert_eq!(tint, colors.on_background.gamma_multiply(alpha));
                });
            });
        });
    };
    let menu = holds.hold();
    let nested = holds.hold();
    frame(20. / 255. + 0.12);
    drop(menu);
    frame(20. / 255. + 0.12);
    drop(nested);
    frame(0.12);
}

#[test]
fn custom_indication_combines_hover_and_focus_but_hold_replaces_press() {
    let style = MiuixIndication {
        color: Color32::RED,
        press_alpha: 0.75,
        hover_alpha: 0.25,
        focus_alpha: 0.125,
    };
    assert_eq!(style.alpha([true, false, true, true]), 1.);
    assert_eq!(style.alpha([true, true, true, false]), 0.25 + 20. / 255.);
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let (_, hit) = ui.allocate_exact_size(vec2(60., 40.), Sense::click());
            assert_eq!(
                style.overlay(ui, &hit, true),
                Color32::RED.gamma_multiply(20. / 255.)
            );
        });
    });
}

#[test]
fn ordinary_cards_use_themed_hold_and_release_tints() {
    let ctx = Context::default();
    Palette::DARK.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    let pos = pos2(20., 20.);
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let frame = |time, events, held| {
        let out = ctx.run(
            RawInput {
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    crate::Card::new()
                        .clickable(true)
                        .show_indication(true)
                        .hold_down(held)
                        .show(ui, |ui| {
                            ui.allocate_space(vec2(80., 60.));
                        });
                });
            },
        );
        out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Vec(layers) => match layers.as_slice() {
                [_, Shape::Path(tint)] => Some(tint.fill),
                _ => None,
            },
            _ => None,
        })
    };
    let held = Some(Palette::DARK.on_background.gamma_multiply(20. / 255.));
    let pressed = Some(Palette::DARK.on_background.gamma_multiply(36. / 255.));
    assert_eq!(frame(0., vec![], true), held);
    let _ = frame(0.1, vec![Event::PointerMoved(pos), button(true)], false);
    assert_eq!(
        frame(0.2, vec![button(false), Event::PointerGone], false),
        pressed
    );
    assert_eq!(frame(0.3, vec![], true), held);
    assert_eq!(frame(0.35, vec![], false), pressed);
    assert_eq!(frame(0.41, vec![], false), None);
}

#[test]
fn press_survives_release_for_200_ms_but_external_hold_takes_precedence() {
    let ctx = Context::default();
    Palette::DARK.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    let pos = pos2(20., 20.);
    let click = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let frame = |time, events, held| {
        let mut result = None;
        let out = ctx.run(
            RawInput {
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let r = ui.add(IconButton::symbol(Symbol::Edit, "Edit").hold_down(held));
                    let state = ui.data(|d| d.get_temp::<Indication>(r.id.with("icon.indication")));
                    result = Some((r.clicked(), state.map(|s| s.motion.position.x)));
                });
            },
        );
        let (clicked, alpha) = result.unwrap();
        // Idle buttons should neither retain motion nor paint a tint.
        let painted = out.shapes.iter().find_map(|entry| match &entry.shape {
            Shape::Circle(c) if c.radius == 20. => Some(c.fill),
            _ => None,
        });
        assert_eq!(
            painted,
            alpha.map(|a| Palette::DARK.on_background.gamma_multiply(a))
        );
        (clicked, alpha)
    };
    let press = Some(36. / 255.);
    assert_eq!(frame(0., vec![], false), (false, None));
    assert!(
        frame(0.1, vec![Event::PointerMoved(pos), click(true)], false)
            .1
            .is_some()
    );
    assert!(frame(0.2, vec![click(false)], false).0);
    assert_eq!(
        frame(0.3, vec![Event::PointerMoved(pos2(80., 80.))], false),
        (false, press)
    );
    assert_eq!(frame(0.35, vec![], true), (false, Some(20. / 255.)));
    assert_eq!(frame(0.39, vec![], false), (false, press));
    assert_eq!(frame(0.41, vec![], false), (false, None));

    // A touch backend can remove the pointer in the release batch. Only
    // the hover contribution disappears. The release hold still runs.
    assert!(
        frame(0.5, vec![Event::PointerMoved(pos), click(true)], false)
            .1
            .is_some()
    );
    assert_eq!(
        frame(0.55, vec![click(false), Event::PointerGone], false),
        (true, press)
    );
    assert_eq!(frame(0.65, vec![], false), (false, press));
    assert_eq!(frame(0.76, vec![], false), (false, None));

    // A stationary press can outlive egui's click candidate. Only the tint
    // survives the release. The move after it removes the hover contribution.
    ctx.options_mut(|o| o.input_options.max_click_duration = 0.5);
    let down = || vec![Event::PointerMoved(pos), click(true)];
    let away = Event::PointerMoved(pos2(80., 80.));
    frame(0.8, down(), false);
    frame(1.4, vec![], false);
    assert_eq!(
        frame(1.45, vec![click(false), away.clone()], false),
        (false, press)
    );
    assert_eq!(frame(1.64, vec![], false), (false, press));
    assert_eq!(frame(1.66, vec![], false), (false, None));

    // Moving out before the up, or cancelling at the up, cancels the hold.
    frame(1.7, down(), false);
    frame(2.3, vec![], false);
    assert_eq!(
        frame(2.35, vec![away.clone(), click(false), away], false),
        (false, None)
    );
    frame(2.4, down(), false);
    frame(3., vec![], false);
    let cancel = Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase: egui::TouchPhase::Cancel,
        pos,
        force: None,
    };
    assert_eq!(
        frame(3.05, vec![cancel, click(false), Event::PointerGone], false),
        (false, None)
    );

    // Re-entry alone cannot recapture a press. A backend may deliver
    // the corresponding button-up only after the pointer has returned.
    for (time, lost) in [
        (3.1, Event::PointerMoved(pos2(80., 80.))),
        (4.1, Event::PointerGone),
        (5.1, Event::WindowFocused(false)),
    ] {
        frame(time, down(), false);
        frame(time + 0.6, vec![], false);
        frame(time + 0.65, vec![lost], false);
        frame(time + 0.7, vec![Event::PointerMoved(pos)], false);
        assert_eq!(
            frame(time + 0.75, vec![click(false), Event::PointerGone], false),
            (false, None)
        );
    }

    // Desktop touch end sends the up before PointerGone. A cancellation
    // can precede a synthesized up by a separate frame.
    let touch = |phase| Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(2),
        phase,
        pos,
        force: None,
    };
    for (time, cancelled) in [(6.1, true), (7.1, false)] {
        let mut events = vec![touch(egui::TouchPhase::Start)];
        events.extend(down());
        frame(time, events, false);
        frame(time + 0.6, vec![], false);
        let mut up = vec![click(false), Event::PointerGone];
        if cancelled {
            frame(time + 0.65, vec![touch(egui::TouchPhase::Cancel)], false);
        } else {
            up.insert(0, touch(egui::TouchPhase::End));
        }
        let expected = if cancelled { None } else { press };
        assert_eq!(frame(time + 0.7, up, false), (false, expected));
        assert_eq!(frame(time + 0.89, vec![], false), (false, expected));
        assert_eq!(frame(time + 0.91, vec![], false), (false, None));
    }
}

#[test]
fn hover_spring_settles_and_a_canceled_drag_has_no_release_hold() {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let pos = pos2(20., 20.);
    let outside = pos2(80., 80.);
    let frame = |events| {
        let mut result = None;
        let _ = ctx.run(
            RawInput {
                time: Some(ctx.cumulative_frame_nr() as f64 / 60.),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let r = ui.add(IconButton::symbol(Symbol::Edit, "Edit"));
                    assert!(!r.clicked());
                    result =
                        Some(ui.data(|d| d.get_temp::<Indication>(r.id.with("icon.indication"))));
                });
            },
        );
        let state = result.unwrap();
        if let Some(s) = state {
            assert!(s.motion.position.is_finite() && s.motion.velocity.is_finite());
        }
        state
    };
    assert!(frame(vec![]).is_none());
    let first = frame(vec![Event::PointerMoved(pos)])
        .unwrap()
        .motion
        .position
        .x;
    assert!(first > 0. && first < 0.08);
    for _ in 0..50 {
        assert!(frame(vec![]).is_some());
    }
    assert_eq!(frame(vec![]).unwrap().motion.position.x, 0.08);
    let event = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    assert!(frame(vec![event(pos, true)]).unwrap().active[0]);
    assert!(frame(vec![Event::PointerMoved(outside)]).is_some());
    let released = frame(vec![event(outside, false)]).unwrap();
    assert!(!released.active[0] && released.release.is_none());
    assert!(released.motion.position.x > 0.);
    // Cancelling starts the exit spring. Reclaim its state only after rest.
    for _ in 0..60 {
        let _ = frame(vec![]);
    }
    assert!(frame(vec![]).is_none());
}

#[test]
fn cancelled_icon_and_floating_presses_neither_click_nor_start_a_release_hold() {
    let pos = pos2(20., 20.);
    let press = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let cancel = || Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase: egui::TouchPhase::Cancel,
        pos,
        force: None,
    };
    for floating in [false, true] {
        let ctx = Context::default();
        let frame = |events, enabled| {
            let mut result = None;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let r = if floating {
                            ui.add_enabled(enabled, FloatingActionButton::new("+", "Add"))
                        } else {
                            ui.add_enabled(enabled, IconButton::symbol(Symbol::Edit, "Edit"))
                        };
                        let state =
                            ui.data(|d| d.get_temp::<Indication>(r.id.with("icon.indication")));
                        result = Some((
                            r.clicked(),
                            state.is_some_and(|s| s.active[0] || s.release.is_some()),
                        ));
                    });
                },
            );
            result.unwrap()
        };
        let down = || frame(vec![Event::PointerMoved(pos), press(true)], true);
        frame(vec![], true);
        assert_eq!(down(), (false, true));
        assert_eq!(frame(vec![cancel()], true), (false, false));
        assert_eq!(frame(vec![press(false)], true), (false, false));
        assert_eq!(down(), (false, true));
        assert_eq!(frame(vec![cancel(), press(false)], true), (false, false));
        assert_eq!(down(), (false, true));
        assert_eq!(frame(vec![], false), (false, false));
        assert_eq!(frame(vec![press(false)], true), (false, false));
        assert_eq!(frame(vec![press(true), press(false)], true), (true, true));
    }
}
