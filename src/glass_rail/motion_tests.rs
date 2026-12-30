// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{Context, Event, Frame, FullOutput, Modifiers, PointerButton, RawInput};

#[test]
fn rail_morph_and_icon_enter_share_the_curve_at_different_speeds() {
    let mut flight = Flight::at(false);
    flight.step(true, 0.);
    flight.step(true, 0.15);
    assert_eq!(flight.morph, crate::fast_out_slow_in(0.5));
    assert_eq!(flight.icons, crate::fast_out_slow_in(0.75));
}

struct Scene {
    ctx: Context,
    selected: usize,
    expanded: bool,
    rtl: bool,
    animate: bool,
}

impl Scene {
    fn new(expanded: bool, rtl: bool) -> Self {
        Self {
            ctx: Context::default(),
            selected: 0,
            expanded,
            rtl,
            animate: false,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> (Response, FullOutput) {
        let mut result = None;
        let out = self.ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.style_mut().animation_time = if self.animate { 0.3 } else { 0. };
                        let layout = if self.rtl {
                            egui::Layout::right_to_left(egui::Align::Min)
                        } else {
                            egui::Layout::left_to_right(egui::Align::Min)
                        };
                        ui.with_layout(layout, |ui| {
                            result = Some(
                                ui.add(
                                    GlassNavigationRail::new(
                                        &mut self.selected,
                                        &["Home", "Library", "More"],
                                        &[Symbol::HomeFill, Symbol::Book, Symbol::Settings],
                                    )
                                    .expanded(&mut self.expanded)
                                    .secondary_start(2)
                                    .overlay(true),
                                ),
                            );
                        });
                    });
            },
        );
        (result.unwrap(), out)
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn touch(id: u64, pos: Pos2, phase: egui::TouchPhase) -> Event {
    Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(id),
        phase,
        pos,
        force: None,
    }
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        pressed,
        physical_key: None,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

impl Scene {
    fn rail(
        &mut self,
        count: usize,
        primary: usize,
        height: f32,
        internal: bool,
        events: Vec<Event>,
    ) -> (Response, FullOutput) {
        let labels = [
            "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven",
        ];
        let mut response = None;
        let out = self.ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., height))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.style_mut().animation_time = if self.animate { 0.3 } else { 0. };
                        let mut rail =
                            GlassNavigationRail::new(&mut self.selected, &labels[..count], &[])
                                .show_toggle(internal)
                                .secondary_start(primary)
                                .overlay(true);
                        if !internal {
                            rail = rail.expanded(&mut self.expanded);
                        }
                        response = Some(ui.add(rail));
                    });
            },
        );
        (response.unwrap(), out)
    }
}

fn label_rect(out: &FullOutput, label: &str) -> Option<Rect> {
    out.shapes.iter().find_map(|e| match &e.shape {
        Shape::Text(t) if t.galley.text() == label => Some(e.clip_rect),
        _ => None,
    })
}

#[test]
fn floating_column_wheel_respects_its_clip_transform_and_covering_dialog() {
    let ctx = Context::default();
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::new("floating-rail"));
    let body = Rect::from_min_size(pos2(12., 72.), vec2(250., 180.));
    let shift = vec2(40., 24.);
    let mut state = State::new(true, Some(0), 2, 2, &[0., 60., 120.]);
    let mut frame = |pos, delta, dialog| {
        let mut result = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 400.))),
                events: vec![
                    Event::PointerMoved(pos),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0., delta),
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                ctx.move_to_top(layer);
                ctx.set_transform_layer(layer, egui::emath::TSTransform::from_translation(shift));
                let mut ui = Ui::new(
                    ctx.clone(),
                    layer.id,
                    egui::UiBuilder::new().layer_id(layer),
                );
                ui.shrink_clip_rect(body.shrink(4.));
                state.scroll(&ui, body, layer.id.with("scroll"), 10., 0.016);
                if ctx.current_pass_index() == 0 {
                    result = Some((state.offset, ctx.input(|i| i.smooth_scroll_delta.y)));
                }
                if dialog {
                    egui::Modal::new(layer.id.with("dialog")).show(ctx, |ui| ui.label("Confirm"));
                }
            },
        );
        result.unwrap()
    };
    let middle = body.center() + shift;
    frame(middle, 0., false);
    assert_eq!(
        frame(body.center_top() + shift + vec2(0., 2.), -6., false),
        (0., -6.)
    );
    assert_eq!(frame(middle, -6., false), (6., 0.));
    assert_eq!(frame(middle, -6., false), (10., -2.));
    frame(middle, 0., true);
    frame(middle, 0., true);
    assert_eq!(frame(middle, 6., true), (10., 6.));
}

