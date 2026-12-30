// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::Scaffold;
use egui::{
    Align2, CentralPanel, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Shape,
    TextureId, emath::GuiRounding, epaint::Primitive, pos2,
};

const GLASS: TextureId = TextureId::User(74);
const DIM: Color32 = Color32::from_black_alpha(113);

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Unchanged,
    Left,
    Opener,
    Action,
}

struct Scene {
    ctx: Context,
    open: bool,
    glass: bool,
    root: bool,
    pane: Rect,
}

struct Sample {
    caption: Response,
    left: Response,
    covered_bar: Response,
    opener: Response,
    dialog: DialogResponse<Response>,
    output: FullOutput,
}

impl Scene {
    fn new(glass: bool) -> Self {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let screen = Self::screen();
        Self {
            ctx,
            glass,
            open: true,
            root: false,
            pane: Rect::from_min_max(screen.min + vec2(570., 40.), screen.max),
        }
    }

    fn screen() -> Rect {
        Rect::from_min_size(pos2(14., 28.), vec2(960., 640.))
    }

    fn frame(&mut self, events: Vec<Event>, focus: Focus) -> Sample {
        let mut caption = None;
        let mut covered_bar = None;
        let mut samples = None;
        let output = self.ctx.run(
            RawInput {
                screen_rect: Some(Self::screen()),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    Scaffold::new()
                        .top_bar(40., |ui| caption = Some(ui.button("Caption")))
                        .show(ui, |ui| {
                            let left = ui.button("Left");
                            if focus == Focus::Left {
                                left.request_focus();
                            }
                            let mut right =
                                ui.new_child(UiBuilder::new().id_salt("right").max_rect(self.pane));
                            Scaffold::new()
                                .top_bar(32., |ui| covered_bar = Some(ui.button("Toolbar")))
                                .show(&mut right, |ui| {
                                    let opener = ui.button("Open");
                                    if focus == Focus::Opener {
                                        opener.request_focus();
                                    }
                                    let content = |ui: &mut Ui| {
                                        let action = ui.button("Apply");
                                        if focus == Focus::Action {
                                            action.request_focus();
                                        }
                                        action
                                    };
                                    let dialog = if self.glass {
                                        Dialog::glass("")
                                            .backdrop_texture(GLASS)
                                            .render_in_root_scaffold(self.root)
                                            .outside_margin(vec2(12., 0.))
                                            .window_insets(40., 0.)
                                            .horizontal_insets(80., 0.)
                                            .dim_color(DIM)
                                            .show_in_ui(ui, &mut self.open, content)
                                    } else {
                                        Dialog::new("")
                                            .render_in_root_scaffold(self.root)
                                            .outside_margin(vec2(12., 0.))
                                            .window_insets(40., 0.)
                                            .horizontal_insets(80., 0.)
                                            .dim_color(DIM)
                                            .show_in_ui(ui, &mut self.open, content)
                                    };
                                    samples = Some((left, opener, dialog));
                                });
                        });
                });
            },
        );
        let (left, opener, dialog) = samples.unwrap();
        Sample {
            caption: caption.unwrap(),
            covered_bar: covered_bar.unwrap(),
            left,
            opener,
            dialog,
            output,
        }
    }

    fn idle(&mut self) -> Sample {
        self.frame(vec![], Focus::Unchanged)
    }

    fn tap(&mut self, pos: Pos2) -> Sample {
        let events = |pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        self.frame(events(true), Focus::Unchanged);
        self.frame(events(false), Focus::Unchanged)
    }
}

fn scrim(output: &FullOutput) -> Rect {
    output
        .shapes
        .iter()
        .find_map(|entry| {
            if let Shape::Rect(rect) = &entry.shape
                && rect.fill == DIM
            {
                assert_eq!(entry.clip_rect, rect.rect);
                return Some(rect.rect);
            }
            None
        })
        .expect("visible dialog scrim")
}

#[test]
fn local_dialog_blocks_its_own_toolbar_but_not_the_caption_or_sibling() {
    for glass in [false, true] {
        let mut s = Scene::new(glass);
        s.idle();
        let sample = s.idle();
        assert_eq!(scrim(&sample.output), s.pane);
        let panel = sample.dialog.rect.unwrap();
        // The desktop breakpoint still comes from the window. The nested
        // pane has already cleared the top and left system insets.
        let anchor = Align2::CENTER_CENTER.align_size_within_rect(panel.size(), s.pane);
        assert_eq!(panel.min, anchor.min.round_ui());
        assert_eq!(panel.width(), s.pane.width() - 24.);
        assert!(s.ctx.memory(|m| m.top_modal_layer().is_none()));
        assert!(s.tap(sample.caption.rect.center()).caption.clicked());
        assert!(s.tap(sample.left.rect.center()).left.clicked());
        let action = sample.dialog.inner.unwrap().rect.center();
        assert!(s.tap(action).dialog.inner.unwrap().clicked());
        assert!(s.open);
        let hit = s.tap(sample.covered_bar.rect.center());
        assert!(!hit.covered_bar.clicked());
        assert!(hit.dialog.dismiss_requested && hit.dialog.finished && !s.open);
    }
}

