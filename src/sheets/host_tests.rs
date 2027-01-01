// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{GlassBottomSheet, take_window_popup};
use egui::{CentralPanel, Event, Key, Modifiers, RawInput, pos2};

fn input(width: f32, key: Option<Key>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(6., 9.), vec2(width, 720.))),
        events: key
            .into_iter()
            .flat_map(|key| {
                [true, false].map(move |pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn both_surfaces_center_on_the_first_pass_after_resizing() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        for width in [960., 960., 304., 420., 900.] {
            let mut panel = None;
            let raw = input(width, None);
            let screen = raw.screen_rect.unwrap();
            let _ = ctx.run(raw, |ctx| {
                let gutter = vec2(12., 0.);
                panel = if glass {
                    GlassBottomSheet::new("glass")
                        .outside_margin(gutter)
                        .show(ctx, &mut open, |ui| ui.add_space(180.))
                        .rect
                } else {
                    BottomSheet::new("ordinary")
                        .window(true)
                        .outside_margin(gutter)
                        .show(ctx, &mut open, |ui| ui.add_space(180.))
                        .rect
                };
            });
            let rect = panel.unwrap();
            assert_eq!(rect.width(), width.min(640.) - 24.);
            assert_eq!(rect.center().x, screen.center().x);
            assert_eq!(take_window_popup(&ctx), !glass);
        }
    }
}

#[test]
fn cancelled_drag_does_not_dismiss_the_window_or_leave_the_sheet_offset() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = true;
    let mut frame = |events| {
        let mut raw = input(420., None);
        raw.events = events;
        let mut panel = None;
        let _ = ctx.run(raw, |ctx| {
            let sheet = BottomSheet::new("cancel")
                .window(true)
                .show(ctx, &mut open, |ui| ui.add_space(320.));
            assert!(!sheet.dismiss_requested && !sheet.finished && open);
            panel = sheet.rect;
        });
        assert!(take_window_popup(&ctx));
        panel.unwrap()
    };
    frame(vec![]);
    let resting = frame(vec![]);
    let start = resting.center_top() + vec2(0., 12.);
    let end = start + vec2(0., 180.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        modifiers: Modifiers::NONE,
        button: egui::PointerButton::Primary,
    };
    frame(vec![Event::PointerMoved(start), button(start, true)]);
    let pulled = frame(vec![Event::PointerMoved(end)]);
    assert_eq!(pulled.top() - resting.top(), 180.);
    let cancelled = frame(vec![
        Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase: egui::TouchPhase::Cancel,
            pos: end,
            force: None,
        },
        button(end, false),
        Event::PointerGone,
    ]);
    assert_eq!(cancelled, resting);
    assert_eq!(frame(vec![]), resting);
}

#[test]
fn a_sizing_pass_cannot_reset_a_restarted_preview_before_cancellation() {
    for keyboard in [false, true] {
        let ctx = Context::default();
        ctx.options_mut(|o| o.max_passes = 2.try_into().unwrap());
        ctx.style_mut(|s| s.animation_time = 0.);
        let key = BottomSheet::new("repeat").id.with("motion");
        let state = || ctx.data(|d| d.get_temp::<State>(key));
        let mut open = true;
        let mut draw = |ms: i32, progress, mut raw: RawInput| {
            raw.time = Some(1. + f64::from(ms) / 1000.);
            let mut response = None;
            let mut passes = 0;
            let _ = ctx.run(raw, |ctx| {
                passes += 1;
                if open {
                    CentralPanel::default().show(ctx, |ui| ui.label("Page"));
                }
                // The host drains each preview sample once. Measuring the
                // resized sheet again must not synthesize a cancellation.
                let sample = if ctx.current_pass_index() == 0 {
                    if progress > 0. {
                        ctx.request_discard("Measure page");
                    }
                    progress
                } else {
                    0.
                };
                response = Some(BottomSheet::new("repeat").back_progress(sample).show(
                    ctx,
                    &mut open,
                    |ui| ui.add_space(if ms < 180 { 220. } else { 300. }),
                ));
            });
            if progress > 0. {
                assert_eq!(passes, 2);
            }
            response.unwrap()
        };
        let idle = || input(420., None);
        draw(-60, 0., idle());
        draw(-40, 0., idle());
        ctx.style_mut(|s| s.animation_time = 0.2);
        let preview = draw(-20, 0.5, idle()).rect.unwrap();
        assert_eq!(draw(0, 0., idle()).rect, Some(preview));
        assert_eq!(state().unwrap().opacity(true), 0.5);
        draw(150, 0., idle());
        let restarted = draw(180, 0.25, idle()).rect.unwrap();
        assert!(restarted.height() > preview.height());
        assert_eq!(draw(200, 0., idle()).rect, Some(restarted));
        assert_eq!(state().unwrap().opacity(true), 0.75);

        let mut press = idle();
        let mut dismiss = input(420., keyboard.then_some(Key::Escape));
        if !keyboard {
            let pos = pos2(42., 42.);
            let click = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            press.events.extend([Event::PointerMoved(pos), click(true)]);
            dismiss.events.push(click(false));
        }
        assert!(!draw(360, 0., press).dismiss_requested);
        let closing = draw(380, 0., dismiss);
        assert!(closing.dismiss_requested && !closing.finished);
        assert!(ctx.input(crate::nav::pending_discrete_back).is_none());
        // The underlying page is gone during the exit, then the host unmounts.
        let exit = draw(400, 0., idle());
        assert!(!exit.dismiss_requested && !exit.finished);
        assert_eq!(state().unwrap().phase, Phase::Closing);
        let _ = ctx.run(idle(), |_| {});
        assert!(state().is_none());
    }
}