#[test]
fn bound_scroll_restores_before_paint_and_clamps_after_resize_or_removal() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let id = egui::Id::new("bound-rail");
    let labels = [
        "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven",
    ];
    let draw = |offset: &mut f32, count: usize, height: f32, mut expanded: bool, events| {
        let mut selected = 0;
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500., height))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.add(
                            GlassNavigationRail::new(&mut selected, &labels[..count], &[])
                                .id(id)
                                .secondary_start(4)
                                .expanded(&mut expanded)
                                .scroll_offset(offset),
                        );
                        if ui.ctx().current_pass_index() == 0 {
                            ui.ctx()
                                .request_discard("verify rail scroll survives layout retry");
                        }
                    });
            },
        )
    };
    let mut offset = 2. * PITCH;
    let first = draw(&mut offset, 8, 224., true, vec![]);
    assert!(label_rect(&first, "Zero").is_none());
    assert_eq!(label_rect(&first, "Two").unwrap().top(), MARGIN + FIRST);
    draw(&mut offset, 8, 224., false, vec![]);
    let reopened = draw(&mut offset, 8, 224., true, vec![]);
    assert_eq!(label_rect(&reopened, "Two"), label_rect(&first, "Two"));
    assert_eq!(offset, 2. * PITCH);

    offset = f32::MAX;
    for (count, last) in [(8, "Seven"), (5, "Four")] {
        let out = draw(&mut offset, count, 224., true, vec![]);
        assert_eq!(offset, content_height(count, 4) - (224. - 2. * MARGIN));
        assert_eq!(label_rect(&out, last).unwrap().bottom(), 224. - 2. * MARGIN);
    }
    draw(&mut offset, 5, 600., true, vec![]);
    assert_eq!(offset, 0.);
    for bad in [-12., f32::NAN] {
        offset = bad;
        draw(&mut offset, 8, 224., true, vec![]);
        assert_eq!(offset, 0.);
    }

    ctx.memory_mut(|m| m.request_focus(id.with(0usize)));
    for (key_code, label) in [(Key::End, "Seven"), (Key::Home, "Zero")] {
        let out = draw(
            &mut offset,
            8,
            224.,
            true,
            vec![key(key_code, true), key(key_code, false)],
        );
        assert_eq!(label_rect(&out, label).unwrap().height(), ROW);
        assert_eq!(offset > 0., key_code == Key::End);
    }

    let out = draw(
        &mut offset,
        8,
        224.,
        true,
        vec![
            Event::PointerMoved(pos2(100., 120.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -6.),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert_eq!(offset, 6.);
    assert_eq!(
        label_rect(&out, "One").unwrap().top(),
        MARGIN + FIRST + PITCH - offset
    );
}

#[test]
fn controlled_capsule_drag_reports_the_release_and_returns_to_the_host_selection() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut selected = 0;
    let mut draw = |events| {
        let mut expanded = false;
        let mut requests = Vec::new();
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500., 240.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let response = ui.add(
                            GlassNavigationRail::new(&mut selected, &["Home", "Library"], &[])
                                .expanded(&mut expanded)
                                .controlled(true)
                                .on_select(|i| requests.push(i)),
                        );
                        assert!(!response.changed());
                    });
            },
        );
        assert_eq!(selected, 0);
        (out, requests)
    };
    let (initial, _) = draw(vec![]);
    let home = label_rect(&initial, "Home").unwrap().center();
    let library = label_rect(&initial, "Library").unwrap().center();
    assert!(
        draw(vec![Event::PointerMoved(home), button(home, true)])
            .1
            .is_empty()
    );
    assert!(draw(vec![Event::PointerMoved(library)]).1.is_empty());
    let (release, requests) = draw(vec![button(library, false)]);
    assert_eq!(requests, [1]);
    assert_eq!(indicator(&release).unwrap(), indicator(&initial).unwrap());
}

#[test]
fn keyboard_reveals_before_paint_and_only_release_commits() {
    let mut s = Scene::new(true, false);
    s.rail(8, 8, 224., false, vec![]);
    s.rail(
        8,
        8,
        224.,
        false,
        vec![key(Key::Tab, true), key(Key::Tab, false)],
    );
    let focus = s.ctx.memory(|m| m.focused()).unwrap();
    let (r, out) = s.rail(
        8,
        8,
        224.,
        false,
        vec![key(Key::End, true), key(Key::End, false)],
    );
    assert!(!r.changed());
    assert_eq!(s.selected, 0);
    assert_ne!(s.ctx.memory(|m| m.focused()), Some(focus));
    let last = label_rect(&out, "Seven").unwrap();
    assert_eq!(last.height(), ROW);
    assert!(label_rect(&out, "Zero").is_none());
    let (down, _) = s.rail(8, 8, 224., false, vec![key(Key::Space, true)]);
    assert!(!down.changed() && !down.clicked());
    let (up, out) = s.rail(8, 8, 224., false, vec![key(Key::Space, false)]);
    assert!(up.changed());
    assert_eq!(s.selected, 7);
    assert_eq!(indicator(&out), Some(last));
    let (response, out) = s.rail(
        8,
        8,
        224.,
        false,
        vec![key(Key::Home, true), key(Key::Home, false)],
    );
    assert!(!response.changed());
    assert_eq!(label_rect(&out, "Zero").unwrap().height(), ROW);
    assert_eq!(s.selected, 7);
}

#[test]
fn arrows_move_focus_and_a_key_cannot_activate_the_new_focus_owner() {
    for rtl in [false, true] {
        let mut scene = Scene::new(false, rtl);
        scene.frame(vec![]);
        // With the toggle enabled, find the first tab in traversal order.
        let mut focused = false;
        for _ in 0..4 {
            scene.frame(vec![key(Key::Tab, true), key(Key::Tab, false)]);
            let focus = scene.ctx.memory(|m| m.focused()).unwrap();
            if scene.ctx.read_response(focus).unwrap().rect.width() > CAPSULE {
                focused = true;
                break;
            }
        }
        assert!(focused);
        scene.frame(vec![key(Key::Enter, true)]);
        let arrow = if rtl { Key::ArrowLeft } else { Key::ArrowRight };
        let (r, _) = scene.frame(vec![key(arrow, true), key(arrow, false)]);
        assert!(!r.changed());
        scene.frame(vec![key(Key::Enter, false)]);
        assert_eq!(scene.selected, 0);
        let (r, _) = scene.frame(vec![key(Key::Enter, true), key(Key::Enter, false)]);
        assert!(r.changed());
        assert_eq!(scene.selected, 1);
    }
}

