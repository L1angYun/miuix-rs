// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::TextField;
use egui::{CentralPanel, Context, Modifiers, OutputCommand, RawInput, output::OutputEvent};

struct Editor {
    ctx: Context,
    text: String,
    id: Id,
    read_only: bool,
    enabled: bool,
    limit: usize,
}

impl Editor {
    fn new(text: &str) -> Self {
        let mut editor = Self {
            ctx: Context::default(),
            id: Id::NULL,
            text: text.into(),
            read_only: false,
            enabled: true,
            limit: 20,
        };
        editor.frame(vec![], false);
        editor.ctx.memory_mut(|m| m.request_focus(editor.id));
        editor.frame(vec![], false);
        editor
    }

    fn frame(&mut self, events: Vec<Event>, changed: bool) -> Vec<OutputCommand> {
        let output = self.ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let response = ui.add_enabled(
                        self.enabled,
                        TextField::new(&mut self.text)
                            .done(true)
                            .max_length_reject(self.limit)
                            .read_only(self.read_only),
                    );
                    self.id = response.id;
                    assert_eq!(response.changed(), changed, "value {:?}", self.text);
                });
            },
        );
        assert_eq!(
            output
                .platform_output
                .events
                .iter()
                .filter(|e| matches!(e, OutputEvent::ValueChanged(_)))
                .count(),
            usize::from(changed)
        );
        output.platform_output.commands
    }

    fn selection(&self) -> CCursorRange {
        TextEdit::load_state(&self.ctx, self.id)
            .unwrap()
            .cursor
            .char_range()
            .unwrap()
    }

    fn focused(&self) -> bool {
        self.ctx.memory(|m| m.has_focus(self.id))
    }
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    }
}

#[test]
fn password_mark_keeps_no_plaintext_in_widget_data_and_checks_replacements() {
    let ctx = Context::default();
    let id = Id::new("private mark");
    let draw = |value: &mut String, events| {
        let mut display = String::new();
        let raw = RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.memory_mut(|m| m.request_focus(id));
                let field = TextField::new(value).id(id).password(true);
                ui.add(field.on_text_layout(|layout| display = layout.galley.text().to_owned()));
            });
        });
        display
    };
    let mut text = "A".to_owned();
    let first = vec![
        Event::Ime(ImeEvent::Commit("字".into())),
        Event::Ime(ImeEvent::Preedit("mi".into())),
    ];
    assert_eq!(draw(&mut text, first), "••");
    let key = mark_key(&ctx, id);
    for _ in 0..2 {
        let pending = ctx.data(|d| d.get_temp::<Mark>(key)).unwrap();
        assert!(pending.password && pending.text.is_empty() && pending.base.is_none());
        assert_eq!(draw(&mut text, vec![]), "••••");
    }
    text.replace_range(.., "B字");
    let commit = vec![Event::Ime(ImeEvent::Commit("密".into()))];
    assert_eq!(draw(&mut text, commit), "••");
    assert_eq!(text, "B字");
}

#[test]
fn closing_an_active_or_parked_editor_releases_only_its_own_history() {
    let root = egui::ViewportId::ROOT;
    let child = egui::ViewportId::from_hash_of("secondary");
    let id = Id::new("editor");
    for park_child in [false, true] {
        let ctx = Context::default();
        let draw = |viewport_id, value: &mut String, events, expected: &str, caret| {
            let mut raw = RawInput {
                viewport_id,
                events,
                ..Default::default()
            };
            raw.viewports.entry(child).or_default().parent = Some(root);
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ctx.memory_mut(|m| m.request_focus(id));
                    ui.add(TextField::new(value).id(id).single_line(true));
                });
            });
            assert_eq!(value.as_str(), expected);
            let state = TextEdit::load_state(&ctx, id).unwrap();
            assert_eq!(
                state.cursor.char_range().unwrap().as_sorted_char_range(),
                caret..caret
            );
        };
        let undo = || vec![key(Key::Z, Modifiers::COMMAND)];
        let redo = || vec![key(Key::Y, Modifiers::COMMAND)];
        let mut a = "A".to_owned();
        let mut b = "旧".to_owned();
        draw(root, &mut a, vec![], "A", 1);
        draw(child, &mut b, vec![], "旧", 1);
        draw(root, &mut a, vec![Event::Text("B".into())], "AB", 2);
        draw(child, &mut b, vec![Event::Text("窗口".into())], "旧窗口", 3);
        draw(root, &mut a, undo(), "A", 1);
        draw(child, &mut b, undo(), "旧", 1);
        draw(root, &mut a, redo(), "AB", 2);
        draw(child, &mut b, redo(), "旧窗口", 3);
        if park_child {
            draw(root, &mut a, vec![], "AB", 2);
        }
        // Neither editor is drawn in the pass that reports the closed child.
        let _ = ctx.run(RawInput::default(), |_| {});
        ctx.data(|data| {
            assert!(data.get_temp::<ParkedEditor>(id.with(child)).is_none());
            assert_eq!(data.count::<TextEditState>(), usize::from(park_child));
            assert_eq!(data.count::<ParkedEditor>(), usize::from(!park_child));
        });
        draw(root, &mut a, undo(), "A", 1);
        b = "重新打开".into();
        draw(child, &mut b, undo(), "重新打开", 4);
        draw(root, &mut a, redo(), "AB", 2);
    }
}