#[test]
fn a_recorded_exit_blocks_only_the_visible_scrim_without_reopening_the_modal() {
    for glass in [false, true] {
        for root in [false, true] {
            let mut s = Scene::new(glass);
            s.root = root;
            s.idle();
            let live = s.idle();
            let covered = live.covered_bar.rect.center();
            let sibling = live.left.rect.center();
            s.ctx.style_mut(|style| style.animation_time = 0.2);
            s.open = false;
            // egui hit-tests the previous pass. Let every live target expire.
            s.idle();
            s.idle();
            let hit = s.tap(covered);
            assert!(hit.dialog.rect.is_some() && hit.dialog.inner.is_none());
            assert!(!hit.covered_bar.clicked() && !hit.dialog.dismiss_requested);
            assert!(s.ctx.memory(|m| m.top_modal_layer().is_none()));
            let left = s.tap(sibling);
            assert!(left.dialog.rect.is_some());
            assert_eq!(left.left.clicked(), !root);

            s.ctx.style_mut(|style| style.animation_time = 0.);
            assert!(s.idle().dialog.finished);
            assert!(s.tap(covered).covered_bar.clicked());
        }
    }
}

#[test]
fn a_scrim_press_cannot_survive_focus_loss_even_if_the_release_is_delayed() {
    for root in [false, true] {
        for delayed in [false, true] {
            let mut s = Scene::new(false);
            s.root = root;
            s.idle();
            let pos = s.idle().covered_bar.rect.center();
            let button = |pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            s.frame(
                vec![Event::PointerMoved(pos), button(true)],
                Focus::Unchanged,
            );
            let mut interruption = vec![Event::WindowFocused(false), Event::WindowFocused(true)];
            if delayed {
                s.frame(std::mem::take(&mut interruption), Focus::Unchanged);
            }
            interruption.push(button(false));
            let hit = s.frame(interruption, Focus::Unchanged);
            assert!(s.open && !hit.dialog.dismiss_requested && !hit.covered_bar.clicked());
            assert!(s.tap(pos).dialog.dismiss_requested);
        }
    }
}

#[test]
fn back_returns_focus_only_to_the_local_opener() {
    for target in [Focus::Left, Focus::Opener] {
        let mut s = Scene::new(false);
        let first = s.frame(vec![], target);
        let local = target == Focus::Opener;
        let expected = if local {
            first.opener.id
        } else {
            first.left.id
        };
        let live = s.frame(
            vec![],
            if local {
                Focus::Action
            } else {
                Focus::Unchanged
            },
        );
        let focused = if local {
            live.dialog.inner.unwrap().id
        } else {
            expected
        };
        assert_eq!(s.ctx.memory(|m| m.focused()), Some(focused));
        assert!(has_local_dialog(&s.ctx));
        let events = [true, false].map(|pressed| Event::Key {
            key: Key::BrowserBack,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        assert!(s.frame(events.into(), Focus::Unchanged).dialog.finished);
        s.idle();
        assert!(!has_local_dialog(&s.ctx));
        assert_eq!(s.ctx.memory(|m| m.focused()), Some(expected));
    }
}

#[test]
fn the_scrim_intercepts_wheels_before_a_background_list_but_preserves_live_content() {
    for root in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let screen = Scene::screen();
        let pane = Rect::from_min_max(screen.min + vec2(570., 40.), screen.max);
        let covered = pane.min + vec2(100., 32.);
        let sibling = screen.min + vec2(100., 140.);
        let draw = |mut open: bool, wheel: Option<Pos2>| {
            let mut input = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            if let Some(pos) = wheel {
                input.events.extend([
                    Event::PointerMoved(pos),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0., -6.),
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            let mut sample = None;
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let background = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| ui.add_space(1800.));
                    let mut right = ui.new_child(UiBuilder::new().id_salt("right").max_rect(pane));
                    Scaffold::new().show(&mut right, |ui| {
                        let dialog = Dialog::new("Wheel")
                            .render_in_root_scaffold(root)
                            .show_in_ui(ui, &mut open, |ui| {
                                ui.add_space(120.);
                                ui.input(|i| i.smooth_scroll_delta.y)
                            });
                        sample = Some((background.state.offset.y, dialog));
                    });
                });
            });
            sample.unwrap()
        };
        draw(true, None);
        let panel = draw(true, None).1.rect.unwrap();
        assert!(draw(true, Some(panel.center())).1.inner.unwrap() < 0.);
        assert_eq!(draw(true, Some(covered)).0, 0.);
        ctx.style_mut(|style| style.animation_time = 0.2);
        draw(false, None);
        draw(false, None);
        let (offset, frozen) = draw(false, Some(covered));
        assert!(frozen.rect.is_some() && frozen.inner.is_none());
        assert_eq!(offset, 0.);
        let sibling_offset = draw(false, Some(sibling)).0;
        assert_eq!(sibling_offset > 0., !root);
        ctx.style_mut(|style| style.animation_time = 0.);
        assert!(draw(false, None).1.finished);
        assert!(draw(false, Some(covered)).0 > sibling_offset);
    }
}

