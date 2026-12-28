// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::cell::RefCell;

struct Editor {
    ctx: Context,
    state: TextEditState,
    text: String,
    glass: bool,
}

impl Editor {
    fn new(glass: bool, text: &str) -> Self {
        let mut editor = Self {
            ctx: Context::default(),
            state: TextEditState::default(),
            text: text.into(),
            glass,
        };
        editor.run(vec![]).0.request_focus();
        editor.run(vec![]);
        editor
    }

    fn select(&mut self, anchor: usize, active: usize) -> CCursorRange {
        let range = CCursorRange::two(CCursor::new(anchor), CCursor::new(active));
        self.state.cursor.set_char_range(Some(range));
        range
    }

    fn selection(&self) -> CCursorRange {
        self.state.cursor.char_range().unwrap()
    }

    fn run(&mut self, events: Vec<Event>) -> (Response, FullOutput) {
        self.check(events, |_, _, next, _| next.starts_with("ID-"))
    }

    fn check(
        &mut self,
        events: Vec<Event>,
        accept: impl Fn(&str, CCursorRange, &str, CCursorRange) -> bool,
    ) -> (Response, FullOutput) {
        let id = Id::new("editing");
        let result = frame(&self.ctx, events, |ui| {
            if self.glass {
                ui.add(
                    GlassTextField::new(&mut self.text)
                        .id(id)
                        .state(&mut self.state)
                        .max_length_reject(8)
                        .accept_edit(&accept),
                )
            } else {
                ui.add(
                    TextField::new(&mut self.text)
                        .id(id)
                        .state(&mut self.state)
                        .max_length_reject(8)
                        .accept_edit(&accept),
                )
            }
        });
        let changed = result
            .1
            .platform_output
            .events
            .iter()
            .filter(|e| matches!(e, egui::output::OutputEvent::ValueChanged(_)))
            .count();
        assert_eq!(changed, usize::from(result.0.changed()));
        result
    }
}

#[test]
fn repeated_backspace_and_rejected_cut_paste_delete_keep_the_last_valid_selection() {
    for glass in [false, true] {
        let mut editor = Editor::new(glass, "ID-a");
        let mut deletes = key(Key::Backspace, Modifiers::NONE);
        deletes.extend(key(Key::Backspace, Modifiers::NONE));
        assert!(editor.run(deletes).0.changed());
        assert_eq!(editor.text, "ID-");
        assert_eq!(editor.selection().single().unwrap().index, 3);
        assert!(!editor.run(key(Key::Backspace, Modifiers::NONE)).0.changed());
        editor.run(vec![Event::Text("xy".into())]);
        let range = editor.select(4, 0);
        for events in [
            vec![Event::Cut],
            vec![Event::Paste("oops".into())],
            key(Key::Delete, Modifiers::NONE),
            key(Key::W, Modifiers::CTRL),
            enter(),
        ] {
            let (response, out) = editor.run(events);
            assert!(response.has_focus() && !response.changed());
            assert!(
                !out.platform_output
                    .commands
                    .iter()
                    .any(|c| matches!(c, OutputCommand::CopyText(_)))
            );
            assert_eq!(editor.selection(), range);
            assert_eq!(editor.text, "ID-xy");
        }
        let mut batch = key(Key::A, Modifiers::COMMAND);
        batch.push(Event::Text("x".into()));
        assert!(!editor.run(batch).0.changed());
        assert_eq!(editor.selection().as_sorted_char_range(), 0..5);
    }
}

#[test]
fn check_observes_each_proposal_after_the_last_accepted_edit_in_character_indices() {
    for glass in [false, true] {
        let mut editor = Editor::new(glass, "ID-abc");
        let range = editor.select(6, 3);
        let seen = RefCell::new(Vec::new());
        let (response, _) = editor.check(
            vec![
                Event::Paste("😀".into()),
                Event::Text("!".into()),
                Event::Text("文".into()),
            ],
            |old, before, new, after| {
                seen.borrow_mut()
                    .push((old.to_owned(), before, new.to_owned(), after));
                !new.ends_with('!')
            },
        );
        assert!(response.changed());
        assert_eq!(editor.text, "ID-😀文");
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0].1, range);
        assert_eq!(seen[0].2, "ID-😀");
        assert_eq!(seen[0].3.single().unwrap().index, 4);
        assert_eq!(seen[1].2, "ID-😀!");
        assert_eq!(seen[2].0, "ID-😀");
        assert_eq!(seen[2].1, seen[0].3);
        assert_eq!(seen[2].3, editor.selection());
    }
}

