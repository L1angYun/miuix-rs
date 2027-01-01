// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from OverlayListPopupTouchReleaseTest.kt (Apache-2.0).

use super::*;
use egui::{
    CentralPanel, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Sense, TouchDeviceId,
    TouchId, TouchPhase,
};

#[test]
fn only_popup_content_uses_the_default_tween() {
    let mut motion = Motion::default();
    motion.update(0., true, 0., true);
    motion.update(0.1, true, 0., true);
    let (_, content, dim) = motion.values();
    assert_eq!(content, crate::fast_out_slow_in(0.5));
    assert_eq!(dim, crate::SinOutEasing.transform(0.1 / 0.3));
}

#[test]
fn frozen_menu_rows_follow_the_host_and_the_current_font_atlas() {
    use crate::{
        GlassDropdownPopup, GlassSecondaryPopup, GlassTransformPopup, glass_popup::MenuOptions,
    };

    #[derive(Clone, Copy, Debug)]
    enum Menu {
        List,
        Dropdown,
        Stacked,
        Secondary,
    }
    for menu in [Menu::List, Menu::Dropdown, Menu::Stacked, Menu::Secondary] {
        let ctx = Context::default();
        let frame = |time, frozen: bool, width, side| {
            let host = Rect::from_min_size(pos2(20., 30.), vec2(width, 430.));
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.))),
                    max_texture_side: Some(side),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        if side == 1024 {
                            // Move the text's texels even at unchanged DPI.
                            let _ = ui.painter().layout_no_wrap(
                                "ABCDE".into(),
                                egui::FontId::proportional(40.),
                                Color32::WHITE,
                            );
                        }
                        let rect =
                            Rect::from_min_size(pos2(host.right() - 64., 70.), vec2(44., 36.));
                        let anchor = ui.interact(rect, ui.id().with("anchor"), Sense::click());
                        let mut open = !frozen;
                        let content = |ui: &mut Ui| {
                            assert!(!frozen, "frozen {menu:?} reran its content");
                            ui.label("Frozen");
                        };
                        let _ = match menu {
                            Menu::List => ListPopup::new(&anchor)
                                .open(&mut open)
                                .window(true)
                                .bounds(host)
                                .min_width(240.)
                                .show(content),
                            Menu::Dropdown => GlassDropdownPopup::new(&anchor)
                                .open(open)
                                .window_bounds(host)
                                .width(240.)
                                .show_content(content),
                            Menu::Stacked => GlassTransformPopup::new(&anchor)
                                .window_bounds(host)
                                .width(240.)
                                .stacked(frozen)
                                .show_with(
                                    MenuOptions {
                                        open: Some(true),
                                        ..Default::default()
                                    },
                                    |ui, _| {
                                        egui::WidgetText::from("Frozen")
                                            .into_galley(
                                                ui,
                                                None,
                                                f32::INFINITY,
                                                egui::TextStyle::Body,
                                            )
                                            .size()
                                    },
                                    content,
                                ),
                            Menu::Secondary => GlassSecondaryPopup::new("child", rect)
                                .window_bounds(host)
                                .width(240.)
                                .show(ctx, &mut open, content),
                        };
                    });
                },
            );
            if frozen {
                let (clip, text) = out
                    .shapes
                    .iter()
                    .find_map(|entry| match &entry.shape {
                        Shape::Text(text) if text.galley.text() == "Frozen" => {
                            Some((entry.clip_rect, text))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {menu:?} at {time}"));
                let center = text.pos + text.galley.rect.center().to_vec2();
                assert!(
                    host.contains(center) && clip.contains(center),
                    "{menu:?}: {center:?} in {clip:?}"
                );
                assert_eq!(text.galley.pixels_per_point, ctx.pixels_per_point());
                let fresh = ctx.fonts(|fonts| fonts.layout_job((*text.galley.job).clone()));
                let vertices = &text.galley.rows[0].visuals.mesh.vertices;
                let expected = &fresh.rows[0].visuals.mesh.vertices;
                assert!(!vertices.is_empty() && vertices.len() == expected.len());
                assert!(vertices.iter().zip(expected).all(|(a, b)| a.uv == b.uv));
            }
        };
        for time in [0., 0.1, 0.8, 1.] {
            frame(time, false, 840., 2048);
        }
        frame(1.1, true, 340., 2048);
        ctx.set_pixels_per_point(1.5);
        frame(1.11, true, 160., 2048);
        frame(1.12, true, 160., 1024);
    }
}

#[test]
fn placement_accounts_for_host_offset_edges_and_the_actual_pivot() {
    use ListPopupAlign::*;
    let host = Rect::from_min_size(pos2(20., 30.), vec2(400., 400.));
    let anchor = Rect::from_min_size(pos2(170., 200.), vec2(60., 40.));
    let pos = |align: ListPopupAlign, height, rtl| {
        align.position(anchor, host, vec2(200., height), align.margins(), rtl)
    };
    assert_eq!(pos(Start, 100., false), pos2(170., 248.));
    assert_eq!(pos(Start, 100., true), pos(End, 100., false));
    assert_eq!(pos(TopEnd, 100., false), pos2(30., 240.));
    assert_eq!(pos(BottomStart, 100., false), pos2(170., 100.));
    let centered = Rect::from_min_size(pos(Start, 300., false), vec2(200., 300.));
    assert_eq!(centered.center().y, anchor.center().y);
    assert_eq!(layout::pivot(anchor, centered), centered.left_center());
    let near_bottom = anchor.translate(vec2(0., 140.));
    let above = Start.position(near_bottom, host, vec2(200., 100.), Start.margins(), false);
    assert_eq!(above, pos2(170., 232.));
    let covering = Rect::from_center_size(anchor.center(), vec2(240., 140.));
    assert_eq!(layout::pivot(anchor, covering), anchor.center());
}