#[test]
fn collapsed_drag_returns_across_the_boundary_in_both_directions() {
    for rtl in [false, true] {
        let mut scene = Scene::new(false, rtl);
        let (_, out) = scene.frame(vec![]);
        let home = label_rect(&out, "Home").unwrap();
        let direction = if rtl { -1. } else { 1. };
        let start = if rtl {
            home.left_center()
        } else {
            home.right_center()
        } - vec2(direction * 3., 0.);
        let across = start + vec2(direction * 15., 0.);
        scene.frame(vec![Event::PointerMoved(start), button(start, true)]);
        scene.frame(vec![Event::PointerMoved(across)]);
        scene.frame(vec![Event::PointerMoved(start)]);
        assert!(!scene.frame(vec![button(start, false)]).0.changed());
        assert_eq!(scene.selected, 0);
        scene.frame(vec![Event::PointerMoved(start), button(start, true)]);
        scene.frame(vec![
            Event::PointerMoved(across),
            Event::PointerMoved(across + vec2(0., 25.)),
        ]);
        assert!(
            scene
                .frame(vec![button(across + vec2(0., 25.), false)])
                .0
                .changed()
        );
        assert_eq!(scene.selected, 1);
    }
}

#[test]
fn a_complete_drag_between_frames_respects_the_first_axis_and_direction() {
    for rtl in [false, true] {
        let mut s = Scene::new(false, rtl);
        let (_, out) = s.frame(vec![]);
        let home = label_rect(&out, "Home").unwrap().center();
        let library = label_rect(&out, "Library").unwrap().center();
        let swipe = |vertical: bool| {
            vec![
                Event::PointerMoved(home),
                button(home, true),
                Event::PointerMoved(if vertical {
                    home + vec2(0., 20.)
                } else {
                    library
                }),
                Event::PointerMoved(library),
                button(library, false),
            ]
        };
        let (cancelled, _) = s.frame(swipe(true));
        assert!(!cancelled.changed() && !cancelled.clicked());
        assert_eq!(s.selected, 0);
        let (committed, _) = s.frame(swipe(false));
        assert!(committed.changed() && committed.clicked());
        assert_eq!(s.selected, 1);
    }
}

#[test]
fn row_gaps_header_and_capsule_end_padding_are_not_destinations() {
    for rtl in [false, true] {
        let mut s = Scene::new(true, rtl);
        s.selected = 2;
        let (_, out) = s.frame(vec![]);
        let home = label_rect(&out, "Home").unwrap();
        let library = label_rect(&out, "Library").unwrap();
        for pos in [
            home.center_top() - vec2(0., 1.),
            home.center_bottom() + vec2(0., 2.),
            library.center_bottom(),
        ] {
            s.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
            let (r, _) = s.frame(vec![button(pos, false)]);
            assert!(!r.changed() && !r.clicked(), "{pos:?}");
            assert_eq!(s.selected, 2);
        }
        s.expanded = false;
        s.selected = 0;
        let (_, out) = s.frame(vec![]);
        let last = label_rect(&out, "Library").unwrap();
        let pos = if rtl {
            last.left_center() - vec2(1., 0.)
        } else {
            last.right_center() + vec2(1., 0.)
        };
        let (r, _) = s.frame(vec![
            Event::PointerMoved(pos),
            button(pos, true),
            button(pos, false),
        ]);
        assert!(!r.changed() && !r.clicked());
        assert_eq!(s.selected, 0);
    }
}

#[test]
fn overlapping_flying_rows_use_the_nearest_visible_slot_in_both_directions() {
    for rtl in [false, true] {
        let mut s = Scene::new(false, rtl);
        s.selected = 1;
        s.animate = true;
        s.frame(vec![]);
        s.expanded = true;
        for _ in 0..4 {
            s.frame(vec![]);
        }
        let (_, out) = s.frame(vec![]);
        let home = label_rect(&out, "Home").unwrap();
        let library = label_rect(&out, "Library").unwrap();
        let pos = pos2(home.center().x, library.top() + 1.);
        assert!(home.contains(pos) && library.contains(pos));
        let down = s.frame(vec![Event::PointerMoved(pos), button(pos, true)]).0;
        assert!(!down.changed());
        assert_eq!(s.selected, 1);
        let (up, _) = s.frame(vec![button(pos, false)]);
        assert!(up.changed() && up.clicked());
        assert_eq!(s.selected, 0);
    }
}

#[test]
fn a_scrollable_panel_keeps_a_stationary_hold_until_up_but_cancels_on_swipe() {
    let mut s = Scene::new(true, false);
    let (_, out) = s.rail(
        8,
        8,
        224.,
        false,
        vec![Event::PointerMoved(pos2(100., 211.))],
    );
    let one = label_rect(&out, "One").unwrap().center();
    let (_, pressed) = s.rail(
        8,
        8,
        224.,
        false,
        vec![Event::PointerMoved(one), button(one, true)],
    );
    assert_eq!(label_rect(&pressed, "One").unwrap().center(), one);
    let (_, jitter) = s.rail(
        8,
        8,
        224.,
        false,
        vec![Event::PointerMoved(one - vec2(0., 3.))],
    );
    assert_eq!(label_rect(&jitter, "One").unwrap().center(), one);
    for _ in 0..50 {
        let (r, _) = s.rail(8, 8, 224., false, vec![]);
        assert!(!r.changed() && !r.clicked());
    }
    let (r, out) = s.rail(8, 8, 224., false, vec![button(one, false)]);
    assert!(r.changed() && r.clicked());
    assert_eq!(s.selected, 1);
    let two = label_rect(&out, "Two").unwrap().center();
    let end = two - vec2(0., 64.);
    s.rail(
        8,
        8,
        224.,
        false,
        vec![Event::PointerMoved(two), button(two, true)],
    );
    s.rail(8, 8, 224., false, vec![Event::PointerMoved(end)]);
    let (r, out) = s.rail(8, 8, 224., false, vec![button(end, false)]);
    assert!(!r.changed() && !r.clicked());
    assert_eq!(s.selected, 1);
    assert!(label_rect(&out, "Zero").is_none());
}

