// SPDX-License-Identifier: GPL-3.0-only
//! Match the native IME session to the editor and presentation window.

use crate::Input;
use egui::{Context, FullOutput, Id, Rect};
use miuix_ime_win32::WindowIme;
use std::cell::Cell;
use tauri::Window;

type Session = ((bool, Id), WindowIme);

// Tauri requires a Send plugin builder. Keep only the owner slot in it.
// Each registration is created, used and released on the event thread.
thread_local! {
    static SESSIONS: [Cell<Option<Session>>; 2] = const { [const { Cell::new(None) }; 2] };
}

pub(super) struct Bridge(pub usize);

impl Bridge {
    pub fn drain(&self, input: &mut Input) -> bool {
        let Some(session) = SESSIONS.with(|s| s[self.0].take()) else {
            return false;
        };
        let events = session.1.take_events();
        SESSIONS.with(|s| s[self.0].set(Some(session)));
        let changed = !events.is_empty();
        for event in events {
            input.ime(event);
        }
        changed
    }

    pub fn clear(&mut self, input: &mut Input) {
        SESSIONS.with(|s| s[self.0].set(None));
        input.reset_ime();
    }

    pub fn update(
        &mut self,
        input: &mut Input,
        ctx: &Context,
        out: &FullOutput,
        window: &Window,
        popup: bool,
    ) {
        let editor = ctx.memory(|m| m.focused());
        let caret = out
            .platform_output
            .ime
            .as_ref()
            .and_then(|ime| pixels(ime.cursor_rect, out.pixels_per_point));
        let Some((id, rect)) = editor.zip(caret) else {
            self.clear(input);
            return;
        };
        let key = (popup, id);
        let mut active = SESSIONS.with(|s| s[self.0].take());
        if active.as_ref().is_none_or(|(owner, _)| *owner != key) {
            drop(active);
            input.reset_ime();
            // If either access fails, the regular Tao commit events still work.
            active = window
                .hwnd()
                .ok()
                .and_then(|hwnd| WindowIme::attach(hwnd.0 as isize))
                .map(|ime| (key, ime));
        }
        if let Some((_, ime)) = &active {
            ime.set_caret(rect);
        }
        SESSIONS.with(|s| s[self.0].set(active));
    }
}

// Both Tauri surfaces are aligned to the same physical client area. egui
// has already transformed the cursor to viewport points, including scrolling.
fn pixels(rect: Rect, scale: f32) -> Option<[i32; 4]> {
    if !rect.is_finite() || !scale.is_finite() || scale <= 0. || rect.is_negative() {
        return None;
    }
    let left = (rect.left() * scale).floor() as i32;
    let top = (rect.top() * scale).floor() as i32;
    Some([
        left,
        top,
        ((rect.right() * scale).ceil() as i32).max(left.saturating_add(1)),
        ((rect.bottom() * scale).ceil() as i32).max(top.saturating_add(1)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, TextEdit, pos2,
        text::{CCursor, CCursorRange},
    };
    use miuix_ime_win32::Edit;
    use tauri_runtime_wry::tao::event::WindowEvent;

    struct Editor {
        ctx: Context,
        input: Input,
        id: Id,
        value: String,
    }

    impl Editor {
        fn new(initial: &str) -> Self {
            let mut editor = Editor {
                ctx: Context::default(),
                input: Input::default(),
                id: Id::NULL,
                value: initial.into(),
            };
            editor.frame([]);
            editor.ctx.memory_mut(|m| m.request_focus(editor.id));
            editor.frame([]);
            editor
        }

        fn frame(&mut self, edits: impl IntoIterator<Item = Edit>) -> FullOutput {
            for edit in edits {
                self.input.ime(edit);
            }
            let raw = self.input.take(
                [735, 1470],
                1.75,
                self.ctx.cumulative_frame_nr() as f64 / 60.,
            );
            self.ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    self.id = ui
                        .add(miuix::TextField::new(&mut self.value).max_length_reject(20))
                        .id;
                });
            })
        }

        fn selection(&self) -> CCursorRange {
            TextEdit::load_state(&self.ctx, self.id)
                .unwrap()
                .cursor
                .char_range()
                .unwrap()
        }
    }

    #[test]
    fn preedit_replaces_marked_text_then_commits_once_per_composition() {
        let mut editor = Editor::new("X");
        let origin = editor.frame([]).platform_output.ime.unwrap().cursor_rect;
        editor.frame([Edit::Begin, Edit::Preedit("n".into())]);
        assert_eq!(editor.value, "Xn");
        let out = editor.frame([Edit::Preedit("ni".into())]);
        assert_eq!(editor.value, "Xni");
        assert_eq!(editor.selection().as_sorted_char_range(), 1..3);
        let caret = out.platform_output.ime.unwrap().cursor_rect;
        assert!(caret.left() > origin.left());
        assert_eq!(out.pixels_per_point, 1.75);
        editor.frame([Edit::Commit("你".into()), Edit::End]);
        assert_eq!(editor.value, "X你");
        assert!(editor.selection().is_empty());
        editor.frame([Edit::Begin, Edit::Commit("你".into()), Edit::End]);
        assert_eq!(editor.value, "X你你");
    }

    #[test]
    fn backwards_selection_and_segmented_commit_start_a_fresh_range() {
        let mut editor = Editor::new("Xabc");
        let mut state = TextEdit::load_state(&editor.ctx, editor.id).unwrap();
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(4), CCursor::new(1))));
        TextEdit::store_state(&editor.ctx, editor.id, state);
        editor.frame([Edit::Begin, Edit::Preedit("a".into())]);
        editor.frame([Edit::Commit("啊".into()), Edit::Preedit("b".into())]);
        assert_eq!(editor.value, "X啊b");
        assert_eq!(editor.selection().as_sorted_char_range(), 2..3);
        editor.frame([Edit::Commit("吧".into()), Edit::End]);
        assert_eq!(editor.value, "X啊吧");
    }

    #[test]
    fn cancel_and_blur_discard_marked_text_and_restore_regular_input() {
        let mut editor = Editor::new("abc");
        editor.frame([Edit::Begin, Edit::Preedit("z".into())]);
        editor.frame([Edit::End]);
        assert_eq!(editor.value, "abc");
        editor.frame([Edit::Begin, Edit::Preedit("abc".into())]);
        editor.input.handle(&WindowEvent::Focused(false), 1.75);
        editor.frame([]);
        assert_eq!(editor.value, "abc");
        editor.input.handle(&WindowEvent::Focused(true), 1.75);
        editor.ctx.memory_mut(|m| m.request_focus(editor.id));
        editor
            .input
            .handle(&WindowEvent::ReceivedImeText("恢复".into()), 1.75);
        editor.frame([]);
        assert_eq!(editor.value, "abc恢复");
    }

    #[test]
    fn caret_uses_client_pixels_with_outward_rounding_and_nonempty_width() {
        let caret = Rect::from_min_max(pos2(14.25, 18.5), pos2(14.25, 33.));
        assert_eq!(pixels(caret, 1.75), Some([24, 32, 25, 58]));
        assert_eq!(pixels(caret, 2.), Some([28, 37, 29, 66]));
        assert_eq!(pixels(caret, f32::NAN), None);
        assert_eq!(pixels(Rect::NOTHING, 1.), None);
    }
}
