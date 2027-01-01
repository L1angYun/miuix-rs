// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of basic/SecureTextField.kt (Apache-2.0).

use super::{PreferenceImeAction, PreferenceKeyboardOptions, TextField, TextFieldColors};
use crate::TextObfuscationMode;
use egui::{Id, Response, Ui, Widget};

impl TextObfuscationMode {
    const SYSTEM_REVEAL_KEY: &'static str = "miuix::TextObfuscationMode::System";

    /// Supply the host's password visibility setting for [Self::System].
    /// By default desktop fields mask every character immediately.
    /// Enabling this uses the same short reveal as [Self::RevealLastTyped].
    /// Explicit modes take precedence. This setting lives in the current
    /// egui context and applies to all of its viewports.
    pub fn set_system_reveal_last_typed(ctx: &egui::Context, enabled: bool) {
        let key = Id::new(Self::SYSTEM_REVEAL_KEY);
        let changed = ctx.data_mut(|data| {
            if data.get_temp::<bool>(key).unwrap_or(false) == enabled {
                return false;
            }
            data.insert_temp(key, enabled);
            true
        });
        if changed {
            // A disabled reveal must also disappear in an idle window.
            let windows = ctx.input(|i| i.raw.viewports.keys().copied().collect::<Vec<_>>());
            for viewport in windows {
                ctx.request_repaint_of(viewport);
            }
        }
    }

    pub(crate) fn resolve_for_platform(self, ctx: &egui::Context) -> Self {
        if self != Self::System {
            return self;
        }
        let reveal = ctx.data(|data| data.get_temp::<bool>(Id::new(Self::SYSTEM_REVEAL_KEY)));
        if reveal.unwrap_or(false) {
            Self::RevealLastTyped
        } else {
            Self::Hidden
        }
    }
}

/// A single-line password field with the same decoration as [TextField].
///
/// The caller owns the secret. Keep it in memory and out of saved UI state.
/// Switching to [TextObfuscationMode::Visible] reveals the value in the layout
/// while keeping clipboard protections and the password keyboard hint.
///
/// ```
/// # fn password(ui: &mut miuix::egui::Ui, secret: &mut String, reveal: &mut bool) {
/// use miuix::{SecureTextField, TextObfuscationMode};
/// let mode = if *reveal {
///     TextObfuscationMode::Visible
/// } else {
///     TextObfuscationMode::System
/// };
/// ui.add(SecureTextField::new(secret)
///     .label("Password")
///     .text_obfuscation_mode(mode)
///     .trailing_content(|ui| {
///         if ui.button(if *reveal { "Hide" } else { "Show" }).clicked() {
///             *reveal = !*reveal;
///         }
///     }));
/// # }
/// ```
#[must_use = "Add the secure field with ui.add(...)"]
pub struct SecureTextField<'a> {
    field: TextField<'a>,
    keyboard: SecureKeyboard,
}

// Both boxed variants publish the same host hints and participate in the
// preference form's Next traversal. No password text goes into these hints.
pub(crate) struct SecureKeyboard {
    pub(crate) id: Option<Id>,
    pub(crate) enabled: bool,
    pub(crate) read_only: bool,
    pub(crate) options: PreferenceKeyboardOptions,
    pub(crate) auto_correct_enabled: bool,
    pub(crate) next: Option<Id>,
    pub(crate) custom_action: bool,
}

impl Default for SecureKeyboard {
    fn default() -> Self {
        Self {
            id: None,
            enabled: true,
            read_only: false,
            options: PreferenceKeyboardOptions::secure(),
            auto_correct_enabled: false,
            next: None,
            custom_action: false,
        }
    }
}