#[test]
fn a_press_started_during_collapse_uses_the_settled_slot_for_later_motion() {
    for rtl in [false, true] {
        let mut s = Scene::new(true, rtl);
        s.selected = 1;
        s.animate = true;
        s.frame(vec![]);
        s.expanded = false;
        let (_, out) = s.frame(vec![]);
        let origin = library(&out);
        s.frame(vec![Event::PointerMoved(origin), button(origin, true)]);
        for _ in 0..45 {
            s.frame(vec![]);
        }
        let (_, out) = s.frame(vec![]);
        let delta = label_rect(&out, "Home").unwrap().center().x
            - label_rect(&out, "Library").unwrap().center().x;
        let end = origin + vec2(delta, 0.);
        s.frame(vec![Event::PointerMoved(end)]);
        assert_eq!(s.selected, 1);
        let (r, _) = s.frame(vec![button(end, false)]);
        assert!(r.clicked() && r.changed());
        assert_eq!(s.selected, 0);
    }
}

#[test]
fn native_holds_can_cancel_and_restart_without_a_mouse_echo() {
    use egui::TouchPhase::{Cancel, End, Move, Start};
    for rtl in [false, true] {
        let mut s = Scene::new(false, rtl);
        let (_, out) = s.frame(vec![]);
        let home = label_rect(&out, "Home").unwrap().center();
        let other = label_rect(&out, "Library").unwrap().center();
        s.frame(vec![touch(1, home, Start)]);
        s.frame(vec![touch(1, other, Move)]);
        let (r, _) = s.frame(vec![touch(1, other, Cancel), touch(2, home, Start)]);
        assert!(!r.changed() && !r.clicked());
        s.frame(vec![touch(2, other, Move)]);
        let (r, _) = s.frame(vec![
            key(Key::Escape, true),
            touch(2, other, End),
            touch(3, home, Start),
        ]);
        assert!(!r.changed() && !r.clicked());
        s.frame(vec![key(Key::Escape, false)]);
        for _ in 0..40 {
            assert!(!s.frame(vec![]).0.clicked());
        }
        s.frame(vec![touch(3, other, Move)]);
        s.frame(vec![touch(3, home, Move), touch(3, other, Move)]);
        assert_eq!(s.selected, 0);
        let (r, _) = s.frame(vec![touch(3, other, End)]);
        assert!(r.changed() && r.clicked());
        assert_eq!(s.selected, 1);
    }
}

#[test]
fn moving_the_parent_layer_cannot_drag_a_stationary_contact() {
    use egui::TouchPhase::{End, Move, Start};
    for rtl in [false, true] {
        let mut s = Scene::new(false, rtl);
        let (panel, out) = s.frame(vec![]);
        let pos = library(&out);
        let home = label_rect(&out, "Home").unwrap().center();
        s.frame(vec![touch(1, pos, Start)]);
        let translation = egui::emath::TSTransform::from_translation(pos - home);
        s.ctx.set_transform_layer(panel.layer_id, translation);
        s.frame(vec![touch(1, pos, Move)]);
        let (r, _) = s.frame(vec![touch(1, pos, End)]);
        assert!(r.changed());
        assert_eq!(s.selected, 1);
    }
}

#[test]
fn contact_owns_the_gesture_until_its_own_release_or_cancel() {
    for cancel_owner in [false, true] {
        let mut s = Scene::new(false, false);
        let (_, out) = s.frame(vec![]);
        let pos = library(&out);
        s.frame(vec![
            Event::PointerMoved(pos),
            button(pos, true),
            touch(1, pos, egui::TouchPhase::Start),
        ]);
        s.frame(vec![
            touch(2, pos, egui::TouchPhase::Start),
            touch(
                if cancel_owner { 1 } else { 2 },
                pos,
                egui::TouchPhase::Cancel,
            ),
        ]);
        let (r, _) = s.frame(vec![
            button(pos, false),
            touch(1, pos, egui::TouchPhase::End),
        ]);
        assert_eq!(r.clicked(), !cancel_owner);
        assert_eq!(r.changed(), !cancel_owner);
        assert_eq!(s.selected, usize::from(!cancel_owner));
    }
}

#[test]
fn cancelling_a_second_touch_keeps_the_original_mouse_press() {
    use egui::TouchPhase::{Cancel, Start};

    for expanded in [false, true] {
        let mut scene = Scene::new(expanded, false);
        let (_, out) = scene.frame(vec![]);
        let mouse = library(&out);
        let finger = label_rect(&out, "Home").unwrap().center();
        scene.frame(vec![Event::PointerMoved(mouse), button(mouse, true)]);
        scene.frame(vec![touch(7, finger, Start), touch(7, finger, Cancel)]);
        let (response, _) = scene.frame(vec![button(mouse, false)]);
        assert!(response.changed() && response.clicked());
        assert_eq!(scene.selected, 1);
    }
}

