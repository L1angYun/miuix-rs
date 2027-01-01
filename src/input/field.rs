// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/TextField.kt.

use crate::{Colors, GlassTextField, Symbol, typography::TextStyle};
use egui::{
    Color32, FontId, Id, Response, Ui, Widget, text::CCursorRange, text_edit::TextEditState,
};

mod output;
pub(crate) use output::Offsets;
pub use output::TextFieldOutput;

#[cfg(test)]
mod tests;

/// How a single-line password editor renders its value. Copy, Cut and
/// accessibility events remain protected even while the value is visible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextObfuscationMode {
    /// Follow the platform policy. Desktop defaults to fully hidden text.
    #[default]
    System,
    /// Draw the obfuscation character for every Unicode scalar.
    Hidden,
    /// Show a single newly typed character for up to 1.5 seconds.
    RevealLastTyped,
    /// Show the whole value, for example while a visibility button is on.
    Visible,
}

/// The displayed text and its placement after the editor handled this pass.
/// Positions use the widget's egui layer, including scrolling and floating
/// label offsets. The galley is shared with the painter, with no edit history.
#[derive(Clone)]
pub struct TextFieldLayout {
    /// Laid-out text, including any output transform or password mask.
    pub galley: std::sync::Arc<egui::Galley>,
    /// Origin for the galley's row and glyph positions.
    pub galley_pos: egui::Pos2,
    /// The text viewport intersected with the parent clip rectangle.
    pub text_clip_rect: egui::Rect,
    /// Focused selection in displayed Unicode scalar indices.
    pub cursor_range: Option<CCursorRange>,
    /// Primary caret bounds before clipping.
    pub cursor_rect: Option<egui::Rect>,
    /// The visible selection is a provisional IME composition.
    pub composing: bool,
    pub(crate) offsets: Option<Offsets>,
}

impl TextFieldLayout {
    /// Map an original Unicode scalar boundary to its displayed position,
    /// after any inserted separator. During composition the original input
    /// includes the temporary preedit in place of the selected range.
    pub fn original_to_display(&self, index: usize) -> usize {
        self.offsets.as_ref().map_or(index, |m| m.display(index))
    }

    /// Map a displayed Unicode scalar boundary back to the source. Both
    /// edges of a separator map to its insertion point. Hidden characters
    /// sharing a boundary resolve to the end of the hidden range.
    pub fn display_to_original(&self, index: usize) -> usize {
        self.offsets.as_ref().map_or(index, |m| m.original(index))
    }
}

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
}

impl<'a> TextField<'a> {
    /// Default corner radius in points.
    pub const CORNER_RADIUS: f32 = 16.;
    /// Default horizontal and vertical margins in points.
    pub const INSIDE_MARGIN: [i8; 2] = [16, 16];
    /// Default replacement glyph in a secure text field.
    pub const OBFUSCATION_CHARACTER: char = '\u{2022}';

    pub fn new(text: &'a mut String) -> Self {
        Self {
            editor: GlassTextField::new(text),
            id: None,
            colors: None,
            label: "",
            placeholder: false,
        }
    }

    /// A stable identifier for focus and native selection state.
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    /// Supply and receive the native editing state. Password fields share
    /// the selection but keep undo history private to the focused editor.
    pub fn state(mut self, state: &'a mut TextEditState) -> Self {
        self.editor = self.editor.state(state);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.editor = self.editor.enabled(enabled);
        self
    }

