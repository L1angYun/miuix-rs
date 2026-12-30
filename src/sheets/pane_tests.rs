// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{GlassBottomSheet, Scaffold, dialog::has_local_dialog};
use egui::{
    CentralPanel, Event, Frame, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput,
    Response, TextureId, emath::TSTransform, epaint::Primitive, pos2,
};

const DIM: Color32 = Color32::from_black_alpha(119);
const GLASS: TextureId = TextureId::User(104);

struct Scene {
    ctx: Context,
    glass: bool,
    open: bool,
    owner: Rect,
    client: Rect,
    offset: Vec2,
}

struct Sample {
    left: Response,
    covered: Response,
    trigger: Response,
    sheet: BottomSheetResponse<Response>,
    output: FullOutput,
}

fn pointer(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

impl Scene {
    fn screen() -> Rect {
        Rect::from_min_size(pos2(16., 24.), vec2(960., 640.))
    }

    fn new(glass: bool) -> Self {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let screen = Self::screen();
        Self {
            ctx,
            glass,
            open: true,
            owner: Rect::from_min_max(screen.min + vec2(430., 40.), screen.max - vec2(52., 40.)),
            client: Rect::from_min_max(screen.min, screen.max - vec2(72., 0.)),
            offset: Vec2::ZERO,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> Sample {
        let mut covered = None;
        let mut result = None;
        let output = self.ctx.run(
            RawInput {
                screen_rect: Some(Self::screen()),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ctx.set_transform_layer(
                        ui.layer_id(),
                        TSTransform::from_translation(self.offset),
                    );
                    Scaffold::new().show(ui, |ui| {
                        let left = ui.button("Left");
                        let mut right =
                            ui.new_child(UiBuilder::new().id_salt("right").max_rect(self.owner));
                        Scaffold::new()
                            .top_bar(36., |ui| {
                                covered = Some(ui.button("Toolbar"));
                            })
                            .show(&mut right, |ui| {
                                let trigger = ui.button("Open");
                                let content = |ui: &mut Ui| {
                                    let apply = ui.button("Apply");
                                    ui.add_space(160.);
                                    apply
                                };
                                let sheet = if self.glass {
                                    GlassBottomSheet::new("local")
                                        .render_in_root_scaffold(false)
                                        .window_bounds(self.client)
                                        .window_insets(40., 120.)
                                        .dim_color(DIM)
                                        .backdrop_texture(GLASS)
                                        .show_in_ui(ui, &mut self.open, content)
                                } else {
                                    BottomSheet::new("local")
                                        .window_bounds(self.client)
                                        .render_in_root_scaffold(false)
                                        .window_insets(40., 120.)
                                        .dim_color(DIM)
                                        .show_in_ui(ui, &mut self.open, content)
                                };
                                result = Some((left, trigger, sheet));
                            });
                    });
                });
            },
        );
        let (left, trigger, sheet) = result.unwrap();
        Sample {
            left,
            trigger,
            sheet,
            covered: covered.unwrap(),
            output,
        }
    }

    fn idle(&mut self) -> Sample {
        self.frame(vec![])
    }

    fn tap(&mut self, pos: Pos2) -> Sample {
        self.frame(vec![Event::PointerMoved(pos), pointer(pos, true)]);
        self.frame(vec![pointer(pos, false)])
    }
}

#[test]
fn sheet_actions_mirror_with_their_hits_but_not_the_physical_anchor() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        let density = 1.75;
        let mut draw = |rtl, events| {
            let mut raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(283., 1001.) / density)),
                events,
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut sample = None;
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    Scaffold::new().right_to_left(rtl).show(ui, |owner| {
                        let (mut start, mut end) = (None, None);
                        let button = |ui: &mut Ui| {
                            assert_eq!(crate::controls::reading_rtl(ui), rtl);
                            let (rect, response) =
                                ui.allocate_exact_size(Vec2::splat(24.), Sense::click());
                            ui.painter().rect_filled(rect, 2., Color32::RED);
                            assert!(response.rect.contains(rect.center()));
                            response
                        };
                        let first = |ui: &mut Ui| start = Some(button(ui));
                        let last = |ui: &mut Ui| end = Some(button(ui));
                        let output = if glass {
                            GlassBottomSheet::new("direction")
                                .progressive_blur(true)
                                .sheet_max_width(144.)
                                .outside_margin(vec2(4., 0.))
                                .window_insets(0., 84.)
                                .start_action(first)
                                .end_action(last)
                                .show_in_ui(owner, &mut open, button)
                        } else {
                            BottomSheet::new("direction")
                                .sheet_max_width(144.)
                                .outside_margin(vec2(4., 0.))
                                .window_insets(0., 84.)
                                .start_action(first)
                                .end_action(last)
                                .show_in_ui(owner, &mut open, button)
                        };
                        sample = Some((
                            output.rect.unwrap(),
                            start.unwrap(),
                            end.unwrap(),
                            output.inner.unwrap(),
                        ));
                    });
                });
            });
            sample.unwrap()
        };
        let (_, initial, _, _) = draw(false, vec![]);
        for rtl in [true, false] {
            let (panel, start, end, body) = draw(rtl, vec![]);
            // A 252 px outer box has 31 spare pixels, with 7 px of padding.
            assert_eq!((panel.left() * density).round(), 23.);
            assert_eq!((panel.bottom() * density).round(), 854.);
            assert_eq!(start.id, initial.id);
            assert_eq!(start.rect.center().x > end.rect.center().x, rtl);
            assert_eq!(body.rect.center().x > panel.center().x, rtl);
            for (index, rect) in [start.rect, end.rect, body.rect].into_iter().enumerate() {
                let at = rect.center();
                draw(rtl, vec![Event::PointerMoved(at), pointer(at, true)]);
                let (_, start, end, body) = draw(rtl, vec![pointer(at, false)]);
                assert_eq!(
                    [start.clicked(), end.clicked(), body.clicked()],
                    [index == 0, index == 1, index == 2]
                );
            }
        }
    }
}