#[test]
fn separate_touch_cancellations_do_not_steal_the_mouse_after_a_frame_boundary() {
    use egui::TouchPhase::{Cancel, Start};

    let mut scene = Scene::new(false, false);
    let (_, out) = scene.frame(vec![]);
    let mouse = library(&out);
    scene.frame(vec![Event::PointerMoved(mouse), button(mouse, true)]);
    scene.frame(vec![touch(7, mouse, Start), touch(8, mouse, Start)]);
    scene.frame(vec![touch(8, mouse, Cancel)]);
    scene.frame(vec![touch(7, mouse, Cancel)]);
    let (response, _) = scene.frame(vec![button(mouse, false)]);
    assert!(response.clicked() && response.changed());
    assert_eq!(scene.selected, 1);
}

#[test]
fn removed_rail_cannot_commit_an_old_press_when_it_returns() {
    let mut s = Scene::new(false, false);
    let (_, out) = s.frame(vec![]);
    let pos = library(&out);
    s.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
    let _ = s.ctx.run(RawInput::default(), |_| {});
    let (release, _) = s.frame(vec![button(pos, false)]);
    assert!(!release.clicked() && !release.changed());
    assert_eq!(s.selected, 0);
}

#[test]
fn internal_expansion_and_last_primary_survive_destination_count_changes() {
    let mut s = Scene::new(true, false);
    s.selected = 1;
    let (r, _) = s.rail(3, 2, 500., true, vec![]);
    let toggle = r.rect.min + vec2(38., 34.);
    s.rail(
        3,
        2,
        500.,
        true,
        vec![Event::PointerMoved(toggle), button(toggle, true)],
    );
    s.rail(3, 2, 500., true, vec![button(toggle, false)]);
    let (r, out) = s.rail(3, 2, 500., true, vec![]);
    assert_eq!(r.rect.height(), CAPSULE);
    let primary = indicator(&out).unwrap();
    s.selected = 2;
    let (r, out) = s.rail(4, 2, 500., true, vec![]);
    assert_eq!(r.rect.height(), CAPSULE);
    assert_eq!(indicator(&out), Some(primary));
    let (r, out) = s.rail(4, 1, 500., true, vec![]);
    assert_eq!(r.rect.height(), CAPSULE);
    let chip = indicator(&out).unwrap();
    let zero = label_rect(&out, "Zero").unwrap();
    assert!((chip.center() - zero.center()).length() < 1.);
    assert!((chip.width() - zero.width()).abs() < 1.1);
}

#[test]
fn a_smaller_viewport_keeps_the_selected_row_visible() {
    let mut s = Scene::new(true, false);
    s.selected = 7;
    s.rail(8, 4, 720., false, vec![]);
    let (_, out) = s.rail(8, 4, 224., false, vec![]);
    assert_eq!(label_rect(&out, "Seven").unwrap().height(), ROW);
    let (_, out) = s.rail(8, 4, 720., false, vec![]);
    assert_eq!(label_rect(&out, "Zero").unwrap().height(), ROW);
}

#[test]
fn toggle_renders_above_destination_content() {
    let mut s = Scene::new(false, false);
    let (r, out) = s.frame(vec![]);
    let center = r.rect.left_center() + vec2(28., 0.);
    let toggle = out
        .shapes
        .iter()
        .position(|e| matches!(&e.shape,Shape::Mesh(m) if m.calc_bounds().contains(center)))
        .unwrap();
    let last = out
        .shapes
        .iter()
        .rposition(|e| matches!(&e.shape, Shape::Text(_)))
        .unwrap();
    assert!(toggle > last);
}

#[test]
fn changing_reading_direction_cancels_the_original_slot_owner() {
    let mut s = Scene::new(false, false);
    let (_, out) = s.frame(vec![]);
    let pos = library(&out);
    s.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
    s.rtl = true;
    let (r, _) = s.frame(vec![button(pos, false)]);
    assert!(!r.changed());
    assert_eq!(s.selected, 0);
}

#[test]
fn removing_the_pressed_destination_cancels_it_and_keeps_valid_selection() {
    let mut s = Scene::new(false, false);
    let (_, out) = s.rail(4, 4, 380., false, vec![]);
    let pos = label_rect(&out, "Three").unwrap().center();
    s.rail(
        4,
        4,
        380.,
        false,
        vec![Event::PointerMoved(pos), button(pos, true)],
    );
    s.rail(2, 2, 380., false, vec![Event::PointerMoved(pos)]);
    let (r, _) = s.rail(2, 2, 380., false, vec![button(pos, false)]);
    assert!(!r.changed());
    assert_eq!(s.selected, 0);
}

#[test]
fn end_never_sends_focus_to_transparent_secondary_rows() {
    let mut s = Scene::new(false, false);
    s.animate = true;
    s.rail(4, 2, 480., false, vec![]);
    s.rail(
        4,
        2,
        480.,
        false,
        vec![key(Key::Tab, true), key(Key::Tab, false)],
    );
    s.expanded = true;
    let (_, out) = s.rail(
        4,
        2,
        480.,
        false,
        vec![key(Key::End, true), key(Key::End, false)],
    );
    assert!(label_rect(&out, "Three").is_none());
    let owner = s.ctx.memory(|m| m.focused()).unwrap();
    let focus = s
        .ctx
        .read_response(owner)
        .expect("focus must have a visible target");
    let expected = label_rect(&out, "One").unwrap();
    assert!(expected.contains(focus.rect.center()));
    assert_eq!(s.selected, 0);
}

