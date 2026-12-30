// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::glass_controls::{awaiting_focus_tap, desktop_caret};
use crate::input::transform;
use egui::{Galley, cache::FramePublisher};
use std::sync::{Arc, Weak};

// The editor and its hint share headline1. Move only the ink, keeping the
// row box, selection, hit targets and IME rect in native editor coordinates.
fn align_ink(ui: &Ui, style: TextStyle, line: Arc<Galley>) -> Arc<Galley> {
    let y = style.galley_offset(ui, &line).y;
    if y == 0. {
        return line;
    }
    // Reuse a shifted row while the source galley is cached. The weak
    // reference reserves its address even if fonts change between passes.
    type Rows = FramePublisher<(usize, u32), (Weak<Galley>, Arc<Galley>)>;
    let key = (Arc::as_ptr(&line) as usize, y.to_bits());
    ui.memory_mut(|memory| {
        let cache = memory.caches.cache::<Rows>();
        let pair = cache.get(&key).cloned().unwrap_or_else(|| {
            let delta = vec2(0., y);
            let mut aligned = (*line).clone();
            for placed in &mut aligned.rows {
                let row = Arc::make_mut(&mut placed.row);
                for glyph in &mut row.glyphs {
                    glyph.pos.y += y;
                }
                row.visuals.mesh.translate(delta);
                row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(delta);
            }
            aligned.mesh_bounds = aligned.mesh_bounds.translate(delta);
            (Arc::downgrade(&line), Arc::new(aligned))
        });
        let result = pair.1.clone();
        cache.set(key, pair);
        result
    })
}

