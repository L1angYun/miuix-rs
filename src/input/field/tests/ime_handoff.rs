// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn field(ui: &mut Ui, id: Id, text: &mut String, glass: bool) -> Response {
    if glass {
        ui.add(GlassTextField::new(text).id(id).single_line(true))
    } else {
        ui.add(TextField::new(text).id(id).single_line(true))
    }
}

#[test]
fn pointer_transfer_routes_altgr_once_and_preserves_app_shortcuts_in_order() {
    let altgr = Modifiers {
        command: true,
        ctrl: true,
        alt: true,
        ..Modifiers::NONE
    };
    for glass in [false, true] {
        let ctx = Context::default();
        let (a, b) = (Id::new("old"), Id::new("new"));
        let mut first = String::from("old");
        let mut second = String::new();
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                // Shift has already been released. The press-time override
                // belongs to the second editor only.
                let map = |ch| {
                    assert!(!ctx.input(|i| i.modifiers.shift));
                    ch
                };
                if glass {
                    ui.add(
                        GlassTextField::new(&mut first)
                            .id(a)
                            .single_line(true)
                            .output_transformation(map),
                    );
                } else {
                    ui.add(
                        TextField::new(&mut first)
                            .id(a)
                            .single_line(true)
                            .output_transformation(map),
                    );
                }
                field(ui, b, &mut second, !glass)
            })
            .0
        };
        draw(vec![]);
        ctx.memory_mut(|m| m.request_focus(a));
        let pos = draw(vec![]).rect.center();
        assert!(ctx.memory(|m| m.has_focus(a)));
        let mut events = vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::SHIFT,
            },
        ];
        events.extend(key(Key::K, altgr));
        let mut typed = key(Key::A, altgr);
        typed.insert(1, Event::Text("ą".into()));
        events.extend(typed);
        events.extend(key(Key::N, altgr));
        events.extend(key(Key::H, altgr));
        let next = draw(events);
        assert!(next.changed() && next.has_focus());
        assert_eq!(first, "old");
        assert_eq!(second, "ą");
        let remaining = ctx.input(|i| {
            assert!(!i.modifiers.shift);
            i.events
                .iter()
                .filter_map(|e| match e {
                    Event::Key {
                        key, pressed: true, ..
                    } => Some(*key),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(remaining, [Key::K, Key::N, Key::H]);
    }
}

#[test]
fn typing_and_selection_are_consumed_before_an_on_change_focus_transfer() {
    for glass in [false, true] {
        let ctx = Context::default();
        let (a, b) = (Id::new("sender"), Id::new("receiver"));
        let mut first = "替换".to_owned();
        let mut second = "保留".to_owned();
        frame(&ctx, vec![], |ui| field(ui, a, &mut first, glass))
            .0
            .request_focus();
        let mut events = key(Key::A, Modifiers::COMMAND);
        events.extend(key(Key::N, Modifiers::NONE));
        events.push(Event::Text("您".into()));
        events.push(Event::Paste("好\n呀".into()));
        events.extend(key(Key::F2, Modifiers::NONE));
        let (next, _) = frame(&ctx, events, |ui| {
            if field(ui, a, &mut first, glass).changed() {
                ui.memory_mut(|m| m.request_focus(b));
            }
            field(ui, b, &mut second, !glass)
        });
        assert_eq!(first, "您好 呀");
        assert_eq!(second, "保留");
        assert!(next.has_focus() && !next.changed());
        assert!(ctx.input(|i| i.key_pressed(Key::F2)));
        frame(&ctx, vec![Event::Text("！".into())], |ui| {
            field(ui, b, &mut second, !glass)
        });
        assert_eq!(second, "保留！");
    }
}

#[test]
fn a_vetoed_paste_and_select_all_do_not_follow_the_keyboard_action() {
    let ctx = Context::default();
    let (a, b) = (Id::new("first"), Id::new("second"));
    let mut first = "旧".to_owned();
    let mut second = "新".to_owned();
    frame(&ctx, vec![], |ui| field(ui, a, &mut first, false))
        .0
        .request_focus();
    let mut events = key(Key::A, Modifiers::COMMAND);
    events.push(Event::Paste("过长".into()));
    events.extend(enter());
    let (next, _) = frame(&ctx, events, |ui| {
        let result = ui.add(
            TextField::new(&mut first)
                .id(a)
                .single_line(true)
                .max_length_reject(1)
                .on_keyboard_action(|| ctx.memory_mut(|m| m.request_focus(b))),
        );
        assert!(!result.changed());
        field(ui, b, &mut second, false)
    });
    assert!(next.has_focus() && !next.changed());
    assert_eq!(first, "旧");
    assert_eq!(second, "新");
    frame(&ctx, vec![Event::Text("字".into())], |ui| {
        field(ui, b, &mut second, false)
    });
    assert_eq!(second, "新字");
}

fn mark() -> Vec<Event> {
    vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("ni".into())),
    ]
}

