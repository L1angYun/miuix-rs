// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/TextField.kt.

use super::transform::WrappedLayout;
use crate::{Colors, GlassTextField, Symbol};
use egui::{
    Color32, Event, FontId, Id, ImeEvent, Key, Modifiers, Response, Ui, Widget,
    text_edit::TextEditState,
};

#[cfg(test)]
mod tests;

type InputTransform<'a> = Box<dyn Fn(&str) -> String + 'a>;

/// Background, label and focus border used by a regular text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextFieldColors {
    pub background_color: Color32,
    pub label_color: Color32,
    pub border_color: Color32,
}

impl TextFieldColors {
    pub fn of(ui: &Ui) -> Self {
        let colors = Colors::of(ui);
        Self {
            background_color: colors.secondary_container,
            label_color: colors.on_secondary_container,
            border_color: colors.primary,
        }
    }
}

/// A Miuix text field backed by a borrowed string. The default field wraps
/// and grows with the input. Use [Self::single_line] for horizontal scrolling
/// or [Self::max_lines] for a bounded, vertically scrolling editor.
///
/// The returned response identifies the editor and reports focus and edits.
/// ```
/// # fn field(ui: &mut egui::Ui, value: &mut String) {
/// ui.add(miuix::TextField::new(value)
///     .label("Description")
///     .max_lines(4)
///     .max_length_reject(160)
///     .done(true));
/// # }
/// ```
#[must_use = "Add the text field with ui.add(...)"]
pub struct TextField<'a> {
    // Both Kotlin variants share the same BasicTextField decorations. The
    // native editor paints no glass layer unless given a backdrop texture.
    editor: GlassTextField<'a>,
    id: Option<Id>,
    colors: Option<TextFieldColors>,
    label: &'a str,
    placeholder: bool,
    single: bool,
    password: bool,
    enabled: bool,
    read_only: bool,
    done: bool,
    action: Option<Box<dyn FnOnce() + 'a>>,
    transform: Option<InputTransform<'a>>,
    validation: bool,
    layout: WrappedLayout,
}

impl<'a> TextField<'a> {
    pub fn new(text: &'a mut String) -> Self {
        Self {
            editor: GlassTextField::new(text),
            id: None,
            colors: None,
            label: "",
            placeholder: false,
            single: false,
            password: false,
            enabled: true,
            read_only: false,
            done: false,
            action: None,
            transform: None,
            validation: false,
            layout: WrappedLayout::default(),
        }
    }

    /// A stable identifier for focus and native selection state.
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    pub fn state(mut self, state: &'a mut TextEditState) -> Self {
        self.editor = self.editor.state(state);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Preserve focus, selection and copying without accepting changes.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Use a 17-point label that moves above populated text at 10 points.
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self.placeholder = false;
        self
    }

    /// Show a placeholder only when the text is empty.
    pub fn hint(self, hint: &'a str) -> Self {
        self.label(hint).use_label_as_placeholder(true)
    }

    pub fn use_label_as_placeholder(mut self, placeholder: bool) -> Self {
        self.placeholder = placeholder;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.editor = self.editor.width(width);
        self
    }

    pub fn inside_margin(mut self, horizontal: i8, vertical: i8) -> Self {
        self.layout.margin = f32::from(horizontal.max(0));
        self.editor = self.editor.inside_margin(horizontal, vertical);
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.editor = self.editor.corner_radius(radius);
        self
    }

    pub fn colors(mut self, colors: TextFieldColors) -> Self {
        self.colors = Some(colors);
        self
    }

    pub fn text_color(mut self, ink: Color32) -> Self {
        self.editor = self.editor.text_color(ink);
        self
    }

    pub fn cursor_color(mut self, color: Color32) -> Self {
        self.editor = self.editor.cursor_color(color);
        self
    }

    pub fn font(mut self, font: FontId) -> Self {
        self.layout.font = Some(font.clone());
        self.editor = self.editor.font(font);
        self
    }

    /// Mask the text using the native single-line editor and its clipboard protections.
    pub fn password(mut self, enabled: bool) -> Self {
        self.password = enabled;
        self
    }

    /// Prevent line breaks and scroll horizontally. Enter finishes editing.
    pub fn single_line(mut self, enabled: bool) -> Self {
        self.single = enabled;
        self
    }

    /// Minimum number of visible rows, clamped to the configured maximum.
    pub fn min_lines(mut self, count: usize) -> Self {
        self.editor = self.editor.min_lines(count);
        self
    }

    /// Limit visible rows without truncating text. Single-line mode takes priority.
    pub fn max_lines(mut self, count: usize) -> Self {
        self.editor = self.editor.max_lines(count);
        self
    }

    /// Read and write the bounded multiline editor's vertical offset in points.
    pub fn scroll_offset(mut self, offset: &'a mut f32) -> Self {
        self.editor = self.editor.scroll_offset(offset);
        self
    }

    /// Reject an entire insertion or replacement over the UTF-16 limit.
    /// External assignments and ordinary deletions are left untouched.
    pub fn max_length_reject(mut self, limit: usize) -> Self {
        self.validation = true;
        self.editor = self.editor.max_length_reject(limit);
        self
    }

    pub fn accept_insertion(mut self, predicate: fn(&str) -> bool) -> Self {
        self.validation = true;
        self.editor = self.editor.accept_insertion(predicate);
        self
    }

    /// Rewrite complete user insertions before validation. Returning an empty
    /// string rejects the insertion without deleting the selected range.
    pub fn input_transformation(mut self, transform: impl Fn(&str) -> String + 'a) -> Self {
        self.transform = Some(Box::new(transform));
        self
    }