#[test]
fn a_popup_opened_during_layout_gets_back_before_its_sheet() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = true;
    for mount in [false, false, true] {
        let raw = input(480., mount.then_some(Key::BrowserBack));
        let _ = ctx.run(raw, |ctx| {
            BottomSheet::new("container").show(ctx, &mut open, |ui| {
                ui.add_space(180.);
                if mount {
                    Popup::open_id(ctx, Id::new("nested"));
                }
            });
            if mount && ctx.current_pass_index() == 0 {
                assert!(ctx.input_mut(crate::nav::take_discrete_back));
            }
        });
        assert!(open);
    }
}

#[test]
fn a_back_press_consumed_by_sheet_content_cannot_close_the_sheet() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = true;
    let mut consumed = false;
    for pressed in [None, None, Some(true), Some(false)] {
        let mut raw = input(480., None);
        if let Some(pressed) = pressed {
            raw.events.push(Event::PointerButton {
                pos: pos2(120., 300.),
                button: egui::PointerButton::Extra1,
                modifiers: Modifiers::NONE,
                pressed,
            });
        }
        let _ = ctx.run(raw, |ctx| {
            BottomSheet::new("outer").show(ctx, &mut open, |ui| {
                consumed |= crate::SearchEscape::consume_system_back(ui.ctx());
                ui.add_space(320.);
            });
        });
        assert!(open);
    }
    assert!(consumed);
}

#[test]
fn locked_top_sheet_owns_back_and_keeps_the_lower_window_open() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut window = true;
    let mut glass = false;
    let mut frame = |glass: &mut bool, allow, key: Option<Key>| {
        let _ = ctx.run(input(480., key), |ctx| {
            BottomSheet::new("outer")
                .window(true)
                .show(ctx, &mut window, |ui| ui.add_space(320.));
            GlassBottomSheet::new("child")
                .allow_dismiss(allow)
                .show(ctx, glass, |ui| ui.add_space(120.));
            if let Some(key) = key {
                assert!(!ctx.input(|i| i.key_pressed(key)), "leaked {key:?}");
            }
        });
        assert!(take_window_popup(&ctx) && window);
    };
    frame(&mut glass, true, None);
    glass = true;
    frame(&mut glass, false, None);
    frame(&mut glass, false, None);
    for key in [Key::BrowserBack, Key::Escape] {
        frame(&mut glass, false, Some(key));
        assert!(glass);
    }
    frame(&mut glass, true, Some(Key::Escape));
    assert!(!glass);
    frame(&mut glass, true, None);
}

#[test]
fn return_focus_after_the_window_exits_without_overriding_a_new_selection() {
    for (animated, retarget) in [(false, false), (false, true), (true, false)] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = if animated { 0.2 } else { 0. });
        let mut open = true;
        let mut finished = 0;
        let mut expected = None;
        for frame in 0..100 {
            let key = (frame == 50).then_some(Key::Escape);
            let _ = ctx.run(input(500., key), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let trigger = ui.button("Open");
                    let next = ui.button("Other");
                    if frame == 0 {
                        trigger.request_focus();
                    } else if retarget && frame == 51 {
                        next.request_focus();
                    }
                    expected = Some(if retarget { next.id } else { trigger.id });
                });
                let sheet = BottomSheet::new("focus")
                    .window(true)
                    .show(ctx, &mut open, |ui| {
                        let field = ui.button("Inside");
                        if frame == 45 {
                            field.request_focus();
                        }
                        ui.add_space(200.);
                    });
                finished += usize::from(sheet.finished);
            });
            let hosted = take_window_popup(&ctx);
            if hosted && frame >= 46 && (animated || frame < 50) {
                assert_ne!(ctx.memory(|m| m.focused()), expected);
            }
            if frame > 50 && !hosted {
                assert_eq!(ctx.memory(|m| m.focused()), expected);
            }
        }
        assert!(!open);
        assert_eq!(finished, 1);
    }
}