#[test]
fn deferred_parent_reuses_undo_only_while_the_same_window_is_alive() {
    use egui::{ViewportEvent, ViewportId, ViewportInfo};

    // Derive the native window list from egui's output, including passes
    // that receive a close request but still show the same viewport.
    fn run(ctx: &Context, raw: &mut RawInput, viewport: ViewportId, draw: impl FnMut(&Context)) {
        assert!(raw.viewports.contains_key(&viewport));
        raw.viewport_id = viewport;
        let out = ctx.run(raw.take(), draw);
        raw.viewports = out
            .viewport_output
            .into_iter()
            .map(|(id, view)| {
                let info = ViewportInfo {
                    parent: (id != ViewportId::ROOT).then_some(view.parent),
                    ..Default::default()
                };
                (id, info)
            })
            .collect();
    }

    let root = ViewportId::ROOT;
    let child = ViewportId::from_hash_of("document");
    let id = Id::new("editor");
    for parent in [root, ViewportId::from_hash_of("workspace")] {
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        ctx.options_mut(|options| options.max_passes = 2.try_into().unwrap());
        let mut raw = RawInput::default();
        if parent != root {
            // This is the root's only frame. A deferred parent can keep
            // repainting independently for the rest of the test.
            run(&ctx, &mut raw, root, |ctx| {
                ctx.show_viewport_deferred(parent, Default::default(), |_, _| {});
            });
        }
        let show = |raw: &mut RawInput, visible: bool| {
            run(&ctx, raw, parent, |ctx| {
                if visible {
                    ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
                }
            });
            assert_eq!(raw.viewports.contains_key(&child), visible);
        };
        let edit = |raw: &mut RawInput, value: &mut String, events| {
            raw.events = events;
            run(&ctx, raw, child, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ctx.memory_mut(|m| m.request_focus(id));
                    ui.add(TextField::new(value).id(id).single_line(true));
                });
            });
        };
        let mut value = "旧".to_owned();
        show(&mut raw, true);
        edit(&mut raw, &mut value, vec![]);
        edit(&mut raw, &mut value, vec![Event::Text("字".into())]);
        assert_eq!(value, "旧字");
        raw.viewports
            .get_mut(&child)
            .unwrap()
            .events
            .push(ViewportEvent::Close);
        show(&mut raw, true);
        assert!(ctx.cumulative_pass_nr_for(child) > 0);
        // A discarded layout can forget egui's viewport and recreate it in
        // the very same parent frame. No native window was removed.
        run(&ctx, &mut raw, parent, |ctx| {
            if ctx.current_pass_index() == 0 {
                ctx.request_discard("reopen on final layout");
            } else {
                ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
            }
        });
        assert!(raw.viewports.contains_key(&child));
        assert_eq!(ctx.cumulative_pass_nr_for(child), 0);
        edit(&mut raw, &mut value, vec![key(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(value, "旧");
        edit(&mut raw, &mut value, vec![key(Key::Y, Modifiers::COMMAND)]);
        assert_eq!(value, "旧字");

        show(&mut raw, false);
        assert_eq!(ctx.cumulative_pass_nr_for(child), 0);
        show(&mut raw, true);
        assert!(TextEdit::load_state(&ctx, id).is_none());
        value = "重新打开".into();
        edit(&mut raw, &mut value, vec![key(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(value, "重新打开");
        let cursor = TextEdit::load_state(&ctx, id)
            .unwrap()
            .cursor
            .char_range()
            .unwrap();
        assert_eq!(cursor.as_sorted_char_range(), 4..4);
    }
}

#[test]
fn closed_child_editors_leave_no_composition_or_multiline_scroll() {
    let ctx = Context::default();
    let id = Id::new("multiline");
    for n in 0..4 {
        let viewport_id = egui::ViewportId::from_hash_of(("secondary", n));
        let mut raw = RawInput {
            viewport_id,
            events: vec![Event::Ime(ImeEvent::Preedit("mi".into()))],
            ..Default::default()
        };
        raw.viewports.entry(viewport_id).or_default().parent = Some(egui::ViewportId::ROOT);
        let mut value = "a\n".repeat(20);
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ctx.memory_mut(|m| m.request_focus(id));
                ui.add(TextField::new(&mut value).id(id).max_lines(2));
            });
        });
        let counts = || {
            ctx.data(|data| {
                (
                    data.count::<EditorOwner>(),
                    data.count::<Mark>(),
                    data.count::<egui::scroll_area::State>(),
                )
            })
        };
        assert_eq!(counts(), (1, 1, 1));
        let _ = ctx.run(RawInput::default(), |_| {});
        assert_eq!(counts(), (0, 0, 0));
    }
}