    /// Replace each displayed character independently without modifying the
    /// original text, selection offsets or clipboard contents.
    pub fn output_transformation(mut self, transform: impl Fn(char) -> char + 'a) -> Self {
        self.editor = self.editor.output_transformation(transform);
        self
    }

    /// Submit and release focus on Enter. Multiline fields continue to accept
    /// Shift+Enter and pasted line breaks. IME confirmation is not a submission.
    pub fn done(mut self, enabled: bool) -> Self {
        self.done = enabled;
        self
    }

    /// Handle plain Enter in place of the default action. Combine with
    /// [Self::done] to release focus after the callback.
    pub fn on_keyboard_action(mut self, action: impl FnOnce() + 'a) -> Self {
        self.action = Some(Box::new(action));
        self
    }

    pub fn leading_icon(mut self, icon: Symbol) -> Self {
        self.layout.leading = true;
        self.editor = self.editor.leading_icon(icon);
        self
    }

    pub fn trailing_icon(mut self, icon: Symbol) -> Self {
        self.layout.trailing = true;
        self.editor = self.editor.trailing_icon(icon);
        self
    }

    pub fn leading_content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.layout.leading = true;
        self.editor = self.editor.leading_content(content);
        self
    }

    pub fn trailing_content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.layout.trailing = true;
        self.editor = self.editor.trailing_content(content);
        self
    }
}

// Keyboard line breaks must pass through the same replacement and UTF-16
// validation as paste. Keep an IME confirmation separate from Done even
// when the commit and the Enter event are delivered in the same frame.
fn prepare_edits(ui: &Ui, id: Id, field: &TextField<'_>) -> Option<Vec<Event>> {
    // The shared editor updates this flag after it reads an IME batch.
    let key = id.with("composition");
    if !field.enabled || field.read_only || !ui.is_enabled() || !ui.memory(|m| m.has_focus(id)) {
        // The underlying editor does not dispatch actions while disabled.
        // End a marked composition even when the OS sends its end after blur.
        ui.data_mut(|d| d.remove::<bool>(key));
        return None;
    }
    let single = field.single || field.password;
    let plain_enter = !field.done && field.action.is_none();
    let mut events = ui.input(|i| i.events.clone());
    if events.is_empty() {
        return None;
    }
    let composing = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false))
        || events.iter().any(|event| match event {
            Event::Ime(ImeEvent::Preedit(s)) => !s.is_empty(),
            Event::Ime(ImeEvent::Commit(_)) => true,
            _ => false,
        });
    let mut changed = false;
    events.retain_mut(|event| {
        if let Event::Key {
            key: Key::Enter,
            pressed: true,
            modifiers,
            ..
        } = event
        {
            if composing {
                // A rejected commit is converted to ImeEvent::Disabled. Keep
                // its Enter out of the editor even when no preedit preceded it.
                changed = true;
                return false;
            }
            if !single && (*modifiers == Modifiers::SHIFT || (plain_enter && modifiers.is_none())) {
                *event = Event::Paste("\n".into());
                changed = true;
            }
        }
        let is_preedit = matches!(event, Event::Ime(ImeEvent::Preedit(_)));
        let text = match event {
            Event::Paste(text) if !text.is_empty() => text,
            Event::Text(text) | Event::Ime(ImeEvent::Commit(text) | ImeEvent::Preedit(text))
                if !matches!(text.as_str(), "" | "\n" | "\r") =>
            {
                text
            }
            _ => return true,
        };
        if !is_preedit && let Some(transform) = &field.transform {
            *text = transform(text);
            changed = true;
            if text.is_empty() {
                if matches!(event, Event::Ime(_)) {
                    *event = Event::Ime(ImeEvent::Disabled);
                    return true;
                }
                return false;
            }
        }
        if single && text.contains(['\r', '\n']) {
            *text = text.replace(['\r', '\n'], " ");
            changed = true;
        }
        true
    });
    changed.then(|| {
        ui.input_mut(|i| {
            let mut original = std::mem::replace(&mut i.events, events);
            // Restore the original text events, but never leak an Enter already
            // handled by this field to a following keyboard control.
            original.retain(|event| match event {
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } => !modifiers.is_none() && *modifiers != Modifiers::SHIFT,
                _ => true,
            });
            original
        })
    })
}

impl Widget for TextField<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let colors = self.colors.unwrap_or_else(|| TextFieldColors::of(ui));
        let id = self.id.unwrap_or_else(|| ui.next_auto_id().with("edit"));
        let single = self.single || self.password;
        let editable = ui.is_enabled() && self.enabled && !self.read_only;
        let release = self.done || (single && self.action.is_none());
        let original = prepare_edits(ui, id, &self);
        let action = self.action;
        let ctx = ui.ctx().clone();
        let mut editor = self
            .editor
            .id(id)
            .enabled(self.enabled)
            .read_only(self.read_only)
            .single_line(single)
            .password(self.password)
            .background_color(colors.background_color)
            .label_color(colors.label_color)
            .border_color(colors.border_color)
            .on_keyboard_action(move || {
                if let Some(action) = action {
                    action();
                }
                if release && ctx.memory(|m| m.has_focus(id)) {
                    ctx.memory_mut(|m| m.surrender_focus(id));
                    ctx.output_mut(|o| o.ime = None);
                    ctx.request_repaint();
                }
            });
        editor = if self.placeholder {
            editor.hint(self.label)
        } else {
            editor.label(self.label)
        };
        let response = if self.validation && !single && editable {
            self.layout.during(ui, id, |ui| editor.ui(ui))
        } else {
            editor.ui(ui)
        };
        if let Some(events) = original {
            ui.input_mut(|i| i.events = events);
        }
        response
    }
}
