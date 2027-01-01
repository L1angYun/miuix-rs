// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{CentralPanel, Context, Event, Frame, PointerButton, RawInput, pos2};

const LABELS: [&str; 6] = ["One", "Two", "Three", "Four", "Five", "Six"];

struct Scene {
    ctx: Context,
    output: egui::FullOutput,
    selected_hit: Option<Response>,
    first_visible_hit: Option<Response>,
    view: Option<TabRowState>,
    width: f32,
    selected: usize,
    contour: bool,
    indication: Option<bool>,
    style: Option<crate::MiuixIndication>,
    colors: Option<TabRowColors>,
    radius: Option<f32>,
    rtl: bool,
}

impl Default for Scene {
    fn default() -> Self {
        let ctx = Context::default();
        Palette::LIGHT.apply(&ctx);
        Self {
            ctx,
            output: egui::FullOutput::default(),
            selected_hit: None,
            first_visible_hit: None,
            view: None,
            width: 300.,
            selected: 0,
            contour: true,
            indication: None,
            style: None,
            colors: None,
            radius: None,
            rtl: false,
        }
    }
}
impl Scene {
    fn frame(&mut self, time: f64, events: Vec<Event>) -> (Response, State) {
        let mut response = None;
        self.output = self.ctx.run(
            RawInput {
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let dir = if self.rtl {
                        Layout::right_to_left(Align::Min)
                    } else {
                        Layout::left_to_right(Align::Min)
                    };
                    ui.with_layout(dir, |ui| {
                        let mut row = TabRow::new(&mut self.selected, &LABELS)
                            .width(self.width)
                            .indication_style(self.style);
                        if let Some(colors) = self.colors {
                            row = row.colors(colors);
                        }
                        if let Some(radius) = self.radius {
                            row = row.corner_radius(radius);
                        }
                        if let Some(visible) = self.indication {
                            row = row.indication(visible);
                        }
                        if !self.contour {
                            row = row.plain();
                        }
                        if let Some(view) = &mut self.view {
                            row = row.list_state(view);
                        }
                        let hit = ui.add(row);
                        // egui swaps this_pass and prev_pass at end_pass. Read
                        // the current bounds now, while this_pass is current.
                        self.selected_hit = ctx.read_response(hit.id.with(self.selected));
                        self.first_visible_hit = self
                            .view
                            .as_ref()
                            .and_then(TabRowState::first_visible_item)
                            .and_then(|(index, _)| ctx.read_response(hit.id.with(index)));
                        response = Some(hit);
                    });
                });
            },
        );
        let hit = response.unwrap();
        let state = State::load(&self.ctx, hit.id).unwrap();
        (hit, state)
    }
}

#[test]
fn custom_tab_tint_respects_the_visibility_switch_on_both_layouts() {
    let style = crate::MiuixIndication {
        color: Color32::RED,
        hover_alpha: 0.125,
        focus_alpha: 0.25,
        ..Default::default()
    };
    let count = |scene: &Scene, alpha| {
        let ink = style.color.gamma_multiply(alpha);
        scene
            .output
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, Shape::Path(p) if p.fill == ink))
            .count()
    };
    for contour in [true, false] {
        let mut scene = Scene {
            contour,
            width: 720.,
            style: Some(style),
            ..Default::default()
        };
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        scene.frame(0., vec![]);
        let pos = scene.selected_hit.as_ref().unwrap().rect.center();
        scene.frame(0.1, vec![Event::PointerMoved(pos)]);
        assert_eq!(count(&scene, 0.125), 0);
        scene.indication = Some(true);
        scene.frame(0.2, vec![]);
        assert_eq!(count(&scene, 0.125), 1);
        scene.selected_hit.as_ref().unwrap().request_focus();
        scene.frame(0.3, vec![]);
        assert_eq!(count(&scene, 0.375), 1);
        scene.style = None;
        scene.frame(0.4, vec![]);
        assert_eq!(count(&scene, 0.375), 0);
        assert_eq!(scene.selected, 0);
    }
}

#[test]
fn an_indication_clips_an_interior_label_to_its_own_tab_corners() {
    for plain in [false, true] {
        for indication in [false, true] {
            let ctx = Context::default();
            let mut selected = 1;
            let mut origin = egui::Pos2::ZERO;
            let output = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let colors = TabRowColors {
                        selected_content_color: Color32::RED,
                        ..TabRowColors::of(ui)
                    };
                    let tabs = TabRow::new(&mut selected, &["A", "HEADER", "C"])
                        .width(380.)
                        .height(120.)
                        .corner_radius(50.)
                        .content_alignment(Align2::LEFT_TOP)
                        .indication(indication)
                        .colors(colors);
                    let row = ui.add(if plain { tabs.plain() } else { tabs });
                    origin = ctx.read_response(row.id.with(1_usize)).unwrap().rect.min;
                });
            });
            // The middle tab is fully inside the row's mask. For its own
            // 50pt corner, the 45-degree tangent is x + y = 29.29pt.
            let mut nearest = f32::INFINITY;
            for job in ctx.tessellate(output.shapes, output.pixels_per_point) {
                if let egui::epaint::Primitive::Mesh(mesh) = job.primitive {
                    for vertex in mesh.vertices.iter().filter(|v| v.color == Color32::RED) {
                        let delta = vertex.pos - origin;
                        nearest = nearest.min(delta.x + delta.y);
                    }
                }
            }
            assert!(nearest.is_finite(), "interior text was lost");
            assert_eq!(
                nearest < 27.,
                !indication,
                "plain={plain}, nearest={nearest}"
            );
        }
    }
}