#[test]
fn reveal_dim_and_predictive_back_have_separate_tracks() {
    let mut motion = Motion::default();
    motion.update(0., true, 0., true);
    motion.update(0.2, true, 0., true);
    let (_, alpha, dim) = motion.values();
    assert_eq!(alpha, 1.);
    assert!((dim - 0.866).abs() < 0.001);
    motion.update(0.6, true, 0.5, true);
    assert_eq!(motion.values().1, 0.5);
    motion.update(1.4, true, 0., true);
    assert_eq!(motion.values(), (1., 1., 1.));
    motion.update(1.4, false, 0., true);
    motion.update(1.448, false, 0., true);
    let partial = motion.values();
    assert!(partial.1 > 0. && partial.1 < 1.);
    motion.update(1.448, true, 0., true);
    assert_eq!(motion.values(), partial);
}

#[derive(Default)]
struct Scene {
    ctx: Context,
    time: f64,
    open: bool,
    anchor: Pos2,
    row: Pos2,
    bounds: Option<Rect>,
    client_frame: Option<crate::WindowComponentFrame>,
    area: Option<Rect>,
    area_layer: Option<LayerId>,
    back: f32,
    row_calls: usize,
    selected: usize,
    close_on_press: bool,
    last_selection: Option<usize>,
    underlying: usize,
    requests: usize,
    finished: usize,
    height: f32,
    area_height: f32,
    blue: bool,
    thumb: bool,
}

impl Scene {
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.016;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 600.))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let output = self.ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let anchor = ui.button("Open");
                self.anchor = anchor.rect.center();
                if ui
                    .allocate_response(ui.available_size(), Sense::click())
                    .clicked()
                {
                    self.underlying += 1;
                }
                let mut popup = OverlayListPopup::new(&anchor);
                popup.window_frame = self.client_frame;
                let popup = popup
                    .open(&mut self.open)
                    .bounds(self.bounds.unwrap_or(ctx.screen_rect()))
                    .back_progress(self.back)
                    .enable_window_dim(false)
                    .max_height(self.height)
                    .on_dismiss_request(|| self.requests += 1)
                    .on_dismiss_finished(|| self.finished += 1)
                    .show_rows(12, |ui, i| {
                        let (rect, row) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
                        ui.painter().rect_filled(rect, 0., Color32::BLUE);
                        if i == 0 {
                            self.row_calls += 1;
                            self.row = rect.center();
                            if self.close_on_press && row.is_pointer_button_down_on() {
                                ui.close();
                            }
                        }
                        if row.clicked() {
                            self.selected += 1;
                            self.last_selection = Some(i);
                            ui.close();
                        }
                    });
                if let Some(popup) = popup {
                    self.area_height = popup.response.rect.height();
                    self.area = Some(popup.response.rect);
                    self.area_layer = Some(popup.response.layer_id);
                }
            });
        });
        self.blue = output.shapes.iter().any(|s| {
            matches!(&s.shape, Shape::Rect(r) if r.fill.b() > 0 && r.fill.r() == 0 && r.fill.g() == 0)
        });
        self.thumb = output.shapes.iter().any(|s| {
            matches!(&s.shape, Shape::Rect(r) if r.rect.width() < 4. && r.rect.height() > 15. && r.fill.a() > 0)
        });
    }

    fn contact(&mut self, pos: Pos2, phase: TouchPhase) {
        let mut events = vec![Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(2),
            phase,
            pos,
            force: None,
        }];
        if phase != TouchPhase::End {
            events.push(Event::PointerMoved(pos));
        }
        if phase != TouchPhase::Move {
            events.push(Event::PointerButton {
                pos,
                pressed: phase == TouchPhase::Start,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            });
        }
        if phase == TouchPhase::End {
            events.push(Event::PointerGone);
        }
        self.frame(events);
    }

    fn tap(&mut self, pos: Pos2) {
        self.contact(pos, TouchPhase::Start);
        self.contact(pos, TouchPhase::End);
    }

    fn opened(height: f32) -> Self {
        let mut s = Self {
            height,
            ..Default::default()
        };
        s.frame(vec![]);
        s.tap(s.anchor);
        for _ in 0..36 {
            s.frame(vec![]);
        }
        assert!(s.open && s.blue && s.thumb);
        s
    }
}