#[test]
fn browser_back_restores_focus_even_if_finished_unmounts_the_sheet() {
    for (glass, retarget) in [(false, false), (true, false), (true, true)] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        let mut mounted = true;
        let mut expected = None;
        for frame in 0..5 {
            let key = (frame == 2).then_some(Key::BrowserBack);
            let _ = ctx.run(input(500., key), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let trigger = ui.button("Open");
                    let next = ui.button("Other");
                    if frame == 0 {
                        trigger.request_focus();
                    } else if retarget && frame == 3 {
                        next.request_focus();
                    }
                    expected = Some(if retarget { next.id } else { trigger.id });
                });
                if mounted {
                    let body = |ui: &mut Ui| {
                        let field = ui.button("Inside");
                        if frame == 1 {
                            field.request_focus();
                        }
                    };
                    let response = if glass {
                        GlassBottomSheet::new("unmount").show(ctx, &mut open, body)
                    } else {
                        BottomSheet::new("unmount")
                            .window(true)
                            .show(ctx, &mut open, body)
                    };
                    mounted = !response.finished;
                }
            });
            if frame >= 2 {
                assert!(!open && !mounted);
            }
            if frame == 2 {
                assert!(ctx.memory(|m| m.focused()).is_none());
            }
            if frame > 2 {
                assert_eq!(ctx.memory(|m| m.focused()), expected);
            }
        }
    }
}

#[test]
fn tab_skips_sheet_gesture_targets_after_open_and_reopen() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let frame = |mut open, key| {
            let mut trigger = None;
            let mut response = None;
            let _ = ctx.run(input(420., key), |ctx| {
                CentralPanel::default().show(ctx, |ui| trigger = Some(ui.button("Open")));
                let body = |ui: &mut Ui| ui.button("Apply").id;
                response = Some(if glass {
                    GlassBottomSheet::new("tab").show(ctx, &mut open, body)
                } else {
                    BottomSheet::new("tab")
                        .window(true)
                        .show(ctx, &mut open, body)
                });
            });
            (trigger.unwrap(), response.unwrap())
        };
        let opener = frame(false, None).0;
        opener.request_focus();
        for _ in 0..2 {
            // Reopen immediately, on the pass that would restore the opener.
            frame(true, None);
            assert!(ctx.memory(|m| m.focused()).is_none());
            frame(true, None);
            let action = frame(true, Some(Key::Tab)).1.inner.unwrap();
            assert_eq!(ctx.memory(|m| m.focused()), Some(action));
            assert!(frame(true, Some(Key::Escape)).1.finished);
        }
        frame(false, None);
        assert_eq!(ctx.memory(|m| m.focused()), Some(opener.id));
    }
}

#[test]
fn newly_focused_sheet_actions_scroll_into_view_without_pinning_the_wheel() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        let mut frame = |time, key, wheel, focus_first| {
            let mut raw = input(420., key);
            raw.time = Some(time);
            if wheel {
                raw.events.extend([
                    Event::PointerMoved(raw.screen_rect.unwrap().center()),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0., 6.),
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            let mut sample = None;
            let _ = ctx.run(raw, |ctx| {
                let body = |ui: &mut Ui| {
                    let first = ui.button("First");
                    if focus_first {
                        first.request_focus();
                    }
                    ui.add_space(1000.);
                    (first.rect.top(), ui.button("Last"))
                };
                sample = if glass {
                    GlassBottomSheet::new("scroll-focus")
                        .progressive_blur(true)
                        .body_scroll_id("page")
                        .show(ctx, &mut open, body)
                        .inner
                } else {
                    BottomSheet::new("scroll-focus")
                        .show(ctx, &mut open, body)
                        .inner
                };
            });
            sample.unwrap()
        };
        let visible = |r: &egui::Response| r.interact_rect.contains(r.rect.center());
        frame(0., None, false, false);
        let (top, last) = frame(1., None, false, true);
        assert!(!visible(&last));
        frame(1.1, Some(Key::Tab), false, false);
        assert_eq!(ctx.memory(|m| m.focused()), Some(last.id));
        frame(1.5, None, false, false);
        assert!(visible(&frame(2., None, false, false).1));
        for i in 0..12 {
            frame(2.1 + i as f64 * 0.1, None, true, false);
        }
        assert!(!visible(&frame(4., None, false, false).1));
        assert_eq!(ctx.memory(|m| m.focused()), Some(last.id));
        frame(5., None, false, true);
        frame(5.5, None, false, false);
        let (restored, _) = frame(6., None, false, false);
        assert!((restored - top).abs() < 1.);
    }
}