#[test]
fn preedit_is_visible_but_does_not_escape_to_the_model_undo_or_validator() {
    for glass in [false, true] {
        let mut editor = Editor::new(glass, "ID-ab");
        let range = editor.select(5, 3);
        for events in [
            vec![
                Event::Ime(ImeEvent::Enabled),
                Event::Ime(ImeEvent::Preedit("ni".into())),
            ],
            vec![],
        ] {
            let (response, out) =
                editor.check(events, |_, _, _, _| panic!("preedit was validated"));
            assert!(!response.changed());
            assert!(painted(&out, "ID-ni").is_some());
            assert_eq!(editor.text, "ID-ab");
            assert_eq!(editor.selection(), range);
        }
        let mut commit = vec![Event::Ime(ImeEvent::Commit("你".into()))];
        commit.extend(enter());
        let (response, _) = editor.run(commit);
        assert!(response.changed() && response.has_focus());
        assert_eq!(editor.text, "ID-你");
        assert_eq!(editor.selection().single().unwrap().index, 4);
        assert!(editor.run(key(Key::Z, Modifiers::COMMAND)).0.changed());
        assert_eq!(editor.text, "ID-ab");
    }
}

#[test]
fn cancelled_or_rejected_composition_preserves_backward_selection_and_utf16_limit() {
    for glass in [false, true] {
        let mut editor = Editor::new(glass, "ID-ab");
        for (to, finish) in [
            (3, ImeEvent::Disabled),
            (3, ImeEvent::Commit("😀😀😀".into())),
            (0, ImeEvent::Commit("文".into())),
        ] {
            let range = editor.select(5, to);
            editor.run(vec![Event::Ime(ImeEvent::Preedit("pinyin".into()))]);
            let (response, _) = editor.run(vec![Event::Ime(finish)]);
            assert!(!response.changed());
            assert_eq!(editor.text, "ID-ab");
            assert_eq!(editor.selection(), range);
        }
        editor.select(5, 3);
        assert!(
            editor
                .run(vec![Event::Ime(ImeEvent::Commit("😀😀你".into()))])
                .0
                .changed()
        );
        assert_eq!(editor.text, "ID-😀😀你");
        assert_eq!(editor.selection().single().unwrap().index, 6);
    }
}

#[test]
fn vetoing_undo_or_redo_does_not_consume_native_history() {
    for glass in [false, true] {
        let mut editor = Editor::new(glass, "ID-");
        editor.run(vec![Event::Text("x".into())]);
        for (shortcut, before, after) in [(Key::Z, "ID-x", "ID-"), (Key::Y, "ID-", "ID-x")] {
            let events = key(shortcut, Modifiers::COMMAND);
            let range = editor.selection();
            assert!(!editor.check(events.clone(), |_, _, _, _| false).0.changed());
            assert_eq!(editor.text, before);
            assert_eq!(editor.selection(), range);
            assert!(editor.run(events).0.changed());
            assert_eq!(editor.text, after);
        }
    }
}

#[test]
fn a_fragment_transform_alone_can_reject_an_ime_commit_after_preedit() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut text = "ID-ab".to_owned();
        let mut state = TextEditState::default();
        let selection = CCursorRange::two(CCursor::new(5), CCursor::new(3));
        state.cursor.set_char_range(Some(selection));
        let mut run = |events| {
            frame(&ctx, events, |ui| {
                if glass {
                    ui.add(
                        GlassTextField::new(&mut text)
                            .state(&mut state)
                            .input_transformation(|_| String::new()),
                    )
                } else {
                    ui.add(
                        TextField::new(&mut text)
                            .state(&mut state)
                            .input_transformation(|_| String::new()),
                    )
                }
            })
            .0
        };
        run(vec![]).request_focus();
        run(vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("ni".into())),
        ]);
        let mut commit = vec![Event::Ime(ImeEvent::Commit("你".into()))];
        commit.extend(enter());
        assert!(!run(commit).changed());
        assert_eq!(text, "ID-ab");
        assert_eq!(state.cursor.char_range(), Some(selection));
    }
}

#[test]
fn a_pointer_press_and_paste_in_the_same_batch_validate_the_new_caret() {
    for glass in [false, true] {
        for focused in [false, true] {
            let mut editor = Editor::new(glass, "ID-abc");
            let (response, out) = editor.run(vec![]);
            if !focused {
                response.surrender_focus();
            }
            let pos = painted(&out, "ID-abc").unwrap().left_center();
            let events = vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::Paste("x".into()),
            ];
            let (r, _) = editor.run(events);
            assert!(r.has_focus() && !r.changed());
            assert_eq!(editor.text, "ID-abc");
            assert_eq!(editor.selection().single().unwrap().index, 0);
        }
    }
}

