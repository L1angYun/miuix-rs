// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::{Mark, editor_event, mark_key, selection};
use crate::{TextField, TextObfuscationMode};
use egui::{
    Event, Galley, Id, ImeEvent, TextEdit, Ui, cache::FramePublisher, text_edit::TextEditState,
};
use std::{
    cell::Cell,
    hash::{BuildHasher, RandomState},
    sync::Arc,
    time::Duration,
};

// TextEdit records the source text even in password mode. Cloning its
// state shares the undo stack, so a later ordinary field using the same id
// or the caller's state could otherwise restore a password with Undo.
struct History {
    editor: TextEditState,
    value: ValueKey,
    reveal: Option<Reveal>,
    preedit: Option<String>,
}

type Sessions = FramePublisher<Id, Option<History>>;

// The native undoer already owns the history. Its public getter clones all
// snapshots, so use a short-lived cache key to detect model replacements
// without retaining another plaintext copy. This is only for cache identity.
#[derive(Clone)]
struct ValueKey {
    bytes: usize,
    tags: [(RandomState, u64); 2],
}

impl ValueKey {
    fn new(value: &str) -> Self {
        Self {
            bytes: value.len(),
            tags: std::array::from_fn(|_| {
                let state = RandomState::new();
                let tag = state.hash_one(value);
                (state, tag)
            }),
        }
    }

    fn matches(&self, value: &str) -> bool {
        self.bytes == value.len()
            && self
                .tags
                .iter()
                .all(|(state, tag)| state.hash_one(value) == *tag)
    }
}

#[derive(Clone, Copy)]
struct Reveal {
    index: usize,
    bytes: usize,
    until: f64,
}

// Remember the input source before filter() normalizes IME commits to
// Paste. A replacement, a bulk insertion or a history command should
// never briefly reveal a character from an existing password.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Intent {
    Idle,
    Type,
    Hide,
}

fn intent(events: &[Event]) -> Intent {
    let mut intent = Intent::Idle;
    for event in events {
        match event {
            Event::Text(s) | Event::Ime(ImeEvent::Commit(s))
                if intent == Intent::Idle
                    && s.chars().count() == 1
                    && !s.contains(['\r', '\n']) =>
            {
                intent = Intent::Type;
            }
            // Desktop IMEs may clear the preedit immediately before Commit.
            Event::Ime(ImeEvent::Preedit(s)) if s.is_empty() => {}
            Event::Copy | Event::Cut | Event::Ime(ImeEvent::Enabled | ImeEvent::Disabled) => {}
            // egui also moves the caret on macOS Ctrl+B/F/A/E and on
            // accessibility requests. The pre-batch caret would then point
            // at an old character. Reveal only for unambiguous input.
            Event::Key { modifiers, .. } if !modifiers.ctrl && !editor_event(event) => {}
            Event::PointerMoved(_) | Event::MouseMoved(_) | Event::MouseWheel { .. } => {}
            _ => return Intent::Hide,
        }
    }
    intent
}

/// One pass of a password editor. Only the cursor goes back to the caller.
/// Its history and timed reveal belong to this focused viewport and value.
pub(crate) struct PasswordSession {
    public: TextEditState,
    previous: Option<ValueKey>,
    writable: bool,
    mode: TextObfuscationMode,
    mask: char,
    intent: Intent,
    reveal: Cell<Option<Reveal>>,
}