#[test]
fn select_all_and_copy_before_a_first_preedit_use_the_original_text() {
    for glass in [false, true] {
        let ctx = Context::default();
        let id = Id::new("mixed");
        let original = "Aאב😀";
        let mut text = original.to_owned();
        let mut run = |events| frame(&ctx, events, |ui| field(ui, id, &mut text, glass));
        run(vec![]).0.request_focus();
        let mut events = key(Key::A, Modifiers::COMMAND);
        events.push(Event::Copy);
        events.extend(mark());
        let (response, output) = run(events);
        assert!(response.has_focus() && !response.changed());
        assert!(
            output
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, OutputCommand::CopyText(value) if value == original))
        );
        let (response, marked) = run(vec![Event::Copy]);
        assert!(!response.changed() && painted(&marked, "ni").is_some());
        assert!(
            !marked
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, OutputCommand::CopyText(_)))
        );
        assert!(
            run(vec![Event::Ime(ImeEvent::Commit("你".into()))])
                .0
                .changed()
        );
        assert_eq!(text, "你");
    }
}

#[test]
fn switching_on_change_consumes_the_commit_and_its_correction_keys_exactly_once() {
    for glass in [false, true] {
        let ctx = Context::default();
        let (a, b) = (Id::new("first"), Id::new("second"));
        let mut first = "A".to_owned();
        let mut second = "B".to_owned();
        frame(&ctx, vec![], |ui| field(ui, a, &mut first, glass))
            .0
            .request_focus();
        frame(&ctx, mark(), |ui| field(ui, a, &mut first, glass));
        let mut events = key(Key::Backspace, Modifiers::NONE);
        events.push(Event::Ime(ImeEvent::Commit("你".into())));
        events.push(Event::Ime(ImeEvent::Disabled));
        events.push(Event::Text("!".into()));
        events.extend(enter());
        events.extend(key(Key::F2, Modifiers::NONE));
        let (next, _) = frame(&ctx, events, |ui| {
            let response = field(ui, a, &mut first, glass);
            if response.changed() {
                ui.memory_mut(|m| m.request_focus(b));
            }
            field(ui, b, &mut second, !glass)
        });
        assert!(next.has_focus() && !next.changed());
        assert_eq!(first, "A你!");
        assert_eq!(second, "B");
        assert!(ctx.input(|i| i.key_pressed(Key::F2)));
    }
}

#[test]
fn first_preedit_belongs_only_to_the_focused_editor() {
    for glass in [false, true] {
        let ctx = Context::default();
        let (a, b) = (Id::new("first"), Id::new("second"));
        let mut first = "A".to_owned();
        let mut second = "B".to_owned();
        frame(&ctx, vec![], |ui| field(ui, a, &mut first, glass))
            .0
            .request_focus();
        let (next, out) = frame(&ctx, mark(), |ui| {
            field(ui, a, &mut first, glass);
            ui.memory_mut(|m| m.request_focus(b));
            field(ui, b, &mut second, !glass)
        });
        assert!(next.has_focus() && !next.changed());
        assert!(painted(&out, "Ani").is_some());
        assert!(painted(&out, "Bni").is_none());
        // An unfocused editor earlier in the layout must not take a fresh
        // preedit from the current owner.
        let (_, out) = frame(&ctx, mark(), |ui| {
            field(ui, a, &mut first, glass);
            field(ui, b, &mut second, !glass)
        });
        assert!(painted(&out, "Bni").is_some());
        assert!(painted(&out, "Ani").is_none());
        assert_eq!((first.as_str(), second.as_str()), ("A", "B"));
    }
}