#[test]
fn clearing_a_phonetic_preedit_with_backspace_does_not_delete_the_selection() {
    for glass in [false, true] {
        let mut editor = Editor::new(glass, "ID-ab");
        let range = editor.select(5, 3);
        editor.run(vec![Event::Ime(ImeEvent::Preedit("a".into()))]);
        let mut batch = key(Key::Backspace, Modifiers::NONE);
        batch.push(Event::Ime(ImeEvent::Preedit(String::new())));
        assert!(!editor.run(batch).0.changed());
        assert_eq!(editor.text, "ID-ab");
        assert_eq!(editor.selection(), range);
    }
}

#[test]
fn a_commit_and_the_next_preedit_in_one_frame_do_not_swallow_the_commit() {
    for glass in [false, true] {
        let mut editor = Editor::new(glass, "ID-");
        editor.run(vec![Event::Ime(ImeEvent::Preedit("ni".into()))]);
        let batch = vec![
            Event::Ime(ImeEvent::Commit("你".into())),
            Event::Ime(ImeEvent::Preedit("hao".into())),
        ];
        assert!(editor.run(batch).0.changed());
        assert_eq!(editor.text, "ID-你");
        let (r, out) = editor.run(vec![]);
        assert!(!r.changed());
        assert!(painted(&out, "ID-你hao").is_some());
        assert!(
            editor
                .run(vec![Event::Ime(ImeEvent::Commit("好".into()))])
                .0
                .changed()
        );
        assert_eq!(editor.text, "ID-你好");
    }
}

#[test]
fn single_line_transform_and_utf16_rejection_precede_the_whole_edit_check() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut text = "ID-".to_owned();
        let seen = RefCell::new(Vec::new());
        let check = |_: &str, _: CCursorRange, next: &str, after: CCursorRange| {
            seen.borrow_mut()
                .push((next.to_owned(), after.single().unwrap().index));
            !next.ends_with('X')
        };
        let mut run = |events| {
            frame(&ctx, events, |ui| {
                if glass {
                    ui.add(
                        GlassTextField::new(&mut text)
                            .single_line(true)
                            .input_transformation(str::to_uppercase)
                            .max_length_reject(7)
                            .accept_edit(check),
                    )
                } else {
                    ui.add(
                        TextField::new(&mut text)
                            .single_line(true)
                            .input_transformation(str::to_uppercase)
                            .max_length_reject(7)
                            .accept_edit(check),
                    )
                }
            })
            .0
        };
        run(vec![]).request_focus();
        assert!(run(vec![Event::Paste("ß\na".into())]).changed());
        let mut replace = key(Key::ArrowLeft, Modifiers::SHIFT);
        replace.push(Event::Text("x".into()));
        assert!(!run(replace).changed());
        assert!(!run(vec![Event::Ime(ImeEvent::Commit("😀".into()))]).changed());
        assert_eq!(
            seen.into_inner(),
            [("ID-SS A".into(), 7), ("ID-SS X".into(), 7)]
        );
        assert_eq!(text, "ID-SS A");
    }
}

#[test]
fn default_fields_keep_preedit_out_of_the_model_and_route_enter_once() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut text = "AxyB".to_owned();
        let mut state = TextEditState::default();
        let range = CCursorRange::two(CCursor::new(3), CCursor::new(1));
        state.cursor.set_char_range(Some(range));
        let mut actions = 0;
        let mut run = |events| {
            let (response, out) = frame(&ctx, events, |ui| {
                let response = if glass {
                    ui.add(
                        GlassTextField::new(&mut text)
                            .state(&mut state)
                            .done(true)
                            .on_keyboard_action(|| actions += 1),
                    )
                } else {
                    ui.add(
                        TextField::new(&mut text)
                            .state(&mut state)
                            .done(true)
                            .on_keyboard_action(|| actions += 1),
                    )
                };
                assert!(!ui.input(|i| i.key_pressed(Key::Enter)));
                response
            });
            (
                response,
                out,
                text.clone(),
                state.cursor.char_range().unwrap(),
                actions,
            )
        };
        run(vec![]).0.request_focus();
        let mut candidate_keys = key(Key::ArrowLeft, Modifiers::NONE);
        candidate_keys.push(Event::Copy);
        candidate_keys.extend(enter());
        for events in [
            vec![
                Event::Ime(ImeEvent::Enabled),
                Event::Ime(ImeEvent::Preedit("ni".into())),
            ],
            candidate_keys,
        ] {
            let (r, out, value, selection, count) = run(events);
            assert!(r.has_focus() && !r.changed());
            assert_eq!(value, "AxyB");
            assert_eq!(selection, range);
            assert_eq!(count, 0);
            assert!(painted(&out, "AniB").is_some());
            assert!(
                !out.platform_output
                    .commands
                    .iter()
                    .any(|c| matches!(c, OutputCommand::CopyText(_)))
            );
        }
        let mut commit = vec![Event::Ime(ImeEvent::Commit("你".into()))];
        commit.extend(enter());
        let (r, _, value, selection, count) = run(commit);
        assert!(r.has_focus() && r.changed());
        assert_eq!(value, "A你B");
        assert_eq!(selection.single().unwrap().index, 2);
        assert_eq!(count, 0);
        let (r, _, value, _, count) = run(key(Key::Enter, Modifiers::SHIFT));
        assert!(r.has_focus() && r.changed());
        assert_eq!(value, "A你\nB");
        assert_eq!(count, 0);
        let (r, out, _, _, count) = run(enter());
        assert!(!r.has_focus() && !r.changed());
        assert!(out.platform_output.ime.is_none());
        assert_eq!(count, 1);
    }
}

