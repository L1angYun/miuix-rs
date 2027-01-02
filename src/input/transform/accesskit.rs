// SPDX-License-Identifier: GPL-3.0-only
//! Keep text actions addressed to their editor until its normal edit filter
//! has resolved focus, the live selection and the current value.

use egui::{
    Event, Galley, Id, Key, Modifiers, Ui,
    accesskit::{Action, ActionData, NodeId, TextPosition, TextSelection},
};

pub(super) fn targeted(id: Id, event: &Event) -> bool {
    matches!(event, Event::AccessKitActionRequest(request)
        if request.target == NodeId(id.value()) && matches!(request.action,
            Action::SetTextSelection | Action::SetValue | Action::ReplaceSelectedText))
}

// Native TextEdit takes focus during show(), after our validation and
// password guards have run. Resolve it before opening either kind of editor.
pub(crate) fn accesskit_focus(ui: &Ui, id: Id, enabled: bool, read_only: bool, password: bool) {
    let target = NodeId(id.value());
    if !ui.input(|input| {
        input.events.iter().any(|event| {
            matches!(event, Event::AccessKitActionRequest(request) if request.target == target)
        })
    }) {
        return;
    }
    let allowed = enabled && ui.is_enabled() && ui.memory(|m| m.allows_interaction(ui.layer_id()));
    let focus = ui.input_mut(|input| {
        if password {
            // egui keeps a second copy in InputState::raw. Retain the
            // action and target for observers, without its password value.
            for event in &mut input.raw.events {
                if let Event::AccessKitActionRequest(request) = event
                    && request.target == target
                    && matches!(
                        request.action,
                        Action::SetValue | Action::ReplaceSelectedText
                    )
                {
                    request.data = None;
                }
            }
        }
        let mut focus = false;
        input.events.retain(|event| {
            let Event::AccessKitActionRequest(request) = event else {
                return true;
            };
            if request.target != target {
                return true;
            }
            match (&request.action, &request.data) {
                (Action::Focus | Action::Click, None)
                | (Action::SetTextSelection, Some(ActionData::SetTextSelection(_))) => {
                    focus = true;
                    allowed
                }
                (Action::SetValue | Action::ReplaceSelectedText, data) => {
                    // Disabled editors skip filter entirely. Discard the
                    // payload here as well as invalid and read-only requests.
                    let writable =
                        allowed && !read_only && matches!(data, Some(ActionData::Value(_)));
                    focus |= writable;
                    writable
                }
                _ => true,
            }
        });
        focus
    });
    if allowed && focus {
        ui.memory_mut(|m| m.request_focus(id));
    }
}

// A queued UIA range can outlive the row or the text it described. egui
// adds character_index to the row offset without checking its bounds.
pub(super) fn valid(id: Id, galley: &Galley, selection: &TextSelection) -> bool {
    let contains = |pos: &TextPosition| {
        galley.rows.iter().enumerate().any(|(index, row)| {
            pos.node == NodeId(id.with(index).value())
                && pos.character_index <= row.glyphs.len() + usize::from(row.ends_with_newline)
        })
    };
    contains(&selection.anchor) && contains(&selection.focus)
}

pub(super) fn select_all() -> Event {
    key(Key::A, Modifiers::COMMAND)
}

pub(super) fn replacement(value: Box<str>, has_selection: bool) -> Option<Event> {
    if value.is_empty() {
        // A collapsed replacement with "" must not delete the next character.
        has_selection.then(|| key(Key::Delete, Modifiers::NONE))
    } else {
        Some(Event::Paste(value.into_string()))
    }
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    }
}
