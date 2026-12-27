// SPDX-License-Identifier: GPL-3.0-only
//! Validate edits before TextEdit handles them. Its native `char_limit`
//! truncates scalar values after deleting the selection and marks even a
//! rejected edit as changed, neither of which implements maxLengthReject.

use egui::{
    Color32, Event, FontId, FontSelection, Id, ImeEvent, Key, TextBuffer, TextEdit, Ui,
    text::{CCursor, CCursorRange, LayoutJob},
};

/// Simulate same-batch selection changes against the same visual rows as
/// the editor. Its child Ui already excludes the measured icon slots.
#[derive(Clone)]
pub(super) struct WrappedLayout {
    pub font: Option<FontId>,
    pub margin: f32,
    pub leading: bool,
    pub trailing: bool,
}

impl Default for WrappedLayout {
    fn default() -> Self {
        Self {
            font: None,
            margin: 16.,
            leading: false,
            trailing: false,
        }
    }
}

impl WrappedLayout {
    pub fn during<R>(self, ui: &mut Ui, id: Id, draw: impl FnOnce(&mut Ui) -> R) -> R {
        let key = id.with("wrapped_input_validation");
        ui.data_mut(|d| d.insert_temp(key, self));
        let result = draw(ui);
        ui.data_mut(|d| d.remove::<Self>(key));
        result
    }

    fn job(self, ui: &Ui, text: &str) -> LayoutJob {
        let font = self
            .font
            .unwrap_or_else(|| crate::typography::TextStyle::new(17.).font_id(ui));
        let sides = f32::from(!self.leading) + f32::from(!self.trailing);
        // egui TextEdit has a 24-point minimum wrap width.
        let width = (ui.available_width() - self.margin * sides).max(24.);
        LayoutJob::simple(text.to_owned(), font, Color32::WHITE, width)
    }
}

fn mutates(event: &Event) -> bool {
    match event {
        Event::Key {
            key,
            modifiers,
            pressed: true,
            ..
        } => {
            matches!(key, Key::Backspace | Key::Delete)
                || (modifiers.command && matches!(key, Key::Z | Key::Y))
                || (modifiers.ctrl && matches!(key, Key::H | Key::K | Key::U | Key::W))
        }
        Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Ime(_) => true,
        _ => false,
    }
}