impl TextFieldPreference<'_> {
    pub(super) fn edit(
        &mut self,
        ui: &mut Ui,
        id: Id,
        style: TextStyle,
        colors: TextFieldPreferenceColors,
        painted: bool,
        rtl: bool,
    ) -> (Response, bool) {
        let enabled = ui.is_enabled();

        let bounds = ui.max_rect();
        let ink = colors.text_color(painted);
        let cursor = colors.cursor_color;
        // Like the other BasicTextField decorators, keep press-time IME
        // and selection routing while the first tap is still pending.
        let writable = enabled && !self.read_only;
        let awaiting_tap = writable && awaiting_focus_tap(ui, id);
        let visuals = ui.visuals_mut();
        visuals.selection.bg_fill = cursor.gamma_multiply(0.22);
        visuals.selection.stroke.color = cursor;
        visuals.text_cursor.stroke.color = if awaiting_tap {
            Color32::TRANSPARENT
        } else {
            cursor
        };
        transform::activate_editor(ui.ctx(), id);
        if let Some(state) = self.state.as_deref() {
            TextEdit::store_state(ui.ctx(), id, state.clone());
        }
        let mut preview = transform::preview_with_mode(ui, id, self.text, writable, true, false);
        let composing = preview.is_some();
        let font = style.font_id(ui);
        let layout = |ui: &Ui, text: &str| {
            // Empty rows have no advances to shape. The editor already
            // resolved its face and its pixel-aligned line height.
            let mut job = if text.is_empty() {
                egui::text::LayoutJob::simple_singleline(String::new(), font.clone(), ink)
            } else {
                style.layout_job(ui, &single_line_value(text), ink, f32::INFINITY)
            };
            job.break_on_newline = false;
            for section in &mut job.sections {
                section.format.line_height = Some(bounds.height());
            }
            align_ink(ui, style, ui.painter().layout_job(job))
        };
        let batch = if enabled {
            transform::filter(
                ui,
                id,
                self.text,
                transform::Rules {
                    read_only: self.read_only,
                    password: false,
                    pending: composing,
                    margin: Margin::ZERO,
                    single: true,
                    enter_inserts: false,
                    char_limit: usize::MAX,
                    limit: None,
                    accept: None,
                    edit: None,
                    transform: self.transform.as_deref(),
                },
                |s| layout(ui, s),
            )
        } else {
            None
        };

        // Keep the placeholder out of the editor's selection, undo and IME
        // buffers. Paint below the caret and hide it on a first insertion.
        let decoration = if !self.placeholder.is_empty()
            && !composing
            && bounds.is_positive()
            && ui.is_rect_visible(bounds)
            && (self.text.is_empty() || batch.as_ref().is_some_and(|b| b.clears_text))
        {
            let color = colors.placeholder_color(painted);
            let align = if rtl { Align::Min } else { Align::Max };
            // The placeholder is maxLines = 1 Text. A hard break ends the
            // visible line even when the entire string fits horizontally.
            let line = if let Some(end) = self.placeholder.find(['\r', '\n']) {
                let first = format!("{}\n", &self.placeholder[..end]);
                let mut job = style.layout_job(ui, &first, color, bounds.width());
                job.halign = align;
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                ui.painter().layout_job(job)
            } else {
                aligned_label(
                    ui,
                    self.placeholder,
                    style,
                    color,
                    bounds.width(),
                    false,
                    align,
                )
            };
            hint::paint(ui, bounds, !rtl, style, color, line)
        } else {
            0..0
        };
        // Preserve native editor geometry and the draw order of the caret.
        // A first edit may turn an empty field into a painted run in this pass.
        let mask = cfg!(windows) && !composing && (!self.text.is_empty() || batch.is_some());
        let desktop = writable
            && !awaiting_tap
            && (batch.is_some() || ui.memory(|m| m.has_focus(id)))
            && crate::typography::uses_platform_metrics(ui);
        let first = ((mask || desktop) && ui.is_rect_visible(bounds)).then(|| hint::next(ui));
        let mut borrowed;
        let mut editable;
        let buffer: &mut dyn TextBuffer = if self.read_only {
            borrowed = self.text.as_str();
            &mut borrowed
        } else if let Some(p) = preview.as_mut() {
            &mut p.text
        } else {
            editable = transform::Buffer(self.text);
            &mut editable
        };
        let align = if rtl { Align::Min } else { Align::Max };
        let accessible_hint = if self.title.is_empty() {
            self.placeholder
        } else {
            self.title
        };
        let mut layouter = |ui: &Ui, buf: &dyn TextBuffer, _: f32| layout(ui, buf.as_str());
        let editor = TextEdit::singleline(buffer)
            .id(id)
            .frame(false)
            .font(font.clone())
            .text_color(ink)
            .margin(Margin::ZERO)
            .horizontal_align(align)
            .vertical_align(Align::Min)
            .desired_width(f32::INFINITY)
            .min_size(vec2(0., bounds.height()))
            .return_key(None)
            .interactive(enabled)
            .hint_text(hint::semantics(ui, accessible_hint))
            .layouter(&mut layouter);
        let out = transform::show_editor(ui, id, editor);
        if let Some(first) = first {
            if desktop && let Some(range) = out.cursor_range {
                let height = ui.fonts(|fonts| fonts.row_height(&font));
                desktop_caret(ui, egui::layers::ShapeIdx(first), &out, range, height);
            }
            if mask {
                crate::typography::mask::editor_line(ui, first, &out, style, ink, align);
            }
        }
        let submitted = batch.as_ref().is_some_and(|b| b.submit);
        if let Some(batch) = batch {
            ui.input_mut(|input| input.events = batch.original);
        }
        if !decoration.is_empty() && !self.text.is_empty() {
            hint::hide(ui, decoration);
        }
        let mut response = out.response;
        if self.read_only {
            response.flags.remove(egui::response::Flags::CHANGED);
        }
        let state = if let Some(preview) = preview {
            TextEdit::store_state(ui.ctx(), id, preview.state.clone());
            preview.state
        } else {
            // A first pointer press can share its input batch with Delete.
            // Match the offset TextEdit saved while the row was unfocused.
            transform::remember_offset(ui, id, out.galley_pos.x - out.text_clip_rect.left());
            out.state
        };
        if let Some(external) = self.state.as_deref_mut() {
            *external = state;
        }
        if response.changed() {
            ui.ctx().request_repaint();
        }
        (response, submitted)
    }
}