#[test]
fn keyboard_padding_can_be_disabled_without_losing_the_top_safe_area() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        for (padded, height) in [(true, 500.), (false, 680.), (true, 500.)] {
            let mut rect = None;
            for _ in 0..2 {
                let _ = ctx.run(input(420., None), |ctx| {
                    rect = if glass {
                        GlassBottomSheet::new("glass")
                            .window_insets(40., 220.)
                            .default_window_insets_padding(padded)
                            .show(ctx, &mut open, |ui| ui.add_space(1000.))
                            .rect
                    } else {
                        BottomSheet::new("window")
                            .window(true)
                            .default_window_insets_padding(padded)
                            .window_insets(40., 220.)
                            .show(ctx, &mut open, |ui| ui.add_space(1000.))
                            .rect
                    };
                });
            }
            let panel = rect.unwrap();
            assert_eq!(panel.height(), height);
            assert_eq!(panel.bottom(), if padded { 509. } else { 729. });
        }
    }
}

#[test]
fn sheet_fills_follow_the_actual_background_and_dynamic_surface_roles() {
    for dark in [false, true] {
        let fixed = Colors::fixed(dark);
        let expected = if dark {
            fixed.background
        } else {
            fixed.surface
        };
        assert_eq!(sheet_background(fixed), expected);
        assert_eq!(
            crate::GlassBottomSheetDefaults::container_color(fixed.into()),
            expected
        );
        let mut colors = Colors::platform_dynamic(dark);
        colors.surface = Color32::RED;
        colors.surface_variant = Color32::GREEN;
        colors.background = Color32::WHITE;
        assert_eq!(sheet_background(colors), Color32::RED);
        colors.background = Color32::from_gray(180);
        assert_eq!(sheet_background(colors), Color32::GREEN);
    }
}

#[test]
fn the_window_paints_the_installed_scrim_handle_and_sheet_colors() {
    let mut colors = Colors::fixed(false);
    colors.window_dimming = Color32::from_rgba_unmultiplied(10, 20, 40, 99);
    colors.on_surface_variant_summary = Color32::RED;
    colors.background = Color32::from_gray(100);
    let ctx = Context::default();
    colors.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = true;
    let mut paint = || {
        ctx.run(input(420., None), |ctx| {
            BottomSheet::new("theme")
                .window(true)
                .show(ctx, &mut open, |ui| ui.add_space(100.));
        })
    };
    let _ = paint();
    let output = paint();
    let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
    for color in [
        colors.window_dimming,
        Color32::RED.gamma_multiply(0.2),
        colors.background,
    ] {
        assert!(primitives.iter().any(|p| matches!(&p.primitive,
            egui::epaint::Primitive::Mesh(mesh) if mesh.vertices.iter().any(|v| v.color == color)
        )), "missing color {color:?}");
    }
}

#[test]
fn framed_sheets_follow_rotation_keyboard_and_asymmetric_client_insets() {
    let dim = Color32::from_black_alpha(87);
    for window in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut open = true;
        for (step, (size, caption, ime)) in [
            (vec2(420., 800.), 32., 0.),
            (vec2(420., 800.), 32., 0.),
            (vec2(420., 800.), 32., 260.),
            (vec2(800., 420.), 32., 140.),
            (vec2(800., 420.), 0., 0.),
            (vec2(420., 800.), 52., 0.),
        ]
        .into_iter()
        .enumerate()
        {
            let screen = Rect::from_min_size(pos2(6., 9.), size);
            let frame =
                Rect::from_min_max(screen.min + vec2(8., caption), screen.max - vec2(16., 12.));
            let mut panel = None;
            let mut raw = input(size.x, None);
            raw.screen_rect = Some(screen);
            let out = ctx.run(raw, |ctx| {
                panel = BottomSheet::new("client")
                    .window(window)
                    .window_bounds(frame)
                    .window_insets(40., ime)
                    .outside_margin(vec2(12., 0.))
                    .dim_color(dim)
                    .show(ctx, &mut open, |ui| ui.add_space(1200.))
                    .rect;
            });
            let panel = panel.unwrap();
            assert_eq!(panel.center().x, frame.center().x);
            assert_eq!(panel.width(), frame.width().min(640.) - 24.);
            assert_eq!(panel.height(), (frame.height() - ime).min(size.y - 40.));
            assert_eq!(panel.bottom(), frame.bottom() - ime);
            assert_eq!(take_window_popup(&ctx), window);
            if step > 0 {
                assert_eq!(out.platform_output.num_completed_passes, 1);
                assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                    Shape::Rect(r) if r.fill == dim && r.rect.intersect(s.clip_rect) == frame
                )));
            }
        }
    }
}