#[test]
fn frozen_glass_follows_a_resized_pane_and_keeps_window_uvs() {
    let mut s = Scene::new(true);
    s.idle();
    s.idle();
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    s.open = false;
    s.pane.min.x += 120.;
    let frame = s.idle();
    assert!(frame.dialog.inner.is_none());
    assert!(s.pane.contains_rect(frame.dialog.rect.unwrap()));
    let window = Scene::screen();
    let jobs = s
        .ctx
        .tessellate(frame.output.shapes, frame.output.pixels_per_point);
    let mut found = false;
    for job in jobs {
        if let Primitive::Mesh(mesh) = job.primitive
            && mesh.texture_id == GLASS
        {
            found = true;
            assert!(s.pane.contains_rect(job.clip_rect));
            for v in mesh.vertices {
                assert_eq!(v.uv, ((v.pos - window.min) / window.size()).to_pos2());
            }
        }
    }
    assert!(found);
}

#[test]
fn a_nested_dialog_cancels_a_pending_scrim_tap_but_an_adjacent_dialog_does_not() {
    let screen = Scene::screen();
    let pos = screen.min + vec2(150., 44.);
    let pointer = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    for nested in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let (mut parent, mut child) = (true, false);
        let mut draw = |mount, events| {
            child |= mount;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        for i in 0..2 {
                            let pane = Rect::from_min_size(
                                screen.min + vec2(i as f32 * 480., 0.),
                                vec2(480., screen.height()),
                            );
                            let mut owner =
                                ui.new_child(UiBuilder::new().id_salt(i).max_rect(pane));
                            Scaffold::new().show(&mut owner, |ui| {
                                let mut show_child = |ui: &mut Ui| {
                                    Dialog::new("nested")
                                        .render_in_root_scaffold(false)
                                        .show_in_ui(ui, &mut child, |ui| ui.add_space(60.));
                                };
                                if i == 0 {
                                    Dialog::new("parent")
                                        .render_in_root_scaffold(false)
                                        .show_in_ui(ui, &mut parent, |ui| {
                                            ui.add_space(100.);
                                            if nested {
                                                show_child(ui);
                                            }
                                        });
                                } else if !nested {
                                    show_child(ui);
                                }
                            });
                        }
                    });
                },
            );
            (parent, child)
        };
        draw(false, vec![]);
        draw(false, vec![]);
        draw(false, vec![Event::PointerMoved(pos), pointer(true)]);
        assert_eq!(draw(true, vec![]), (true, true));
        let mut release = vec![pointer(false)];
        release.extend([true, false].map(|pressed| Event::Key {
            key: Key::BrowserBack,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }));
        // Only a covering child invalidates the initial press.
        assert_eq!(draw(false, release), (nested, false));
    }
}

#[test]
fn root_still_blocks_other_panes() {
    let mut s = Scene::new(false);
    s.root = true;
    s.idle();
    let frame = s.idle();
    assert_eq!(scrim(&frame.output), Scene::screen());
    let hit = s.tap(frame.left.rect.center());
    assert!(!hit.left.clicked());
    assert!(hit.dialog.dismiss_requested);
}

#[test]
fn a_fully_clipped_pane_does_not_turn_into_a_root_dialog() {
    let mut s = Scene::new(false);
    s.idle();
    s.idle();
    s.pane = s.pane.translate(vec2(Scene::screen().width(), 0.));
    let hidden = s.idle();
    assert!(hidden.dialog.rect.is_none() && hidden.dialog.inner.is_none());
    assert!(s.open && !has_local_dialog(&s.ctx));
    s.open = false;
    assert!(s.idle().dialog.finished);
    assert!(!s.idle().dialog.finished);
}
