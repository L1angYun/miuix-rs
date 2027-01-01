// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 SearchBar.kt and GlassSearchOverlay.kt.
//! Single-line query editing for custom search layouts. Search results
//! receive committed text while the editor paints the current IME candidate.

use super::{Buffer, Mark, Rules, editor_event, filter, preview_with_mode, remember_offset};
use egui::{Context, Event, FontId, Id, Key, Margin, Modifiers, Response, TextEdit, Ui};

/// Forget the cursor, history and composition on clear or dismissal.
/// The caller owns the query string and focus.
pub fn reset_query(ctx: &Context, id: Id) {
    super::activate_editor(ctx, id);
    let mark = super::mark_key(ctx, id);
    let offset = super::offset_key(ctx, id);
    ctx.data_mut(|data| {
        data.remove::<Mark>(mark);
        data.remove::<f32>(offset);
        data.remove::<egui::text_edit::TextEditState>(id);
    });
}

// TextEdit lays out the line before applying the input batch. An empty
// editor may already need room for Clear, including on redo.
pub(crate) fn may_insert(ui: &Ui) -> bool {
    ui.input(|i| {
        i.events.iter().any(|event| match event {
            Event::Text(s) | Event::Paste(s) | Event::Ime(egui::ImeEvent::Commit(s)) => {
                !s.is_empty()
            }
            Event::Key {
                key: Key::Z | Key::Y,
                pressed: true,
                modifiers,
                ..
            } => modifiers.command,
            _ => false,
        })
    })
}

/// Call on the active search before [crate::SearchEscape::released]. Escape
/// cancels a candidate first, even when the IME reports an empty preedit
/// in the same batch.
pub fn prepare_query_escape(ctx: &Context, id: Id) {
    if !ctx.input(|i| i.focused && i.key_pressed(Key::Escape)) {
        return;
    }
    // The first Escape after focus can precede egui's focus lock.
    if ctx.memory(|m| m.focused().is_none() && m.had_focus_last_frame(id)) {
        ctx.memory_mut(|m| m.request_focus(id));
    }
    let key = super::mark_key(ctx, id);
    if ctx.memory(|m| m.has_focus(id))
        && ctx.data_mut(|data| data.remove_temp::<Mark>(key).is_some())
    {
        ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    }
}

/// Opacity of the ordinary InputField's editable text, in seconds since
/// collapse. The decorator and clear icon have independent visibility.
/// The 100 ms delay also applies with motion disabled.
pub fn exit_alpha(elapsed: f64, animate: bool) -> f32 {
    if elapsed < 0.1 {
        return 1.;
    }
    if !animate {
        return 0.;
    }
    // Animatable<Float>.animateTo uses the default critically damped spring.
    let t = (elapsed as f32 - 0.1) * 1500_f32.sqrt();
    let alpha = (1. + t) * (-t).exp();
    if alpha < 0.01 { 0. } else { alpha }
}

/// Draw a single-line editor with the supplied stable identity and style.
/// Returns its response, whether Search was submitted, and whether an IME
/// candidate is being shown. Configure the appearance without changing
/// the editor ID, margins or input handling.
pub fn edit_query(
    ui: &mut Ui,
    id: Id,
    query: &mut String,
    enabled: bool,
    margin: Margin,
    font: FontId,
    configure: impl for<'a> FnOnce(TextEdit<'a>) -> TextEdit<'a>,
) -> (Response, bool, bool) {
    super::activate_editor(ui.ctx(), id);
    let mut preview = preview_with_mode(ui, id, query, enabled, true, false);
    let pending = preview.is_some();
    let needs_filter = pending
        || ui.input(|i| {
            i.events.iter().any(|event| match event {
                Event::Ime(_) => true,
                Event::Paste(_) => super::standalone_paste(&i.events),
                // Let the shared filter pair AltGr fallback keys with the
                // following printable text before egui processes shortcuts.
                event if super::altgr_edit_key(event) => true,
                Event::Text(s) => s.contains(['\r', '\n']),
                // An Enter held after accepting a candidate can repeat in
                // a batch without IME events. Let the same filter distinguish
                // a fresh Search action from repeats and app shortcuts.
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    ..
                } => true,
                Event::Key {
                    key: Key::ArrowLeft | Key::ArrowRight,
                    pressed: true,
                    ..
                } => !query.is_ascii(),
                _ => false,
            })
        });
    let batch = if enabled && needs_filter {
        filter(
            ui,
            id,
            query,
            Rules {
                read_only: false,
                password: false,
                pending,
                margin,
                single: true,
                enter_inserts: false,
                char_limit: usize::MAX,
                limit: None,
                accept: None,
                edit: None,
                transform: None,
            },
            |value| {
                ui.painter()
                    .layout_job(egui::text::LayoutJob::simple_singleline(
                        value.to_owned(),
                        font.clone(),
                        ui.visuals().text_color(),
                    ))
            },
        )
    } else {
        None
    };
    let mut buffer = Buffer(preview.as_mut().map_or(&mut *query, |p| &mut p.text));
    let editor = TextEdit::singleline(&mut buffer)
        .id(id)
        .frame(false)
        .font(font)
        .interactive(enabled)
        .margin(margin)
        .desired_width(f32::INFINITY)
        .return_key(None);
    let mut out = super::show_editor(ui, id, configure(editor));
    let mut submitted = false;
    if let Some(batch) = batch {
        submitted = batch.submit;
        batch.finish(ui, &mut out, query);
    } else if enabled && out.response.changed() {
        // Leave navigation-only keys available to suggestion lists. A
        // committed edit can itself open and focus another search this pass.
        ui.input_mut(|input| input.events.retain(|e| !editor_event(e)));
    }
    if let Some(preview) = preview {
        TextEdit::store_state(ui.ctx(), id, preview.state);
    } else if out.response.has_focus() {
        remember_offset(ui, id, out.galley_pos.x - out.text_clip_rect.left());
    }
    let submitted = enabled && out.response.has_focus() && submitted;
    (out.response, submitted, pending)
}