#[test]
fn minimum_width_makes_the_contour_row_scroll_and_resize_recenters() {
    let mut scene = Scene {
        selected: 4,
        ..Default::default()
    };
    let (hit, initial) = scene.frame(0., vec![]);
    assert_eq!(initial.layout.item, 62.);
    assert_eq!(initial.layout.max_scroll(), 107.);
    assert_eq!(initial.offset, 107.);
    assert_eq!(hit.rect.size(), vec2(300., 45.));
    scene.width = 420.;
    let (hit, wide) = scene.frame(0.1, vec![]);
    assert_eq!(wide.offset, 0.);
    assert!((wide.layout.extent() - 410.).abs() < 0.001);
    assert_eq!(hit.rect.width(), 420.);
    scene.width = 260.;
    scene.selected = 2;
    let (_, resizing) = scene.frame(0.2, vec![]);
    assert_eq!(resizing.offset, resizing.layout.centered(4));
    assert!(resizing.travel.is_some());
    let (hit, narrow) = scene.frame(1.2, vec![]);
    assert_eq!(narrow.offset, 40.);
    assert_eq!(
        scene.selected_hit.as_ref().unwrap().rect.center().x,
        hit.rect.center().x
    );
}

#[test]
fn resizing_and_selecting_in_one_frame_starts_at_the_last_settled_tab() {
    // TabRowResizeTest.selectionChangedWithAResizeStillAnimates.
    for contour in [false, true] {
        for rtl in [false, true] {
            let mut scene = Scene {
                width: 180.,
                selected: 2,
                contour,
                rtl,
                ..Default::default()
            };
            scene.frame(0., vec![]);
            scene.width = 206.;
            scene.selected = 4;
            let (row, start) = scene.frame(1., vec![]);
            let settled = scene
                .output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::Text(t) if t.galley.text() == "Three" => Some(shape.clip_rect),
                    _ => None,
                })
                .unwrap();
            assert_eq!(settled.center().x, row.rect.center().x);
            assert_eq!(start.indicator, if contour { 2. } else { 4. });
            let (_, moving) = scene.frame(1.04, vec![]);
            let (row, end) = scene.frame(2., vec![]);
            assert_ne!(moving.offset, start.offset);
            assert_ne!(moving.offset, end.offset);
            assert_eq!(end.indicator, 4.);
            assert_eq!(
                scene.selected_hit.as_ref().unwrap().rect.center().x,
                row.rect.center().x
            );
        }
    }
}

#[test]
fn direction_switch_mirrors_live_scroll_and_keeps_the_indicator_timeline() {
    for contour in [false, true] {
        for external in [false, true] {
            let mut scene = Scene {
                contour,
                view: external.then(TabRowState::default),
                ..Default::default()
            };
            scene.frame(0., vec![]);
            scene.selected = 4;
            scene.frame(1., vec![]);
            let (_, before) = scene.frame(1.06, vec![]);
            scene.rtl = true;
            let (row, after) = scene.frame(1.06, vec![]);
            assert!(!row.changed());
            assert!(after.travel.is_some());
            assert!((after.layout.reflect(after.offset) - before.offset).abs() < 0.01);
            assert_eq!(after.indicator, before.indicator);
            let (_, half) = scene.frame(1.1, vec![]);
            assert_eq!(half.indicator, if contour { 2. } else { 4. });
            assert!(half.offset < after.offset);
            scene.rtl = false;
            let (_, end) = scene.frame(2., vec![]);
            assert_eq!(end.offset, end.layout.centered(4));
            assert_eq!(end.indicator, 4.);
            assert!(end.travel.is_none() && end.slide.is_none());
        }
    }
}

#[test]
fn only_contour_indicator_animates_and_retargeting_keeps_the_current_position() {
    for contour in [true, false] {
        let mut scene = Scene {
            contour,
            ..Default::default()
        };
        scene.frame(0., vec![]);
        scene.selected = 4;
        let (_, start) = scene.frame(1., vec![]);
        assert_eq!(start.indicator, if contour { 0. } else { 4. });
        let (_, half) = scene.frame(1.1, vec![]);
        assert_eq!(half.indicator, if contour { 2. } else { 4. });
        scene.selected = 1;
        let (_, reversed) = scene.frame(1.1, vec![]);
        assert_eq!(reversed.indicator, if contour { 2. } else { 1. });
        let (_, end) = scene.frame(1.3, vec![]);
        assert_eq!(end.indicator, 1.);
    }
}

#[test]
fn returning_to_the_last_settled_tab_snaps_only_before_scroll_completion() {
    for contour in [false, true] {
        for rtl in [false, true] {
            let mut scene = Scene {
                contour,
                rtl,
                ..Default::default()
            };
            let (_, initial) = scene.frame(0., vec![]);
            scene.selected = 4;
            scene.frame(1., vec![]);
            let (_, forward) = scene.frame(1.06, vec![]);
            assert!(forward.travel.is_some());
            assert_ne!(forward.offset, initial.offset);
            scene.selected = 0;
            let (_, back) = scene.frame(1.07, vec![]);
            assert_eq!(back.offset, initial.offset);
            assert_eq!(back.indicator, 0.);
            assert!(back.travel.is_none() && back.slide.is_none());

            // A completed trip advances the settled index. This return
            // should now animate, even though it has the same destination.
            scene.selected = 4;
            scene.frame(2., vec![]);
            let (_, settled) = scene.frame(3., vec![]);
            assert!(settled.travel.is_none());
            scene.selected = 0;
            let (_, returning) = scene.frame(3.01, vec![]);
            assert!(returning.travel.is_some());
            assert_eq!(returning.offset, settled.offset);
            assert_eq!(returning.indicator, if contour { 4. } else { 0. });
        }
    }
}