#[test]
fn expanded_to_capsule_press_stays_inside_the_panel_outline() {
    let mut s = Scene::new(true, false);
    s.frame(vec![]);
    s.expanded = false;
    let (_, out) = s.frame(vec![]);
    let pos = library(&out);
    let (r, out) = s.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
    let path = squircle_points(r.rect, 22.);
    let colors = [
        Color32::BLACK.gamma_multiply(0.16),
        Color32::WHITE.gamma_multiply(0.26),
    ];
    let geometry = out
        .shapes
        .iter()
        .find_map(|e| match &e.shape {
            Shape::Vec(children) => children.iter().find_map(|shape| match shape {
                Shape::Mesh(mesh) if filled(shape, colors).is_some() => Some(mesh),
                _ => None,
            }),
            _ => None,
        })
        .expect("the edge of the pressed chip needs clipping");
    assert!(!geometry.indices.is_empty());
    for v in &geometry.vertices {
        for (&a, &b) in path.iter().zip(path.iter().cycle().skip(1)) {
            let d = (b - a).rot90().normalized().dot(v.pos - a);
            assert!(d <= 0.001, "{:?} outside by {d}", v.pos);
        }
    }
}

fn filled(shape: &Shape, colors: [Color32; 2]) -> Option<Rect> {
    // Corner-crossing draws are tessellated by the panel's convex clip.
    match shape {
        Shape::Path(path) if colors.contains(&path.fill) => Some(Rect::from_points(&path.points)),
        Shape::Vec(shapes) => shapes.iter().find_map(|s| filled(s, colors)),
        Shape::Mesh(m) if m.vertices.iter().any(|v| colors.contains(&v.color)) => {
            Some(m.calc_bounds())
        }
        _ => None,
    }
}

fn indicator(out: &FullOutput) -> Option<Rect> {
    let colors = [
        Color32::BLACK.gamma_multiply(0.06),
        Color32::WHITE.gamma_multiply(0.12),
    ];
    out.shapes
        .iter()
        .find_map(|entry| filled(&entry.shape, colors))
}

fn library(out: &FullOutput) -> Pos2 {
    out.shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            Shape::Text(text) if text.galley.text() == "Library" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn custom_indicator_previews_the_drag_but_tint_waits_for_selection() {
    let ctx = Context::default();
    let mut selected = 0;
    let rest = Color32::from_rgb(24, 135, 108);
    let held = Color32::from_rgb(59, 100, 168);
    let active = Color32::from_rgb(59, 6, 179);
    let idle = Color32::from_rgb(97, 69, 48);
    let mut render = |mut expanded, events| {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.style_mut().animation_time = 0.;
                        ui.add(
                            GlassNavigationRail::new(&mut selected, &["Home", "Library"], &[])
                                .expanded(&mut expanded)
                                .dynamic_color(false)
                                .selected_color(active)
                                .unselected_color(idle)
                                .indicator_color(rest)
                                .indicator_pressed_color(held)
                                .overlay(true),
                        );
                    });
            },
        );
        (selected, out)
    };
    let tint = |out: &FullOutput, name| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == name => {
                    Some(t.galley.job.sections[0].format.color)
                }
                _ => None,
            })
            .unwrap()
    };
    let chip = |out: &FullOutput, fill| {
        out.shapes
            .iter()
            .find_map(|s| filled(&s.shape, [fill; 2]))
            .unwrap()
    };
    let (_, initial) = render(false, vec![]);
    let home = label_rect(&initial, "Home").unwrap().center();
    let other = library(&initial);
    assert!(chip(&initial, rest).contains(home));
    assert_eq!(tint(&initial, "Library"), idle);
    render(false, vec![Event::PointerMoved(home), button(home, true)]);
    let (index, preview) = render(false, vec![Event::PointerMoved(other)]);
    assert_eq!(index, 0);
    assert_eq!(tint(&preview, "Home"), active);
    assert!(chip(&preview, held).contains(other));
    let (index, committed) = render(false, vec![button(other, false)]);
    assert_eq!(index, 1);
    assert!(chip(&committed, rest).contains(other));
    assert_eq!(tint(&committed, "Library"), active);
    let (_, expanded) = render(true, vec![]);
    assert!(chip(&expanded, rest).contains(library(&expanded)));
    assert_eq!(tint(&expanded, "Home"), idle);
}

#[test]
fn invalid_selection_stays_unset_until_a_user_selects_a_destination() {
    for expanded in [false, true] {
        let mut scene = Scene::new(expanded, false);
        scene.selected = usize::MAX;
        let (hit, out) = scene.frame(vec![]);
        assert_eq!(scene.selected, usize::MAX);
        assert!(!hit.changed());
        assert!(indicator(&out).is_none());
        let label = library(&out);
        scene.frame(vec![Event::PointerMoved(label), button(label, true)]);
        assert_eq!(scene.selected, usize::MAX);
        let (hit, out) = scene.frame(vec![button(label, false)]);
        assert!(hit.changed());
        assert_eq!(scene.selected, 1);
        assert!(indicator(&out).is_some());
        scene.selected = 3;
        let (hit, out) = scene.frame(vec![]);
        assert!(!hit.changed());
        assert_eq!(scene.selected, 3);
        assert!(indicator(&out).is_none());
    }
}

#[test]
fn interrupted_rebounds_restart_at_the_visible_panel_edge_in_both_directions() {
    for rtl in [false, true] {
        let mut scene = Scene::new(true, rtl);
        scene.animate = true;
        let edge = |scene: &mut Scene| {
            let rect = scene.frame(vec![]).0.rect;
            if rtl {
                800. - rect.right()
            } else {
                rect.left()
            }
        };
        assert_eq!(edge(&mut scene), MARGIN);
        for target in [false, true, false, true] {
            let before = edge(&mut scene);
            scene.expanded = target;
            let after = edge(&mut scene);
            assert!((before - after).abs() < 0.01, "{before} -> {after}");
            for _ in 0..5 {
                edge(&mut scene);
            }
        }
        for _ in 0..45 {
            edge(&mut scene);
        }
        assert_eq!(edge(&mut scene), MARGIN);
    }
}