#[test]
fn identical_editors_in_two_viewports_keep_independent_compositions() {
    let ctx = Context::default();
    let child = egui::ViewportId::from_hash_of("secondary");
    let root = egui::ViewportId::ROOT;
    let id = Id::new("editor");
    let mut buffers = [String::from("A旧B"), String::from("A旧B")];
    let mut states = buffers.each_ref().map(|_| {
        let mut state = TextEditState::default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(2), CCursor::new(1))));
        state
    });
    let mut draw = |viewport_id, read_only, events| {
        let mut raw = RawInput {
            viewport_id,
            events,
            ..Default::default()
        };
        raw.viewports.entry(child).or_default().parent = Some(root);
        let index = usize::from(viewport_id == child);
        let mut layout = None;
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ctx.memory_mut(|m| m.request_focus(id));
                let field = TextField::new(&mut buffers[index])
                    .id(id)
                    .state(&mut states[index])
                    .single_line(true)
                    .read_only(read_only)
                    .on_text_layout(|l| layout = Some(l));
                ui.add(field);
            });
        });
        let layout = layout.unwrap();
        layout.galley.text().to_owned()
    };
    let mark = |s: &str| vec![Event::Ime(ImeEvent::Preedit(s.into()))];
    let commit = |s: &str| vec![Event::Ime(ImeEvent::Commit(s.into()))];
    // Equal frame counters, ids, selections and values are all intentional.
    assert_eq!(draw(root, false, mark("かな")), "AかなB");
    assert_eq!(draw(child, false, vec![]), "A旧B");
    assert_eq!(draw(child, false, mark("ㅎ")), "AㅎB");
    assert_eq!(draw(child, true, commit("한")), "A旧B");
    assert_eq!(draw(root, false, vec![]), "AかなB");
    assert_eq!(draw(root, false, vec![Event::Paste("米".into())]), "A米B");
    assert_eq!(draw(child, false, mark("han")), "AhanB");
    assert_eq!(draw(child, false, commit("汉")), "A汉B");
    assert_eq!(buffers, ["A米B", "A汉B"]);
}

#[test]
fn implicit_editor_state_survives_a_sibling_and_a_changed_ime_transform() {
    use egui::{ViewportId, emath::TSTransform};
    let ctx = Context::default();
    let child = ViewportId::from_hash_of("secondary");
    let root = ViewportId::ROOT;
    let id = Id::new("shared editor");
    let mut buffers = ["m".repeat(40), "B".to_owned()];
    let mut draw = |viewport_id, events, transform: TSTransform| {
        let mut raw = RawInput {
            viewport_id,
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 640.))),
            ..Default::default()
        };
        raw.viewports.entry(child).or_default().parent = Some(root);
        raw.viewports
            .entry(viewport_id)
            .or_default()
            .native_pixels_per_point = Some(1.75);
        // A popup may put the recorded layer at its final position after
        // the editor has already produced the IME rectangle.
        let painted = if transform == TSTransform::IDENTITY {
            transform
        } else {
            transform * TSTransform::new(vec2(7., 3.), 0.9)
        };
        let mut layout = None;
        let out = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ctx.memory_mut(|m| m.request_focus(id));
                ctx.set_transform_layer(ui.layer_id(), transform);
                // No external .state() to replace a sibling's native cursor.
                let response = ui.add(
                    GlassTextField::new(&mut buffers[usize::from(viewport_id == child)])
                        .id(id)
                        .width(180.)
                        .single_line(true)
                        .on_text_layout(|l| layout = Some(l)),
                );
                assert_eq!(response.id, id);
                ctx.set_transform_layer(ui.layer_id(), painted);
                crate::input::transform::replay_ime(ctx, ui.layer_id(), transform, painted);
            });
        });
        let layout = layout.unwrap();
        let actual = out.platform_output.ime.unwrap().cursor_rect;
        let expected = painted * layout.cursor_rect.unwrap();
        assert!(actual.min.distance(expected.min) < 0.001);
        assert!(actual.max.distance(expected.max) < 0.001);
        layout
    };
    let base = TSTransform::IDENTITY;
    draw(root, key(Key::End, Modifiers::NONE), base);
    let moves = (0..5)
        .flat_map(|_| key(Key::ArrowLeft, Modifiers::NONE))
        .collect();
    let before = draw(root, moves, base);
    assert_eq!(before.cursor_range.unwrap().primary.index, 35);
    assert!(before.galley_pos.x < before.text_clip_rect.left());
    draw(child, key(Key::Home, Modifiers::NONE), base);
    let shifted = TSTransform::new(vec2(24., 18.), 1.25);
    let preview = draw(
        root,
        vec![Event::Ime(ImeEvent::Preedit("mi".into()))],
        shifted,
    );
    assert_eq!(preview.cursor_range.unwrap().as_sorted_char_range(), 35..37);
    assert!((preview.galley_pos.x - before.galley_pos.x).abs() < 0.001);
    let other = draw(child, vec![], base);
    assert_eq!(other.cursor_range.unwrap().primary.index, 0);
    let done = draw(
        root,
        vec![Event::Ime(ImeEvent::Commit("米".into()))],
        shifted,
    );
    assert_eq!(done.cursor_range.unwrap().primary.index, 36);
    assert_eq!(buffers[0], format!("{}米{}", "m".repeat(35), "m".repeat(5)));
    assert_eq!(buffers[1], "B");
}