#[test]
fn shrinking_a_context_menu_keeps_the_focused_action_visible_without_undoing_manual_scroll() {
    use crate::{DropdownEntry, DropdownItem, OverlayDropdownPopup};
    use egui::scroll_area::State as Scroll;
    for window in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut visible = false;
        let mut items = [DropdownItem::new("Action"); 6];
        items[5] = DropdownItem::new("Rename").selected(true);
        let entries = [DropdownEntry::new(&items)];
        let mut draw = |height, events| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., height))),
                events,
                ..Default::default()
            };
            let mut menu = None;
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = ui.button("Document");
                    visible |= anchor.secondary_clicked();
                    menu = Some(
                        OverlayDropdownPopup::new(&anchor, &entries)
                            .window(window)
                            .visible(visible)
                            .collapse_on_selection(false)
                            .show(ui),
                    );
                });
            });
            let menu = menu.unwrap();
            assert_eq!(crate::take_window_popup(&ctx), window && menu.expanded);
            menu
        };
        let anchor = draw(600., vec![]).response;
        let pos = anchor.rect.center();
        let click = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Secondary,
            modifiers: Modifiers::NONE,
        };
        draw(
            600.,
            vec![Event::PointerMoved(pos), click(true), click(false)],
        );
        let id = Popup::default_response_id(&anchor);
        let last_id = id.with((0usize, 5usize));
        // end_pass swaps the widget lists. read_response between frames
        // prefers this_pass, which still holds the discarded geometry.
        let tail = || ctx.viewport(|vp| *vp.prev_pass.widgets.get(last_id).unwrap());
        for height in [600., 160.] {
            assert!(draw(height, vec![]).expanded);
            let row = tail();
            assert!(ctx.memory(|m| m.has_focus(last_id)));
            assert!(
                row.interact_rect.contains(row.rect.center()),
                "window={window}, height={height}, row={row:?}"
            );
        }
        let enter = [true, false].map(|pressed| Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        assert_eq!(draw(160., enter.into()).activated, Some((0, 5)));

        // Scrolling away from the focused item is intentional.
        let state = ctx
            .data(|d| d.get_temp::<State>(id.with("miuix.list")))
            .unwrap();
        let scroll = state.picture.unwrap().scroll;
        let mut saved = Scroll::load(&ctx, scroll).unwrap();
        assert!(saved.offset.y > 0.);
        saved.offset.y = 0.;
        saved.store(&ctx, scroll);
        draw(160., vec![]);
        assert!(!tail().interact_rect.is_positive());
        draw(132., vec![]);
        assert_eq!(Scroll::load(&ctx, scroll).unwrap().offset.y, 0.);
    }
}

#[test]
fn resizing_an_open_list_flips_placement_and_hits_together() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let anchor = Rect::from_min_size(pos2(40., 300.), vec2(80., 28.));
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(400., 440.));
    let draw = |count| {
        let mut last = Rect::NOTHING;
        let mut panel = Rect::NOTHING;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let trigger = ui.interact(anchor, Id::new("resize"), Sense::click());
                    let mut open = true;
                    panel = ListPopup::new(&trigger)
                        .open(&mut open)
                        .show_rows(count, |ui, _| {
                            last = ui
                                .allocate_response(vec2(ui.available_width(), 44.), Sense::click())
                                .interact_rect;
                        })
                        .unwrap()
                        .response
                        .rect;
                });
            },
        );
        (panel, last)
    };
    draw(2);
    draw(2);
    for count in [6, 2] {
        let (panel, last) = draw(count);
        if count == 6 {
            assert_eq!(panel.bottom(), anchor.top() - 8.);
        } else {
            assert_eq!(panel.top(), anchor.bottom() + 8.);
        }
        assert_eq!(panel.height(), count as f32 * 44.);
        assert!(last.contains(panel.center_bottom() - vec2(0., 22.)));
    }
}

#[test]
fn a_stable_difference_between_measured_and_actual_height_does_not_poll() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = true;
    let mut actual = 0.;
    let estimate = vec2(200., 100.);
    for _ in 0..8 {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 600.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = ui.button("Open");
                    let list = ListPopup::new(&anchor)
                        .open(&mut open)
                        .measured_size(estimate)
                        .show(|ui| {
                            ui.allocate_space(vec2(ui.available_width(), 56.));
                        })
                        .unwrap();
                    actual = list.response.rect.height();
                });
            },
        );
    }
    assert!(open && actual < estimate.y);
    assert!(!ctx.has_requested_repaint(), "{:?}", ctx.repaint_causes());
}

#[test]
fn abandoning_a_preview_or_an_immediate_close_releases_the_input_transform() {
    for close in [false, true] {
        let mut s = Scene::opened(160.);
        s.ctx
            .options_mut(|options| options.max_passes = 1.try_into().unwrap());
        s.ctx.style_mut(|style| style.animation_time = 0.);
        if close {
            s.tap(s.row);
            assert!(!s.open && s.selected == 1);
        } else {
            s.back = 0.5;
            s.frame(vec![]);
        }
        let layer = s.area_layer.unwrap();
        assert!(s.ctx.layer_transform_to_global(layer).is_some());
        let _ = s.ctx.run(RawInput::default(), |_| {});
        assert!(s.ctx.layer_transform_to_global(layer).is_none());
    }
}

#[test]
fn a_single_pass_releases_the_entire_dismissed_layer() {
    for animate in [false, true] {
        let mut s = Scene::opened(160.);
        s.ctx
            .options_mut(|options| options.max_passes = 1.try_into().unwrap());
        if !animate {
            s.ctx.style_mut(|style| style.animation_time = 0.);
        }
        let row = s.row;
        s.tap(row);
        assert_eq!((s.open, s.selected, s.underlying), (false, 1, 0));
        s.tap(row);
        assert_eq!((s.selected, s.underlying, s.requests), (1, 1, 1));
        s.tap(s.anchor);
        assert!(s.open);
    }
}

