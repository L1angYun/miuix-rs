// SPDX-License-Identifier: GPL-3.0-only
//! Both search surfaces expose only committed text to their result lists.

use super::{Buffer, Mark, Rules, editor_event, filter, preview_with_mode, remember_offset};
use egui::{Context, Event, FontId, Id, Key, Margin, Modifiers, Response, TextEdit, Ui};

/// The same ID may be reused by an unrelated query after a dismissal.
pub(crate) fn reset_query(ctx: &Context, id: Id) {
    ctx.data_mut(|data| {
        data.remove::<Mark>(id.with("marked-input"));
        data.remove::<f32>(id.with("editor-offset"));
        data.remove::<egui::text_edit::TextEditState>(id);
    });
}

/// Escape cancels an active composition first. Do this before the overlay
/// pairs the press with a release for dismissal, including when the IME
/// itself reports the empty preedit in the same batch.
pub(crate) fn cancel_query_escape(ctx: &Context, id: Id) {
    if ctx.input(|i| i.key_pressed(Key::Escape))
        && ctx.memory(|m| m.has_focus(id))
        && ctx.data_mut(|data| data.remove_temp::<Mark>(id.with("marked-input")).is_some())
    {
        ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    }
}

/// Ordinary typing and pastes go straight to egui. It already converts
/// pasted line breaks, but Text and IME events need single-line handling.
/// Reuse the field transaction for composing, and for non-ASCII arrows
/// so the selection moves by the same units as Backspace and Delete.
pub(crate) fn edit_query(
    ui: &mut Ui,
    id: Id,
    query: &mut String,
    enabled: bool,
    margin: Margin,
    font: FontId,
    configure: impl for<'a> FnOnce(TextEdit<'a>) -> TextEdit<'a>,
) -> (Response, bool, bool) {
    let mut preview = preview_with_mode(ui, id, query, enabled, true, false);
    let pending = preview.is_some();
    let needs_filter = pending
        || ui.input(|i| {
            i.events.iter().any(|event| match event {
                Event::Ime(_) => true,
                Event::Text(s) => s.contains(['\r', '\n']),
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
    let mut buffer = Buffer(preview.as_mut().map_or(query, |p| &mut p.text));
    let editor = TextEdit::singleline(&mut buffer)
        .id(id)
        .frame(false)
        .font(font)
        .interactive(enabled)
        .margin(margin)
        .desired_width(f32::INFINITY)
        .return_key(None);
    let out = configure(editor).show(ui);
    let mut submitted = false;
    if let Some(batch) = batch {
        submitted = batch.submit;
        ui.input_mut(|input| input.events = batch.original);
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
    let submitted = enabled
        && out.response.has_focus()
        && (submitted || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)));
    (out.response, submitted, pending)
}