#[test]
fn implicit_multiline_scroll_is_local_to_each_viewport() {
    let ctx = Context::default();
    let child = egui::ViewportId::from_hash_of("secondary");
    let root = egui::ViewportId::ROOT;
    let mut value = "a\n".repeat(20);
    let mut draw = |viewport_id, mut offset: Option<f32>| {
        let mut raw = RawInput {
            viewport_id,
            ..Default::default()
        };
        raw.viewports.entry(child).or_default().parent = Some(root);
        let mut layout = None;
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let mut field = TextField::new(&mut value)
                    .id(Id::new("multiline"))
                    .width(180.)
                    .max_lines(2);
                if let Some(y) = &mut offset {
                    field = field.scroll_offset(y);
                }
                ui.add(field.on_text_layout(|l| layout = Some(l)));
            });
        });
        let layout = layout.unwrap();
        layout.text_clip_rect.top() - layout.galley_pos.y
    };
    let first = draw(root, Some(56.));
    assert!(first > 0.);
    assert_eq!(draw(child, None), 0.);
    assert_eq!(draw(root, None), first);
}

#[test]
fn a_remounted_editor_does_not_restore_the_previous_sessions_mark() {
    for glass in [false, true] {
        let ctx = Context::default();
        let id = Id::new("reused");
        let mut value = "A".to_owned();
        frame(&ctx, vec![], |ui| field(ui, id, &mut value, glass))
            .0
            .request_focus();
        let (_, marked) = frame(&ctx, mark(), |ui| field(ui, id, &mut value, glass));
        assert!(painted(&marked, "Ani").is_some());
        let _ = ctx.run(RawInput::default(), |_| {});
        ctx.memory_mut(|m| m.request_focus(id));
        let (reopened, out) = frame(&ctx, vec![], |ui| field(ui, id, &mut value, glass));
        assert!(reopened.has_focus() && !reopened.changed());
        assert!(painted(&out, "A").is_some() && painted(&out, "Ani").is_none());
        assert!(
            !frame(&ctx, enter(), |ui| field(ui, id, &mut value, glass))
                .0
                .has_focus()
        );
        assert_eq!(value, "A");
    }
}

#[test]
fn a_deferred_candidate_does_not_follow_a_menu_replacement_on_immediate_refocus() {
    for glass in [false, true] {
        let ctx = Context::default();
        let id = Id::new("editing");
        let mut value = "A".to_owned();
        frame(&ctx, vec![], |ui| field(ui, id, &mut value, glass))
            .0
            .request_focus();
        let events = vec![
            Event::Ime(ImeEvent::Commit("你".into())),
            Event::Ime(ImeEvent::Preedit("hao".into())),
        ];
        frame(&ctx, events, |ui| {
            let editor = field(ui, id, &mut value, glass);
            if editor.changed() {
                assert_eq!(value, "A你");
                ui.button("Replace").request_focus();
                value = "B字".to_owned();
                editor.request_focus();
            }
            editor
        });
        let (reopened, output) = frame(&ctx, vec![], |ui| field(ui, id, &mut value, glass));
        assert!(reopened.has_focus() && !reopened.changed());
        assert!(painted(&output, "B字").is_some());
        assert!(painted(&output, "B字hao").is_none());
        frame(&ctx, vec![Event::Text("!".into())], |ui| {
            field(ui, id, &mut value, glass)
        });
        assert_eq!(value, "B字!");
    }
}

#[test]
fn layout_retries_keep_the_mark_and_anchor_a_followup_to_the_committed_text() {
    for glass in [false, true] {
        let ctx = Context::default();
        let id = Id::new("retried");
        let mut value = "A".to_owned();
        frame(&ctx, vec![], |ui| field(ui, id, &mut value, glass))
            .0
            .request_focus();
        for (events, expected) in [
            (mark(), "Ani"),
            (
                vec![
                    Event::Ime(ImeEvent::Commit("你".into())),
                    Event::Ime(ImeEvent::Preedit("hao".into())),
                ],
                "A你hao",
            ),
        ] {
            let (_, out) = frame(&ctx, events, |ui| {
                let r = field(ui, id, &mut value, glass);
                if ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("remeasure input");
                }
                r
            });
            assert!(out.platform_output.num_completed_passes > 1);
            assert!(painted(&out, expected).is_some());
        }
        assert_eq!(value, "A你");
    }
}