#[test]
fn nearest_scaffold_moves_in_screen_space_without_moving_the_glass_uv_origin() {
    for glass in [false, true] {
        let mut scene = Scene::new(glass);
        scene.idle();
        for offset in [Vec2::ZERO, vec2(19., -13.)] {
            scene.offset = offset;
            let sample = scene.idle();
            let window = Scene::screen();
            let host = scene.owner.translate(offset).intersect(scene.client);
            let panel = sample.sheet.rect.unwrap();
            assert_eq!(panel.x_range(), host.x_range());
            assert_eq!(panel.bottom(), window.bottom() - 120.);
            assert!(sample.output.shapes.iter().any(|item| matches!(&item.shape,
                Shape::Rect(scrim) if scrim.fill == DIM && scrim.rect == host && item.clip_rect == host)));
            if glass {
                let jobs = scene
                    .ctx
                    .tessellate(sample.output.shapes, sample.output.pixels_per_point);
                let panel = jobs
                    .iter()
                    .find_map(|job| match &job.primitive {
                        Primitive::Mesh(mesh) if mesh.texture_id == GLASS => {
                            assert!(host.contains_rect(job.clip_rect));
                            Some(mesh)
                        }
                        _ => None,
                    })
                    .expect("panel backdrop");
                for v in &panel.vertices {
                    let at = window.min + v.uv.to_vec2() * window.size();
                    assert!(at.distance(v.pos) < 0.001);
                }
            }
        }
    }
}

#[test]
fn sibling_and_panel_receive_clicks_while_the_covered_toolbar_hits_the_scrim() {
    for glass in [false, true] {
        let mut scene = Scene::new(glass);
        scene.idle();
        let sample = scene.idle();
        assert!(scene.ctx.memory(|m| m.top_modal_layer().is_none()));
        assert!(scene.tap(sample.left.rect.center()).left.clicked());
        let action = sample.sheet.inner.unwrap();
        assert!(
            scene
                .tap(action.rect.center())
                .sheet
                .inner
                .unwrap()
                .clicked()
        );
        assert!(scene.open);
        let hit = scene.tap(sample.covered.rect.center());
        assert!(!hit.covered.clicked());
        assert!(hit.sheet.dismiss_requested && hit.sheet.finished && !scene.open);
        assert!(!has_local_dialog(&scene.ctx));
    }
}

