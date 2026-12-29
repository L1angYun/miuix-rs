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