#[test]
fn key_navigation_can_reveal_the_last_item_and_rtl_arrows_follow_the_screen() {
    for rtl in [false, true] {
        let mut scene = Scene {
            rtl,
            ..Default::default()
        };
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        let (hit, start) = scene.frame(0., vec![]);
        assert_eq!(start.offset, if rtl { 107. } else { 0. });
        let key = |key| Event::Key {
            key,
            pressed: true,
            repeat: false,
            physical_key: None,
            modifiers: Modifiers::NONE,
        };
        scene
            .ctx
            .memory_mut(|m| m.request_focus(hit.id.with(0_usize)));
        scene.frame(0.05, vec![]);
        scene.frame(0.1, vec![key(Key::End)]);
        assert_eq!(scene.selected, 5);
        let (_, last) = scene.frame(0.15, vec![]);
        assert_eq!(last.offset, if rtl { 0. } else { 107. });
        scene.frame(
            0.2,
            vec![key(if rtl { Key::ArrowRight } else { Key::ArrowLeft })],
        );
        assert_eq!(scene.selected, 4);
    }
}

#[test]
fn cancelled_or_disabled_tabs_never_replay_the_pointer_release() {
    for plain in [false, true] {
        for rtl in [false, true] {
            let ctx = Context::default();
            let mut selected = 0;
            let mut calls = Vec::new();
            let mut draw = |enabled: bool, events| {
                let mut center = egui::Pos2::ZERO;
                let mut clicked = false;
                let _ = ctx.run(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            let align = if rtl { Align::Max } else { Align::Min };
                            ui.with_layout(Layout::top_down(align), |ui| {
                                if !enabled {
                                    ui.disable();
                                }
                                let row = TabRow::new(&mut selected, &["A", "B"])
                                    .width(240.)
                                    .on_select(|i| calls.push(i));
                                let response = ui.add(if plain { row.plain() } else { row });
                                let tab = ctx.read_response(response.id.with(1usize)).unwrap();
                                assert_eq!(tab.enabled(), enabled);
                                assert_eq!(tab.sense.senses_click(), enabled);
                                assert_eq!(tab.sense.is_focusable(), enabled);
                                center = tab.rect.center();
                                clicked = response.clicked() || response.changed();
                            });
                        });
                    },
                );
                (center, clicked)
            };
            let pos = draw(true, vec![]).0;
            let button = |pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            draw(true, vec![Event::PointerMoved(pos), button(true)]);
            draw(false, vec![]);
            draw(true, vec![]);
            assert!(!draw(true, vec![button(false)]).1);
            draw(true, vec![button(true)]);
            draw(
                true,
                vec![Event::Touch {
                    device_id: egui::TouchDeviceId(1),
                    id: egui::TouchId(1),
                    phase: egui::TouchPhase::Cancel,
                    pos,
                    force: None,
                }],
            );
            assert!(!draw(true, vec![button(false)]).1);
            draw(true, vec![button(true)]);
            assert!(draw(true, vec![button(false)]).1);
            assert_eq!(calls, [1]);
            assert_eq!(selected, 1);
        }
    }
}

#[test]
fn drag_scrolls_the_strip_without_selecting_the_tab_under_the_finger() {
    let mut scene = Scene::default();
    let (hit, _) = scene.frame(0., vec![]);
    let start = pos2(hit.rect.right() - 20., hit.rect.center().y);
    let end = start - vec2(95., 0.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    scene.frame(0.1, vec![Event::PointerMoved(start), button(start, true)]);
    scene.frame(0.15, vec![Event::PointerMoved(end)]);
    let (_, state) = scene.frame(0.2, vec![button(end, false)]);
    assert!(state.offset > 0.);
    assert_eq!(scene.selected, 0);
}

#[test]
fn replacing_or_disabling_the_strip_does_not_resume_a_held_drag() {
    for (count, enabled) in [(0, true), (1, true), (5, true), (6, false)] {
        let ctx = Context::default();
        let mut selected = 0;
        let mut view = TabRowState::default();
        let mut draw = |n: usize, enabled: bool, events| {
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        if !enabled {
                            ui.disable();
                        }
                        ui.add(
                            TabRow::new(&mut selected, &LABELS[..n])
                                .width(176.)
                                .list_state(&mut view)
                                .on_select(|_| panic!("drag selected a tab")),
                        );
                    });
                },
            );
            view.offset()
        };
        let button = |x, pressed| Event::PointerButton {
            pos: pos2(x, 22.),
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let moved = |x| Event::PointerMoved(pos2(x, 22.));
        draw(6, true, vec![]);
        draw(6, true, vec![moved(144.), button(144., true)]);
        let scrolled = draw(6, true, vec![moved(105.)]);
        assert!(scrolled > 0.);
        draw(count, enabled, vec![]);
        let n = if count > 1 { count } else { 6 };
        let resting = if enabled { 0. } else { scrolled };
        assert_eq!(draw(n, true, vec![moved(90.)]), resting);
        assert_eq!(draw(n, true, vec![moved(68.)]), resting);
        assert_eq!(draw(n, true, vec![button(68., false)]), resting);
        draw(n, true, vec![moved(144.), button(144., true)]);
        assert!(draw(n, true, vec![moved(100.)]) > resting);
    }
}

#[test]
fn resize_during_a_slide_preserves_progress_then_centers_in_the_new_view() {
    let mut scene = Scene::default();
    scene.frame(0., vec![]);
    scene.selected = 4;
    scene.frame(1., vec![]);
    scene.width = 240.;
    let (_, half) = scene.frame(1.1, vec![]);
    assert_eq!(half.indicator, 2.);
    assert!(half.offset < half.layout.max_scroll());
    let (_, end) = scene.frame(2., vec![]);
    assert_eq!(end.indicator, 4.);
    assert_eq!(end.offset, 167.);
    assert!(end.travel.is_none() && end.slide.is_none());
}