#[test]
fn explicit_window_frame_overrides_the_owner_only_for_native_presentations() {
    let outer = input(420., None).screen_rect.unwrap();
    let owner = crate::WindowComponentFrame {
        insets: crate::SafeInsets {
            left: 90.,
            ..Default::default()
        },
        ..Default::default()
    };
    let frame = crate::WindowComponentFrame {
        insets: crate::SafeInsets {
            left: 20.,
            bottom: 14.,
            ..Default::default()
        },
        top_corner_radius: 10.,
        bottom_corner_radius: 24.,
    };
    let limit = Rect::from_min_max(outer.min, outer.max - vec2(16., 4.));
    for window in [true, false] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut open = true;
        let mut panel = None;
        let _ = ctx.run(input(420., None), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                owner.scope(ui, |ui| {
                    panel = BottomSheet::new("override-frame")
                        .window_frame(frame)
                        .window_bounds(limit)
                        .window(window)
                        .show_in_ui(ui, &mut open, |ui| {
                            assert_eq!(
                                crate::WindowComponentFrame::of(ui),
                                window.then_some(frame)
                            );
                            ui.add_space(900.);
                        })
                        .rect;
                });
            });
        });
        let expected = if window {
            frame.bounds(outer).intersect(limit)
        } else {
            limit
        };
        assert_eq!(panel.unwrap(), expected);
        assert_eq!(take_window_popup(&ctx), window);
    }
}

#[test]
fn window_frame_clips_the_scrim_sheet_and_body_without_remapping_the_texture() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let outer = input(420., None).screen_rect.unwrap();
    let frame = crate::MiuixWindowInfo::default().component_frame(
        crate::SafeInsets {
            left: 8.,
            top: 2.,
            right: 12.,
            bottom: 6.,
        },
        34.,
    );
    let bounds = frame.bounds(outer);
    let dim = Color32::from_black_alpha(97);
    let texture = egui::TextureId::User(125);
    let draw = || {
        let mut rect = None;
        let mut open = true;
        let output = ctx.run(input(420., None), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                frame.scope(ui, |ui| {
                    rect = BottomSheet::new("client-frame")
                        .window(true)
                        .dim_color(dim)
                        .inside_margin(Vec2::ZERO)
                        .show_in_ui(ui, &mut open, |ui| {
                            assert_eq!(crate::WindowComponentFrame::of(ui), Some(frame));
                            ui.add_space(240.);
                            ui.painter().image(
                                texture,
                                bounds,
                                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                                Color32::WHITE,
                            );
                        })
                        .rect;
                });
            });
        });
        assert!(take_window_popup(&ctx));
        (output, rect.unwrap())
    };
    let _ = draw();
    let _ = draw();
    let (output, panel) = draw();
    assert_eq!(panel.x_range(), bounds.x_range());
    assert_eq!(panel.bottom(), bounds.bottom());
    let outline = frame.outline(outer);
    assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
        Shape::Path(path) if path.fill == dim && path.points == outline
    )));
    let mut vertices = 0;
    for draw in ctx.tessellate(output.shapes, output.pixels_per_point) {
        let egui::epaint::Primitive::Mesh(mesh) = draw.primitive else {
            continue;
        };
        if mesh.texture_id != texture {
            continue;
        }
        for vertex in &mesh.vertices {
            let original = bounds.min + vertex.uv.to_vec2() * bounds.size();
            assert!(vertex.pos.distance(original) < 0.001);
            for (a, b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
                assert!((vertex.pos - *a).dot((*b - *a).rot90().normalized()) < 0.001);
            }
        }
        vertices += mesh.vertices.len();
    }
    assert!(vertices > 4);
}

fn rounded_window_sheet() -> impl FnMut(Vec<Event>) -> Option<State> {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let frame = crate::WindowComponentFrame {
        top_corner_radius: 48.,
        bottom_corner_radius: 32.,
        ..Default::default()
    };
    let mut open = true;
    let mut draw = move |events| {
        let mut raw = input(420., None);
        raw.events = events;
        let mut dismissed = false;
        let _ = ctx.run(raw, |ctx| {
            dismissed = BottomSheet::new("corner")
                .window(true)
                .window_frame(frame)
                .inside_margin(Vec2::ZERO)
                .show(ctx, &mut open, |ui| ui.add_space(1200.))
                .dismiss_requested;
        });
        let key = BottomSheet::new("corner").id.with("motion");
        let state = ctx.data(|d| d.get_temp::<State>(key));
        assert_eq!(state.is_none(), dismissed);
        state
    };
    draw(vec![]).unwrap();
    draw(vec![]).unwrap();
    draw
}

