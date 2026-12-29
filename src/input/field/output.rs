// SPDX-License-Identifier: GPL-3.0-only

use std::{ops::Range, sync::Arc};

/// Display-only edits for [super::TextField::output_formatter]. All ranges
/// refer to Unicode scalar offsets in the original input, before any edits.
/// The same offsets work for non-BMP characters, selection and IME preedit.
#[derive(Default)]
pub struct TextFieldOutput {
    edits: Vec<Edit>,
    fragments: String,
}

struct Edit {
    source: Range<usize>,
    fragment: Range<usize>,
}

impl TextFieldOutput {
    /// Insert a prefix, suffix or separator. Clicking either side of it
    /// places the caret at the same position in the original string.
    pub fn insert(&mut self, index: usize, text: &str) {
        self.replace(index..index, text);
    }

    /// Replace a range for display. An empty string hides the range.
    /// Interior caret positions are distributed across the replacement.
    /// Edits are applied in source order. Invalid or overlapping ranges
    /// are ignored. Insertions at one boundary keep their call order.
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        if range.start > range.end || (range.is_empty() && text.is_empty()) {
            return;
        }
        let start = self.fragments.len();
        self.fragments.push_str(text);
        self.edits.push(Edit {
            source: range,
            fragment: start..self.fragments.len(),
        });
    }

    pub(crate) fn finish(mut self, source: &str) -> Option<(String, Offsets)> {
        if self.edits.is_empty() {
            return None;
        }
        let length = source.chars().count();
        self.edits.retain(|edit| edit.source.end <= length);
        if self.edits.is_empty() {
            return None;
        }
        self.edits.sort_by_key(|e| (e.source.start, e.source.end));
        let mut input = source.chars();
        let mut display = String::with_capacity(source.len() + self.fragments.len());
        let mut boundaries = Vec::with_capacity(length + 1);
        boundaries.push(Boundary::at(0));
        let mut position = 0;
        for edit in self.edits {
            let range = edit.source;
            let consumed = boundaries.len() - 1;
            if range.start < consumed {
                continue;
            }
            for ch in input.by_ref().take(range.start - consumed) {
                display.push(ch);
                position += 1;
                boundaries.push(Boundary::at(position));
            }
            let text = &self.fragments[edit.fragment];
            display.push_str(text);
            let shown = text.chars().count();
            if range.is_empty() {
                boundaries.last_mut().unwrap().after += shown;
            } else {
                let count = range.len();
                let _ = input.nth(count - 1);
                for i in 1..=count {
                    let step = ((i as u128 * shown as u128) / count as u128) as usize;
                    boundaries.push(Boundary::at(position + step));
                }
            }
            position += shown;
        }
        for ch in input {
            display.push(ch);
            position += 1;
            boundaries.push(Boundary::at(position));
        }
        Some((display, Offsets(Arc::new(boundaries))))
    }
}

// An inserted fragment spans a single original boundary. Retaining both
// edges keeps separators out of the adjacent glyphs' pointer hit areas.
#[derive(Clone, Copy)]
struct Boundary {
    before: usize,
    after: usize,
}

impl Boundary {
    fn at(index: usize) -> Self {
        Self {
            before: index,
            after: index,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Offsets(Arc<Vec<Boundary>>);

impl Offsets {
    pub(crate) fn before(&self, index: usize) -> usize {
        self.0.get(index).map_or(index, |b| b.before)
    }

    pub(crate) fn display(&self, index: usize) -> usize {
        self.0.get(index).map_or(index, |b| b.after)
    }

    pub(crate) fn original(&self, index: usize) -> usize {
        // finish() always records the initial boundary at zero.
        let next = self.0.partition_point(|b| b.before <= index);
        let left = self.0[next - 1].after;
        if let Some(right) = self.0.get(next)
            && index.saturating_sub(left) >= right.before - index
        {
            next
        } else {
            next - 1
        }
    }
}