#[test]
fn plain_character_key_and_paste_do_not_request_a_speculative_layout_or_retain_the_payload() {
    let ctx = Context::default();
    let id = Id::new("typing");
    let value = "文字".repeat(4096);
    let events = vec![
        key(Key::A, Modifiers::NONE),
        Event::Text("a".into()),
        Event::Paste(value.clone()),
        key(Key::F2, Modifiers::NONE),
    ];
    let _ = ctx.run(
        RawInput {
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                if ctx.current_pass_index() != 0 {
                    return;
                }
                ctx.memory_mut(|m| m.request_focus(id));
                let rules = Rules {
                    read_only: false,
                    password: false,
                    pending: false,
                    margin: egui::Margin::ZERO,
                    single: true,
                    enter_inserts: false,
                    char_limit: usize::MAX,
                    limit: None,
                    accept: None,
                    edit: None,
                    transform: None,
                };
                let batch =
                    filter(ui, id, &value, rules, |_| panic!("unexpected text layout")).unwrap();
                assert!(!batch.submit && !batch.clears_text);
                assert!(batch.original.iter().all(|event| !editor_event(event)));
                assert!(
                    batch
                        .original
                        .iter()
                        .any(|e| matches!(e, Event::Key { key: Key::F2, .. }))
                );
                assert!(ctx.input(|i| {
                    i.events
                        .iter()
                        .any(|e| matches!(e, Event::Paste(s) if s == &value))
                }));
            });
        },
    );
}

#[test]
fn exact_paste_changes_once_and_oversize_paste_changes_nothing() {
    let mut editor = Editor::new("");
    editor.frame(vec![Event::Paste("a".repeat(20))], true);
    assert_eq!(editor.text, "a".repeat(20));
    editor.frame(vec![key(Key::Backspace, Modifiers::NONE)], true);
    let cursor = editor.selection();
    editor.frame(vec![Event::Paste("XY".into())], false);
    assert_eq!(editor.text, "a".repeat(19));
    assert_eq!(editor.selection(), cursor);
    assert!(editor.focused());
    editor.frame(vec![Event::Text("Z".into())], true);
    assert_eq!(editor.text, format!("{}Z", "a".repeat(19)));
}

#[test]
fn replacement_rejection_preserves_backwards_selection_and_next_edit() {
    let mut editor = Editor::new("abcdefghijklmnopqrst");
    editor.frame(vec![key(Key::ArrowLeft, Modifiers::SHIFT)], false);
    let selected = editor.selection();
    assert_eq!((selected.primary.index, selected.secondary.index), (19, 20));
    for insertion in [Event::Text("😀".into()), Event::Paste("XY".into())] {
        editor.frame(vec![insertion], false);
        assert_eq!(editor.text, "abcdefghijklmnopqrst");
        assert_eq!(editor.selection(), selected);
    }
    editor.frame(vec![Event::Text("Z".into())], true);
    assert_eq!(editor.text, "abcdefghijklmnopqrsZ");
}