#[test]
fn reselecting_a_tab_notifies_once_without_changing_the_response() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut activations = Vec::new();
    let mut draw = |events| {
        let mut hit = None;
        let _ = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    hit = Some(
                        ui.add(
                            TabRow::new(&mut selected, &LABELS[..3])
                                .width(300.)
                                .on_select(|index| activations.push(index)),
                        ),
                    );
                });
            },
        );
        hit.unwrap()
    };
    let pos = draw(vec![]).rect.center();
    let click = || {
        let mut events = vec![Event::PointerMoved(pos)];
        for pressed in [true, false] {
            events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        events
    };
    assert!(draw(click()).changed());
    assert!(!draw(click()).changed());
    assert_eq!(activations, [1, 1]);
}

#[test]
fn plain_desktop_selection_precedes_the_first_pixel_of_centering() {
    let ctx = crate::typography::test_metrics_context(true);
    let density = 1.75;
    ctx.set_pixels_per_point(density);
    let mut selected = 0;
    let mut draw = |frame: u32, pressed: Option<bool>| {
        let pos = pos2(339. / density, 20.);
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        let mut left = None;
        let input = RawInput {
            time: Some(f64::from(frame) / 60.),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let row = ui.add(
                    TabRow::new(&mut selected, &LABELS[..3])
                        .plain()
                        .width(678. / density),
                );
                let tab = ctx.read_response(row.id.with(1_usize)).unwrap();
                left = Some((tab.rect.left() - row.rect.left()) * density);
            });
        });
        (selected, left.unwrap())
    };
    // The 678px row has three 216px tabs and two 16px gaps. Centering
    // the second tab moves its left edge from 232 to 231 physical pixels.
    let idle = draw(5, None);
    assert_eq!((idle.0, idle.1.round()), (0, 232.));
    assert_eq!(draw(7, Some(true)), idle);
    assert_eq!(draw(8, None), idle);
    assert_eq!(draw(9, Some(false)), (1, idle.1));
    for frame in 10..=12 {
        assert_eq!(draw(frame, None), (1, idle.1));
    }
    let middle = draw(18, None);
    assert_eq!((middle.0, middle.1.round()), (1, 231.));
    assert_eq!(draw(57, None), middle);
}

#[test]
fn platform_indicator_uses_unrounded_spacing_relative_to_first_visible_tab() {
    egui::__run_test_ui(|ui| {
        let mut selected = 0;
        let mut layout = TabRow::new(&mut selected, &LABELS).metrics(ui);
        layout.platform = true;
        layout.density = 1.5;
        layout.item = 62.;
        layout.spacing = 5.;
        layout.gap = 8. / 1.5;
        // At 1.5x the LazyRow gap is 8px, but the indicator uses 7.5px.
        let view = Rect::from_min_size(pos2(0., 0.), vec2(300., 35.));
        let area = Rect::from_min_size(pos2(-70., 0.), vec2(layout.extent(), 35.));
        let left = layout.indicator_left(area, view, 3.);
        // Scroll by one 101px stride plus 4px, then advance two tabs.
        assert!((left * 1.5 - 197.).abs() < 0.001);
        layout.rtl = true;
        let area = area.translate(vec2(view.right() + 70. - area.right(), 0.));
        assert!(
            ((view.right() - layout.indicator_left(area, view, 3.) - layout.item) * 1.5 - 197.)
                .abs()
                < 0.001
        );
    });
}

#[test]
fn long_rows_register_only_visible_tabs_and_release_private_scroll_state() {
    let labels = vec!["Tab"; 10_000];
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut selected = 5_000;
        let mut id = Id::NULL;
        let output = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let direction = if rtl {
                    Layout::right_to_left(Align::Min)
                } else {
                    Layout::left_to_right(Align::Min)
                };
                ui.with_layout(direction, |ui| {
                    id = ui.add(TabRow::new(&mut selected, &labels).width(200.)).id;
                });
            });
        });
        assert_eq!(
            output
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape, Shape::Text(_)))
                .count(),
            3
        );
        for i in [0, 4_998, 4_999, 5_000, 5_001, 5_002, 9_999_usize] {
            assert_eq!(
                ctx.read_response(id.with(i)).is_some(),
                (4_999..=5_001).contains(&i)
            );
        }
        assert!(State::load(&ctx, id).unwrap().scroll.is_some());
        assert_eq!(ctx.data(|d| d.count::<ScrollState>()), 0);
        let _ = ctx.run(RawInput::default(), |_| {});
        assert!(State::load(&ctx, id).is_none());
    }
}

#[test]
fn keyboard_focus_survives_frames_outside_the_scroll_view() {
    let mut scene = Scene {
        width: 120.,
        ..Default::default()
    };
    let (row, _) = scene.frame(0., vec![]);
    scene
        .ctx
        .memory_mut(|m| m.request_focus(row.id.with(0_usize)));
    scene.frame(0.05, vec![]);
    let key = |key| Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    scene.frame(0.1, vec![key(Key::End)]);
    scene.frame(0.11, vec![]);
    scene.frame(0.12, vec![]);
    assert!(scene.ctx.memory(|m| m.has_focus(row.id.with(5_usize))));
    scene.frame(0.13, vec![key(Key::ArrowLeft)]);
    assert_eq!(scene.selected, 4);
}

