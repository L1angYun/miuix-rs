// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{CentralPanel, Context, Event, Frame, PointerButton, RawInput, pos2};

const LABELS: [&str; 6] = ["One", "Two", "Three", "Four", "Five", "Six"];

struct Scene {
    ctx: Context,
    output: egui::FullOutput,
    selected_hit: Option<Response>,
    width: f32,
    selected: usize,
    contour: bool,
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
            width: 300.,
            selected: 0,
            contour: true,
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
                        let mut row = TabRow::new(&mut self.selected, &LABELS).width(self.width);
                        if !self.contour {
                            row = row.plain();
                        }
                        let hit = ui.add(row);
                        // egui swaps this_pass and prev_pass at end_pass. Read
                        // the current bounds now, while this_pass is current.
                        self.selected_hit = ctx.read_response(hit.id.with(self.selected));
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
    let (hit, narrow) = scene.frame(0.2, vec![]);
    assert_eq!(narrow.offset, 40.);
    assert_eq!(
        scene.selected_hit.as_ref().unwrap().rect.center().x,
        hit.rect.center().x
    );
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