#[test]
fn immediately_reopened_list_rejects_release_from_previous_row() {
    for (animate, release) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut scene = Scene::opened(160.);
        scene
            .ctx
            .options_mut(|o| o.max_passes = 1.try_into().unwrap());
        if !animate {
            scene.ctx.style_mut(|s| s.animation_time = 0.);
        }
        let row = scene.row;
        scene.close_on_press = true;
        scene.contact(row, TouchPhase::Start);
        assert!(!scene.open);
        scene.close_on_press = false;
        scene.open = true;
        let calls = scene.row_calls;
        if !release {
            scene.frame(vec![]);
            assert!(scene.open);
            assert_eq!(scene.row_calls, calls);
        }
        scene.contact(row, TouchPhase::End);
        assert!(scene.open);
        assert_eq!(
            (scene.selected, scene.requests, scene.underlying),
            (0, 1, 0)
        );
        scene.frame(vec![]);
        scene.tap(scene.row);
        assert_eq!(
            (scene.selected, scene.requests, scene.underlying),
            (1, 2, 0)
        );
    }
}

#[test]
fn closing_releases_the_first_wheel_over_the_old_rows_to_the_host() {
    for (animate, close_row) in [(true, false), (false, false), (true, true), (false, true)] {
        let ctx = Context::default();
        ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
        if !animate {
            ctx.style_mut(|s| s.animation_time = 0.);
        }
        let draw = |time, mut open, close, wheel: Option<Pos2>| {
            let mut raw = RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 600.))),
                ..Default::default()
            };
            if let Some(pos) = wheel {
                raw.events.push(Event::PointerMoved(pos));
                raw.events.push(Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -4.),
                    modifiers: Modifiers::NONE,
                });
            }
            let mut panel = None;
            let mut offset = 0.;
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |owner| {
                    let host = ScrollArea::vertical().show(owner, |ui| {
                        let anchor = ui.button("Menu");
                        panel = ListPopup::new(&anchor)
                            .open(&mut open)
                            .max_height(140.)
                            .show(|ui| {
                                ui.allocate_space(vec2(200., 600.));
                                if close {
                                    ui.close();
                                }
                            })
                            .map(|r| r.response.rect);
                        ui.allocate_space(vec2(400., 1200.));
                    });
                    offset = host.state.offset.y;
                });
            });
            (offset, panel, open)
        };
        draw(0., true, false, None);
        let pos = draw(1., true, false, None).1.unwrap().center();
        assert_eq!(draw(1.01, true, false, Some(pos)).0, 0.);
        if close_row {
            assert!(!draw(1.02, true, true, None).2);
        }
        // Aim directly at the old rows, including during an animated exit.
        assert_eq!(draw(1.03, false, false, Some(pos)), (4., None, false));
        assert!(draw(1.04, true, false, None).1.is_some());
        assert_eq!(draw(1.05, true, false, Some(pos)).0, 4.);
    }
}

#[test]
fn a_touch_beyond_the_enter_reveal_dismisses_without_selecting_a_hidden_row() {
    let mut s = Scene {
        height: 160.,
        ..Default::default()
    };
    s.frame(vec![]);
    s.tap(s.anchor);
    for _ in 0..3 {
        s.frame(vec![]);
    }
    let hidden = s.row + vec2(0., 88.);
    assert!(s.open && s.area.unwrap().contains(hidden));
    s.tap(hidden);
    assert_eq!(
        (s.open, s.selected, s.underlying, s.requests),
        (false, 0, 0, 1)
    );
    s.tap(hidden);
    assert_eq!(s.underlying, 1);
}

#[test]
fn predictive_back_hits_the_visible_row_at_its_scaled_position() {
    let mut s = Scene::opened(160.);
    s.back = 0.5;
    s.frame(vec![]);
    let origin = s.area.unwrap().min;
    let second = s.row + vec2(0., 44.);
    let scaled = origin + (second - origin) * 0.575;
    assert!(scaled.y < origin.y + 44.);
    s.tap(scaled);
    assert_eq!(s.last_selection, Some(1));
    assert_eq!((s.open, s.underlying, s.requests), (false, 0, 1));
}

#[test]
fn consecutive_outside_anchor_outside_taps_cancel_only_the_first_exit() {
    let mut s = Scene::opened(160.);
    let outside = pos2(400., 510.);
    s.tap(outside);
    assert!(!s.open);
    s.tap(s.anchor);
    assert!(s.open);
    s.tap(outside);
    assert!(!s.open);
    for _ in 0..12 {
        s.frame(vec![]);
    }
    assert_eq!((s.requests, s.finished, s.underlying), (2, 1, 0));
}

#[test]
fn standalone_overlay_intersects_the_transformed_scaffold_and_safe_bounds() {
    let ctx = Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(600., 420.));
    let pane = Rect::from_min_max(pos2(100., 40.), pos2(350., 240.));
    let safe = Rect::from_min_max(pos2(80., 42.), pos2(490., 368.));
    let transform = TSTransform::new(vec2(20., 30.), 1.5);
    let input = RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let outer = ui.button("Outer");
            let root = OverlayListPopup::new_in(ui, &outer).in_scaffold(ui);
            assert_eq!(root.host().bounds, screen);
            let mut owner = ui.new_child(egui::UiBuilder::new().max_rect(pane));
            ctx.set_transform_layer(owner.layer_id(), transform);
            crate::Scaffold::new().show(&mut owner, |ui| {
                let anchor = ui.button("Sort");
                let popup = OverlayListPopup::new_in(ui, &anchor);
                assert_eq!(popup.host().bounds, screen);
                let local = popup.bounds(safe).in_scaffold(ui);
                assert_eq!(local.host().bounds, (transform * pane).intersect(safe));
            });
        });
    });
}