/// Temporarily filter only this editor's events. The caller restores the
/// original stream immediately after TextEdit so other widgets see it intact.
pub(crate) fn filter(
    ui: &Ui,
    id: Id,
    text: &str,
    read_only: bool,
    limit: Option<usize>,
    accept: Option<fn(&str) -> bool>,
) -> Option<Vec<Event>> {
    if !ui.input(|i| {
        i.events.iter().any(|event| {
            if read_only {
                mutates(event)
            } else {
                matches!(
                    event,
                    Event::Text(_)
                        | Event::Paste(_)
                        | Event::Ime(ImeEvent::Preedit(_) | ImeEvent::Commit(_))
                )
            }
        })
    }) {
        return None;
    }
    let mut events = ui.input(|i| i.events.clone());
    let mut filtered = false;
    if read_only {
        events.retain_mut(|event| {
            if !mutates(event) {
                return true;
            }
            filtered = true;
            if matches!(event, Event::Cut) {
                *event = Event::Copy;
                true
            } else {
                false
            }
        });
    } else {
        let limit = limit.unwrap_or(usize::MAX);
        let state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let len = text.chars().count();
        let mut cursor = state
            .cursor
            .char_range()
            .unwrap_or(CCursorRange::one(CCursor::new(len)));
        cursor.primary.index = cursor.primary.index.min(len);
        cursor.secondary.index = cursor.secondary.index.min(len);
        // A new pointer press may collapse the old selection before TextEdit
        // reads the keyboard batch. Don't reserve space for a stale selection.
        if ui.input(|i| i.pointer.any_pressed() && !i.modifiers.shift) {
            cursor = CCursorRange::one(cursor.primary);
        }
        // Multiple edits may arrive together. Only accepted replacements
        // advance the proposed cursor used for the next event.
        let mut proposal = text.to_owned();
        events.retain_mut(|event| {
            let inserted = match event {
                Event::Text(s) if s == "\n" || s == "\r" => return true,
                Event::Text(s) | Event::Paste(s) if !s.is_empty() => s,
                Event::Ime(ImeEvent::Preedit(s) | ImeEvent::Commit(s))
                    if s == "\n" || s == "\r" =>
                {
                    return true;
                }
                Event::Ime(ImeEvent::Preedit(s) | ImeEvent::Commit(s)) => s,
                Event::Cut => {
                    cursor = CCursorRange::one(proposal.delete_selected(&cursor));
                    return true;
                }
                Event::Key { pressed: true, .. } => {
                    advance(ui, id, &mut proposal, &mut cursor, event);
                    return true;
                }
                _ => return true,
            };
            let remaining = proposal.encode_utf16().count()
                - cursor.slice_str(&proposal).encode_utf16().count();
            if accept.is_some_and(|check| !check(inserted))
                || remaining > limit
                || inserted.encode_utf16().nth(limit - remaining).is_some()
            {
                filtered = true;
                if matches!(event, Event::Ime(ImeEvent::Commit(_))) {
                    // Finish composing without collapsing the selected range.
                    *event = Event::Ime(ImeEvent::Disabled);
                    return true;
                }
                return false;
            }
            let start = proposal.delete_selected(&cursor);
            let mut end = start;
            proposal.insert_text_at(&mut end, inserted, usize::MAX);
            cursor = if matches!(event, Event::Ime(ImeEvent::Preedit(_))) {
                CCursorRange::two(start, end)
            } else {
                CCursorRange::one(end)
            };
            true
        });
    }
    filtered.then(|| ui.input_mut(|i| std::mem::replace(&mut i.events, events)))
}

// Track selection changes and erasures that precede an insertion in the same
// input batch. TextEdit remains responsible for making the actual edits.
fn advance(ui: &Ui, id: Id, text: &mut String, cursor: &mut CCursorRange, event: &Event) {
    let Event::Key { key, modifiers, .. } = event else {
        return;
    };
    if *key == Key::Delete && modifiers.shift && ui.ctx().os() == egui::os::OperatingSystem::Windows
    {
        return;
    }
    let job = if let Some(layout) =
        ui.data(|d| d.get_temp::<WrappedLayout>(id.with("wrapped_input_validation")))
    {
        layout.job(ui, text)
    } else {
        let font = FontSelection::default().resolve(ui.style());
        LayoutJob::simple_singleline(text.clone(), font, Color32::WHITE)
    };
    let galley = ui.fonts(|f| f.layout_job(job));
    if cursor.on_event(ui.ctx().os(), event, &galley, id) {
        return;
    }
    let by_word = modifiers.alt || modifiers.ctrl;
    let next = match key {
        Key::Backspace if modifiers.mac_cmd => text.delete_paragraph_before_cursor(&galley, cursor),
        Key::Delete if modifiers.mac_cmd => text.delete_paragraph_after_cursor(&galley, cursor),
        Key::Backspace | Key::Delete if !cursor.is_empty() => text.delete_selected(cursor),
        Key::Backspace if by_word => text.delete_previous_word(cursor.primary),
        Key::Delete if by_word => text.delete_next_word(cursor.primary),
        Key::Backspace => text.delete_previous_char(cursor.primary),
        Key::Delete => text.delete_next_char(cursor.primary),
        Key::H if modifiers.ctrl => text.delete_previous_char(cursor.primary),
        Key::K if modifiers.ctrl => text.delete_paragraph_after_cursor(&galley, cursor),
        Key::U if modifiers.ctrl => text.delete_paragraph_before_cursor(&galley, cursor),
        Key::W if modifiers.ctrl && !cursor.is_empty() => text.delete_selected(cursor),
        Key::W if modifiers.ctrl => text.delete_previous_word(cursor.primary),
        _ => return,
    };
    *cursor = CCursorRange::one(next);
}

#[cfg(test)]
mod tests;