impl PasswordSession {
    pub(crate) fn open(
        ui: &Ui,
        id: Id,
        external: Option<&TextEditState>,
        value: &str,
        mode: TextObfuscationMode,
        mask: char,
        writable: bool,
    ) -> Self {
        // A previously ordinary editor may already have recorded the same
        // value. Carry only its cursor, never the shared undo/redo stack.
        let mut public = TextEditState::default();
        public.cursor = external
            .map(|s| s.cursor)
            .or_else(|| TextEdit::load_state(ui.ctx(), id).map(|s| s.cursor))
            .unwrap_or_default();
        let scope = crate::list_popup::viewport_key(ui.ctx(), id);
        // A native blur and refocus can arrive together in the same batch.
        let active = writable
            && ui.input(|i| i.focused && !i.events.contains(&Event::WindowFocused(false)))
            && ui.memory(|m| m.has_focus(id));
        let (mut editor, previous, mut reveal, preedit) = ui
            .memory_mut(|m| {
                if !active {
                    return None;
                }
                m.caches
                    .cache::<Sessions>()
                    .get(&scope)?
                    .as_ref()
                    .filter(|session| session.value.matches(value))
                    .map(|s| {
                        (
                            s.editor.clone(),
                            Some(s.value.clone()),
                            s.reveal,
                            s.preedit.clone(),
                        )
                    })
            })
            .unwrap_or_default();
        let mode = mode.resolve_for_platform(ui.ctx());
        let intent = if active && mode == TextObfuscationMode::RevealLastTyped {
            ui.input(|i| {
                if i.pointer.primary_down() {
                    Intent::Hide
                } else {
                    intent(&i.events)
                }
            })
        } else {
            Intent::Hide
        };
        let same_cursor = editor.cursor.char_range() == public.cursor.char_range();
        if intent != Intent::Idle || !same_cursor {
            reveal = None;
        }
        if same_cursor && let Some(text) = preedit {
            let key = mark_key(ui.ctx(), id);
            ui.data_mut(|data| {
                if let Some(mut mark) = data.remove_temp::<Mark>(key) {
                    if mark.password {
                        mark.text = text;
                    }
                    data.insert_temp(key, mark);
                }
            });
        }
        editor.cursor = public.cursor;
        TextEdit::store_state(ui.ctx(), id, editor);
        Self {
            public,
            previous,
            writable,
            mode,
            mask: match mask {
                '\r' | '\n' => TextField::OBFUSCATION_CHARACTER,
                _ => mask,
            },
            intent,
            reveal: Cell::new(reveal),
        }
    }

