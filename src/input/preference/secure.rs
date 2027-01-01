// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of preference/SecureTextFieldPreference.kt (Apache-2.0).

use super::*;
use crate::{Symbol, TextField, TextObfuscationMode};
use egui::{Vec2, cache::FramePublisher};

#[derive(Clone, Copy)]
pub(super) struct Password {
    pub mode: TextObfuscationMode,
    pub character: char,
}

impl Password {
    pub(super) fn measurement_text(self, text: &str) -> std::borrow::Cow<'_, str> {
        if matches!(self.mode, TextObfuscationMode::Visible) {
            text.replace(['\r', '\n'], " ").into()
        } else {
            let mask = match self.character {
                '\r' | '\n' => TextField::OBFUSCATION_CHARACTER,
                ch => ch,
            };
            std::iter::repeat_n(mask, text.chars().count())
                .collect::<String>()
                .into()
        }
    }
}

pub(super) type Trailing<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;

/// Single-line password preference. Copy and Cut stay disabled even when
/// the value is visible. Keep the borrowed secret out of saved UI state.
///
/// ```
/// # fn password_row(ui: &mut egui::Ui, value: &mut String, visible: &mut bool) {
/// use miuix::{SecureTextFieldPreference, TextObfuscationMode};
/// let mode = if *visible { TextObfuscationMode::Visible } else { TextObfuscationMode::System };
/// ui.add(SecureTextFieldPreference::new("Password", value)
///     .placeholder("Required")
///     .text_obfuscation_mode(mode)
///     .trailing_content(|ui| {
///         if ui.button(if *visible { "Hide" } else { "Show" }).clicked() {
///             *visible = !*visible;
///         }
///     }));
/// # }
/// ```
#[must_use = "Add the preference to a Ui with ui.add(...)"]
pub struct SecureTextFieldPreference<'a> {
    row: TextFieldPreference<'a>,
    password: Password,
    trailing: Option<Trailing<'a>>,
}

impl<'a> SecureTextFieldPreference<'a> {
    pub const INSIDE_MARGIN: Margin = TextFieldPreference::INSIDE_MARGIN;
    pub const MIN_HEIGHT: f32 = TextFieldPreference::MIN_HEIGHT;
    pub const SPACING: f32 = TextFieldPreference::SPACING;

    pub fn new(title: &'a str, text: &'a mut String) -> Self {
        Self {
            row: TextFieldPreference::new(title, text)
                .keyboard_options(PreferenceKeyboardOptions::secure())
                .auto_correct_enabled(false),
            password: Password {
                mode: TextObfuscationMode::System,
                character: TextField::OBFUSCATION_CHARACTER,
            },
            trailing: None,
        }
    }

    pub fn placeholder(mut self, value: &'a str) -> Self {
        self.row = self.row.placeholder(value);
        self
    }

    pub fn id(mut self, value: Id) -> Self {
        self.row = self.row.id(value);
        self
    }

    pub fn enabled(mut self, value: bool) -> Self {
        self.row = self.row.enabled(value);
        self
    }

    pub fn read_only(mut self, value: bool) -> Self {
        self.row = self.row.read_only(value);
        self
    }

    pub fn inside_margin(mut self, value: Margin) -> Self {
        self.row = self.row.inside_margin(value);
        self
    }

    pub fn title_color(mut self, value: BasicComponentColors) -> Self {
        self.row = self.row.title_color(value);
        self
    }

    pub fn colors(mut self, value: TextFieldPreferenceColors) -> Self {
        self.row = self.row.colors(value);
        self
    }

    pub fn text_color(mut self, value: Color32) -> Self {
        self.row = self.row.text_color(value);
        self
    }

    pub fn cursor_color(mut self, value: Color32) -> Self {
        self.row = self.row.cursor_color(value);
        self
    }

    /// Share the selection while keeping undo history in the focused editor.
    pub fn state(mut self, state: &'a mut TextEditState) -> Self {
        self.row = self.row.state(state);
        self
    }

    pub fn input_transformation(mut self, transform: impl Fn(&str) -> String + 'a) -> Self {
        self.row = self.row.input_transformation(transform);
        self
    }