fn focus_toggle(scene: &mut Scene) {
    scene.frame(vec![]);
    let width = if scene.expanded { CAPSULE } else { 38. };
    // Tab past the primary and optional secondary destinations.
    for _ in 0..4 {
        scene.frame(vec![key(Key::Tab, true), key(Key::Tab, false)]);
        if let Some(owner) = scene.ctx.memory(|m| m.focused())
            && scene
                .ctx
                .read_response(owner)
                .is_some_and(|r| r.rect.width() == width)
        {
            return;
        }
    }
    panic!("toggle missing from keyboard traversal");
}

#[test]
fn toggle_holds_through_key_repeat_and_switches_once_on_release() {
    for (expanded, action) in [(false, Key::Space), (true, Key::Enter)] {
        let mut scene = Scene::new(expanded, false);
        focus_toggle(&mut scene);
        for _ in 0..3 {
            let (hit, _) = scene.frame(vec![key(action, true)]);
            assert!(!hit.clicked() && !hit.changed());
            assert_eq!(scene.expanded, expanded);
        }
        let (hit, _) = scene.frame(vec![key(action, false)]);
        assert!(hit.clicked() && !hit.changed());
        assert_eq!(scene.expanded, !expanded);
        assert_eq!(scene.selected, 0);
    }
}

#[test]
fn escape_cancels_keyboard_and_pointer_toggle_presses() {
    let mut scene = Scene::new(false, false);
    focus_toggle(&mut scene);
    scene.frame(vec![key(Key::Space, true)]);
    scene.frame(vec![key(Key::Escape, true), key(Key::Escape, false)]);
    let (hit, _) = scene.frame(vec![key(Key::Space, false)]);
    assert!(!hit.clicked() && !scene.expanded);
    let center = hit.rect.left_center() + vec2(28., 0.);
    scene.frame(vec![Event::PointerMoved(center), button(center, true)]);
    scene.frame(vec![key(Key::Escape, true), key(Key::Escape, false)]);
    let (hit, _) = scene.frame(vec![button(center, false)]);
    assert!(!hit.clicked() && !scene.expanded);
    scene.frame(vec![button(center, true)]);
    scene.frame(vec![button(center, false)]);
    assert!(scene.expanded);
}

#[test]
fn collapsed_toggle_dims_its_glyph_without_painting_a_press_background() {
    let mut scene = Scene::new(false, false);
    let (hit, out) = scene.frame(vec![]);
    let center = hit.rect.left_center() + vec2(28., 0.);
    let alpha = |out: &FullOutput| {
        out.shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Mesh(mesh) if mesh.calc_bounds().contains(center) => {
                    Some(mesh.vertices[0].color.a())
                }
                _ => None,
            })
            .unwrap()
    };
    let initial = alpha(&out);
    let (_, pressed) = scene.frame(vec![Event::PointerMoved(center), button(center, true)]);
    assert!(!scene.expanded);
    assert_eq!(alpha(&pressed), (initial as f32 * 0.6).round() as u8);
    assert!(
        !pressed
            .shapes
            .iter()
            .any(|entry| matches!(&entry.shape, Shape::Path(p)
        if (Rect::from_points(&p.points).size() - Vec2::splat(38.)).length() < 0.01))
    );
    let (_, released) = scene.frame(vec![button(center, false)]);
    assert_eq!(alpha(&released), initial);
    assert!(scene.expanded);
}

#[test]
fn halfway_labels_icons_and_badges_fly_from_the_unexpanded_slot() {
    let row = Rect::from_min_size(pos2(50., 20.), vec2(160., 40.));
    let (lead, _) = label_geometry(94., 60., 226., 0.5, true, None);
    for rtl in [false, true] {
        let x = |x| if rtl { row.right() - x } else { x - row.left() };
        for (badge, alpha, start, badge_x, badge_y) in [
            (0., 0., 32.5, 0., 0.),
            (6., 1., 30., 56.25, 11.5),
            (16., 1., 27.5, 52., 8.),
            (16., 0.5, 30., 50.25, 8.),
        ] {
            let (at, icon, bounds) = row_content(
                (row, row.width()),
                lead,
                0.5,
                vec2(60., 18.),
                (Vec2::splat(badge), alpha),
                rtl,
                (1., false, true),
            );
            assert_eq!(x(at.x + if rtl { 60. } else { 0. }), start);
            assert_eq!(x(icon.x), 10.5);
            if badge > 0. {
                assert_eq!(x(if rtl { bounds.right() } else { bounds.left() }), badge_x);
                assert_eq!(bounds.top() - row.top(), badge_y);
            }
        }
    }
    assert_eq!(label_geometry(34., 70., 226., 0.5, true, None), (0., 100.));
    assert_eq!(
        label_geometry(94., 60., 226., 0.5, false, None),
        (48., 166.)
    );
}

#[test]
fn hidden_capsule_springs_preserve_interruptions_without_requesting_repaints() {
    let mut hidden = State::new(true, Some(0), 2, 2, &[0., 80., 170.]);
    let mut visible = hidden.clone();
    let aim = [80., 170.];
    let dt = 1. / 32.;
    assert!(!hidden.step_indicator(aim, None, false, dt, 0.));
    for frame in 0..3 {
        assert!(visible.step_indicator(aim, None, true, dt, frame as f64 / 32.));
    }
    assert!(hidden.step_indicator(aim, None, true, dt, 2. / 32.));
    for (a, b) in hidden.indicator.iter().zip(&visible.indicator) {
        assert!((a.value() - b.value()).abs() < 0.001);
    }
    assert!(!hidden.step_indicator(aim, None, false, dt, 3. / 32.));
    assert!(!hidden.step_indicator(aim, None, true, dt, 3.));
    assert_eq!(hidden.indicator.map(|edge| edge.value()), aim);
}

