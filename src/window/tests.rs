// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{Context, Event, Frame, RawInput, pos2};

#[test]
fn rounded_scope_filters_child_clicks_without_disabling_content_or_losing_close() {
    let ctx = Context::default();
    let size = vec2(200., 160.);
    let window = Rect::from_min_size(Pos2::ZERO, size);
    let frame = WindowComponentFrame {
        top_corner_radius: 60.,
        ..Default::default()
    };
    let corner = pos2(2., 2.);
    assert!(frame.clipped_corner(window, corner));
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    let tap = |pos| {
        vec![
            Event::PointerMoved(pos),
            button(pos, true),
            button(pos, false),
        ]
    };
    let render = |events, enabled, filter| {
        let mut result = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(window),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.scope_builder(UiBuilder::new().closable(), |ui| {
                            let click = ui.input(|i| i.pointer.any_click());
                            let content = |ui: &mut Ui| {
                                assert_eq!(WindowComponentFrame::of(ui), Some(frame));
                                if ui.input(|i| i.key_pressed(Key::Escape)) {
                                    ui.close();
                                }
                                ui.add_enabled_ui(enabled, |ui| {
                                    ui.allocate_response(size, Sense::click_and_drag())
                                })
                                .inner
                            };
                            let child = if filter {
                                frame.scope_with_corner_click_filter(ui, content)
                            } else {
                                frame.scope(ui, content)
                            }
                            .inner;
                            assert_eq!(child.enabled(), enabled);
                            assert_eq!(ui.input(|i| i.pointer.any_click()), click);
                            result = Some((child, ui.should_close()));
                        });
                    });
            },
        );
        result.unwrap()
    };
    // Supplying geometry for overlays must not block a visible owner button.
    render(vec![], true, false);
    assert!(render(tap(corner), true, false).0.clicked());
    let draw = |events, enabled| render(events, enabled, true);
    draw(vec![], true);
    assert!(draw(tap(window.center()), true).0.clicked());
    let mut events = tap(corner);
    events.push(Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let (child, closed) = draw(events, true);
    assert!(child.interact_rect.contains(corner));
    assert!(!child.clicked());
    assert!(closed);
    draw(vec![button(window.center(), true)], true);
    assert!(draw(vec![Event::PointerMoved(corner)], true).0.dragged());
    assert!(draw(vec![button(corner, false)], true).0.drag_stopped());
    assert!(!draw(tap(window.center()), false).0.clicked());
}

#[test]
fn a_corner_click_still_dismisses_a_disjoint_sibling_on_the_same_layer() {
    let ctx = Context::default();
    let window = Rect::from_min_size(Pos2::ZERO, vec2(200., 160.));
    let frame = WindowComponentFrame {
        top_corner_radius: 60.,
        ..Default::default()
    };
    let pos = pos2(2., 2.);
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    let mut releases = 0;
    let mut draw = |events, focus| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(window),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let released = ui.input(|i| i.pointer.primary_released());
                        let first = frame
                            .scope_with_corner_click_filter(ui, |ui| {
                                if released {
                                    assert!(!ui.input(|i| i.pointer.primary_clicked()));
                                    assert!(ui.input(|i| {
                                        i.events
                                            .iter()
                                            .any(|e| matches!(e, Event::MouseWheel { .. }))
                                    }));
                                }
                                ui.allocate_response(vec2(96., 36.), Sense::click())
                            })
                            .inner;
                        assert!(!first.clicked());
                        assert_eq!(ui.input(|i| i.pointer.primary_released()), released);
                        frame.scope_with_corner_click_filter(ui, |ui| {
                            let sibling = ui.allocate_response(vec2(96., 36.), Sense::click());
                            if focus {
                                sibling.request_focus();
                            }
                            if released {
                                assert_eq!(first.layer_id, sibling.layer_id);
                                assert!(!first.interact_rect.intersects(sibling.interact_rect));
                                assert!(sibling.clicked_elsewhere());
                                assert!(!sibling.has_focus());
                                assert!(ui.input(|i| i.pointer.primary_released()));
                                releases += 1;
                                ctx.request_discard("repeat layout without replaying the release");
                            }
                        });
                    });
            },
        );
    };
    draw(vec![], true);
    draw(
        vec![
            Event::PointerMoved(pos),
            button(true),
            button(false),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., 12.),
                modifiers: egui::Modifiers::NONE,
            },
        ],
        false,
    );
    assert_eq!(releases, 1);
}