#[test]
fn local_sheet_consumes_back_and_returns_focus_only_in_its_own_pane() {
    for local in [true, false] {
        let mut scene = Scene::new(true);
        scene.open = false;
        let first = scene.idle();
        let focus = if local { first.trigger } else { first.left };
        focus.request_focus();
        scene.open = true;
        scene.idle();
        let apply = scene.idle().sheet.inner.unwrap();
        if local {
            apply.request_focus();
        }
        scene.idle();
        assert_eq!(
            scene.ctx.memory(|m| m.focused()),
            Some(if local { apply.id } else { focus.id })
        );
        assert!(has_local_dialog(&scene.ctx));
        let key = Key::BrowserBack;
        let sample = scene.frame(
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .into(),
        );
        assert!(sample.sheet.finished && !scene.open);
        assert!(!scene.ctx.input(|input| input.key_pressed(key)));
        assert_eq!(scene.ctx.memory(|m| m.focused()), Some(focus.id));
    }
}

#[test]
fn clipping_a_dragged_sheet_releases_back_and_cannot_promote_it_to_the_root() {
    let mut scene = Scene::new(false);
    scene.idle();
    let panel = scene.idle().sheet.rect.unwrap();
    let start = panel.center_top() + vec2(0., 12.);
    scene.frame(vec![Event::PointerMoved(start), pointer(start, true)]);
    let drag = scene.frame(vec![Event::PointerMoved(start + vec2(0., 36.))]);
    assert!(drag.sheet.rect.unwrap().top() > panel.top());
    scene.owner = scene.owner.translate(vec2(Scene::screen().width(), 0.));
    let hidden = scene.idle();
    assert!(hidden.sheet.inner.is_none() && hidden.sheet.rect.is_none());
    assert!(scene.open && !has_local_dialog(&scene.ctx));
    scene.open = false;
    assert!(scene.idle().sheet.finished);
    assert!(!scene.idle().sheet.finished);
}

#[test]
fn opening_a_local_dialog_mid_press_keeps_its_parent_sheet_alive() {
    for drag in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let (mut parent, mut child) = (true, false);
        let mut draw = |mount, events| {
            child |= mount;
            let input = RawInput {
                screen_rect: Some(Scene::screen()),
                events,
                ..Default::default()
            };
            let mut rect = None;
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    Scaffold::new().show(ui, |ui| {
                        rect = GlassBottomSheet::new("parent")
                            .render_in_root_scaffold(false)
                            .show_in_ui(ui, &mut parent, |ui| {
                                ui.add_space(300.);
                                crate::dialog::Dialog::new("child")
                                    .render_in_root_scaffold(false)
                                    .show_in_ui(ui, &mut child, |ui| ui.add_space(60.));
                            })
                            .rect;
                    });
                });
            });
            assert!(parent);
            if mount {
                assert!(child);
            }
            rect.unwrap()
        };
        draw(false, vec![]);
        let panel = draw(false, vec![]);
        let start = if drag {
            panel.center_top() + vec2(0., 12.)
        } else {
            Scene::screen().center_top() + vec2(0., 40.)
        };
        draw(
            false,
            vec![Event::PointerMoved(start), pointer(start, true)],
        );
        let end = if drag {
            let end = start + vec2(0., 180.);
            let moved = draw(false, vec![Event::PointerMoved(end)]);
            assert_eq!(moved.top(), panel.top() + 180.);
            end
        } else {
            start
        };
        draw(true, vec![]);
        assert_eq!(draw(false, vec![pointer(end, false)]), panel);
        assert!(child);
    }
}