#[test]
fn offscreen_keyboard_destination_is_announced_before_scrolling_and_stays_clickable() {
    use egui::output::OutputEvent;

    let mut scene = Scene {
        width: 120.,
        ..Default::default()
    };
    scene.ctx.options_mut(|o| o.screen_reader = true);
    let (row, _) = scene.frame(0., vec![]);
    let key = |key| Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    scene.frame(0.05, vec![key(Key::Tab)]);
    assert!(matches!(
        scene.output.platform_output.events.as_slice(),
        [OutputEvent::FocusGained(info)] if info.label.as_deref() == Some("One")
    ));
    scene.frame(0.1, vec![key(Key::End)]);
    let target = row.id.with(5_usize);
    let pending = scene.selected_hit.as_ref().unwrap();
    assert_eq!(pending.id, target);
    assert!(!pending.interact_rect.is_positive());
    assert!(matches!(
        scene.output.platform_output.events.as_slice(),
        [OutputEvent::FocusGained(info)]
            if info.label.as_deref() == Some("Six") && info.selected == Some(true)
    ));
    assert!(
        !scene
            .output
            .shapes
            .iter()
            .any(|s| { matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Six") })
    );
    let (hit, _) = scene.frame(0.11, vec![key(Key::Enter)]);
    assert!(hit.clicked() && !hit.changed());
    assert!(matches!(
        scene.output.platform_output.events.as_slice(),
        [OutputEvent::Clicked(info)] if info.label.as_deref() == Some("Six")
    ));
    let (_, settled) = scene.frame(0.6, vec![]);
    assert_eq!(settled.offset, settled.layout.max_scroll());
    let arrived = scene.selected_hit.as_ref().unwrap();
    assert_eq!(arrived.id, target);
    assert!(arrived.interact_rect.is_positive());
    assert!(
        scene
            .output
            .shapes
            .iter()
            .any(|s| { matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Six") })
    );
    assert!(scene.output.platform_output.events.is_empty());
}

#[test]
fn tab_width_uses_spacing_contour_padding_and_a_soft_maximum() {
    egui::__run_test_ui(|ui| {
        let tabs = |width, plain: bool| {
            let mut selected = 1;
            let row = TabRow::new(&mut selected, &LABELS[..3])
                .width(width)
                .height(58.)
                .min_tab_width(70.)
                .max_tab_width(90.)
                .corner_radius(15.)
                .item_spacing(6.);
            if plain { row.plain() } else { row }.metrics(ui)
        };
        let small = tabs(200., false);
        assert_eq!((small.height, small.radius, small.item), (58., 15., 70.));
        assert_eq!(small.max_scroll(), 32.);
        let wide = tabs(352., false);
        assert_eq!(wide.item, 110.);
        assert_eq!(wide.max_scroll(), 0.);
        let plain = tabs(352., true);
        assert_eq!(plain.inset, 0.);
        assert_eq!(plain.height, 58.);
    });
}

#[test]
fn active_and_resting_labels_use_scoped_sizes_colors_and_logical_alignment() {
    for contour in [true, false] {
        for rtl in [true, false] {
            let ctx = Context::default();
            let mut selected = 0;
            let mut id = Id::NULL;
            let styles = TextStyles {
                body1: TextStyle::new(20.),
                body2: TextStyle::new(18.),
                ..TextStyles::default()
            };
            let output = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let dir = if rtl {
                        Layout::right_to_left(Align::Min)
                    } else {
                        Layout::left_to_right(Align::Min)
                    };
                    ui.with_layout(dir, |ui| {
                        styles.scope(ui, |ui| {
                            let colors = TabRowColors {
                                content_color: Color32::GREEN,
                                selected_content_color: Color32::RED,
                                ..TabRowColors::of(ui)
                            };
                            let row = TabRow::new(&mut selected, &["A", "B"])
                                .width(280.)
                                .colors(colors)
                                // Inspect the un-clipped vector text; clipping
                                // itself is covered by the squircle regression.
                                .corner_radius(0.)
                                .content_alignment(Align2::LEFT_TOP);
                            id = ui.add(if contour { row } else { row.plain() }).id;
                        });
                    });
                });
            });
            for (index, expected) in [Color32::RED, Color32::GREEN].into_iter().enumerate() {
                let label = ["A", "B"][index];
                let text = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == label => Some(t),
                        _ => None,
                    })
                    .unwrap();
                let format = &text.galley.job.sections[0].format;
                assert_eq!(format.font_id.size, if contour { 18. } else { 20. });
                assert_eq!(format.color, expected);
                let tab = ctx.read_response(id.with(index)).unwrap().rect;
                let pad = if contour { 0. } else { 12. };
                let x = if rtl {
                    tab.right() - pad - text.galley.size().x
                } else {
                    tab.left() + pad
                };
                assert!((text.pos.x - x).abs() < 0.01 && (text.pos.y - tab.top()).abs() < 0.01);
            }
        }
    }
}