#[test]
fn oversized_frame_radii_scale_together_before_the_individual_cap() {
    let window = Rect::from_min_size(pos2(15., 20.), vec2(180., 100.));
    let frame = WindowComponentFrame {
        insets: crate::SafeInsets {
            top: 10.,
            bottom: 10.,
            ..Default::default()
        },
        top_corner_radius: 120.,
        bottom_corner_radius: 40.,
    };
    // The 80-point client height scales (120, 40) to (60, 20).
    // Only the top radius reaches the 40-point cap.
    let expected = crate::geometry::squircle_points_with_corners(
        frame.bounds(window),
        [40., 40., 20., 20.],
        crate::geometry::DEFAULT_EXTENSION,
    );
    assert_eq!(frame.outline(window), expected);
}

#[test]
fn custom_client_frame_adds_the_caption_and_owns_only_the_remaining_corners() {
    let outer = Rect::from_min_size(pos2(15., 20.), vec2(240., 160.));
    let insets = crate::SafeInsets {
        left: 3.,
        top: 4.,
        right: 5.,
        bottom: 6.,
    };
    let mut info = MiuixWindowInfo {
        caption_bar_height: 28.,
        ..Default::default()
    };
    let frame = info.component_frame(insets, 18.);
    let bounds = frame.bounds(outer);
    assert_eq!(bounds, Rect::from_min_max(pos2(18., 52.), pos2(250., 174.)));
    let path = frame.outline(outer);
    assert!(path.contains(&bounds.left_top()) && path.contains(&bounds.right_top()));
    assert!(!path.contains(&bounds.right_bottom()) && !path.contains(&bounds.left_bottom()));

    info.caption_bar_height = 0.;
    let full = info.component_frame(insets, 18.);
    assert_eq!(full.top_corner_radius, full.bottom_corner_radius);
    assert_eq!(full.bounds(outer).top(), 24.);
    assert!(!full.outline(outer).contains(&full.bounds(outer).left_top()));
    assert!(
        frame
            .outline(Rect::from_min_size(outer.min, vec2(1., 1.)))
            .is_empty()
    );

    let ctx = Context::default();
    let _ = ctx.run(RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert_eq!(WindowComponentFrame::of(ui), None);
            frame.scope(ui, |ui| {
                full.scope(ui, |ui| {
                    assert_eq!(WindowComponentFrame::of(ui), Some(full))
                });
                assert_eq!(WindowComponentFrame::of(ui), Some(frame));
            });
            assert_eq!(WindowComponentFrame::of(ui), None);
        });
    });
}

#[test]
fn close_states_and_disabled_precedence() {
    assert_eq!(
        button_colors(false, true, true, true, false),
        (Color32::from_rgb(229, 57, 53), Color32::WHITE)
    );
    assert_eq!(
        button_colors(true, true, true, true, true),
        (Color32::from_rgb(198, 40, 40), Color32::WHITE)
    );
    assert_eq!(
        button_colors(true, true, false, true, true),
        (Color32::TRANSPARENT, Color32::from_white_alpha(97))
    );
}

#[test]
fn ordinary_button_overlays_match_theme() {
    for (dark, hover, press) in [(false, 15, 31), (true, 20, 41)] {
        assert_eq!(button_colors(dark, false, true, true, false).0.a(), hover);
        assert_eq!(button_colors(dark, false, true, true, true).0.a(), press);
        assert_eq!(
            button_colors(dark, false, true, false, false).1,
            caption_ink(dark)
        );
    }
}

#[test]
fn caption_reserves_controls_and_skips_zero_height() {
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let bar = MiuixCaptionBar::new().show(ui, |ui| ui.max_rect()).unwrap();
            assert_eq!(bar.response.rect.height(), 32.);
            assert_eq!(bar.response.rect.right() - bar.inner.right(), 138.);
            assert_eq!(bar.action, None);

            let bar = MiuixCaptionBar::new()
                .buttons_align(CaptionButtonsAlign::Start)
                .reserve_buttons(90.)
                .show(ui, |ui| ui.max_rect())
                .unwrap();
            assert_eq!(bar.inner.left() - bar.response.rect.left(), 90.);

            let before = ui.cursor();
            let hidden = MiuixCaptionBar::new().height(0.).show(ui, |_| panic!());
            assert!(hidden.is_none());
            assert_eq!(ui.cursor(), before);
        });
    });
}

