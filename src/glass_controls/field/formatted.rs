// SPDX-License-Identifier: GPL-3.0-only

use crate::input::Offsets;
use egui::{Galley, Shape, Ui, layers::ShapeIdx, text::CCursor, text_edit::TextEditOutput};
use std::sync::Arc;

/// The native editor must see one hit target per *source* scalar. Giving
/// it the expanded galley directly would let it cut, copy or delete beyond
/// the buffer. Keep egui's shaped glyphs and meshes intact for the painter.
pub(super) struct Layout {
    pub editor: Arc<Galley>,
    pub display: Option<Display>,
}

pub(super) struct Display {
    galley: Arc<Galley>,
    offsets: Offsets,
}

impl Layout {
    pub fn new(ui: &Ui, source: &str, galley: Arc<Galley>, offsets: Option<Offsets>) -> Self {
        let Some(offsets) = offsets else {
            return Self {
                editor: galley,
                display: None,
            };
        };
        let mut editor = (*galley).clone();
        let job = Arc::make_mut(&mut editor.job);
        job.text.clear();
        job.text.push_str(source);
        job.sections[0].byte_range = 0..source.len();
        let format = &job.sections[0].format;
        // A cached blank row supplies native metrics even if every character
        // is hidden. Building hit targets from this tiny row avoids copying
        // the original glyph meshes on every layout pass.
        let blank =
            ui.painter()
                .layout_no_wrap(" ".to_owned(), format.font_id.clone(), format.color);
        let mut template = (*blank.rows[0].row).clone();
        let base = template.glyphs[0];
        template.glyphs.clear();
        template.visuals = Default::default();
        let mut chars = source.chars().peekable();
        let mut original = 0;
        let mut shown = 0;
        for row in &mut editor.rows {
            let end = shown + row.glyphs.len();
            let stop = offsets.original(end).max(original);
            let mut logical = template.clone();
            logical.glyphs.reserve(stop - original);
            let x = |at: usize| row.x_offset(at.saturating_sub(shown));
            for index in original..stop {
                let mut glyph = base;
                glyph.chr = chars.next().unwrap();
                glyph.pos.x = x(offsets.display(index));
                glyph.advance_width = x(offsets.before(index + 1)) - glyph.pos.x;
                glyph.line_height = row.height();
                logical.glyphs.push(glyph);
            }
            logical.size = row.size;
            logical.size.x = x(offsets.display(stop));
            logical.ends_with_newline = row.ends_with_newline
                && chars.peek() == Some(&'\n')
                && offsets.before(stop + 1) == end + 1;
            if logical.ends_with_newline {
                let _ = chars.next();
            }
            original = stop + usize::from(logical.ends_with_newline);
            shown = end + usize::from(row.ends_with_newline);
            row.row = Arc::new(logical);
        }
        editor.num_indices = 0;
        editor.num_vertices = 0;
        Self {
            editor: Arc::new(editor),
            display: Some(Display { galley, offsets }),
        }
    }
}

impl Display {
    fn cursor(&self, editor: &Galley, mut cursor: CCursor) -> CCursor {
        // A separator may straddle a soft wrap. Keep the side of the wrap
        // chosen by a pointer hit or the native Home/End operation.
        let index = self.offsets.display(cursor.index);
        if editor.rows.len() == 1 {
            cursor.index = index;
            return cursor;
        }
        let row = editor.layout_from_cursor(cursor).row;
        let start: usize = self.galley.rows[..row]
            .iter()
            .map(|r| r.char_count_including_newline())
            .sum();
        let end = start + self.galley.rows[row].glyphs.len();
        cursor.index = index.clamp(start, end);
        cursor
    }

    pub fn paint(mut self, ui: &Ui, start: Option<ShapeIdx>, out: &mut TextEditOutput) -> Offsets {
        if let Some(range) = &mut out.cursor_range {
            let same = range.primary.index == range.secondary.index
                && range.primary.prefer_next_row == range.secondary.prefer_next_row;
            range.primary = self.cursor(&out.galley, range.primary);
            range.secondary = if same {
                range.primary
            } else {
                self.cursor(&out.galley, range.secondary)
            };
        }
        if let Some(start) = start {
            if let Some(range) = out.cursor_range {
                egui::text_selection::visuals::paint_text_selection(
                    &mut self.galley,
                    ui.visuals(),
                    &range,
                    None,
                );
            }
            let layer = ui.layer_id();
            ui.ctx().graphics_mut(|g| {
                let list = g.entry(layer);
                for index in start.0..list.next_idx().0 {
                    list.mutate_shape(ShapeIdx(index), |entry| {
                        // The only text emitted in a nonempty TextEdit is
                        // the value. Leave the native caret and clip intact.
                        if let Shape::Text(text) = &mut entry.shape {
                            text.galley = self.galley.clone();
                        }
                    });
                }
            });
        }
        out.galley = self.galley;
        self.offsets
    }
}