fn corner_button(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn a_bounded_sheet_skips_unusable_viewports_and_recovers_its_hit_area() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let window = input(420., None).screen_rect.unwrap();
    let client = window.shrink(24.);
    let key = BottomSheet::new("resize").id.with("motion");
    let state = || ctx.data(|d| d.get_temp::<State>(key));
    let mut open = true;
    let mut draw = |screen, progress, events| {
        let mut raw = input(420., None);
        raw.screen_rect = Some(screen);
        raw.events = events;
        let mut response = None;
        let _ = ctx.run(raw, |ctx| {
            response = Some(
                BottomSheet::new("resize")
                    .window(true)
                    .window_bounds(client)
                    .back_progress(progress)
                    .show(ctx, &mut open, |ui| {
                        ui.allocate_response(vec2(ui.available_width(), 160.), Sense::click())
                    }),
            );
        });
        response.unwrap()
    };
    let unbounded = |w, h| Rect::from_min_size(window.min, vec2(w, h));
    // A cold preview used to start at infinity, despite the finite client.
    let hidden = draw(unbounded(420., f32::INFINITY), 0.5, vec![]);
    assert!(hidden.rect.is_none() && hidden.inner.is_none());
    assert!(state().is_none() && !take_window_popup(&ctx));

    draw(window, 0., vec![]);
    let rest = draw(window, 0., vec![]).rect.unwrap();
    let preview = draw(window, 0.5, vec![]).rect.unwrap();
    assert!(preview.is_finite() && preview.top() > rest.top());
    for screen in [
        unbounded(0., 720.),
        unbounded(420., 0.),
        unbounded(f32::INFINITY, 720.),
    ] {
        let hidden = draw(screen, 0.5, vec![]);
        assert!(hidden.rect.is_none() && !hidden.finished && !hidden.dismiss_requested);
        assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
        let saved = state().unwrap();
        assert!(saved.height().is_finite() && saved.y == 0.5 * saved.height());
    }
    assert_eq!(draw(window, 0.5, vec![]).rect, Some(preview));
    assert_eq!(draw(window, 0., vec![]).rect, Some(rest));
    let row = draw(window, 0., vec![]).inner.unwrap();
    assert!(row.interact_rect.is_finite() && row.interact_rect.is_positive());
    let mut click = |pos| {
        draw(
            window,
            0.,
            vec![Event::PointerMoved(pos), corner_button(pos, true)],
        );
        draw(window, 0., vec![corner_button(pos, false)])
    };
    let inside = click(row.interact_rect.center());
    assert!(inside.inner.unwrap().clicked() && !inside.dismiss_requested);
    // The native modal also owns the strip outside its clipped client.
    let outside = click(window.center_top() + vec2(0., 8.));
    assert!(outside.dismiss_requested && outside.finished);
}

#[test]
fn clipped_window_sheet_row_does_not_activate_behind_the_frame() {
    let window = input(420., None).screen_rect.unwrap();
    let frame = crate::WindowComponentFrame {
        bottom_corner_radius: 40.,
        ..Default::default()
    };
    let corner = window.left_bottom() + vec2(3., -3.);
    let visible = window.left_bottom() + vec2(60., -3.);
    assert!(frame.clipped_corner(window, corner));
    assert!(!frame.clipped_corner(window, visible));
    for (pos, allow, split, cancel) in [
        (corner, true, false, false),
        (corner, true, true, false),
        (corner, false, true, false),
        (corner, true, true, true),
        (visible, true, true, false),
    ] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        let mut draw = |events| {
            let mut raw = input(420., None);
            raw.events = events;
            let mut result = None;
            let _ = ctx.run(raw, |ctx| {
                let sheet = BottomSheet::new("corner row")
                    .window(true)
                    .window_frame(frame)
                    .allow_dismiss(allow)
                    .inside_margin(Vec2::ZERO)
                    .show(ctx, &mut open, |ui| {
                        ui.allocate_response(vec2(ui.available_width(), 80.), Sense::click())
                    });
                result = Some((sheet.dismiss_requested, sheet.inner.unwrap()));
            });
            result.unwrap()
        };
        for _ in 0..3 {
            draw(vec![]);
        }
        assert!(draw(vec![]).1.interact_rect.contains(pos));
        let mut events = vec![Event::PointerMoved(pos), corner_button(pos, true)];
        if split {
            draw(std::mem::take(&mut events));
        }
        if cancel {
            draw(vec![Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase: egui::TouchPhase::Cancel,
                pos,
                force: None,
            }]);
        }
        events.push(corner_button(pos, false));
        let (dismissed, row) = draw(events);
        assert_eq!(row.clicked(), pos == visible);
        assert_eq!(dismissed, pos == corner && allow && !cancel);
    }
}