impl SecureKeyboard {
    pub(crate) fn prepare(self, ui: &Ui) -> (Id, Option<impl FnOnce() + use<>>) {
        let id = self
            .id
            .unwrap_or_else(|| ui.next_auto_id().with("secure_edit"));
        let editable = self.enabled && ui.is_enabled() && !self.read_only;
        let key = PreferenceKeyboardOptions::next_key(ui);
        let pass = ui.ctx().cumulative_pass_nr();
        if editable {
            // SecureKeyboardOptions merges correction and keyboard type
            // independently. Asking for a text keyboard alone must never
            // opt a password field into keyboard learning.
            self.options
                .publish_with_correction(ui.ctx(), id, self.auto_correct_enabled, true);
            if ui.data_mut(|data| data.remove_temp::<u64>(key) == Some(pass)) {
                ui.memory_mut(|memory| memory.request_focus(id));
            }
        }
        // Run inside the native editor, before it publishes the focused
        // password session, caret geometry and IME anchor for this pass.
        let advance =
            editable && !self.custom_action && self.options.ime_action == PreferenceImeAction::Next;
        let action = advance.then(|| {
            let ctx = ui.ctx().clone();
            move || {
                if let Some(target) = self.next {
                    ctx.memory_mut(|memory| memory.request_focus(target));
                } else {
                    ctx.memory_mut(|memory| memory.surrender_focus(id));
                    ctx.data_mut(|data| data.insert_temp(key, pass));
                }
            }
        });
        (id, action)
    }
}