#[test]
fn a_nested_backdrop_only_owns_taps_in_its_scaffold() {
    let mut s = Scene::opened(160.);
    s.bounds = Some(Rect::from_min_size(Pos2::ZERO, vec2(350., 300.)));
    s.frame(vec![]);
    s.tap(pos2(400., 510.));
    assert_eq!((s.open, s.underlying, s.requests), (true, 1, 0));
    s.tap(pos2(320., 280.));
    assert_eq!((s.open, s.underlying, s.requests), (false, 1, 1));
}

#[test]
fn next_contact_reaches_the_page_while_custom_rows_and_thumb_fade() {
    for select in [false, true] {
        let mut s = Scene::opened(160.);
        assert_eq!(s.area_height, 160.);
        let row = s.row;
        s.tap(if select { row } else { pos2(400., 510.) });
        assert!(!s.open);
        assert_eq!(
            (s.requests, s.underlying, s.selected),
            (1, 0, usize::from(select))
        );
        let calls = s.row_calls;
        s.tap(row);
        s.frame(vec![]); // 48 ms after dismissal
        assert!(s.blue && s.thumb);
        assert_eq!(s.row_calls, calls);
        assert_eq!(
            (s.requests, s.underlying, s.selected),
            (1, 1, usize::from(select))
        );
        for _ in 0..12 {
            s.frame(vec![]);
        }
        assert!(!s.blue && !s.thumb);
        assert_eq!(s.finished, 1);
    }
}

#[test]
fn reopening_during_exit_preserves_scroll_and_cancels_completion() {
    let mut s = Scene::opened(600.);
    assert_eq!(s.area_height, 8. * 44.);
    let row = s.row;
    let start = row + vec2(0., 130.);
    s.contact(start, TouchPhase::Start);
    for n in 1..=5 {
        s.contact(start - vec2(0., 20. * n as f32), TouchPhase::Move);
    }
    s.contact(start - vec2(0., 100.), TouchPhase::End);
    for _ in 0..90 {
        s.frame(vec![]);
    }
    let scrolled = s.row;
    assert!(s.open && scrolled.y < row.y);
    s.tap(pos2(400., 510.));
    assert!(!s.open);
    s.tap(s.anchor);
    for _ in 0..20 {
        s.frame(vec![]);
    }
    assert!(s.open);
    assert_eq!(s.row, scrolled);
    assert_eq!((s.requests, s.finished), (1, 0));
}

#[test]
fn side_button_on_a_row_dismisses_without_selecting_it() {
    let mut s = Scene::opened(150.);
    let pos = s.row;
    for pressed in [true, false] {
        s.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Extra1,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
        assert!(!s.open);
        assert_eq!((s.requests, s.selected), (1, 0));
    }
}

#[test]
fn disabled_animation_finishes_immediately_on_back() {
    let mut s = Scene::opened(150.);
    s.ctx.style_mut(|style| style.animation_time = 0.);
    s.frame(vec![Event::Key {
        key: Key::BrowserBack,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(!s.open && !s.blue);
    s.frame(vec![]);
    assert_eq!((s.requests, s.finished), (1, 1));
}

#[test]
fn interrupted_back_resets_on_reopen_and_cancel_wakes_at_zero_dt() {
    let mut motion = Motion::default();
    motion.update(0., true, 0., true);
    motion.update(1., true, 0.6, true);
    assert!(!motion.moving());
    motion.update(1., true, 0., true);
    assert!(motion.moving());
    motion.update(1.01, false, 0., true);
    motion.update(1.02, true, 0., true);
    assert_eq!(motion.values().0, 1.);
    motion.update(2., true, 0., true);
    assert_eq!(motion.values(), (1., 1., 1.));
    assert!(!motion.moving());
}

#[test]
fn reduced_motion_reveals_the_scroll_target_on_the_next_layout() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let draw = |to_end: bool| {
        let mut hit = None;
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let anchor = ui.button("Actions");
                let mut open = true;
                ListPopup::new(&anchor)
                    .open(&mut open)
                    .max_height(96.)
                    .show_rows(16, |ui, index| {
                        let row =
                            ui.allocate_response(vec2(ui.available_width(), 44.), Sense::click());
                        if index == 15 {
                            if to_end {
                                row.scroll_to_me_animation(
                                    None,
                                    egui::style::ScrollAnimation::none(),
                                );
                            }
                            hit = Some(row);
                        }
                    })
                    .unwrap();
            });
        });
        hit.unwrap()
    };
    draw(false);
    draw(false);
    assert!(!draw(true).interact_rect.is_positive());
    let last = draw(false);
    assert!(last.interact_rect.contains(last.rect.center()));
}