#[test]
fn divider_flies_from_the_last_slot_and_compensates_for_scroll() {
    let panel = Rect::from_min_size(pos2(30., 10.), vec2(250., 500.));
    let slots = [52., 146., 226.];
    for rtl in [false, true] {
        for (t, x, y, width) in [
            (0., 158., 22., 56.),
            (0.5, 91., 83.125, 129.),
            (1., 24., 144.25, 202.),
        ] {
            let rect = divider_bounds(
                panel,
                (2, slots[1], slots[2] - slots[1]),
                226.,
                20.,
                t,
                rtl,
                |value| value,
            );
            let start = if rtl {
                panel.right() - rect.right()
            } else {
                rect.left() - panel.left()
            };
            assert_eq!(
                (start, rect.top() - panel.top(), rect.width()),
                (x, y, width)
            );
        }
    }
}

#[test]
fn secondary_icon_and_label_share_one_fade_after_the_divider_spring() {
    for rtl in [false, true] {
        let mut scene = Scene::new(false, rtl);
        scene.animate = true;
        scene.selected = 2;
        scene.frame(vec![]);
        scene.expanded = true;
        for _ in 0..4 {
            scene.frame(vec![]);
        }
        let (hit, out) = scene.frame(vec![]);
        let (row, text) = out
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Text(text) if text.galley.text() == "More" => Some((entry.clip_rect, text)),
                _ => None,
            })
            .unwrap();
        let icon = out
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Mesh(mesh) if entry.clip_rect == row => Some(mesh),
                _ => None,
            })
            .unwrap();
        let label_alpha = text.galley.job.sections[0].format.color.a();
        assert!((1..255).contains(&label_alpha));
        assert_eq!(icon.vertices[0].color.a(), label_alpha);
        let offset = if rtl {
            row.right() - text.pos.x - text.galley.size().x
        } else {
            text.pos.x - row.left()
        };
        assert!((offset - 48.).abs() < 0.01);
        let divider_y = out
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::LineSegment { points, stroke } if stroke.width == 0.5 => Some(points[0].y),
                _ => None,
            })
            .unwrap();
        let divider_t = (divider_y - hit.rect.top() - 22.25) / (164.25 - 22.);
        let row_t = (row.top() - hit.rect.top() - 3.) / (173. - 3.);
        assert!(divider_t > row_t && divider_t < 1., "{divider_t} {row_t}");
        let chip = indicator(&out).unwrap();
        assert!((chip.top() - row.top()).abs() < 0.01);
    }
}

#[test]
fn secondary_selection_uses_the_last_primary_only_while_collapsed() {
    let mut scene = Scene::new(false, false);
    scene.selected = 1;
    let primary = indicator(&scene.frame(vec![]).1).unwrap();
    scene.selected = 2;
    let (hit, out) = scene.frame(vec![]);
    assert!(!hit.changed());
    assert_eq!(indicator(&out), Some(primary));
    scene.expanded = true;
    let (hit, out) = scene.frame(vec![]);
    assert!(!hit.changed());
    assert_eq!(scene.selected, 2);
    assert_eq!(indicator(&out).unwrap().top(), hit.rect.top() + 173.);
}

#[test]
fn a_caller_can_reject_a_click_without_another_writeback() {
    for rtl in [false, true] {
        let mut scene = Scene::new(false, rtl);
        let (_, out) = scene.frame(vec![]);
        let original = indicator(&out).unwrap();
        let pos = library(&out);
        scene.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
        let (response, _) = scene.frame(vec![button(pos, false)]);
        assert!(response.changed());
        assert_eq!(scene.selected, 1);
        scene.selected = 0;
        let (response, out) = scene.frame(vec![]);
        assert!(!response.changed());
        assert_eq!(scene.selected, 0);
        assert_eq!(indicator(&out), Some(original));
    }
}

#[test]
fn holding_through_reversible_motion_can_cancel_without_committing() {
    for rtl in [false, true] {
        let mut scene = Scene::new(false, rtl);
        scene.animate = true;
        let (_, out) = scene.frame(vec![]);
        let original = indicator(&out).unwrap();
        let pos = library(&out);
        scene.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
        for expanded in [true, false] {
            scene.expanded = expanded;
            for _ in 0..50 {
                assert!(!scene.frame(vec![]).0.changed());
            }
        }
        let (_, out) = scene.frame(vec![]);
        let colors = [
            Color32::BLACK.gamma_multiply(0.16),
            Color32::WHITE.gamma_multiply(0.26),
        ];
        assert!(
            out.shapes
                .iter()
                .any(|e| filled(&e.shape, colors).is_some_and(|r| r.contains(pos)))
        );
        scene.frame(vec![Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(2),
            phase: egui::TouchPhase::Cancel,
            pos,
            force: None,
        }]);
        assert!(!scene.frame(vec![button(pos, false)]).0.changed());
        // The trailing edge has a 0.5 s period and settles later than the tint.
        for _ in 0..90 {
            scene.frame(vec![]);
        }
        assert_eq!(scene.selected, 0);
        assert_eq!(indicator(&scene.frame(vec![]).1), Some(original));
    }
}