// Share the safe subset of the native field builders. In particular there
// is no switch back to ordinary editing, wrapping or output formatting.
macro_rules! secure_field_methods {
    () => {
        /// Stable identity for focus, selection and horizontal scrolling.
        pub fn id(mut self, id: $crate::egui::Id) -> Self {
            self.keyboard.id = Some(id);
            self
        }

        /// Share the native selection. Password undo history stays private.
        pub fn state(mut self, state: &'a mut $crate::egui::text_edit::TextEditState) -> Self {
            self.field = self.field.state(state);
            self
        }

        pub fn enabled(mut self, enabled: bool) -> Self {
            self.keyboard.enabled = enabled;
            self
        }

        /// Allow selection without accepting edits or publishing keyboard hints.
        pub fn read_only(mut self, read_only: bool) -> Self {
            self.keyboard.read_only = read_only;
            self
        }

        pub fn label(mut self, label: &'a str) -> Self {
            self.field = self.field.label(label);
            self
        }

        pub fn hint(mut self, hint: &'a str) -> Self {
            self.field = self.field.hint(hint);
            self
        }

        pub fn use_label_as_placeholder(mut self, placeholder: bool) -> Self {
            self.field = self.field.use_label_as_placeholder(placeholder);
            self
        }

        pub fn width(mut self, width: f32) -> Self {
            self.field = self.field.width(width);
            self
        }

        pub fn inside_margin(mut self, horizontal: i8, vertical: i8) -> Self {
            self.field = self.field.inside_margin(horizontal, vertical);
            self
        }

        pub fn corner_radius(mut self, radius: f32) -> Self {
            self.field = self.field.corner_radius(radius);
            self
        }

        pub fn text_color(mut self, ink: $crate::egui::Color32) -> Self {
            self.field = self.field.text_color(ink);
            self
        }

        pub fn cursor_color(mut self, color: $crate::egui::Color32) -> Self {
            self.field = self.field.cursor_color(color);
            self
        }

        pub fn font(mut self, font: $crate::egui::FontId) -> Self {
            self.field = self.field.font(font);
            self
        }

        pub fn text_style(mut self, style: $crate::typography::TextStyle) -> Self {
            self.field = self.field.text_style(style);
            self
        }

        /// The layout contains exactly the displayed glyphs, including any
        /// characters deliberately revealed by the selected mode.
        pub fn on_text_layout(
            mut self,
            callback: impl FnOnce($crate::TextFieldLayout) + 'a,
        ) -> Self {
            self.field = self.field.on_text_layout(callback);
            self
        }

        /// Change how the value is displayed without enabling Copy or Cut.
        pub fn text_obfuscation_mode(mut self, mode: $crate::TextObfuscationMode) -> Self {
            self.field = self.field.text_obfuscation_mode(mode);
            self
        }

        /// Set the character drawn in place of each hidden Unicode scalar.
        pub fn text_obfuscation_character(mut self, ch: char) -> Self {
            self.field = self.field.text_obfuscation_character(ch);
            self
        }

        pub fn char_limit(mut self, count: usize) -> Self {
            self.field = self.field.char_limit(count);
            self
        }

        pub fn max_length_reject(mut self, limit: usize) -> Self {
            self.field = self.field.max_length_reject(limit);
            self
        }

        pub fn accept_insertion(mut self, predicate: fn(&str) -> bool) -> Self {
            self.field = self.field.accept_insertion(predicate);
            self
        }

        pub fn accept_edit(
            mut self,
            predicate: impl Fn(
                &str,
                $crate::egui::text::CCursorRange,
                &str,
                $crate::egui::text::CCursorRange,
            ) -> bool
            + 'a,
        ) -> Self {
            self.field = self.field.accept_edit(predicate);
            self
        }

        pub fn input_transformation(mut self, transform: impl Fn(&str) -> String + 'a) -> Self {
            self.field = self.field.input_transformation(transform);
            self
        }

        /// Merge an IME action with password defaults. Use [Self::keyboard_type]
        /// after this call to explicitly override the default Text hint.
        pub fn keyboard_options(mut self, options: $crate::PreferenceKeyboardOptions) -> Self {
            self.keyboard.options = options.for_secure();
            self
        }

        /// Override the keyboard layout without opting into auto-correction
        /// or changing editing protections.
        pub fn keyboard_type(mut self, kind: $crate::PreferenceKeyboardType) -> Self {
            self.keyboard.options.keyboard_type = kind;
            self
        }

        /// Request auto-correction from the host keyboard. Disabled by
        /// default even with an explicit text keyboard. Only enable this
        /// for input that may be learned by the keyboard. The host reads
        /// [`PreferenceKeyboardOptions::focused_auto_correct_enabled`](crate::PreferenceKeyboardOptions::focused_auto_correct_enabled).
        pub fn auto_correct_enabled(mut self, enabled: bool) -> Self {
            self.keyboard.auto_correct_enabled = enabled;
            self
        }

        pub fn ime_action(mut self, action: $crate::PreferenceImeAction) -> Self {
            self.keyboard.options.ime_action = action;
            self
        }

        /// Direct the built-in Next action to a specific widget.
        pub fn next_focus(mut self, target: $crate::egui::Id) -> Self {
            self.keyboard.next = Some(target);
            self
        }

        /// Release focus on Enter even when a custom action is installed.
        pub fn done(self, enabled: bool) -> Self {
            self.ime_action(if enabled {
                $crate::PreferenceImeAction::Done
            } else {
                $crate::PreferenceImeAction::Default
            })
        }

        /// Override the automatic Enter action. The handler owns focus
        /// traversal unless [Self::done] requests a release after it returns.
        pub fn on_keyboard_action(mut self, action: impl FnOnce() + 'a) -> Self {
            self.keyboard.custom_action = true;
            self.field = self.field.on_keyboard_action(action);
            self
        }

        pub fn leading_icon(mut self, icon: $crate::Symbol) -> Self {
            self.field = self.field.leading_icon(icon);
            self
        }

        pub fn trailing_icon(mut self, icon: $crate::Symbol) -> Self {
            self.field = self.field.trailing_icon(icon);
            self
        }

        pub fn suffix(mut self, text: &'a str) -> Self {
            self.field = self.field.suffix(text);
            self
        }

        pub fn leading_content(mut self, slot: impl FnOnce(&mut $crate::egui::Ui) + 'a) -> Self {
            self.field = self.field.leading_content(slot);
            self
        }

        pub fn trailing_content(mut self, slot: impl FnOnce(&mut $crate::egui::Ui) + 'a) -> Self {
            self.field = self.field.trailing_content(slot);
            self
        }
    };
}
pub(crate) use secure_field_methods;

macro_rules! secure_field_ui {
    ($this:ident, $ui:ident) => {{
        let keyboard = $this.keyboard;
        let mut field = $this
            .field
            .enabled(keyboard.enabled)
            .read_only(keyboard.read_only)
            .done(keyboard.options.ime_action == $crate::PreferenceImeAction::Done);
        let (id, next) = keyboard.prepare($ui);
        if let Some(action) = next {
            field = field.on_keyboard_action(action);
        }
        $crate::egui::Widget::ui(field.id(id), $ui)
    }};
}
pub(crate) use secure_field_ui;