#[test]
fn native_popup_recomputes_the_client_without_insetting_its_barrier() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut open = true;
    for (height, top) in [(600., 40.), (380., 120.), (380., 80.)] {
        let window = Rect::from_min_size(pos2(10., 20.), vec2(440., height));
        let frame = crate::WindowComponentFrame {
            insets: crate::SafeInsets {
                left: 60.,
                right: 60.,
                top,
                bottom: 40.,
            },
            ..Default::default()
        };
        let client = frame.bounds(window);
        let mut panel = Rect::NOTHING;
        for _ in 0..3 {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(window),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        frame.scope(ui, |ui| {
                            let anchor = ui.interact(
                                Rect::from_center_size(client.center(), vec2(60., 38.)),
                                Id::new("native client"),
                                Sense::click(),
                            );
                            let popup = ListPopup::new_in(ui, &anchor);
                            assert_eq!(popup.host().bounds, window);
                            assert_eq!(popup.content_bounds(), client);
                            let popup = popup.window(true).open(&mut open).max_height(800.);
                            assert_eq!(popup.host().bounds, window);
                            assert_eq!(popup.content_bounds(), client);
                            panel = popup
                                .show(|ui| {
                                    assert_eq!(crate::WindowComponentFrame::of(ui), Some(frame));
                                    ui.add_space(900.);
                                })
                                .unwrap()
                                .response
                                .rect;
                        });
                    });
                },
            );
        }
        assert!(client.contains_rect(panel));
        assert_eq!(panel.height(), client.height() - 16.);
        assert!(crate::take_window_popup(&ctx));
    }
}

#[test]
fn overlay_list_places_rows_in_the_frame_but_the_scrim_fills_the_local_scaffold() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let window = Rect::from_min_size(Pos2::ZERO, vec2(500., 420.));
    let pane = Rect::from_min_max(pos2(40., 40.), pos2(380., 340.));
    let frame = crate::WindowComponentFrame {
        insets: crate::SafeInsets {
            left: 100.,
            top: 115.,
            bottom: 110.,
            ..Default::default()
        },
        ..Default::default()
    };
    let client = pane.intersect(frame.bounds(window));
    let draw = |events| {
        let mut dismissed = false;
        let mut panel = Rect::NOTHING;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(window),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut owner = ui.new_child(egui::UiBuilder::new().max_rect(pane));
                    frame.scope(&mut owner, |ui| {
                        crate::Scaffold::new().show(ui, |ui| {
                            let anchor = ui.interact(
                                Rect::from_min_size(pos2(-100., -60.), vec2(50., 20.)),
                                Id::new("offscreen"),
                                Sense::click(),
                            );
                            panel = OverlayListPopup::new_in(ui, &anchor)
                                .in_scaffold(ui)
                                .visible(true)
                                .on_dismiss_request(|| dismissed = true)
                                .show_rows(12, |ui, _| {
                                    assert_eq!(crate::WindowComponentFrame::of(ui), Some(frame));
                                    let _ = ui.allocate_response(
                                        vec2(ui.available_width(), 44.),
                                        Sense::click(),
                                    );
                                })
                                .unwrap()
                                .response
                                .rect;
                        });
                    });
                });
            },
        );
        (panel, dismissed, output)
    };
    for _ in 0..3 {
        let _ = draw(vec![]);
    }
    let (panel, _, output) = draw(vec![]);
    assert!(client.contains_rect(panel));
    assert_eq!(panel.left_top(), client.left_top() + vec2(0., 8.));
    assert_eq!(panel.height(), client.height() - 16.);
    assert!(output.shapes.iter().any(|entry| {
        matches!(&entry.shape, Shape::Rect(r) if r.rect == pane && (1..255).contains(&r.fill.a()))
            && entry.clip_rect.contains_rect(pane)
    }));
    let tap = |pos| {
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        draw(vec![Event::PointerMoved(pos), button(true), button(false)]).1
    };
    assert!(!tap(pos2(20., 70.)));
    assert!(tap(pos2(150., 70.)));
}

#[test]
fn restoring_rows_does_not_steal_a_press_on_the_empty_backdrop() {
    for restore_while_held in [false, true] {
        let mut s = Scene::opened(160.);
        let row = s.row;
        s.client_frame = Some(crate::WindowComponentFrame {
            insets: crate::SafeInsets {
                bottom: 600.,
                ..Default::default()
            },
            ..Default::default()
        });
        s.frame(vec![]);
        assert!(s.open && !s.blue);
        s.contact(row, TouchPhase::Start);
        s.client_frame = None;
        if restore_while_held {
            s.frame(vec![]);
            assert!(s.open && s.blue);
        }
        s.contact(row, TouchPhase::End);
        assert_eq!(
            (s.open, s.requests, s.selected, s.underlying),
            (false, 1, 0, 0)
        );
        if !restore_while_held {
            // An old recording must not flash back on an otherwise empty exit.
            assert!(!s.blue);
        }
        s.tap(row);
        assert_eq!((s.requests, s.selected, s.underlying), (1, 0, 1));
    }
}