#[test]
fn an_external_viewport_aligns_the_requested_item_without_selecting_it() {
    for contour in [true, false] {
        for rtl in [true, false] {
            let mut scene = Scene {
                contour,
                rtl,
                width: 150.,
                view: Some(TabRowState::default()),
                ..Default::default()
            };
            scene.frame(0., vec![]);
            scene.view.as_mut().unwrap().scroll_to_item(2);
            let (row, state) = scene.frame(0.1, vec![]);
            assert!(!row.changed() && !row.clicked());
            assert_eq!(scene.selected, 0);
            let stride = if contour { 67. } else { 85. };
            let view = scene.view.unwrap();
            assert_eq!(view.offset(), stride * 2.);
            assert_eq!(view.first_visible_item(), Some((2, 0.)));
            let tab = scene.first_visible_hit.as_ref().unwrap();
            assert_eq!(tab.id, row.id.with(2_usize));
            let clip = row.rect.shrink(state.layout.inset);
            assert!(tab.interact_rect.is_positive());
            if rtl {
                assert_eq!(tab.rect.right(), clip.right());
            } else {
                assert_eq!(tab.rect.left(), clip.left());
            }
            assert!(
                scene
                    .output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Three"))
            );

            // The same tab stays visible. Its hit target must move on the
            // request frame, even if the previous pass also registered it.
            let aligned = tab.rect;
            scene.view.as_mut().unwrap().scroll_to(2. * stride + 7.);
            scene.frame(0.2, vec![]);
            let shifted = scene.first_visible_hit.as_ref().unwrap();
            assert_eq!(shifted.id, row.id.with(2_usize));
            assert_eq!(
                shifted.rect,
                aligned.translate(vec2(if rtl { 7. } else { -7. }, 0.))
            );
            // Forget the ephemeral widget and its private ScrollArea.
            let _ = scene.ctx.run(RawInput::default(), |_| {});
            assert!(State::load(&scene.ctx, row.id).is_none());
            scene.frame(0.3, vec![]);
            assert_eq!(scene.view.unwrap().first_visible_item(), Some((2, 7.)));
            scene.rtl = !rtl;
            scene.frame(0.35, vec![]);
            assert_eq!(scene.view.unwrap().first_visible_item(), Some((2, 7.)));
            scene.width = 200.;
            scene.frame(0.4, vec![]);
            assert_eq!(scene.view.unwrap().offset(), 0.);
        }
    }
}

#[test]
fn scrolling_commands_replace_each_other_and_yield_to_later_selections() {
    let mut scene = Scene {
        width: 140.,
        view: Some(TabRowState::default()),
        ..Default::default()
    };
    scene.frame(0., vec![]);
    scene.view.as_mut().unwrap().animate_scroll_to_item(3);
    scene.frame(1., vec![]);
    scene.frame(1.04, vec![]);
    let moving = scene.view.unwrap().offset();
    assert!(moving > 0. && moving < 201.);
    let view = scene.view.as_mut().unwrap();
    view.scroll_to_item(1);
    view.scroll_to(32.);
    view.scroll_to(f32::NAN);
    view.scroll_to(f32::INFINITY);
    scene.frame(1.05, vec![]);
    scene.frame(2., vec![]);
    assert_eq!(scene.view.unwrap().offset(), 32.);
    assert_eq!(scene.selected, 0);

    scene.selected = 5;
    scene.frame(3., vec![]);
    scene.frame(3.04, vec![]);
    scene.view.as_mut().unwrap().scroll_to(-10.);
    let (_, state) = scene.frame(3.1, vec![]);
    assert!(state.travel.is_none() && state.slide.is_some());
    let (_, state) = scene.frame(4., vec![]);
    assert_eq!((state.indicator, scene.view.unwrap().offset()), (5., 0.));

    scene.ctx.style_mut(|s| s.animation_time = 0.);
    scene
        .view
        .as_mut()
        .unwrap()
        .animate_scroll_to_item(usize::MAX);
    let (_, end) = scene.frame(4.1, vec![]);
    assert_eq!(scene.view.unwrap().offset(), end.layout.max_scroll());
    assert!(end.travel.is_none());
    scene.selected = 2;
    let (_, centered) = scene.frame(4.2, vec![]);
    assert_eq!(centered.offset, centered.layout.centered(2));
    scene.width = 500.;
    scene.frame(4.3, vec![]);
    let view = scene.view.unwrap();
    assert_eq!((view.offset(), view.max_offset()), (0., 0.));
}

#[test]
fn an_explicit_jump_stops_drag_momentum_and_never_changes_the_selection() {
    let mut scene = Scene {
        width: 160.,
        view: Some(TabRowState::default()),
        ..Default::default()
    };
    let (row, _) = scene.frame(0., vec![]);
    let start = row.rect.center() + vec2(40., 0.);
    let end = start - vec2(75., 0.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    scene.frame(0.1, vec![Event::PointerMoved(start), button(start, true)]);
    scene.frame(0.13, vec![Event::PointerMoved(end)]);
    scene.frame(0.15, vec![button(end, false)]);
    assert!(scene.view.unwrap().offset() > 0.);
    scene.view.as_mut().unwrap().scroll_to_item(1);
    scene.frame(0.16, vec![]);
    scene.frame(0.17, vec![]);
    assert_eq!((scene.view.unwrap().offset(), scene.selected), (67., 0));
    assert_eq!(scene.ctx.data(|d| d.count::<ScrollState>()), 0);
}

#[test]
fn previewing_a_page_keeps_the_controlled_glass_row_independent_on_a_repeat_pass() {
    use crate::{GlassTabColors, GlassTabRow};
    let ctx = Context::default();
    let mut selected = 0;
    let mut view = crate::TabRowState::default();
    view.scroll_to_item(2);
    let mut calls = Vec::new();
    let mut target = None;
    for click in [false, true] {
        let mut input = RawInput::default();
        if let Some(pos) = target {
            input.events.push(Event::PointerMoved(pos));
            for pressed in [true, false] {
                input.events.push(Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        let mut passes = 0;
        let out = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let row = ui.add(
                    TabRow::new(&mut selected, &LABELS)
                        .controlled(true)
                        .width(150.)
                        .list_state(&mut view)
                        .on_select(|index| calls.push(index)),
                );
                assert!(!row.changed());
                target = Some(
                    ctx.read_response(row.id.with(2_usize))
                        .unwrap()
                        .rect
                        .center(),
                );
                let glass = ui.add(
                    GlassTabRow::new(&mut selected, &["Alpha", "Beta", "Gamma"])
                        .width(150.)
                        .scrollable(true)
                        .controlled(true)
                        .colors(GlassTabColors {
                            selected_content_color: Some(Color32::RED),
                            ..Default::default()
                        }),
                );
                assert!(!glass.changed());
                passes += 1;
                if click && ctx.current_pass_index() == 0 {
                    ctx.request_discard("Repeat tab layout");
                }
            });
        });
        if click {
            assert_eq!(passes, 2);
        }
        assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
            if t.galley.text() == "Alpha" && t.fallback_color == Color32::RED)));
        assert_eq!((view.offset(), selected), (134., 0));
    }
    assert_eq!(calls, [2]);
}

