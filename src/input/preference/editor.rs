// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::glass_controls::{awaiting_focus_tap, desktop_caret};
use crate::input::transform;

impl TextFieldPreference<'_> {
    pub(super) fn edit(
        &mut self,
        ui: &mut Ui,
        id: Id,
        appearance: FieldStyle,
        password: Option<secure::Password>,
        outer: &Ui,
        row: egui::Rect,
    ) -> (Response, bool) {
        let FieldStyle {
            style,
            colors,
            painted,
            rtl,
        } = appearance;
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
        #[cfg(feature = "accesskit")]
        transform::accesskit_focus(ui, id, enabled, self.read_only, password.is_some());
        transform::activate_editor(ui.ctx(), id);
        let session = if let Some(password) = password {
            Some(transform::PasswordSession::open(
                ui,
                id,
                self.state.as_deref(),
                self.text,
                password.mode,
                password.character,
                writable,
            ))
        } else {
            if let Some(state) = self.state.as_deref() {
                TextEdit::store_state(ui.ctx(), id, state.clone());
            }
            None
        };
        let mut preview =
            transform::preview_with_mode(ui, id, self.text, writable, true, session.is_some());
        let composing = preview.is_some();
        let font = style.font_id(ui);
        let layout = |ui: &Ui, text: &str| {
            // Empty rows have no advances to shape. The editor already
            // resolved its face and its pixel-aligned line height.
            let mut job = if text.is_empty() {
                egui::text::LayoutJob::simple_singleline(String::new(), font.clone(), ink)
            } else {
                let display = match &session {
                    Some(session) => session.display(text).into(),
                    None => single_line_value(text),
                };
                style.layout_job(ui, &display, ink, f32::INFINITY)
            };
            job.break_on_newline = false;
            for section in &mut job.sections {
                section.format.line_height = Some(bounds.height());
            }
            transform::align_ink(ui, style, ui.painter().layout_job(job))
        };
        let batch = if enabled {
            transform::filter(
                ui,
                id,
                self.text,
                transform::Rules {
                    read_only: self.read_only,
                    password: session.is_some(),
                    pending: composing,
                    margin: Margin::ZERO,
                    single: true,
                    enter_inserts: false,
                    char_limit: usize::MAX,
                    limit: self.reject_limit,
                    accept: None,
                    edit: self.edit_check.as_deref(),
                    transform: self.transform.as_deref(),
                },
                |s| layout(ui, s),
            )
        } else {
            None
        };
        let submitted = batch.as_ref().is_some_and(|b| b.submit);
        if let Some(session) = &session {
            session.prepare(ui, id, self.text, composing, submitted);
        }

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
        let mut layouter = |ui: &Ui, buf: &dyn TextBuffer, _: f32| {
            let galley = layout(ui, buf.as_str());
            match &session {
                Some(session) => session.for_editor(galley),
                None => galley,
            }
        };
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
            .password(session.is_some())
            .hint_text(hint::semantics(ui, accessible_hint))
            .layouter(&mut layouter);
        let mut out = transform::show_editor(ui, id, editor);
        if let Some(first) = first {
            if desktop && let Some(range) = out.cursor_range {
                let height = ui.fonts(|fonts| fonts.row_height(&font));
                desktop_caret(ui, egui::layers::ShapeIdx(first), &out, range, height);
            }
            if mask {
                crate::typography::mask::editor_line(ui, first, &out, style, ink, align);
            }
        }
        if let Some(batch) = batch {
            batch.finish(ui, &mut out, self.text);
        }
        if !decoration.is_empty() && !self.text.is_empty() {
            hint::hide(ui, decoration);
        }
        let mut response = out.response;
        if self.read_only {
            response.flags.remove(egui::response::Flags::CHANGED);
        }
        crate::input::autofill::paint(
            outer,
            &response,
            row,
            bounds.intersect(out.text_clip_rect),
            (self.text.as_str(), &out.galley),
            out.galley_pos,
            crate::input::autofill::Field::Preference,
        );
        let state = if let Some(preview) = preview {
            if session.is_none() {
                TextEdit::store_state(ui.ctx(), id, preview.state.clone());
            }
            preview.state
        } else {
            // A first pointer press can share its input batch with Delete.
            // Match the offset TextEdit saved while the row was unfocused.
            transform::remember_offset(ui, id, out.galley_pos.x - out.text_clip_rect.left());
            out.state
        };
        let state = if let Some(session) = session {
            session.finish(ui, id, self.text, state, response.has_focus() && !submitted)
        } else {
            state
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