    /// Inspect the accepted batch, after input transformations and validation.
    /// The layout closure is already used for hit testing by this point.
    pub(crate) fn prepare(&self, ui: &Ui, id: Id, text: &str, composing: bool, submitted: bool) {
        if self.mode != TextObfuscationMode::RevealLastTyped {
            return;
        }
        if composing || submitted || !ui.memory(|m| m.has_focus(id)) {
            self.reveal.set(None);
            return;
        }
        let now = ui.input(|i| i.time);
        let reveal = if self.intent == Intent::Type {
            let range = selection(&self.public, text);
            ui.input(|i| {
                i.events.iter().find_map(|event| match event {
                    Event::Text(s) | Event::Paste(s)
                        if range.is_empty() && s.chars().count() == 1 =>
                    {
                        Some(Reveal {
                            index: range.primary.index,
                            bytes: text.len() + s.len(),
                            until: now + 1.5,
                        })
                    }
                    _ => None,
                })
            })
        } else {
            self.reveal.get().filter(|r| r.until > now)
        };
        self.reveal.set(reveal);
        if let Some(reveal) = reveal {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(reveal.until - now));
        }
    }

    pub(crate) fn display(&self, text: &str) -> String {
        if self.mode == TextObfuscationMode::Visible {
            return text.replace(['\r', '\n'], " ");
        }
        // TextEdit lays out the old value first, then the accepted edit.
        // Inserting in the middle must never reveal the old suffix.
        let reveal = self.reveal.get().filter(|r| r.bytes == text.len());
        text.chars()
            .enumerate()
            .map(|(i, ch)| {
                if reveal.is_some_and(|r| r.index == i) {
                    ch
                } else {
                    self.mask
                }
            })
            .collect()
    }

    /// egui masks widget events, but AccessKit also reads individual glyphs
    /// from the shaped rows. Keep the painted mesh and cursor advances intact.
    pub(crate) fn for_editor(&self, mut line: Arc<Galley>) -> Arc<Galley> {
        if self.mode == TextObfuscationMode::Visible || self.reveal.get().is_some() {
            for placed in &mut Arc::make_mut(&mut line).rows {
                for glyph in &mut Arc::make_mut(&mut placed.row).glyphs {
                    glyph.chr = self.mask;
                }
            }
        }
        line
    }

    // egui also publishes every glyph's advance and position to AccessKit.
    // With a visible password these still describe the original characters,
    // even after for_editor has masked their text. A secure editor has one
    // row. Keep the field bounds and logical selection, omit glyph metrics.
    #[cfg(feature = "accesskit")]
    fn protect_text_run(&self, ui: &Ui, id: Id) {
        use egui::accesskit::{NodeId, Role};
        let Some((row, bounds)) = ui
            .ctx()
            .accesskit_node_builder(id, |field| {
                // Same ID convention as egui's update_accesskit_for_text_widget.
                // Check membership first so an absent row isn't created at root.
                let row = id.with(0_usize);
                if field.role() != Role::PasswordInput
                    || !field.children().contains(&NodeId(row.value()))
                {
                    return None;
                }
                Some((row, field.bounds()?))
            })
            .flatten()
        else {
            return;
        };
        ui.ctx().accesskit_node_builder(row, |run| {
            run.set_bounds(bounds);
            run.clear_character_positions();
            run.clear_character_widths();
            let count = run.character_lengths().len();
            let mask = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR;
            // UIA Value and Text patterns should agree. A custom visual mask
            // can even be a control character unsuitable for a text provider.
            if self.mask != mask {
                run.set_value(std::iter::repeat_n(mask, count).collect::<String>());
                run.set_character_lengths(vec![mask.len_utf8() as u8; count]);
            }
            // A masked run has no word boundaries. egui casts its entire
            // length to a single u8, losing positions beyond 255 characters.
            if count > usize::from(u8::MAX) {
                let words = run
                    .character_lengths()
                    .chunks(usize::from(u8::MAX))
                    .map(|chunk| chunk.len() as u8)
                    .collect::<Vec<_>>();
                run.set_word_lengths(words);
            }
        });
    }

    pub(crate) fn finish(
        mut self,
        ui: &Ui,
        id: Id,
        value: &str,
        editor: TextEditState,
        focused: bool,
    ) -> TextEditState {
        #[cfg(feature = "accesskit")]
        self.protect_text_run(ui, id);
        self.public.cursor = editor.cursor;
        TextEdit::store_state(ui.ctx(), id, self.public.clone());
        // Temporary egui data outlives the widget. Keep the actual candidate
        // in the same short-lived, value-checked session as the undo stack.
        // An empty mark still identifies late IME events after a mode switch.
        let key = mark_key(ui.ctx(), id);
        let preedit = ui.data_mut(|data| {
            let mut mark = data.remove_temp::<Mark>(key)?;
            let text = std::mem::take(&mut mark.text);
            data.insert_temp(key, mark);
            (!text.is_empty()).then_some(text)
        });
        let scope = crate::list_popup::viewport_key(ui.ctx(), id);
        let history = (focused && self.writable).then(|| {
            let reveal = self.reveal.get().filter(|r| {
                r.bytes == value.len()
                    && editor
                        .cursor
                        .char_range()
                        .is_some_and(|range| range.is_empty() && range.primary.index == r.index + 1)
            });
            let value = self
                .previous
                .filter(|key| key.matches(value))
                .unwrap_or_else(|| ValueKey::new(value));
            History {
                editor,
                value,
                reveal,
                preedit,
            }
        });
        ui.memory_mut(|m| m.caches.cache::<Sessions>().set(scope, history));
        self.public
    }

    pub(crate) fn forget(ui: &Ui, id: Id) {
        let scope = crate::list_popup::viewport_key(ui.ctx(), id);
        ui.memory_mut(|m| m.caches.cache::<Sessions>().set(scope, None));
    }
}