#[test]
fn physical_edges_are_half_open_and_preserve_opposing_sides() {
    use WindowResizeEdge::*;
    let rect = Rect::from_min_size(pos2(-20.0, 10.0), vec2(400.0, 300.0));
    for (row, y) in [(0, 10.0), (1, 50.0), (2, 309.9)] {
        let expected = [
            [TopLeft, Top, TopRight],
            [Left, None, Right],
            [BottomLeft, Bottom, BottomRight],
        ];
        for (col, x) in [(0, -20.0), (1, 25.0), (2, 379.9)] {
            let edge = WindowResizeEdge::hit_test(rect, pos2(x, y), 5.0);
            assert_eq!(edge, expected[row][col]);
            assert_eq!(edge.cursor_icon().is_some(), edge != None);
        }
    }
    assert_eq!(WindowResizeEdge::hit_test(rect, rect.max, 5.), None);
    assert_eq!(WindowResizeEdge::hit_test(rect, rect.min, 0.), None);
    let minimum = vec2(150., 110.);
    let resized = TopLeft.resize(rect, vec2(500., 500.), minimum);
    assert_eq!(resized.size(), minimum);
    assert_eq!(resized.max, rect.max);
    let resized = BottomRight.resize(rect, vec2(-500., -500.), minimum);
    assert_eq!(resized.size(), minimum);
    assert_eq!(resized.min, rect.min);
}

#[test]
fn restore_drag_preserves_the_horizontal_fraction_and_caption_offset() {
    let rect = Rect::from_min_size(pos2(20., 10.), vec2(1200., 800.));
    let drag = WindowDrag::new(rect, pos2(920., 26.), Some(vec2(600., 400.)));
    let moved = drag.bounds_at(pos2(700., 300.));
    assert_eq!(moved.min, pos2(250., 284.));
    assert_eq!(moved.size(), vec2(600., 400.));
    let properties = MiuixWindowProperties {
        min_size: vec2(400., 240.),
        extra_display_scale: 1.25,
        extra_font_scale: 1.5,
        ..Default::default()
    };
    assert_eq!(
        properties.constrain_size(vec2(250., 400.)),
        vec2(400., 400.)
    );
    let density = properties.density(2., 1.).unwrap();
    assert_eq!((density.pixels_per_point, density.font_scale), (2.5, 1.5));
    assert_eq!(properties.density(f32::NAN, 1.), None);
}

fn frame(ctx: &Context, caption: MiuixCaptionBar, events: Vec<Event>) -> Option<WindowAction> {
    let mut action = None;
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500., 100.))),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    let result = caption
                        .clone()
                        .show(ui, |ui| {
                            ui.allocate_exact_size(vec2(80., 32.), Sense::click());
                        })
                        .unwrap();
                    action = result.action;
                });
        },
    );
    action
}

fn button(x: f32, pressed: bool) -> Event {
    Event::PointerButton {
        pos: pos2(x, 16.),
        pressed,
        button: PointerButton::Primary,
        modifiers: Default::default(),
    }
}

#[test]
fn buttons_emit_host_actions_on_release_and_respect_disabled_state() {
    for (x, action) in [
        (385., WindowAction::Minimize),
        (431., WindowAction::Restore),
        (477., WindowAction::Close),
    ] {
        let ctx = Context::default();
        let draw = |events| frame(&ctx, MiuixCaptionBar::new().maximized(true), events);
        draw(vec![]);
        assert_eq!(draw(vec![button(x, true)]), None);
        assert_eq!(draw(vec![button(x, false)]), Some(action));
        let disabled = MiuixCaptionBar::new().buttons_enabled(false, false, false);
        assert_eq!(
            frame(&ctx, disabled, vec![button(x, true), button(x, false)]),
            None
        );
    }
}

#[test]
fn only_blank_caption_space_starts_a_drag_and_the_host_receives_it_once() {
    for (x, expected) in [(30., None), (160., Some(WindowAction::Drag))] {
        let ctx = Context::default();
        let draw = |events| frame(&ctx, MiuixCaptionBar::new(), events);
        draw(vec![]);
        assert_eq!(draw(vec![button(x, true)]), None);
        assert_eq!(
            draw(vec![Event::PointerMoved(pos2(x + 36., 20.))]),
            expected
        );
        assert_eq!(draw(vec![Event::PointerMoved(pos2(x + 72., 20.))]), None);
        assert_eq!(draw(vec![button(x + 72., false)]), None);
    }
}

#[test]
fn double_click_toggles_only_when_maximize_is_available() {
    for (can_maximize, expected) in [(false, None), (true, Some(WindowAction::Maximize))] {
        let ctx = Context::default();
        let bar = MiuixCaptionBar::new().buttons_enabled(true, can_maximize, true);
        let click = || vec![button(180., true), button(180., false)];
        frame(&ctx, bar.clone(), vec![]);
        assert_eq!(frame(&ctx, bar.clone(), click()), None);
        assert_eq!(frame(&ctx, bar, click()), expected);
    }
}