#[test]
fn a_collapsed_list_client_keeps_its_sheet_backdrop_and_drag_target() {
    let window = Rect::from_min_size(Pos2::ZERO, vec2(420., 800.));
    let pane = Rect::from_min_max(pos2(30., 500.), pos2(390., 790.));
    for rtl in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut open = true;
        let mut draw = |collapsed: bool, events| {
            let mut dismissed = false;
            let mut target = Id::NULL;
            let mut rows = false;
            let mut rect = Rect::NOTHING;
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(window),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let sheet = crate::BottomSheet::new("owner").show(ctx, &mut open, |ui| {
                        let frame = crate::WindowComponentFrame {
                            insets: crate::SafeInsets {
                                bottom: if collapsed { 320. } else { 30. },
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        frame.scope(ui, |ui| {
                            let anchor = ui.button("Options");
                            target = Popup::default_response_id(&anchor).with("dismiss");
                            let _ = OverlayListPopup::new_in(ui, &anchor)
                                .bounds(pane)
                                .rtl(rtl)
                                .visible(true)
                                .on_dismiss_request(|| dismissed = true)
                                .show(|ui| {
                                    assert_eq!(crate::controls::reading_rtl(ui), rtl);
                                    assert_eq!(crate::WindowComponentFrame::of(ui), Some(frame));
                                    rows = true;
                                    ui.label("Item");
                                });
                        });
                        ui.add_space(230.);
                    });
                    rect = sheet.rect.unwrap();
                    assert!(!sheet.dismiss_requested);
                },
            );
            assert_eq!(rows, !collapsed);
            assert!(Popup::is_any_open(&ctx));
            assert!(output.shapes.iter().any(|entry| {
                matches!(&entry.shape, Shape::Rect(r) if r.rect == pane && r.fill.a() > 0)
            }));
            (rect, target, dismissed)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        draw(false, vec![]);
        let (sheet, _, _) = draw(false, vec![]);
        draw(true, vec![]);
        // Repeatable drags in both directions, including a release outside.
        let mut seed = 0x3456_u32;
        for i in 0..6 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let start = pos2(60. + (seed % 300) as f32, sheet.top() + 12.);
            let end = start
                + vec2(
                    ((seed >> 16) % 150) as f32 - 75.,
                    if i % 2 == 0 { 95. } else { -95. },
                );
            let (_, pressed, _) = draw(true, vec![Event::PointerMoved(start), button(start, true)]);
            let blocker = ctx.read_response(pressed).unwrap();
            assert!(
                ctx.memory(|m| m.allows_interaction(blocker.layer_id)),
                "sheet covered the backdrop after press {i}, rtl={rtl}"
            );
            let (held, target, _) = draw(true, vec![Event::PointerMoved(end)]);
            assert_eq!(target, pressed);
            assert_eq!(ctx.dragged_id(), Some(target));
            assert_eq!(held, sheet);
            assert!(!draw(true, vec![button(end, false)]).2);
        }
        let tap = pos2(130., 650.);
        assert!(
            draw(
                true,
                vec![
                    Event::PointerMoved(tap),
                    button(tap, true),
                    button(tap, false)
                ]
            )
            .2
        );
        assert_eq!(draw(false, vec![]).0, sheet);
    }
}

#[test]
fn controlled_window_menu_rejects_a_row_hit_behind_the_rounded_frame() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let window = Rect::from_min_size(Pos2::ZERO, vec2(440., 600.));
    let frame = crate::WindowComponentFrame {
        top_corner_radius: 140.,
        ..Default::default()
    };
    let render = |events| {
        let mut dismissed = false;
        let mut row = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(window),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    frame.scope(ui, |ui| {
                        let anchor = ui.interact(
                            Rect::from_center_size(window.center(), vec2(50., 32.)),
                            Id::new("corner anchor"),
                            Sense::click(),
                        );
                        row = ListPopup::new_in(ui, &anchor)
                            .window(true)
                            .visible(true)
                            .margins(Vec2::ZERO)
                            .position_provider(&|p| p.bounds.min)
                            .on_dismiss_request(|| dismissed = true)
                            .show(|ui| ui.allocate_response(vec2(200., 80.), Sense::click()))
                            .map(|r| r.inner);
                    });
                });
            },
        );
        (dismissed, row.unwrap())
    };
    let pos = pos2(6., 6.);
    for _ in 0..3 {
        render(vec![]);
    }
    assert!(render(vec![]).1.interact_rect.contains(pos));
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    let (dismissed, row) = render(vec![Event::PointerMoved(pos), button(true), button(false)]);
    assert!(dismissed);
    assert!(!row.clicked());
}

#[test]
fn sampling_eight_rows_does_not_override_the_host_margin_contract() {
    for (host_height, explicit, window, expected_height, inset) in [
        (180., false, false, 164., 8.),
        (60., false, false, 44., 8.),
        (180., true, false, 180., 0.),
        (180., true, true, 164., 8.),
        (60., true, true, 44., 8.),
    ] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let host = Rect::from_min_size(pos2(30., 70.), vec2(320., host_height));
        let mut open = true;
        let mut panel = Rect::NOTHING;
        let mut last = Rect::NOTHING;
        for _ in 0..4 {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 600.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let anchor = ui.interact(
                            Rect::from_center_size(host.center(), vec2(80., 32.)),
                            Id::new("short host"),
                            Sense::click(),
                        );
                        let popup = ListPopup::new(&anchor)
                            .bounds(host)
                            .open(&mut open)
                            .window(window);
                        let popup = if explicit {
                            popup.max_height(400.)
                        } else {
                            popup
                        };
                        panel = popup
                            .show_rows(12, |ui, index| {
                                let row = ui.allocate_response(
                                    vec2(ui.available_width(), 44.),
                                    Sense::click(),
                                );
                                if index == 11 {
                                    last = row.rect;
                                }
                            })
                            .unwrap()
                            .response
                            .rect;
                    });
                },
            );
        }
        assert_eq!(
            panel.height(),
            expected_height,
            "{host:?} explicit={explicit} window={window}"
        );
        assert_eq!(panel.top(), host.top() + inset);
        assert_eq!(panel.bottom(), host.bottom() - inset);
        assert!(
            last.top() > panel.bottom(),
            "the tail must remain in the scroll content"
        );
    }
}

