// SPDX-License-Identifier: GPL-3.0-only
//! Egui stores offsets in Unicode scalar values. Keep those public offsets
//! while stepping and erasing extended grapheme clusters as one unit.

use egui::{
    Event, Key, Modifiers, TextBuffer,
    text::{CCursor, CCursorRange},
};
use std::ops::Range;
use unicode_segmentation::GraphemeCursor;

/// A pointer or an externally supplied caret can be inside a cluster.
/// In that case either deletion key removes the entire enclosing cluster.
fn span(text: &str, index: usize, backwards: bool) -> Range<usize> {
    let at = text.byte_index_from_char_index(index);
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    // The cursor receives the entire string at a known UTF-8 boundary.
    let inside = !cursor.is_boundary(text, 0).unwrap();
    let mut range = index..index;
    if backwards || inside {
        let start = cursor.prev_boundary(text, 0).unwrap().unwrap_or(0);
        range.start -= text[start..at].chars().count();
    }
    if !backwards || inside {
        cursor.set_cursor(at);
        let end = cursor.next_boundary(text, 0).unwrap().unwrap_or(text.len());
        range.end += text[at..end].chars().count();
    }
    range
}

/// Egui's character cap may fall in the middle of the last grapheme.
pub(super) fn truncate(text: &mut String, available: usize) {
    let Some((at, _)) = text.char_indices().nth(available) else {
        return;
    };
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    let end = if cursor.is_boundary(text, 0).unwrap() {
        at
    } else {
        cursor.prev_boundary(text, 0).unwrap().unwrap_or(0)
    };
    text.truncate(end);
}

/// Plain left/right collapse a selection first. Shift extends it from the
/// active end. Leave word and paragraph navigation to the native editor.
pub(super) fn arrow_steps(text: &str, range: CCursorRange, event: &Event) -> usize {
    let Event::Key {
        key: key @ (Key::ArrowLeft | Key::ArrowRight),
        modifiers,
        pressed: true,
        ..
    } = event
    else {
        return 1;
    };
    if *modifiers != Modifiers::SHIFT && (!modifiers.is_none() || !range.is_empty()) {
        return 1;
    }
    let i = range.primary.index;
    let left = *key == Key::ArrowLeft;
    let cluster = span(text, i, left);
    if left {
        i - cluster.start
    } else {
        cluster.end - i
    }
    .max(1)
}

/// Shared by the proposed edit and the native editor. One erasure remains
/// one undoable event even if the grapheme contains several code points.
pub(crate) struct Buffer<'a>(pub &'a mut String);

impl Buffer<'_> {
    fn erase(&mut self, cursor: CCursor, backwards: bool) -> CCursor {
        let range = span(self.0, cursor.index, backwards);
        if range.is_empty() {
            return cursor;
        }
        let index = range.start;
        self.0.delete_char_range(range);
        CCursor {
            index,
            prefer_next_row: true,
        }
    }
}

impl TextBuffer for Buffer<'_> {
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Buffer<'static>>()
    }

    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        self.0
    }
    fn insert_text(&mut self, text: &str, index: usize) -> usize {
        self.0.insert_text(text, index)
    }
    fn delete_char_range(&mut self, range: Range<usize>) {
        self.0.delete_char_range(range);
    }
    fn replace_with(&mut self, text: &str) {
        self.0.replace_with(text);
    }
    fn delete_previous_char(&mut self, cursor: CCursor) -> CCursor {
        self.erase(cursor, true)
    }
    fn delete_next_char(&mut self, cursor: CCursor) -> CCursor {
        self.erase(cursor, false)
    }
}