#[test]
fn rounded_window_frame_filters_handle_and_list_grabs_but_not_an_inside_drag() {
    let outer = input(420., None).screen_rect.unwrap();
    let corner = outer.left_top() + vec2(3., 3.);
    let list = outer.left_bottom() + vec2(3., -3.);
    for (start, end, visible) in [
        (corner, corner + vec2(0., 90.), false),
        (list, list - vec2(0., 90.), false),
        (outer.center_top() + vec2(0., 3.), corner, true),
    ] {
        let mut draw = rounded_window_sheet();
        let held = draw(vec![Event::PointerMoved(start), corner_button(start, true)]).unwrap();
        assert_eq!(held.drag.is_some(), visible);
        let moved = draw(vec![Event::PointerMoved(end)]).unwrap();
        assert_eq!(moved.drag.is_some(), visible);
        assert_eq!(moved.scroll_y, 0.);
        assert_eq!(moved.y, 0.);
    }
}

#[test]
fn clipped_window_corner_rejects_wheel_and_routes_only_uncancelled_taps_to_the_frame() {
    let outer = input(420., None).screen_rect.unwrap();
    let pos = outer.left_bottom() + vec2(3., -3.);
    let mut draw = rounded_window_sheet();
    let wheel = |pos| {
        vec![
            Event::PointerMoved(pos),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -6.),
                modifiers: Modifiers::NONE,
            },
        ]
    };
    assert_eq!(draw(wheel(pos)).unwrap().scroll_y, 0.);
    assert!(draw(wheel(outer.center())).unwrap().scroll_y > 0.);
    draw(vec![Event::PointerMoved(pos), corner_button(pos, true)]).unwrap();
    draw(vec![Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase: egui::TouchPhase::Cancel,
        pos,
        force: None,
    }])
    .unwrap();
    assert!(draw(vec![corner_button(pos, false)]).is_some());
    assert!(draw(vec![corner_button(pos, true)]).is_some());
    assert!(draw(vec![corner_button(pos, false)]).is_none());
}

#[test]
fn a_cancelled_touch_in_the_window_caption_cannot_dismiss_a_framed_sheet() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let frame =
        crate::MiuixWindowInfo::default().component_frame(crate::SafeInsets::default(), 24.);
    let mut open = true;
    let mut draw = |events| {
        let mut raw = input(420., None);
        raw.events = events;
        let mut dismissed = false;
        let _ = ctx.run(raw, |ctx| {
            dismissed = BottomSheet::new("cancel-caption")
                .window(true)
                .window_frame(frame)
                .show(ctx, &mut open, |ui| ui.add_space(180.))
                .dismiss_requested;
        });
        (open, dismissed)
    };
    let pos = pos2(100., 15.);
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    draw(vec![]);
    draw(vec![]);
    draw(vec![Event::PointerMoved(pos), button(true)]);
    draw(vec![Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase: egui::TouchPhase::Cancel,
        pos,
        force: None,
    }]);
    assert_eq!(draw(vec![button(false)]), (true, false));
    draw(vec![Event::PointerMoved(pos), button(true)]);
    assert_eq!(draw(vec![button(false)]), (false, true));
}

#[test]
fn sheet_padding_consumes_taps_but_only_window_frame_taps_request_dismissal() {
    for window in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut open = true;
        let mut pass = |events| {
            let mut raw = input(960., None);
            raw.events = events;
            let mut frame = raw.screen_rect.unwrap();
            frame.min.y += 40.;
            let mut response = None;
            let _ = ctx.run(raw, |ctx| {
                response = Some(
                    BottomSheet::new("frame-taps")
                        .window(window)
                        .window_bounds(frame)
                        .outside_margin(vec2(24., 0.))
                        .window_insets(0., 120.)
                        .show(ctx, &mut open, |ui| ui.add_space(200.)),
                );
            });
            response.unwrap()
        };
        pass(vec![]);
        let panel = pass(vec![]).rect.unwrap();
        let mut click = |pos| {
            let button = |pressed| Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            pass(vec![Event::PointerMoved(pos), button(true)]);
            pass(vec![button(false)]).dismiss_requested
        };
        assert!(!click(panel.left_center() - vec2(12., 0.)));
        assert!(!click(panel.center_bottom() + vec2(0., 60.)));
        assert_eq!(click(pos2(panel.center().x, 25.)), window);
        if !window {
            assert!(click(panel.left_center() - vec2(36., 0.)));
        }
    }
}