    /// Preserve focus, selection and copying without accepting changes.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.editor = self.editor.read_only(read_only);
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
        self.editor = self.editor.font(font);
        self
    }

    /// Set the input font, weight and optional line height. This replaces
    /// any previous [Self::font] override without changing the label style.
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.editor = self.editor.text_style(style);
        self
    }

    /// Inspect this pass's final text layout, including provisional IME text.
    /// The callback runs once per layout pass, including layout retries.
    pub fn on_text_layout(mut self, callback: impl FnOnce(TextFieldLayout) + 'a) -> Self {
        self.editor = self.editor.on_text_layout(callback);
        self
    }

    /// Mask the text using the native single-line editor and its clipboard protections.
    pub fn password(mut self, enabled: bool) -> Self {
        self.editor = self.editor.password(enabled);
        self
    }

    /// Enable password editing and independently choose whether to show
    /// the characters. Both states stay single-line and suppress Copy and
    /// Cut. The layout callback sees exactly what the user sees.
    /// Use this for a visibility toggle. Passing false to [Self::password]
    /// switches back to a regular editor instead.
    pub fn password_with_visibility(mut self, visible: bool) -> Self {
        self.editor = self.editor.password_with_visibility(visible);
        self
    }

    /// Use single-line password editing with the selected visibility policy.
    /// The layout callback receives the displayed text, including any reveal.
    pub fn text_obfuscation_mode(mut self, mode: TextObfuscationMode) -> Self {
        self.editor = self.editor.text_obfuscation_mode(mode);
        self
    }

    /// Use single-line password editing with a custom replacement character.
    /// The default mode is [TextObfuscationMode::System].
    pub fn text_obfuscation_character(mut self, ch: char) -> Self {
        self.editor = self.editor.text_obfuscation_character(ch);
        self
    }

    /// Prevent line breaks and scroll horizontally. Enter finishes editing.
    pub fn single_line(mut self, enabled: bool) -> Self {
        self.editor = self.editor.single_line(enabled);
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
    /// Focus and caret changes bring the active end into view. An unchanged
    /// selection allows manual scrolling away from the caret.
    pub fn scroll_offset(mut self, offset: &'a mut f32) -> Self {
        self.editor = self.editor.scroll_offset(offset);
        self
    }

    /// Keep the longest complete grapheme prefix that fits the Unicode
    /// scalar limit. Use [Self::max_length_reject] for whole-edit rejection.
    pub fn char_limit(mut self, count: usize) -> Self {
        self.editor = self.editor.char_limit(count);
        self
    }

    /// Reject an entire insertion or replacement over the UTF-16 limit.
    /// External assignments and ordinary deletions are left untouched.
    pub fn max_length_reject(mut self, limit: usize) -> Self {
        self.editor = self.editor.max_length_reject(limit);
        self
    }

    /// Validate the transformed insertion and, if [Self::char_limit] shortens
    /// it, the nonempty prefix that would actually replace the selection.
    pub fn accept_insertion(mut self, predicate: fn(&str) -> bool) -> Self {
        self.editor = self.editor.accept_insertion(predicate);
        self
    }

    /// Inspect each complete edit, including deletion, cut, replacement and
    /// undo. Arguments are the old text and selection, then the proposed text
    /// and selection, in character indices. Return false to keep both unchanged.
    /// IME preedit is provisional and only its commit is proposed.
    ///
    /// ```
    /// # fn example(ui: &mut egui::Ui, id: &mut String) {
    /// ui.add(miuix::TextField::new(id)
    ///     .accept_edit(|_, _, next, _| next.starts_with("ID-")));
    /// # }
    /// ```
    pub fn accept_edit(
        mut self,
        predicate: impl Fn(&str, CCursorRange, &str, CCursorRange) -> bool + 'a,
    ) -> Self {
        self.editor = self.editor.accept_edit(predicate);
        self
    }

    /// Rewrite complete user insertions before validation. Returning an empty
    /// string rejects the insertion without deleting the selected range.
    pub fn input_transformation(mut self, transform: impl Fn(&str) -> String + 'a) -> Self {
        self.editor = self.editor.input_transformation(transform);
        self
    }

    /// Replace each displayed character independently without modifying the
    /// original text, selection offsets or clipboard contents.
    pub fn output_transformation(mut self, transform: impl Fn(char) -> char + 'a) -> Self {
        self.editor = self.editor.output_transformation(transform);
        self
    }

    /// Format nonempty text and IME preedit without changing the borrowed
    /// value, native selection, validation, history or clipboard. This
    /// replaces [Self::output_transformation]. Password mode bypasses both.
    /// Use [Self::password] for secrets, since copying yields original text.
    ///
    /// ```
    /// # fn example(ui: &mut egui::Ui, digits: &mut String) {
    /// ui.add(miuix::TextField::new(digits).output_formatter(|source, out| {
    ///     for i in (4..source.chars().count()).step_by(4) {
    ///         out.insert(i, " ");
    ///     }
    /// }));
    /// # }
    /// ```
    pub fn output_formatter(mut self, format: impl Fn(&str, &mut TextFieldOutput) + 'a) -> Self {
        self.editor = self.editor.output_formatter(format);
        self
    }

    /// Submit and release focus on Enter. Multiline fields continue to accept
    /// Shift+Enter and pasted line breaks. IME confirmation is not a submission.
    pub fn done(mut self, enabled: bool) -> Self {
        self.editor = self.editor.done(enabled);
        self
    }

    /// Handle plain Enter in place of the default action. Combine with
    /// [Self::done] to release focus after the callback.
    pub fn on_keyboard_action(mut self, action: impl FnOnce() + 'a) -> Self {
        self.editor = self.editor.on_keyboard_action(action);
        self
    }

    pub fn leading_icon(mut self, icon: Symbol) -> Self {
        self.editor = self.editor.leading_icon(icon);
        self
    }

    pub fn trailing_icon(mut self, icon: Symbol) -> Self {
        self.editor = self.editor.trailing_icon(icon);
        self
    }

    /// Display a fixed suffix at the logical end of the text field.
    pub fn suffix(mut self, text: &'a str) -> Self {
        self.editor = self.editor.suffix(text);
        self
    }

    pub fn leading_content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.editor = self.editor.leading_content(content);
        self
    }

    pub fn trailing_content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.editor = self.editor.trailing_content(content);
        self
    }
}

impl Widget for TextField<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let colors = self.colors.unwrap_or_else(|| TextFieldColors::of(ui));
        let id = self.id.unwrap_or_else(|| ui.next_auto_id().with("edit"));
        let mut editor = self
            .editor
            .id(id)
            .background_color(colors.background_color)
            .label_color(colors.label_color)
            .border_color(colors.border_color);
        editor = if self.placeholder {
            editor.hint(self.label)
        } else {
            editor.label(self.label)
        };
        editor.ui(ui)
    }
}