    /// Reject whole edits over the UTF-16 limit, including paste and IME commits.
    pub fn max_length_reject(mut self, limit: usize) -> Self {
        self.row = self.row.max_length_reject(limit);
        self
    }

    /// Check the full, unmasked edit. See [TextFieldPreference::accept_edit].
    pub fn accept_edit(
        mut self,
        predicate: impl Fn(&str, CCursorRange, &str, CCursorRange) -> bool + 'a,
    ) -> Self {
        self.row = self.row.accept_edit(predicate);
        self
    }

    /// Action-only options retain the password keyboard. Use
    /// [Self::keyboard_type] afterwards to explicitly request ordinary text.
    pub fn keyboard_options(mut self, value: PreferenceKeyboardOptions) -> Self {
        self.row = self.row.keyboard_options(value.for_secure());
        self
    }

    pub fn keyboard_type(mut self, value: PreferenceKeyboardType) -> Self {
        self.row = self.row.keyboard_type(value);
        self
    }

    /// Correction defaults to off across keyboard types. Explicitly enabling
    /// it can allow a software keyboard to learn sensitive input.
    pub fn auto_correct_enabled(mut self, enabled: bool) -> Self {
        self.row = self.row.auto_correct_enabled(enabled);
        self
    }

    pub fn ime_action(mut self, value: PreferenceImeAction) -> Self {
        self.row = self.row.ime_action(value);
        self
    }

    pub fn next_focus(mut self, value: Id) -> Self {
        self.row = self.row.next_focus(value);
        self
    }

    pub fn on_keyboard_action(mut self, action: impl FnOnce() + 'a) -> Self {
        self.row = self.row.on_keyboard_action(action);
        self
    }

    pub fn text_obfuscation_mode(mut self, mode: TextObfuscationMode) -> Self {
        self.password.mode = mode;
        self
    }

    pub fn text_obfuscation_character(mut self, character: char) -> Self {
        self.password.character = character;
        self
    }

    /// Place a decorative symbol at the logical end of the preference.
    pub fn trailing_icon(self, icon: Symbol) -> Self {
        self.trailing_content(move |ui| {
            ui.add(crate::Icon::new(icon).size(24.));
        })
    }

    /// A separately interactive action, such as a visibility toggle.
    /// The action supplies its own padding in place of the row's end margin.
    pub fn trailing_content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.trailing = Some(Box::new(content));
        self
    }
}

impl Widget for SecureTextFieldPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.row.show_row(ui, Some(self.password), self.trailing)
    }
}

// The immediate-mode action runs once per pass, after the editor in tab
// order. Retain only its intrinsic size to lay out the weighted sibling.
type SlotSizes = FramePublisher<Id, Vec2>;

fn slot_id(ui: &Ui, id: Id) -> Id {
    crate::list_popup::viewport_key(ui.ctx(), id).with("secure-preference-trailing")
}

pub(super) fn slot_size(ui: &Ui, id: Id) -> Vec2 {
    let key = slot_id(ui, id);
    ui.memory_mut(|m| m.caches.cache::<SlotSizes>().get(&key).copied())
        .unwrap_or(Vec2::splat(24.))
}

pub(super) fn show_slot(
    ui: &mut Ui,
    id: Id,
    row: Rect,
    rtl: bool,
    previous: Vec2,
    content: Trailing<'_>,
) {
    let key = slot_id(ui, id);
    let layout = if rtl {
        Layout::left_to_right(Align::Center)
    } else {
        Layout::right_to_left(Align::Center)
    };
    let mut slot = ui.new_child(
        UiBuilder::new()
            .id_salt(key)
            .ui_stack_info(crate::menus::direction_info(rtl))
            .layout(layout)
            .max_rect(row),
    );
    slot.shrink_clip_rect(row);
    content(&mut slot);
    let size = slot.min_size();
    ui.memory_mut(|m| m.caches.cache::<SlotSizes>().set(key, size));
    if (size - previous).abs().max_elem() * ui.pixels_per_point() >= 0.5 {
        ui.ctx().request_discard("Measure secure preference action");
        if !ui.ctx().will_discard() {
            ui.ctx().request_repaint();
        }
    }
}