#[test]
fn empty_rows_keep_both_boxes_and_the_next_widgets_id() {
    for (plain, height, inset, item, gap) in [(true, 42., 0., 76., 9.), (false, 45., 5., 62., 5.)] {
        for rtl in [false, true] {
            let ctx = Context::default();
            let mut selected = 1;
            let mut view = TabRowState::default();
            let mut following = None;
            for count in [0, LABELS.len(), 0, 1] {
                let mut bounds = Rect::NOTHING;
                let output = ctx.run(RawInput::default(), |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let layout = if rtl {
                            Layout::right_to_left(Align::Min)
                        } else {
                            Layout::left_to_right(Align::Min)
                        };
                        ui.with_layout(layout, |ui| {
                            let colors = TabRowColors {
                                selected_background_color: Color32::RED,
                                background_color: Color32::BLUE,
                                ..TabRowColors::of(ui)
                            };
                            let row = TabRow::new(&mut selected, &LABELS[..count])
                                .width(240.)
                                .colors(colors)
                                .list_state(&mut view)
                                .on_select(|_| panic!("layout change selected a tab"));
                            let row = if plain { row.plain() } else { row };
                            assert_eq!(row.is_scrollable(ui), count == LABELS.len());
                            let hit = ui.add(row);
                            assert!(!hit.changed());
                            bounds = hit.rect;
                            let next = ui.next_auto_id();
                            assert_eq!(*following.get_or_insert(next), next);
                        });
                    });
                });
                assert_eq!(bounds.size(), vec2(240., height));
                assert_eq!(selected, 1);
                if count == 0 {
                    assert_eq!(view.first_visible_item(), None);
                    let fill = |color| {
                        output.shapes.iter().find_map(|s| match &s.shape {
                            Shape::Path(p) if p.fill == color => Some(Rect::from_points(&p.points)),
                            Shape::Rect(r) if r.fill == color => Some(r.rect),
                            _ => None,
                        })
                    };
                    assert_eq!(fill(Color32::BLUE), Some(bounds));
                    let track = bounds.shrink(inset);
                    let x = if rtl {
                        track.right() - 2. * item - gap
                    } else {
                        track.left() + item + gap
                    };
                    assert_eq!(
                        fill(Color32::RED),
                        Some(Rect::from_min_size(
                            pos2(x, track.top()),
                            vec2(item, track.height())
                        ))
                    );
                    assert!(
                        !output
                            .shapes
                            .iter()
                            .any(|s| matches!(s.shape, Shape::Text(_)))
                    );
                }
            }
        }
    }
}

#[test]
fn pending_item_waits_for_content_and_uses_the_enclosing_reading_direction() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut view = TabRowState::default();
    view.scroll_to_item(2);
    for (labels, clipped) in [
        (&LABELS[..0], false),
        (&LABELS[..], true),
        (&LABELS[..], false),
    ] {
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut slot = ui.new_child(
                    UiBuilder::new()
                        .layout(Layout::left_to_right(Align::Min))
                        .ui_stack_info(
                            egui::UiStackInfo::default().with_tag_value("miuix.reading.rtl", true),
                        ),
                );
                if clipped {
                    slot.set_clip_rect(Rect::NOTHING);
                }
                let row = slot.add(
                    TabRow::new(&mut selected, labels)
                        .width(150.)
                        .list_state(&mut view),
                );
                if labels.is_empty() || clipped {
                    assert!(view.first_visible_item().is_none());
                } else {
                    let third = ctx.read_response(row.id.with(2_usize)).unwrap();
                    assert_eq!(third.rect.right(), row.rect.right() - CONTOUR_PADDING);
                    assert_eq!(view.first_visible_item(), Some((2, 0.)));
                }
            });
        });
    }
}

#[test]
fn fractional_rtl_item_jumps_report_the_requested_index_at_the_boundary() {
    egui::__run_test_ui(|ui| {
        let mut selected = 0;
        let mut layout = TabRow::new(&mut selected, &["Tab"; 12])
            .width(150.)
            .metrics(ui);
        layout.rtl = true;
        layout.density = 1.5;
        layout.item = 62.;
        layout.gap = 8. / layout.density;
        layout.inset = layout.gap;
        let mut view = TabRowState::default();
        let mut state = State::new(layout, 0);
        for index in 0..8 {
            state.update(ui, 0, 0., Some(Request::Item(index)));
            view.record(&state);
            assert_eq!(view.first_visible_item(), Some((index, 0.)));
        }
    });
}

fn covers(shape: &Shape, color: Color32, point: egui::Pos2) -> bool {
    match shape {
        Shape::Mesh(mesh) => mesh.triangles().any(|tri| {
            let vertices = tri.map(|index| mesh.vertices[index as usize]);
            vertices.iter().all(|v| v.color == color)
                && in_triangle(point, vertices[0].pos, vertices[1].pos, vertices[2].pos)
        }),
        Shape::Vec(shapes) => shapes.iter().any(|shape| covers(shape, color, point)),
        Shape::Path(path) => path.fill == color && in_polygon(&path.points, point),
        Shape::Rect(rect) => rect.fill == color && rect.rect.contains(point),
        _ => false,
    }
}