#[test]
fn back_closing_a_nested_dialog_cannot_uncover_a_pending_parent_scrim_click() {
    let screen = Scene::screen();
    let half = screen.width() * 0.5;
    let pos = screen.center_top() + vec2(half * 0.5, 40.);
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut sheets = [true; 2];
        let mut child = false;
        let mut draw = |mount, mut events: Vec<Event>, back| {
            child |= mount;
            if back {
                events.extend([true, false].map(|pressed| Event::Key {
                    key: Key::BrowserBack,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }));
            }
            let input = RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    for (index, open) in sheets.iter_mut().enumerate() {
                        let rect = Rect::from_min_size(
                            screen.min + vec2(index as f32 * half, 0.),
                            vec2(half, screen.height()),
                        );
                        let mut pane = ui.new_child(UiBuilder::new().id_salt(index).max_rect(rect));
                        Scaffold::new().show(&mut pane, |ui| {
                            let content = |ui: &mut Ui| {
                                ui.add_space(160.);
                                if index == 1 {
                                    crate::dialog::Dialog::new("child")
                                        .render_in_root_scaffold(false)
                                        .show_in_ui(ui, &mut child, |ui| ui.add_space(60.));
                                }
                            };
                            if glass {
                                GlassBottomSheet::new("shared")
                                    .render_in_root_scaffold(false)
                                    .show_in_ui(ui, open, content);
                            } else {
                                BottomSheet::new("shared")
                                    .render_in_root_scaffold(false)
                                    .show_in_ui(ui, open, content);
                            }
                        });
                    }
                });
            });
            (sheets, child)
        };
        draw(false, vec![], false);
        draw(false, vec![], false);
        draw(
            false,
            vec![Event::PointerMoved(pos), pointer(pos, true)],
            false,
        );
        assert_eq!(draw(true, vec![], false), ([true, true], true));
        // egui retains the original click target. The child consumes Back
        // before its parent examines the coalesced primary release.
        assert_eq!(
            draw(false, vec![pointer(pos, false)], true),
            ([true, true], false)
        );
        assert_eq!(draw(false, vec![], true), ([true, false], false));
        assert_eq!(draw(false, vec![], true), ([false, false], false));
        assert!(!has_local_dialog(&ctx));
    }
}

#[test]
fn committing_a_cascading_popup_preview_does_not_move_the_sheet_below() {
    use crate::{DropdownEntry, DropdownItem, OverlayCascadingListPopup};

    let children = [DropdownItem::new("Name")];
    let actions = [DropdownItem::new("Sort by").children(&children)];
    let entries = [DropdownEntry::new(&actions)];
    for key in [Key::Escape, Key::BrowserBack] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let (mut sheet, mut menu) = (true, false);
        let mut draw = |mount, progress, press: Option<Key>| {
            menu |= mount;
            let mut raw = RawInput {
                screen_rect: Some(Scene::screen()),
                ..Default::default()
            };
            if let Some(key) = press {
                raw.events.extend([true, false].map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }));
            }
            let mut submenu = None;
            let mut rect = None;
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    Scaffold::new().show(ui, |ui| {
                        // The popup mounts last, but processes input first. Closing it
                        // clears egui's popup slot before the sheet sees this frame.
                        let anchor = ui.button("Actions");
                        let popup = OverlayCascadingListPopup::new(&anchor, &entries)
                            .open(&mut menu)
                            .back_progress(progress)
                            .show(ui);
                        assert!(popup.activated.is_none());
                        submenu = popup.submenu;
                        rect = BottomSheet::new("sheet")
                            .render_in_root_scaffold(false)
                            .back_progress(progress)
                            .show_in_ui(ui, &mut sheet, |ui| ui.add_space(220.))
                            .rect;
                    });
                });
            });
            assert!(ctx.input(crate::nav::pending_discrete_back).is_none());
            (sheet, menu, submenu, rect)
        };
        draw(false, 0., None);
        let rest = draw(false, 0., None).3.unwrap();
        draw(true, 0., None);
        draw(false, 0., None);
        let child = (true, true, Some((0, 0)), Some(rest));
        let parent = (true, true, None, Some(rest));
        assert_eq!(draw(false, 0., Some(Key::ArrowRight)), child);
        assert_eq!(draw(false, 0.5, None), child);
        assert_eq!(draw(false, 0., None), child);
        assert_eq!(draw(false, 0.5, None), child);
        assert_eq!(draw(false, 0.5, Some(key)), parent);
        assert_eq!(draw(false, 0., None), parent);
        assert_eq!(draw(false, 0.5, None), parent);
        assert_eq!(draw(false, 0., None), parent);
        assert_eq!(draw(false, 0.5, None), parent);
        let committed = draw(false, 0.5, Some(key));
        assert_eq!(committed, (true, false, None, Some(rest)), "{key:?}");
        assert!(!draw(false, 0., Some(key)).0);
    }
}