#[test]
fn scrolling_the_trigger_past_a_viewport_edge_moves_the_list_and_its_hit_map() {
    let viewport = Rect::from_min_max(pos2(260., 100.), pos2(480., 200.));
    let size = vec2(200., 56.);
    for window in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let frame = |offset| {
            let mut sampled = None;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 520.))),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut pane = ui.new_child(egui::UiBuilder::new().max_rect(viewport));
                    let trigger = ScrollArea::vertical()
                        .vertical_scroll_offset(offset)
                        .auto_shrink([false, false])
                        .show(&mut pane, |ui| {
                            ui.shrink_clip_rect(viewport);
                            let origin = ui.max_rect().min + vec2(40., 80.);
                            ui.set_min_height(400.);
                            ui.interact(
                                Rect::from_min_size(origin, vec2(80., 60.)),
                                Id::new("scrolling trigger"),
                                Sense::click(),
                            )
                        })
                        .inner;
                    let panel = ListPopup::new(&trigger)
                        .visible(true)
                        .window(window)
                        .align(ListPopupAlign::End)
                        .measured_size(size)
                        .show(|ui| ui.allocate_response(size, Sense::click()))
                        .unwrap();
                    sampled = Some((trigger, panel.response.rect, panel.inner.interact_rect));
                });
            });
            sampled.unwrap()
        };
        frame(0.);
        for offset in [0., 20., 40., 100., 160.] {
            let (trigger, panel, row) = frame(offset);
            assert_eq!(trigger.rect.bottom(), 240. - offset);
            assert_eq!(trigger.interact_rect, trigger.rect.intersect(viewport));
            assert_eq!(panel.right_top(), pos2(380., 248. - offset));
            assert!(row.contains(panel.center()));
        }
    }
}

#[test]
fn dismissed_rows_follow_the_offscreen_anchor_without_rerunning_content() {
    for window in [false, true] {
        let ctx = Context::default();
        let draw = |open, top| {
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 600.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let anchor = ui.interact(
                            Rect::from_min_size(pos2(80., top), vec2(80., 50.)),
                            Id::new("moving anchor"),
                            Sense::click(),
                        );
                        let popup =
                            ListPopup::new(&anchor)
                                .window(window)
                                .visible(open)
                                .show(|ui| {
                                    assert!(open);
                                    let (_, row) =
                                        ui.allocate_exact_size(vec2(200., 56.), Sense::click());
                                    ui.painter().rect_filled(row.rect, 0., Color32::BLUE);
                                });
                        assert_eq!(popup.is_some(), open);
                    });
                },
            );
            output
                .shapes
                .into_iter()
                .find_map(|entry| match entry.shape {
                    Shape::Rect(row) if row.fill == Color32::BLUE => Some(row.rect.top()),
                    _ => None,
                })
        };
        ctx.style_mut(|s| s.animation_time = 0.);
        let _ = draw(true, 100.);
        assert_eq!(draw(true, 100.), Some(158.));
        // The first exit sample retains full opacity and the original row,
        // but its new origin is clamped to the host's top margin.
        ctx.style_mut(|s| s.animation_time = 0.2);
        assert_eq!(draw(false, -160.), Some(8.));
    }
}

#[test]
fn custom_list_position_sees_measured_rows_and_the_clipped_scaled_anchor() {
    use std::cell::Cell;
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let bounds = Rect::from_min_max(pos2(20., 30.), pos2(680., 510.));
    let anchor = Rect::from_min_max(pos2(310., 130.), pos2(390., 180.));
    let toolbar = 465.;
    let draw = |width: f32, rtl: bool, closing: bool| {
        let mut result = (Rect::NOTHING, Rect::NOTHING);
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 780.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.set_clip_rect(Rect::from_min_max(pos2(0., 50.), pos2(460., 320.)));
                    ctx.set_transform_layer(ui.layer_id(), TSTransform::new(vec2(20., 30.), 2.));
                    let trigger = ui.interact(
                        Rect::from_min_max(pos2(145., 40.), pos2(185., 75.)),
                        Id::new("scaled list"),
                        Sense::click(),
                    );
                    let mut open = !closing;
                    let called = Cell::new(false);
                    let popup = ListPopup::new(&trigger)
                        .bounds(if closing {
                            bounds.with_max_x(420.)
                        } else {
                            bounds
                        })
                        .open(&mut open)
                        .rtl(rtl)
                        .position_provider(&|p| {
                            assert!(!closing && !called.replace(true));
                            assert_eq!((p.anchor, p.bounds, p.rtl), (anchor, bounds, rtl));
                            assert_eq!(p.size, vec2(width, 64.));
                            let left =
                                (p.anchor.center().x - p.size.x / 2.).min(toolbar - p.size.x);
                            pos2(left, p.default_position().y)
                        })
                        .show(|ui| {
                            assert!(!called.get());
                            ui.allocate_response(vec2(width, 64.), Sense::click())
                                .interact_rect
                        });
                    if closing {
                        assert!(popup.is_none() && !called.get());
                    } else {
                        let popup = popup.unwrap();
                        assert!(called.get());
                        result = (popup.response.rect, popup.inner);
                    }
                });
            },
        );
        result
    };
    draw(200., false, false);
    for (width, rtl, left) in [(200., false, 250.), (270., true, 195.), (200., false, 250.)] {
        let (panel, hit) = draw(width, rtl, false);
        assert_eq!(
            panel,
            Rect::from_min_size(pos2(left, 188.), vec2(width, 64.))
        );
        assert!(hit.contains(panel.center()));
        assert!(panel.right() <= toolbar);
    }
    ctx.style_mut(|s| s.animation_time = 0.2);
    draw(200., false, true);
}