#[test]
fn counts_utf16_units_for_emoji_combining_marks_and_ime_replacements() {
    let mut editor = Editor::new(&"文".repeat(18));
    editor.frame(vec![Event::Paste("😀".into())], true);
    assert_eq!(editor.text.encode_utf16().count(), 20);
    editor.frame(vec![key(Key::ArrowLeft, Modifiers::SHIFT)], false);
    let selected = editor.selection();
    editor.frame(
        vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Commit("😀a".into())),
        ],
        false,
    );
    assert_eq!(editor.selection(), selected);
    editor.frame(vec![Event::Text("e\u{301}".into())], true);
    assert_eq!(editor.text, format!("{}e\u{301}", "文".repeat(18)));
}

#[test]
fn coalesced_selection_and_paste_are_atomic_per_event() {
    let mut editor = Editor::new(&"x".repeat(20));
    editor.frame(
        vec![
            key(Key::A, Modifiers::COMMAND),
            Event::Paste("y".repeat(21)),
        ],
        false,
    );
    assert_eq!(editor.selection().as_sorted_char_range(), 0..20);
    editor.frame(
        vec![
            Event::Text("文".repeat(19)),
            Event::Paste("😀".into()),
            Event::Text("z".into()),
        ],
        true,
    );
    assert_eq!(editor.text, format!("{}z", "文".repeat(19)));
    editor.frame(
        vec![
            key(Key::Backspace, Modifiers::NONE),
            Event::Text("A".into()),
        ],
        true,
    );
    assert!(editor.text.ends_with('A'));
}

#[test]
fn read_only_can_select_and_copy_but_cannot_edit_or_cut() {
    let mut editor = Editor::new("Select me");
    editor.read_only = true;
    editor.frame(vec![key(Key::A, Modifiers::COMMAND)], false);
    let selected = editor.selection();
    assert_eq!(selected.as_sorted_char_range(), 0..9);
    for event in [Event::Copy, Event::Cut] {
        let commands = editor.frame(vec![event], false);
        assert!(
            commands
                .iter()
                .any(|c| matches!(c, OutputCommand::CopyText(s) if s == "Select me"))
        );
    }
    editor.frame(
        vec![
            Event::Text("x".into()),
            Event::Paste("paste".into()),
            key(Key::Delete, Modifiers::NONE),
            key(Key::Backspace, Modifiers::NONE),
            Event::Ime(ImeEvent::Preedit("拼音".into())),
        ],
        false,
    );
    assert_eq!(editor.text, "Select me");
    assert_eq!(editor.selection(), selected);
    assert!(editor.focused());
}

#[test]
fn zero_limit_external_values_done_and_disable_are_independent() {
    let mut editor = Editor::new("set externally");
    editor.limit = 0;
    editor.frame(vec![Event::Paste("a".into())], false);
    assert_eq!(editor.text, "set externally");
    editor.frame(vec![key(Key::Enter, Modifiers::NONE)], false);
    assert!(!editor.focused());
    editor.ctx.memory_mut(|m| m.request_focus(editor.id));
    editor.enabled = false;
    editor.frame(vec![Event::Text("x".into())], false);
    assert!(!editor.focused());
    assert_eq!(editor.text, "set externally");
}

#[test]
fn populated_label_floats_above_the_value_while_a_hint_disappears() {
    let ctx = Context::default();
    let mut first = String::from("hello");
    let mut second = String::from("world");
    let out = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            ui.add(TextField::new(&mut first).label("Name").width(250.));
            ui.add(TextField::new(&mut second).hint("Hint").width(250.));
        });
    });
    let bounds = |s: &str| {
        out.shapes.iter().find_map(|item| {
            if let egui::Shape::Text(t) = &item.shape
                && t.galley.text() == s
            {
                return Some(item.shape.visual_bounding_rect());
            }
            None
        })
    };
    assert!(bounds("Hint").is_none());
    assert!(bounds("Name").unwrap().bottom() <= bounds("hello").unwrap().top());
    assert!(bounds("world").is_some());
}