#[test]
fn nested_dialog_consumes_the_mouse_and_keyboard_aliases_before_the_sheet() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let (mut sheet, mut child) = (true, false);
    let mut draw = |mount, back| {
        child |= mount;
        let mut raw = RawInput {
            screen_rect: Some(Scene::screen()),
            ..Default::default()
        };
        if back {
            for pressed in [true, false] {
                raw.events.push(Event::PointerButton {
                    pos: Scene::screen().center(),
                    button: PointerButton::Extra1,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
                raw.events.push(Event::Key {
                    key: Key::BrowserBack,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                Scaffold::new().show(ui, |ui| {
                    BottomSheet::new("sheet")
                        .render_in_root_scaffold(false)
                        .show_in_ui(ui, &mut sheet, |ui| {
                            ui.add_space(160.);
                            crate::dialog::Dialog::new("child")
                                .render_in_root_scaffold(false)
                                .show_in_ui(ui, &mut child, |ui| ui.add_space(60.));
                        });
                });
            });
        });
        assert!(ctx.input(crate::nav::pending_discrete_back).is_none());
        assert!(ctx.memory(|memory| memory.top_modal_layer().is_none()));
        (sheet, child)
    };
    draw(false, false);
    draw(true, false);
    assert_eq!(draw(false, false), (true, true));
    assert_eq!(draw(false, true), (true, false));
    assert_eq!(draw(false, true), (false, false));
}

#[test]
fn a_local_sheet_releases_a_cancelled_drag_without_stealing_the_next_owner() {
    for glass in [false, true] {
        for body in [false, true] {
            for transfer in [false, true] {
                let mut scene = Scene::new(glass);
                scene.idle();
                let resting = scene.idle().sheet.rect.unwrap();
                let start = resting.center_top() + vec2(0., if body { 120. } else { 12. });
                scene.frame(vec![Event::PointerMoved(start), pointer(start, true)]);
                let moved = scene.frame(vec![Event::PointerMoved(start + vec2(0., 60.))]);
                assert_eq!(moved.sheet.rect.unwrap().top(), resting.top() + 60.);
                let foreign = Id::new("sibling drag");
                if transfer {
                    scene.ctx.set_dragged_id(foreign);
                } else {
                    scene.ctx.stop_dragging();
                }
                let end = start + vec2(0., 180.);
                let cancelled = scene.frame(vec![Event::PointerMoved(end)]);
                assert_eq!(cancelled.sheet.rect, Some(resting));
                assert_eq!(scene.ctx.dragged_id(), transfer.then_some(foreign));
                let release = scene.frame(vec![pointer(end, false)]);
                assert!(scene.open && !release.sheet.dismiss_requested && !release.sheet.finished);
                assert_eq!(release.sheet.rect, Some(resting));
            }
        }
    }
}

#[test]
fn a_contact_or_focus_interruption_in_the_release_batch_cancels_the_pull() {
    use egui::{TouchDeviceId, TouchId, TouchPhase};

    for interruption in ["second contact", "refocus", "lost pointer", "none"] {
        let mut scene = Scene::new(true);
        scene.idle();
        let resting = scene.idle().sheet.rect.unwrap();
        let start = resting.center_top() + vec2(0., 12.);
        let end = start + vec2(0., 180.);
        let touch = |id, phase, pos| Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(id),
            phase,
            pos,
            force: None,
        };
        scene.frame(vec![
            touch(1, TouchPhase::Start, start),
            Event::PointerMoved(start),
            pointer(start, true),
        ]);
        let moved = scene.frame(vec![
            touch(1, TouchPhase::Move, end),
            Event::PointerMoved(end),
        ]);
        assert_eq!(moved.sheet.rect.unwrap().top(), resting.top() + 180.);
        let mut events = match interruption {
            "second contact" => vec![
                touch(2, TouchPhase::Start, start),
                touch(2, TouchPhase::End, start),
            ],
            "refocus" => vec![Event::WindowFocused(false), Event::WindowFocused(true)],
            "lost pointer" => vec![Event::PointerGone],
            _ => vec![],
        };
        events.extend([
            touch(1, TouchPhase::End, end),
            pointer(end, false),
            Event::PointerGone,
        ]);
        let result = scene.frame(events);
        let dismiss = interruption == "none";
        assert_eq!(result.sheet.dismiss_requested, dismiss, "{interruption}");
        assert_eq!(result.sheet.finished, dismiss);
        assert_eq!(scene.open, !dismiss);
        if !dismiss {
            assert_eq!(result.sheet.rect, Some(resting));
        }
    }
}