#[test]
fn a_recreated_viewport_does_not_dismiss_an_abandoned_sheet() {
    use egui::ViewportId;
    for (glass, paged) in [(false, false), (true, false), (false, true)] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let child = ViewportId::from_hash_of("temporary");
        let _ = ctx.run(input(420., None), |_| {});
        let frame = |mut open| {
            let mut raw = input(420., None);
            raw.viewport_id = child;
            raw.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
            let mut response = None;
            let _ = ctx.run(raw, |ctx| {
                let body = |ui: &mut Ui| {
                    ui.add_space(1200.);
                    ui.layer_id()
                };
                response = Some(if glass {
                    GlassBottomSheet::new("same").show(ctx, &mut open, body)
                } else {
                    let mut sheet = BottomSheet::new("same").window(true);
                    if paged {
                        sheet = sheet.body_scroll_id("page");
                    }
                    sheet.show(ctx, &mut open, body)
                });
            });
            response.unwrap()
        };
        let layer = frame(true).inner.unwrap();
        let key = layer.id.with("motion");
        let session = || ctx.data(|d| d.get_temp::<State>(key));
        let scroll = session().unwrap().scroll_area.unwrap();
        assert!(egui::scroll_area::State::load(&ctx, scroll).is_some());
        let _ = ctx.run(input(420., None), |_| {});
        assert!(session().is_none());
        assert_eq!(
            egui::scroll_area::State::load(&ctx, scroll).is_some(),
            paged
        );
        let hidden = frame(false);
        assert!(!hidden.finished && hidden.rect.is_none());
        assert_eq!(frame(true).inner, Some(layer));
        assert!(frame(false).finished);
    }
}

#[test]
fn interleaved_manual_passes_cancel_only_the_preview_in_their_viewport() {
    use egui::ViewportId;

    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    ctx.style_mut(|s| s.animation_time = 0.);
    let root = ViewportId::ROOT;
    let child = ViewportId::from_hash_of("second window");
    let draw = |viewport_id, progress| {
        let mut raw = input(420., None);
        raw.viewport_id = viewport_id;
        raw.viewports.entry(child).or_default().parent = Some(root);
        ctx.begin_pass(raw);
        if viewport_id == root {
            ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
        }
        let mut open = true;
        let sheet = BottomSheet::new("same")
            .back_progress(progress)
            .show(&ctx, &mut open, |ui| ui.add_space(220.));
        assert!(open && !sheet.dismiss_requested);
        let _ = ctx.end_pass();
        sheet.rect.unwrap()
    };
    draw(root, 0.);
    draw(child, 0.);
    let a = draw(root, 0.);
    let b = draw(child, 0.);
    let raised = draw(root, 0.5);
    let other = draw(child, 0.25);
    assert!(raised.top() > a.top() && other.top() > b.top());
    assert_eq!(draw(root, 0.), a);
    assert_eq!(draw(child, 0.25), other);
    assert_eq!(draw(root, 0.5), raised);
    assert_eq!(draw(child, 0.), b);
}

#[test]
fn a_hidden_or_closed_copy_in_another_viewport_cannot_finish_a_live_sheet() {
    use egui::ViewportId;

    for (glass, window) in [(false, false), (false, true), (true, false)] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let child = ViewportId::from_hash_of("second window");
        let draw = |viewport_id, mut open| {
            let mut raw = input(420., None);
            raw.viewport_id = viewport_id;
            raw.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
            let mut response = None;
            let _ = ctx.run(raw, |ctx| {
                let content = |ui: &mut Ui| {
                    ui.add_space(1200.);
                    ui.layer_id()
                };
                response = Some(if glass {
                    GlassBottomSheet::new("same").show(ctx, &mut open, content)
                } else {
                    BottomSheet::new("same")
                        .window(window)
                        .show(ctx, &mut open, content)
                });
            });
            response.unwrap()
        };
        let root_layer = draw(ViewportId::ROOT, true).inner.unwrap();
        let hidden = draw(child, false);
        assert!(!hidden.finished && hidden.inner.is_none());
        let child_layer = draw(child, true).inner.unwrap();
        assert_ne!(root_layer, child_layer);
        let session = |layer: LayerId| ctx.data(|d| d.get_temp::<State>(layer.id.with("motion")));
        let root_scroll = session(root_layer).unwrap().scroll_area.unwrap();
        let sibling_scroll = session(child_layer).unwrap().scroll_area.unwrap();
        assert_ne!(root_scroll, sibling_scroll);
        assert!(draw(child, false).finished);
        assert!(session(child_layer).is_none());
        assert_eq!(session(root_layer).unwrap().scroll_area, Some(root_scroll));
        assert!(egui::scroll_area::State::load(&ctx, root_scroll).is_some());
        assert!(draw(ViewportId::ROOT, false).finished);
    }
}