impl<'a> SecureTextField<'a> {
    pub const CORNER_RADIUS: f32 = TextField::CORNER_RADIUS;
    pub const INSIDE_MARGIN: [i8; 2] = TextField::INSIDE_MARGIN;
    pub const OBFUSCATION_CHARACTER: char = TextField::OBFUSCATION_CHARACTER;

    pub fn new(text: &'a mut String) -> Self {
        Self {
            field: TextField::new(text).text_obfuscation_mode(TextObfuscationMode::System),
            keyboard: SecureKeyboard::default(),
        }
    }

    pub fn colors(mut self, colors: TextFieldColors) -> Self {
        self.field = self.field.colors(colors);
        self
    }

    secure_field_methods!();
}

impl Widget for SecureTextField<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        secure_field_ui!(self, ui)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PreferenceKeyboardType;
    use egui::{
        CentralPanel, Context, Event, FullOutput, Key, Modifiers, OutputCommand, RawInput, Rect,
        text::{CCursor, CCursorRange},
        text_edit::TextEditState,
        vec2,
    };

    fn frame<T>(
        ctx: &Context,
        events: Vec<Event>,
        mut draw: impl FnMut(&mut Ui) -> T,
    ) -> (T, FullOutput) {
        let mut result = None;
        let output = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| result = Some(draw(ui)));
            },
        );
        (result.unwrap(), output)
    }

    fn enter() -> Vec<Event> {
        [true, false]
            .map(|pressed| Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .to_vec()
    }

    #[test]
    fn system_uses_the_current_host_setting_without_resetting_the_value_or_selection() {
        use TextObfuscationMode::{Hidden, RevealLastTyped, System, Visible};
        let ctx = Context::default();
        let mut secret = String::from("AB");
        let mut state = TextEditState::default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(1))));
        let mut run = |mode, events| {
            frame(&ctx, events, |ui| {
                let mut display = String::new();
                let response = ui.add(
                    SecureTextField::new(&mut secret)
                        .state(&mut state)
                        .text_obfuscation_character('#')
                        .text_obfuscation_mode(mode)
                        .on_text_layout(|layout| display = layout.galley.text().to_owned()),
                );
                (response, display)
            })
            .0
        };
        let typed = |ch: &str| vec![Event::Text(ch.into())];
        run(System, vec![]).0.request_focus();
        assert_eq!(run(System, typed("x")).1, "###");
        TextObfuscationMode::set_system_reveal_last_typed(&ctx, true);
        assert_eq!(System.resolve_for_platform(&Context::default()), Hidden);
        assert_eq!(run(System, typed("米")).1, "##米#");
        TextObfuscationMode::set_system_reveal_last_typed(&ctx, false);
        let (masked, display) = run(System, vec![]);
        assert!(masked.has_focus() && !masked.changed());
        assert_eq!(display, "####");
        assert_eq!(run(RevealLastTyped, typed("z")).1, "###z#");
        TextObfuscationMode::set_system_reveal_last_typed(&ctx, true);
        assert_eq!(run(Hidden, typed("y")).1, "######");
        assert_eq!(run(Visible, vec![]).1, "Ax米zyB");
        assert_eq!(secret, "Ax米zyB");
        assert_eq!(
            state.cursor.char_range().unwrap().as_sorted_char_range(),
            5..5
        );
    }

    #[test]
    fn default_and_custom_masks_use_one_scalar_per_glyph_with_room_for_both_slots() {
        let mut secret = String::from("密😀a");
        let ctx = Context::default();
        for (custom, enabled, expected) in [(false, true, "•••"), (true, false, "###")] {
            let ((response, layout, leading, trailing), _) = frame(&ctx, vec![], |ui| {
                let mut leading = Rect::NOTHING;
                let mut trailing = Rect::NOTHING;
                let mut layout = None;
                let mut field = SecureTextField::new(&mut secret)
                    .label("Password")
                    .enabled(enabled)
                    .width(256.)
                    .leading_content(|ui| {
                        assert_eq!(ui.is_enabled(), enabled);
                        leading = ui.allocate_space(vec2(32., 24.)).1;
                    })
                    .trailing_content(|ui| {
                        assert_eq!(ui.is_enabled(), enabled);
                        trailing = ui.allocate_space(vec2(40., 24.)).1;
                    })
                    .on_text_layout(|result| layout = Some(result));
                if custom {
                    field = field.text_obfuscation_character('#');
                }
                (ui.add(field), layout.unwrap(), leading, trailing)
            });
            assert_eq!(response.enabled(), enabled);
            assert_eq!(response.rect.width(), 256.);
            assert_eq!(layout.galley.text(), expected);
            assert_eq!(layout.galley.rows.len(), 1);
            assert!(leading.is_positive() && trailing.is_positive());
            assert!(leading.right() <= layout.text_clip_rect.left());
            assert!(layout.text_clip_rect.right() <= trailing.left());
        }
        assert_eq!(secret, "密😀a");
    }

    #[test]
    fn long_password_scrolls_horizontally_and_keeps_the_active_end_in_view() {
        let ctx = Context::default();
        let mut secret = "a".repeat(60);
        let mut state = TextEditState::default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(60))));
        let mut draw = || {
            frame(&ctx, vec![], |ui| {
                let mut layout = None;
                let response = ui.add(
                    SecureTextField::new(&mut secret)
                        .width(120.)
                        .state(&mut state)
                        .on_text_layout(|result| layout = Some(result)),
                );
                (response, layout.unwrap())
            })
            .0
        };
        let (initial, _) = draw();
        initial.request_focus();
        let (focused, layout) = draw();
        assert_eq!(focused.rect.height(), initial.rect.height());
        assert_eq!(layout.galley.rows.len(), 1);
        assert!(layout.galley_pos.x < layout.text_clip_rect.left());
        let caret = layout.cursor_rect.unwrap().center();
        assert!(layout.text_clip_rect.expand(1.).contains(caret));
    }

    #[test]
    fn revealing_keeps_selection_and_clipboard_protections_and_read_only_drops_hints() {
        let ctx = Context::default();
        let mut secret = String::from("secret");
        let mut state = TextEditState::default();
        let selection = CCursorRange::two(CCursor::new(6), CCursor::new(0));
        state.cursor.set_char_range(Some(selection));
        let mut run = |events, mode, read_only| {
            let ((response, layout), out) = frame(&ctx, events, |ui| {
                let mut layout = None;
                let response = ui.add(
                    SecureTextField::new(&mut secret)
                        .state(&mut state)
                        .read_only(read_only)
                        .text_obfuscation_mode(mode)
                        .text_obfuscation_character('*')
                        .on_text_layout(|result| layout = Some(result)),
                );
                (response, layout.unwrap())
            });
            assert_eq!(state.cursor.char_range(), Some(selection));
            assert!(!response.changed());
            assert!(
                !out.platform_output
                    .commands
                    .iter()
                    .any(|command| matches!(command, OutputCommand::CopyText(_)))
            );
            (response, layout)
        };
        let (hidden, layout) = run(vec![], TextObfuscationMode::Hidden, false);
        assert_eq!(layout.galley.text(), "******");
        hidden.request_focus();
        for read_only in [false, true] {
            let (shown, layout) = run(
                vec![Event::Copy, Event::Cut],
                TextObfuscationMode::Visible,
                read_only,
            );
            assert_eq!(layout.galley.text(), "secret");
            assert_eq!(shown.id, hidden.id);
            assert_eq!(
                PreferenceKeyboardOptions::after_run(&ctx, egui::ViewportId::ROOT),
                (!read_only).then_some(PreferenceKeyboardOptions::secure())
            );
        }
        assert_eq!(secret, "secret");
    }

    #[test]
    fn action_only_options_preserve_password_defaults_and_done_submits_single_line_text() {
        let ctx = Context::default();
        let mut value = String::new();
        let calls = std::cell::Cell::new(0);
        let mut run = |events| {
            frame(&ctx, events, |ui| {
                ui.add(
                    SecureTextField::new(&mut value)
                        .input_transformation(str::to_uppercase)
                        .max_length_reject(3)
                        .keyboard_options(PreferenceKeyboardOptions {
                            ime_action: PreferenceImeAction::Done,
                            ..Default::default()
                        })
                        .on_keyboard_action(|| calls.set(calls.get() + 1)),
                )
            })
        };
        run(vec![]).0.request_focus();
        let edited = run(vec![Event::Paste("a\nb".into())]).0;
        assert!(edited.has_focus() && edited.changed());
        let hints = PreferenceKeyboardOptions::after_run(&ctx, egui::ViewportId::ROOT).unwrap();
        assert_eq!(hints.keyboard_type, PreferenceKeyboardType::Password);
        assert_eq!(hints.ime_action, PreferenceImeAction::Done);
        assert!(!hints.auto_correct_enabled());
        assert!(!run(vec![Event::Text("c".into())]).0.changed());
        let (submitted, out) = run(enter());
        assert!(!submitted.has_focus() && out.platform_output.ime.is_none());
        assert_eq!(calls.get(), 1);
        assert_eq!(value, "A B");
    }

    #[test]
    fn correction_is_independent_of_keyboard_layout_visibility_and_action() {
        use PreferenceKeyboardType::{Password, Text};
        let ctx = Context::default();
        let mut secret = String::from("a");
        let read = || {
            PreferenceKeyboardOptions::auto_correct_enabled_after_run(&ctx, egui::ViewportId::ROOT)
        };
        let mut run = |kind, correction: Option<bool>, read_only| {
            frame(&ctx, vec![], |ui| {
                let mut field = SecureTextField::new(&mut secret)
                    .text_obfuscation_mode(TextObfuscationMode::Visible)
                    .read_only(read_only);
                if let Some(enabled) = correction {
                    field = field.auto_correct_enabled(enabled);
                }
                let response = ui.add(
                    field
                        .keyboard_options(PreferenceKeyboardOptions {
                            ime_action: PreferenceImeAction::Next,
                            ..Default::default()
                        })
                        .keyboard_type(kind),
                );
                if response.has_focus() && !read_only {
                    let options = PreferenceKeyboardOptions::focused(&ctx).unwrap();
                    assert_eq!(options.keyboard_type, kind);
                    assert_eq!(options.ime_action, PreferenceImeAction::Next);
                    assert_eq!(
                        PreferenceKeyboardOptions::focused_is_password(&ctx),
                        Some(true)
                    );
                    assert_eq!(
                        PreferenceKeyboardOptions::focused_auto_correct_enabled(&ctx),
                        Some(correction.unwrap_or(false))
                    );
                }
                response
            })
            .0
        };
        run(Text, None, false).request_focus();
        assert!(run(Text, None, false).has_focus());
        assert_eq!(read(), Some(false));
        assert_eq!(
            PreferenceKeyboardOptions::is_password_after_run(&ctx, egui::ViewportId::ROOT),
            Some(true)
        );
        assert!(run(Password, Some(true), false).has_focus());
        assert_eq!(read(), Some(true));
        assert!(run(Text, Some(false), false).has_focus());
        assert_eq!(read(), Some(false));
        assert!(run(Text, Some(true), true).has_focus());
        assert_eq!(read(), None);
        assert_eq!(
            PreferenceKeyboardOptions::is_password_after_run(&ctx, egui::ViewportId::ROOT),
            None
        );
        assert_eq!(secret, "a");
    }

    #[test]
    fn next_skips_read_only_and_transfers_the_keyboard_hint_without_replaying_the_edit() {
        let ctx = Context::default();
        let mut values = [String::new(), String::new(), String::new()];
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                let [first, middle, last] = &mut values;
                [
                    ui.add(SecureTextField::new(first).ime_action(PreferenceImeAction::Next)),
                    ui.add(SecureTextField::new(middle).read_only(true)),
                    ui.add(
                        SecureTextField::new(last)
                            .keyboard_type(PreferenceKeyboardType::NumberPassword),
                    ),
                ]
            })
            .0
        };
        draw(vec![])[0].request_focus();
        let mut batch = vec![Event::Text("a".into())];
        batch.extend(enter());
        let [first, middle, last] = draw(batch);
        assert!(first.changed() && !first.has_focus());
        assert!(!middle.has_focus() && last.has_focus());
        assert_eq!(
            PreferenceKeyboardOptions::after_run(&ctx, egui::ViewportId::ROOT)
                .unwrap()
                .keyboard_type,
            PreferenceKeyboardType::NumberPassword
        );
        assert_eq!(values, ["a", "", ""]);
    }
}