fn in_triangle(point: egui::Pos2, a: egui::Pos2, b: egui::Pos2, c: egui::Pos2) -> bool {
    let side = |a: egui::Pos2, b: egui::Pos2, p: egui::Pos2| {
        f64::from(b.x - a.x) * f64::from(p.y - a.y) - f64::from(b.y - a.y) * f64::from(p.x - a.x)
    };
    let d1 = side(a, b, point);
    let d2 = side(b, c, point);
    let d3 = side(c, a, point);
    let negative = d1 < 0. || d2 < 0. || d3 < 0.;
    let positive = d1 > 0. || d2 > 0. || d3 > 0.;
    !(negative && positive)
}

fn in_polygon(points: &[egui::Pos2], point: egui::Pos2) -> bool {
    let mut inside = false;
    for (index, &a) in points.iter().enumerate() {
        let b = points[(index + points.len() - 1) % points.len()];
        if (a.y > point.y) != (b.y > point.y)
            && point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x
        {
            inside = !inside;
        }
    }
    inside
}

#[test]
fn squircle_clip_keeps_a_scrolled_indicator_inside_the_rounded_viewport() {
    let colors = TabRowColors {
        background_color: Color32::BLUE,
        content_color: Color32::TRANSPARENT,
        selected_background_color: Color32::RED,
        selected_content_color: Color32::TRANSPARENT,
    };
    for (contour, radius) in [
        (true, None),
        (true, Some(14.)),
        (true, Some(0.)),
        (false, None),
        (false, Some(0.)),
    ] {
        for rtl in [false, true] {
            let mut view = TabRowState::default();
            view.scroll_to(30.);
            let mut scene = Scene {
                contour,
                rtl,
                colors: Some(colors),
                radius,
                view: Some(view),
                ..Default::default()
            };
            let (hit, state) = scene.frame(0., vec![]);
            assert!((scene.view.unwrap().offset() - 30.).abs() < 0.01);
            let view = hit.rect.shrink(state.layout.inset);
            let layout_radius = state.layout.radius;
            assert_eq!(
                layout_radius,
                radius.unwrap_or(if contour { 8. } else { 12. })
            );
            let painted = |point| {
                scene.output.shapes.iter().any(|shape| {
                    shape.clip_rect.contains(point) && covers(&shape.shape, Color32::RED, point)
                })
            };
            let start = |x| {
                if rtl {
                    view.right() - x
                } else {
                    view.left() + x
                }
            };
            for y in [view.top() + 0.5, view.bottom() - 0.5] {
                // The plain row and a zero-radius contour have no rounded mask.
                assert_eq!(
                    painted(pos2(start(0.5), y)),
                    !contour || layout_radius == 0.,
                    "rtl={rtl}, contour={contour}, radius={layout_radius}, y={y}"
                );
                assert!(painted(pos2(start(layout_radius + 1.), y)));
            }
            assert!(painted(pos2(start(1.), view.center().y)));
        }
    }
}

#[test]
fn desktop_contour_clip_shares_pixel_edges_with_the_scrolled_indicator_and_hover() {
    for rtl in [false, true] {
        let ctx = crate::typography::test_metrics_context(true);
        let scale = 1.5;
        ctx.set_pixels_per_point(scale);
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut view = TabRowState::default();
        view.scroll_to(30.);
        let mut selected = 0;
        let mut bounds = Rect::NOTHING;
        let mut draw = |events| {
            let output = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        // Both axes start a quarter pixel beyond a physical edge.
                        let slot = Rect::from_min_size(pos2(13.5, 15.5), vec2(240., 64.));
                        let dir = if rtl {
                            Layout::right_to_left(Align::Min)
                        } else {
                            Layout::left_to_right(Align::Min)
                        };
                        let mut ui = ui.new_child(UiBuilder::new().max_rect(slot).layout(dir));
                        let colors = TabRowColors {
                            selected_background_color: Color32::RED,
                            ..TabRowColors::of(&ui)
                        };
                        bounds = ui
                            .add(
                                TabRow::new(&mut selected, &LABELS)
                                    .list_state(&mut view)
                                    .colors(colors)
                                    .indication(true)
                                    .indication_style(crate::MiuixIndication {
                                        color: Color32::GREEN,
                                        hover_alpha: 1.,
                                        ..Default::default()
                                    }),
                            )
                            .rect;
                    });
                },
            );
            (output, bounds)
        };
        let (_, row) = draw(vec![]);
        let logical = row.shrink(CONTOUR_PADDING.round_to_pixels(scale));
        let viewport = logical.round_to_pixels(scale);
        assert_ne!(viewport, logical);
        let start = |rect: Rect| if rtl { rect.right() } else { rect.left() };
        let hover = pos2(
            start(viewport) + if rtl { -12. } else { 12. },
            viewport.center().y,
        );
        let (output, _) = draw(vec![Event::PointerMoved(hover)]);
        for color in [Color32::RED, Color32::GREEN] {
            let painted = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::Path(path) if path.fill == color => {
                        Some(Rect::from_points(&path.points))
                    }
                    _ => None,
                })
                .expect("missing selected or hover fill");
            assert!((start(painted) - start(viewport)).abs() < 0.001);
            assert!((painted.top() - viewport.top()).abs() < 0.001);
            assert!((painted.bottom() - viewport.bottom()).abs() < 0.001);
        }
    }
}