#[test]
fn arrows_and_deletes_treat_graphemes_as_units_but_keep_scalar_indices() {
    for glass in [false, true] {
        for cluster in ["e\u{301}", "👩🏽‍💻", "👨‍👩‍👧‍👦", "🇨🇳", "❤️", "\r\n"]
        {
            let original = format!("ID-{cluster}x");
            let end = 3 + cluster.chars().count();
            let mut editor = Editor::new(glass, &original);
            editor.select(3, 3);
            for (direction, expected) in [(Key::ArrowRight, end), (Key::ArrowLeft, 3)] {
                assert!(!editor.run(key(direction, Modifiers::NONE)).0.changed());
                assert_eq!(
                    editor.selection().single().unwrap().index,
                    expected,
                    "{cluster:?}"
                );
            }
            editor.run(key(Key::ArrowRight, Modifiers::SHIFT));
            assert_eq!(editor.selection().as_sorted_char_range(), 3..end);
            // A plain arrow collapses an existing range without jumping over x.
            editor.run(key(Key::ArrowRight, Modifiers::NONE));
            assert_eq!(editor.selection().single().unwrap().index, end);
            for (delete, index) in [(Key::Backspace, end), (Key::Delete, 3), (Key::Delete, 4)] {
                let mut editor = Editor::new(glass, &original);
                let before = editor.select(index, index);
                let events = key(delete, Modifiers::NONE);
                let (r, _) = editor.check(events.clone(), |_, from, next, to| {
                    assert_eq!(from, before);
                    assert_eq!(next, "ID-x");
                    assert_eq!(to.single().unwrap().index, 3);
                    false
                });
                assert!(!r.changed());
                assert_eq!(editor.text, original);
                assert_eq!(editor.selection(), before);
                assert!(editor.run(events).0.changed());
                assert_eq!(editor.text, "ID-x", "{cluster:?}");
                assert_eq!(editor.selection().single().unwrap().index, 3);
            }
        }
    }
}

#[test]
fn shift_left_and_paste_in_one_batch_validate_the_entire_emoji_selection() {
    for glass in [false, true] {
        let mut editor = Editor::new(glass, "ID-e\u{301}👩‍💻");
        let mut events = key(Key::ArrowLeft, Modifiers::SHIFT);
        events.push(Event::Paste("😀😀".into()));
        assert!(!editor.run(events).0.changed());
        assert_eq!(editor.selection().primary.index, 5);
        assert_eq!(editor.selection().secondary.index, 8);
        editor.select(8, 8);
        let mut events = key(Key::ArrowLeft, Modifiers::SHIFT);
        events.push(Event::Paste("😀文".into()));
        assert!(editor.run(events).0.changed());
        assert_eq!(editor.text, "ID-e\u{301}😀文");
        assert_eq!(editor.text.encode_utf16().count(), 8);
        assert_eq!(editor.selection().single().unwrap().index, 7);
    }
}

#[test]
fn scalar_truncation_keeps_whole_clusters_and_empty_results_preserve_selection() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut text = String::new();
        let mut run = |events| {
            let (response, _) = frame(&ctx, events, |ui| {
                if glass {
                    ui.add(GlassTextField::new(&mut text).char_limit(3))
                } else {
                    ui.add(TextField::new(&mut text).char_limit(3))
                }
            });
            let selection = TextEdit::load_state(&ctx, response.id)
                .unwrap()
                .cursor
                .char_range();
            (response, text.clone(), selection)
        };
        run(vec![]).0.request_focus();
        let (r, value, _) = run(vec![Event::Paste("a👩‍💻".into())]);
        assert!(r.changed());
        assert_eq!(value, "a");
        let selected = run(key(Key::A, Modifiers::COMMAND)).2;
        let (r, value, selection) = run(vec![Event::Paste("👨‍👩‍👧‍👦".into())]);
        assert!(!r.changed());
        assert_eq!(value, "a");
        assert_eq!(selection, selected);
        let (r, value, _) = run(vec![Event::Ime(ImeEvent::Commit("👩‍💻".into()))]);
        assert!(r.changed());
        assert_eq!(value, "👩‍💻");
    }
}
