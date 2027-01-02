// SPDX-License-Identifier: GPL-3.0-only
//! Match the native IME session to the editor and presentation window.

use crate::{Input, Result};
use egui::{Context, Event, FullOutput, Id, ImeEvent, Key, RawInput, Rect, TouchPhase};
use miuix_ime_win32::WindowIme;
use std::cell::Cell;
use tauri::Window;

type Owner = (bool, Id);
type Session = (Owner, WindowIme);

// On Windows Tao 0.38 emits ReceivedImeText only for GCS_RESULTSTR at
// WM_IME_ENDCOMPOSITION. Keep its fallback result in the same focus-transfer
// batch as a native commit, even if the editor could not attach the subclass.
pub(super) fn fallback_commit(input: &mut Input, text: &str) {
    input.ime(miuix_ime_win32::Edit::Commit(text.to_owned()));
    input.ime(miuix_ime_win32::Edit::End);
}

// IMM events drained before this frame all belong to the previous editor.
// egui handles focus and pointer selection before keyboard events, so an
// unsplit batch could paste the result into the field that was just clicked.
pub(super) fn dispatch(
    mut raw: RawInput,
    mut draw: impl FnMut(RawInput) -> Result<FullOutput>,
) -> Result<FullOutput> {
    if !raw.events.iter().any(
        |e| matches!(e, Event::Ime(ImeEvent::Commit(s) | ImeEvent::Preedit(s)) if !s.is_empty()),
    ) {
        return draw(raw);
    }
    let Some(transfer) = raw.events.iter().position(|event| {
        matches!(
            event,
            Event::PointerButton { pressed: true, .. }
                | Event::AccessKitActionRequest(_)
                | Event::Touch {
                    phase: TouchPhase::Start,
                    ..
                }
                | Event::Key {
                    // Keep all aliases of one Back press in the post-commit
                    // pass, including BrowserBack before a mouse side button.
                    key: Key::Tab | Key::Escape | Key::BrowserBack,
                    pressed: true,
                    ..
                }
        )
    }) else {
        return draw(raw);
    };

    let mut previous = raw.take();
    raw.screen_rect = previous.screen_rect;
    for event in previous.events.split_off(transfer) {
        if matches!(event, Event::Ime(_)) {
            previous.events.push(event);
        } else {
            raw.events.push(event);
        }
    }
    let mut out = draw(previous)?;
    // Keep texture deltas and notifications from the commit. Only the
    // post-transfer editor may supply a candidate window for presentation.
    out.platform_output.ime = None;
    out.append(draw(raw)?);
    Ok(out)
}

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
        let Some((key, rect)) = candidate(ctx, out, popup) else {
            self.clear(input);
            return;
        };
        let mut active = SESSIONS.with(|s| s[self.0].take());
        if let Some((owner, ime)) = active.as_mut().filter(|(owner, _)| owner.0 == popup) {
            if *owner != key {
                input.reset_ime();
                ime.retarget();
                *owner = key;
            }
        } else {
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

fn candidate(ctx: &Context, out: &FullOutput, popup: bool) -> Option<(Owner, [i32; 4])> {
    if !ctx.input(|i| i.focused) {
        return None;
    }
    let id = ctx.memory(|m| m.focused())?;
    Some(((popup, id), caret_pixels(out)?))
}

fn caret_pixels(out: &FullOutput) -> Option<[i32; 4]> {
    let ime = out.platform_output.ime.as_ref()?;
    pixels(ime.cursor_rect, out.pixels_per_point)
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
        CentralPanel, Shape, TextEdit,
        epaint::WHITE_UV,
        output::OutputEvent,
        pos2,
        text::{CCursor, CCursorRange},
    };
    use miuix_ime_win32::Edit;
    use std::ops::Range;
    use tauri_runtime_wry::tao::event::WindowEvent;

    struct Editor {
        ctx: Context,
        input: Input,
        id: Id,
        value: String,
        glass: bool,
    }

    impl Editor {
        fn new(initial: &str, glass: bool) -> Self {
            let mut editor = Editor {
                ctx: Context::default(),
                input: Input::default(),
                id: Id::NULL,
                value: initial.into(),
                glass,
            };
            editor.frame([]);
            editor.ctx.memory_mut(|m| m.request_focus(editor.id));
            editor.frame([]);
            editor
        }

        fn frame(&mut self, edits: impl IntoIterator<Item = Edit>) -> FullOutput {
            self.frame_at(1.75, edits)
        }

        fn frame_at(&mut self, scale: f32, edits: impl IntoIterator<Item = Edit>) -> FullOutput {
            self.zoomed_frame(scale, 1., edits)
        }

        fn zoomed_frame(
            &mut self,
            scale: f32,
            zoom: f32,
            edits: impl IntoIterator<Item = Edit>,
        ) -> FullOutput {
            for edit in edits {
                self.input.ime(edit);
            }
            // Leave enough time between batches for egui to checkpoint a
            // stationary preedit if it ever leaks into the real undo history.
            let raw = self.input.take_zoomed(
                &self.ctx,
                [(420. * scale) as u32, (840. * scale) as u32],
                scale,
                self.ctx.cumulative_frame_nr() as f64 * 2.,
                zoom,
            );
            let before = self.value.clone();
            let out = self.ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let response = if self.glass {
                        ui.add(miuix::GlassTextField::new(&mut self.value).max_length_reject(20))
                    } else {
                        ui.add(miuix::TextField::new(&mut self.value).max_length_reject(20))
                    };
                    self.id = response.id;
                });
            });
            let changes = out
                .platform_output
                .events
                .iter()
                .filter(|e| matches!(e, OutputEvent::ValueChanged(_)))
                .count();
            assert_eq!(changes, usize::from(before != self.value));
            assert_eq!(out.pixels_per_point, scale * zoom);
            out
        }

        fn selection(&self) -> CCursorRange {
            TextEdit::load_state(&self.ctx, self.id)
                .unwrap()
                .cursor
                .char_range()
                .unwrap()
        }
    }

    // The preedit selection belongs to the painted galley. TextEdit's stored
    // selection still points into the committed string, even on a backwards edit.
    fn rendered(out: &FullOutput, text: &str, marked: Range<usize>) -> [i32; 4] {
        let (shape, clip) = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) => Some((t, s.clip_rect)),
                _ => None,
            })
            .expect("missing editor text");
        assert_eq!(shape.galley.text(), text);
        assert!(shape.opacity_factor > 0. && clip.intersects(shape.visual_bounding_rect()));
        let row = &shape.galley.rows[0];
        // In a plain text row the only solid fill is the selection background.
        let mut highlight = Rect::NOTHING;
        for vertex in &row.visuals.mesh.vertices {
            if vertex.uv == WHITE_UV && vertex.color.a() != 0 {
                highlight.extend_with(vertex.pos);
            }
        }
        if marked.is_empty() {
            assert_eq!(highlight, Rect::NOTHING);
        } else {
            assert_eq!(highlight.left(), row.x_offset(marked.start));
            assert_eq!(highlight.right(), row.x_offset(marked.end));
            assert!(highlight.height() > 0.);
        }

        let end = shape
            .galley
            .pos_from_cursor(CCursor::new(marked.end))
            .translate(shape.pos.to_vec2());
        assert!(clip.contains(end.center()));
        let rect = caret_pixels(out).unwrap();
        let [left, top, right, bottom] = rect;
        let center = end.center() * out.pixels_per_point;
        assert!(((left + right) as f32 / 2. - center.x).abs() <= 1.);
        assert!(top as f32 <= end.top() * out.pixels_per_point);
        assert!(bottom as f32 >= end.bottom() * out.pixels_per_point);
        rect
    }

    #[test]
    fn preedit_replaces_marked_text_then_commits_once_per_composition() {
        for glass in [false, true] {
            let mut editor = Editor::new("X", glass);
            let origin = rendered(&editor.frame([]), "X", 1..1);
            let selection = editor.selection();
            let out = editor.frame([Edit::Begin, Edit::Preedit("n".into())]);
            let first = rendered(&out, "Xn", 1..2);
            assert_eq!(editor.value, "X");
            assert_eq!(editor.selection(), selection);
            let out = editor.frame([Edit::Preedit("ni".into())]);
            let second = rendered(&out, "Xni", 1..3);
            assert!(origin[0] < first[0] && first[0] < second[0]);
            assert_eq!(rendered(&editor.frame([]), "Xni", 1..3), second);
            assert_eq!(editor.value, "X");
            assert_eq!(editor.selection(), selection);
            let out = editor.frame([Edit::Commit("你".into()), Edit::End]);
            rendered(&out, "X你", 2..2);
            assert_eq!(editor.value, "X你");
            assert_eq!(editor.selection().single().unwrap().index, 2);
            let mut history = TextEdit::load_state(&editor.ctx, editor.id)
                .unwrap()
                .undoer();
            let current = (editor.selection(), editor.value.clone());
            let previous = history.undo(&current).unwrap().clone();
            assert_eq!(previous, (selection, String::from("X")));
            assert_eq!(history.redo(&previous), Some(&current));
            let out = editor.frame([Edit::Begin, Edit::Commit("你".into()), Edit::End]);
            rendered(&out, "X你你", 3..3);
            assert_eq!(editor.value, "X你你");
        }
    }

    #[test]
    fn rejected_result_discards_the_mark_and_restores_the_candidate_position() {
        for glass in [false, true] {
            let mut editor = Editor::new("X", glass);
            let origin = rendered(&editor.frame([]), "X", 1..1);
            let selection = editor.selection();
            let out = editor.frame([Edit::Begin, Edit::Preedit("xiao".into())]);
            rendered(&out, "Xxiao", 1..5);
            // The prefix plus ten supplementary characters exceeds 20 UTF-16 units.
            let out = editor.frame([Edit::Commit("😀".repeat(10)), Edit::End]);
            assert_eq!(rendered(&out, "X", 1..1), origin);
            assert_eq!(editor.value, "X");
            assert_eq!(editor.selection(), selection);
        }
    }

    #[test]
    fn backwards_selection_and_segmented_commit_start_a_fresh_range() {
        for glass in [false, true] {
            let mut editor = Editor::new("Xabc!", glass);
            let range = CCursorRange::two(CCursor::new(4), CCursor::new(1));
            let mut state = TextEdit::load_state(&editor.ctx, editor.id).unwrap();
            state.cursor.set_char_range(Some(range));
            TextEdit::store_state(&editor.ctx, editor.id, state);
            let out = editor.frame([Edit::Begin, Edit::Preedit("a".into())]);
            rendered(&out, "Xa!", 1..2);
            assert_eq!(editor.value, "Xabc!");
            assert_eq!(editor.selection(), range);
            let out = editor.frame([Edit::Commit("啊".into()), Edit::Preedit("b".into())]);
            assert_eq!(editor.value, "X啊!");
            assert_eq!(editor.selection().single().unwrap().index, 2);
            // The next mark needs the accepted commit's final cursor.
            assert!(
                out.viewport_output[&egui::ViewportId::ROOT]
                    .repaint_delay
                    .is_zero()
            );
            rendered(&editor.frame([]), "X啊b!", 2..3);
            assert_eq!(editor.value, "X啊!");
            assert_eq!(editor.selection().single().unwrap().index, 2);
            let out = editor.frame([Edit::Commit("吧".into()), Edit::End]);
            rendered(&out, "X啊吧!", 3..3);
            assert_eq!(editor.value, "X啊吧!");
            assert_eq!(editor.selection().single().unwrap().index, 3);
        }
    }

    #[test]
    fn cancel_and_blur_discard_marked_text_and_restore_regular_input() {
        let mut editor = Editor::new("abc", false);
        let out = editor.frame([Edit::Begin, Edit::Preedit("z".into())]);
        rendered(&out, "abcz", 3..4);
        rendered(&editor.frame([Edit::End]), "abc", 3..3);
        assert_eq!(editor.value, "abc");
        let out = editor.frame([Edit::Begin, Edit::Preedit("abc".into())]);
        rendered(&out, "abcabc", 3..6);
        editor.input.handle(&WindowEvent::Focused(false), 1.75);
        let out = editor.frame([]);
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "abc"))
        );
        assert_eq!(editor.value, "abc");
        editor.input.handle(&WindowEvent::Focused(true), 1.75);
        editor.ctx.memory_mut(|m| m.request_focus(editor.id));
        editor
            .input
            .handle(&WindowEvent::ReceivedImeText("恢复".into()), 1.75);
        rendered(&editor.frame([]), "abc恢复", 5..5);
        assert_eq!(editor.value, "abc恢复");
    }

    #[test]
    fn same_frame_owner_refocus_clears_preedit_and_accepts_the_next_commit() {
        for glass in [false, true] {
            let mut editor = Editor::new("X", glass);
            let mut focus = super::super::dialog::Focus::new();
            assert!(focus.reconcile(true, false).is_none());
            let marked = editor.frame([Edit::Begin, Edit::Preedit("ni".into())]);
            rendered(&marked, "Xni", 1..3);
            for gained in [false, true] {
                let event = focus.observe(gained, false, false).unwrap();
                editor.input.handle(&event, 1.75);
            }
            let restored = editor.frame([]);
            let anchor = rendered(&restored, "X", 1..1);
            assert_eq!(editor.value, "X");
            assert_eq!(
                candidate(&editor.ctx, &restored, false),
                Some(((false, editor.id), anchor))
            );
            let result = editor.frame([Edit::Begin, Edit::Commit("好".into()), Edit::End]);
            rendered(&result, "X好", 2..2);
            assert_eq!(editor.value, "X好");
        }
    }

    #[test]
    fn browser_back_commits_to_the_visible_editor_and_consumes_a_side_button_alias_once() {
        use miuix::nav::{NavController, NavDisplay, WindowNavigationEventScope};

        for side_button in [false, true] {
            let ctx = Context::default();
            let mut input = Input::default();
            let mut display = NavDisplay::new("owner");
            let mut nav = NavController::new(0);
            nav.push(1);
            nav.push(2);
            let id = Id::new("editor");
            let mut value = String::new();
            let mut frame = |raw| {
                dispatch(raw, |raw| {
                    Ok(ctx.run(raw, |ctx| {
                        WindowNavigationEventScope::new(ctx).handle_input(&mut display, &mut nav);
                        if nav.current() == Some(&2) {
                            CentralPanel::default().show(ctx, |ui| {
                                ui.add(miuix::TextField::new(&mut value).id(id));
                            });
                        }
                    }))
                })
                .unwrap()
            };
            frame(input.take([420, 840], 1., 0.));
            ctx.memory_mut(|m| m.request_focus(id));
            frame(input.take([420, 840], 1., 0.1));
            input.ime(Edit::Commit("你".into()));
            input.ime(Edit::End);
            let mut raw = input.take([420, 840], 1., 0.2);
            raw.events.push(Event::Key {
                key: Key::BrowserBack,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            if side_button {
                raw.events.push(Event::PointerButton {
                    pos: pos2(40., 40.),
                    button: egui::PointerButton::Extra1,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let out = frame(raw);
            assert_eq!(value, "你");
            assert_eq!(nav.back_stack, [0, 1]);
            assert!(out.platform_output.ime.is_none());
        }
    }

    #[test]
    fn click_and_native_result_in_either_order_only_edit_the_composition_owner() {
        for old in [0, 1] {
            for result_first in [false, true] {
                for result in [
                    ResultKind::Preedit,
                    ResultKind::Commit,
                    ResultKind::Fallback,
                ] {
                    switch_fields(old, result_first, result, false);
                }
            }
        }
    }

    enum ResultKind {
        Preedit,
        Commit,
        Fallback,
    }

    #[test]
    fn accesskit_focus_does_not_redirect_native_commit_to_another_editor() {
        for old in [0, 1] {
            for result_first in [false, true] {
                switch_fields(old, result_first, ResultKind::Commit, true);
            }
        }
    }

    fn switch_fields(old: usize, result_first: bool, result: ResultKind, accesskit: bool) {
        let ctx = Context::default();
        if accesskit {
            ctx.enable_accesskit();
        }
        let mut input = Input::default();
        let mut values = [String::from("A"), String::from("B")];
        let ids = [Id::new("a"), Id::new("b")];
        let mut frame = |raw| {
            let mut bounds = [Rect::NOTHING; 2];
            let out = dispatch(raw, |raw| {
                Ok(ctx.run(raw, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        for i in 0..2 {
                            bounds[i] = ui
                                .add(miuix::TextField::new(&mut values[i]).id(ids[i]))
                                .rect;
                        }
                    });
                }))
            })
            .unwrap();
            (out, bounds)
        };
        frame(input.take([735, 1470], 1.75, 0.));
        ctx.memory_mut(|m| m.request_focus(ids[old]));
        frame(input.take([735, 1470], 1.75, 0.1));
        if !matches!(result, ResultKind::Fallback) {
            input.ime(Edit::Begin);
            input.ime(Edit::Preedit("ni".into()));
        }
        let (_, bounds) = frame(input.take([735, 1470], 1.75, 0.2));

        let next = 1 - old;
        let pos = bounds[next].center();
        let click = [
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let commit = !matches!(result, ResultKind::Preedit);
        match result {
            ResultKind::Commit => {
                input.ime(Edit::Commit("你".into()));
                input.ime(Edit::End);
            }
            ResultKind::Fallback => fallback_commit(&mut input, "你"),
            ResultKind::Preedit => input.ime(Edit::Preedit("nin".into())),
        }
        let mut raw = input.take([735, 1470], 1.75, 0.3);
        if accesskit {
            let focus = Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
                action: egui::accesskit::Action::Focus,
                target: egui::accesskit::NodeId(ids[next].value()),
                data: None,
            });
            let index = if result_first { raw.events.len() } else { 0 };
            raw.events.insert(index, focus);
        } else if result_first {
            raw.events.extend(click);
        } else {
            raw.events.splice(..0, click);
        }
        let (out, _) = frame(raw);
        let mut expected = [String::from("A"), String::from("B")];
        if commit {
            expected[old].push('你');
        }
        assert_eq!(values, expected);
        assert_eq!(ctx.memory(|m| m.focused()), Some(ids[next]));
        if accesskit {
            let tree = out.platform_output.accesskit_update.as_ref().unwrap();
            assert_eq!(tree.focus, egui::accesskit::NodeId(ids[next].value()));
        }
        assert!(bounds[next].contains(out.platform_output.ime.unwrap().cursor_rect.center()));
        let visible: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert_eq!(visible, expected);
        assert_eq!(
            out.platform_output
                .events
                .iter()
                .filter(|e| matches!(e, OutputEvent::ValueChanged(_)))
                .count(),
            usize::from(commit)
        );
    }

    #[test]
    fn global_scale_keeps_ime_candidates_on_the_preedit_caret() {
        for glass in [false, true] {
            let mut editor = Editor::new("X", glass);
            editor.frame([Edit::Begin, Edit::Preedit("ni".into())]);
            for (native, zoom) in [
                (1.25_f32, 0.8),
                (1.75, 1.1),
                (2., 1.),
                (1.75, 1.),
                (1.25, 0.8),
            ] {
                let mut size =
                    tauri::LogicalSize::new(420., 840.).to_physical::<u32>(native.into());
                assert!(editor.input.handle(
                    &WindowEvent::ScaleFactorChanged {
                        scale_factor: native.into(),
                        new_inner_size: &mut size,
                    },
                    native
                ));
                for _ in 0..3 {
                    let out = editor.zoomed_frame(native, zoom, []);
                    let rect = rendered(&out, "Xni", 1..3);
                    assert_eq!(
                        candidate(&editor.ctx, &out, false),
                        Some(((false, editor.id), rect))
                    );
                    assert_eq!(
                        (editor.ctx.screen_rect().size() * out.pixels_per_point).round(),
                        egui::vec2(420., 840.) * native
                    );
                }
            }
            editor.frame([Edit::Commit("你".into()), Edit::End]);
            assert_eq!(editor.value, "X你");
        }
    }

    #[test]
    fn dpi_and_window_handoffs_keep_independent_anchors_and_confirm_before_blur() {
        let mut main = Editor::new("A", false);
        let mut other = Editor::new("B", true);
        let out = main.frame([Edit::Begin, Edit::Preedit("ni".into())]);
        let first = rendered(&out, "Ani", 1..3);
        assert_eq!(
            candidate(&main.ctx, &out, false),
            Some(((false, main.id), first))
        );
        let popup = other.frame_at(1.25, [Edit::Begin, Edit::Preedit("ba".into())]);
        let second = rendered(&popup, "Bba", 1..3);
        assert_eq!(
            candidate(&other.ctx, &popup, true),
            Some(((true, other.id), second))
        );

        let mut size = tauri::PhysicalSize::new(840, 1680);
        main.input.handle(
            &WindowEvent::ScaleFactorChanged {
                scale_factor: 2.,
                new_inner_size: &mut size,
            },
            2.,
        );
        let moved = main.frame_at(2., []);
        let scaled = rendered(&moved, "Ani", 1..3);
        assert!(scaled[0] > first[0] && scaled[3] > first[3]);
        assert_eq!(
            candidate(&main.ctx, &moved, true),
            Some(((true, main.id), scaled))
        );
        assert_eq!(main.value, "A");

        main.input.ime(Edit::Commit("你".into()));
        main.input.handle(&WindowEvent::Focused(false), 2.);
        let blurred = main.frame_at(2., []);
        assert_eq!(main.value, "A你");
        assert!(candidate(&main.ctx, &blurred, false).is_none());
        let unchanged = other.frame_at(1.25, []);
        assert_eq!(rendered(&unchanged, "Bba", 1..3), second);
        other.frame_at(1.25, [Edit::Commit("吧".into()), Edit::End]);
        assert_eq!(other.value, "B吧");
        assert_eq!(main.value, "A你");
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
