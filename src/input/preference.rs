// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of preference/TextFieldPreference.kt (Apache-2.0).

use crate::{
    BasicComponentColors, Colors,
    controls::reading_rtl,
    glass_search::hint,
    typography::{TextStyle, TextStyles, aligned_label, paint_galley},
};
use egui::{
    Align, Color32, Context, Id, Layout, Margin, Rect, Response, Sense, TextBuffer, TextEdit, Ui,
    UiBuilder, Widget, text::CCursorRange, text_edit::TextEditState, vec2,
};

mod editor;
mod secure;
pub use secure::SecureTextFieldPreference;

/// Separate text and placeholder roles, including when disabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextFieldPreferenceColors {
    pub text_color: Color32,
    pub disabled_text_color: Color32,
    pub placeholder_color: Color32,
    pub disabled_placeholder_color: Color32,
    pub cursor_color: Color32,
}

impl TextFieldPreferenceColors {
    pub fn from_scheme(colors: Colors) -> Self {
        let [r, g, b, _] = colors.on_background.to_srgba_unmultiplied();
        Self {
            text_color: colors.on_background,
            disabled_text_color: colors.disabled_on_secondary_variant,
            placeholder_color: Color32::from_rgba_unmultiplied(r, g, b, 128),
            disabled_placeholder_color: colors.disabled_on_secondary_variant,
            cursor_color: colors.primary,
        }
    }

    pub fn of(ui: &Ui) -> Self {
        Self::from_scheme(Colors::of(ui))
    }

    pub const fn text_color(self, enabled: bool) -> Color32 {
        if enabled {
            self.text_color
        } else {
            self.disabled_text_color
        }
    }

    pub const fn placeholder_color(self, enabled: bool) -> Color32 {
        if enabled {
            self.placeholder_color
        } else {
            self.disabled_placeholder_color
        }
    }
}

/// A software keyboard hint. Use [TextFieldPreference::input_transformation]
/// to restrict edits from physical keyboards or the clipboard.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreferenceKeyboardType {
    #[default]
    Text,
    Number,
    /// A secret text value. The host should disable learning and correction.
    Password,
    /// A PIN or other numeric secret. This does not filter hardware input.
    NumberPassword,
}

/// Default and Done finish editing. Next advances to the next editable
/// preference on the same layer or to an explicit focus target.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreferenceImeAction {
    #[default]
    Default,
    Next,
    Done,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreferenceKeyboardOptions {
    pub keyboard_type: PreferenceKeyboardType,
    pub ime_action: PreferenceImeAction,
}

// Correction and password semantics are independent of keyboard type.
// Keep existing two-field options literals source-compatible.
#[derive(Clone, Copy)]
struct KeyboardHint {
    pass: u64,
    options: PreferenceKeyboardOptions,
    auto_correct_enabled: bool,
    is_password: bool,
}

// A later row's Next action can focus an editor that has already run.
// Resolve the owner when the host reads the hints. Bound the entries to
// the current and preceding pass, including on forms with changing IDs.
type KeyboardHints = egui::cache::FramePublisher<(egui::ViewportId, Id), KeyboardHint>;

impl PreferenceKeyboardOptions {
    /// Defaults for the single-line secure editors.
    pub const fn secure() -> Self {
        Self {
            keyboard_type: PreferenceKeyboardType::Password,
            ime_action: PreferenceImeAction::Default,
        }
    }

    /// An options literal that sets only the action inherits the password
    /// keyboard. Use the widget's explicit keyboard_type setter to opt out.
    pub const fn for_secure(mut self) -> Self {
        if matches!(self.keyboard_type, PreferenceKeyboardType::Text) {
            self.keyboard_type = PreferenceKeyboardType::Password;
        }
        self
    }

    /// Default correction hint for an ordinary editor with this keyboard.
    /// Use [Self::focused_auto_correct_enabled] or
    /// [Self::auto_correct_enabled_after_run] for the editor's actual setting.
    pub const fn auto_correct_enabled(self) -> bool {
        matches!(self.keyboard_type, PreferenceKeyboardType::Text)
    }

    pub(crate) fn publish(self, ctx: &Context, id: Id) {
        self.publish_with_correction(ctx, id, self.auto_correct_enabled(), false);
    }

    pub(crate) fn publish_with_correction(
        self,
        ctx: &Context,
        id: Id,
        auto_correct_enabled: bool,
        is_password: bool,
    ) {
        let viewport = ctx.viewport_id();
        let hint = KeyboardHint {
            pass: ctx.cumulative_pass_nr_for(viewport),
            options: self,
            auto_correct_enabled,
            is_password,
        };
        ctx.memory_mut(|m| m.caches.cache::<KeyboardHints>().set((viewport, id), hint));
    }

    pub(crate) fn next_key(ui: &Ui) -> Id {
        Id::new(("preference-next", ui.ctx().viewport_id(), ui.layer_id()))
    }

    /// Read the focused editor's keyboard hints during the UI pass,
    /// after drawing the form. Read-only fields do not publish a hint.
    pub fn focused(ctx: &Context) -> Option<Self> {
        Self::focused_hint(ctx).map(|hint| hint.options)
    }

    /// Read the resolved software keyboard correction hint with [Self::focused].
    /// Secure editors default to false even with an ordinary text keyboard.
    pub fn focused_auto_correct_enabled(ctx: &Context) -> Option<bool> {
        Self::focused_hint(ctx).map(|hint| hint.auto_correct_enabled)
    }

    /// Whether the focused editable field is secure, including while revealed.
    pub fn focused_is_password(ctx: &Context) -> Option<bool> {
        Self::focused_hint(ctx).map(|hint| hint.is_password)
    }

    /// Read the final pass immediately after a top-level [Context::run].
    /// Pass the viewport from that run's input, normally [egui::ViewportId::ROOT].
    /// Use the same output's `platform_output.ime` for the native caret.
    pub fn after_run(ctx: &Context, viewport: egui::ViewportId) -> Option<Self> {
        Self::final_hint(ctx, viewport).map(|hint| hint.options)
    }

    /// Read the resolved correction hint from the same final pass as [Self::after_run].
    pub fn auto_correct_enabled_after_run(
        ctx: &Context,
        viewport: egui::ViewportId,
    ) -> Option<bool> {
        Self::final_hint(ctx, viewport).map(|hint| hint.auto_correct_enabled)
    }

    /// Read password semantics from the same final pass as [Self::after_run].
    pub fn is_password_after_run(ctx: &Context, viewport: egui::ViewportId) -> Option<bool> {
        Self::final_hint(ctx, viewport).map(|hint| hint.is_password)
    }

    fn focused_hint(ctx: &Context) -> Option<KeyboardHint> {
        let viewport = ctx.viewport_id();
        Self::at_pass(ctx, viewport, ctx.cumulative_pass_nr_for(viewport))
    }

    fn final_hint(ctx: &Context, viewport: egui::ViewportId) -> Option<KeyboardHint> {
        let pass = ctx.cumulative_pass_nr_for(viewport).checked_sub(1)?;
        Self::at_pass(ctx, viewport, pass)
    }

    fn at_pass(ctx: &Context, viewport: egui::ViewportId, pass: u64) -> Option<KeyboardHint> {
        if !ctx.input_for(viewport, |i| i.focused) {
            return None;
        }
        ctx.memory_mut(|m| {
            let id = m.focused()?;
            let &hint = m.caches.cache::<KeyboardHints>().get(&(viewport, id))?;
            (hint.pass == pass).then_some(hint)
        })
    }
}

type InputTransform<'a> = dyn Fn(&str) -> String + 'a;

/// A settings row with a wrapping title and an end-aligned single-line
/// editor. The response belongs to the editor even for a tap on the title.
/// Use [SecureTextFieldPreference] for passwords and PINs.
///
/// ```
/// # fn row(ui: &mut miuix::egui::Ui, address: &mut String) {
/// use miuix::{PreferenceImeAction, TextFieldPreference};
/// ui.add(TextFieldPreference::new("IP address", address)
///     .placeholder("192.168.1.128")
///     .ime_action(PreferenceImeAction::Next));
/// # }
/// ```
#[must_use = "Add the preference to a Ui with ui.add(...)"]
pub struct TextFieldPreference<'a> {
    title: &'a str,
    text: &'a mut String,
    placeholder: &'a str,
    title_color: Option<BasicComponentColors>,
    colors: Option<TextFieldPreferenceColors>,
    ink: Option<Color32>,
    cursor: Option<Color32>,
    margin: Margin,
    id: Option<Id>,
    state: Option<&'a mut TextEditState>,
    enabled: bool,
    read_only: bool,
    transform: Option<Box<InputTransform<'a>>>,
    reject_limit: Option<usize>,
    edit_check: Option<Box<super::transform::EditCheck<'a>>>,
    keyboard: PreferenceKeyboardOptions,
    auto_correct_enabled: Option<bool>,
    action: Option<Box<dyn FnOnce() + 'a>>,
    next: Option<Id>,
}

impl<'a> TextFieldPreference<'a> {
    pub const INSIDE_MARGIN: Margin = Margin::same(16);
    pub const MIN_HEIGHT: f32 = 56.;
    pub const SPACING: f32 = 13.;

    pub fn new(title: &'a str, text: &'a mut String) -> Self {
        Self {
            title,
            text,
            placeholder: "",
            title_color: None,
            colors: None,
            ink: None,
            cursor: None,
            margin: Self::INSIDE_MARGIN,
            id: None,
            state: None,
            enabled: true,
            read_only: false,
            transform: None,
            reject_limit: None,
            edit_check: None,
            keyboard: Default::default(),
            auto_correct_enabled: None,
            action: None,
            next: None,
        }
    }

    pub fn placeholder(mut self, value: &'a str) -> Self {
        self.placeholder = value;
        self
    }

    pub fn id(mut self, value: Id) -> Self {
        self.id = Some(value);
        self
    }

    pub fn enabled(mut self, value: bool) -> Self {
        self.enabled = value;
        self
    }

    pub fn read_only(mut self, value: bool) -> Self {
        self.read_only = value;
        self
    }

    pub fn inside_margin(mut self, value: Margin) -> Self {
        self.margin = value;
        self
    }

    pub fn title_color(mut self, value: BasicComponentColors) -> Self {
        self.title_color = Some(value);
        self
    }

    pub fn colors(mut self, value: TextFieldPreferenceColors) -> Self {
        self.colors = Some(value);
        self
    }

    pub fn text_color(mut self, value: Color32) -> Self {
        self.ink = Some(value);
        self
    }

    pub fn cursor_color(mut self, value: Color32) -> Self {
        self.cursor = Some(value);
        self
    }

    pub fn state(mut self, value: &'a mut TextEditState) -> Self {
        self.state = Some(value);
        self
    }

    /// Transform inserted text, including pasted text and IME commits.
    pub fn input_transformation(mut self, value: impl Fn(&str) -> String + 'a) -> Self {
        self.transform = Some(Box::new(value));
        self
    }

    /// Reject an entire insertion or replacement over the UTF-16 limit,
    /// preserving the selection. Programmatic assignments are left intact.
    pub fn max_length_reject(mut self, limit: usize) -> Self {
        self.reject_limit = Some(limit);
        self
    }

    /// Validate the full proposed value and selection after transforming an
    /// insertion, including paste and IME commits. Deletions and undo also
    /// pass through this predicate. Selection offsets count Unicode scalars.
    pub fn accept_edit(
        mut self,
        predicate: impl Fn(&str, CCursorRange, &str, CCursorRange) -> bool + 'a,
    ) -> Self {
        self.edit_check = Some(Box::new(predicate));
        self
    }

    pub fn keyboard_options(mut self, value: PreferenceKeyboardOptions) -> Self {
        self.keyboard = value;
        self
    }

    pub fn keyboard_type(mut self, value: PreferenceKeyboardType) -> Self {
        self.keyboard.keyboard_type = value;
        self
    }

    /// Override the correction hint independently of keyboard type and IME action.
    pub fn auto_correct_enabled(mut self, enabled: bool) -> Self {
        self.auto_correct_enabled = Some(enabled);
        self
    }

    pub fn ime_action(mut self, value: PreferenceImeAction) -> Self {
        self.keyboard.ime_action = value;
        self
    }

    /// Direct Next to another widget, including other types of editor.
    pub fn next_focus(mut self, value: Id) -> Self {
        self.next = Some(value);
        self
    }

    /// Run on Enter before applying the built-in focus action.
    pub fn on_keyboard_action(mut self, value: impl FnOnce() + 'a) -> Self {
        self.action = Some(Box::new(value));
        self
    }
}

impl Widget for TextFieldPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show_row(ui, None, None)
    }
}

struct FieldStyle {
    style: TextStyle,
    colors: TextFieldPreferenceColors,
    painted: bool,
    rtl: bool,
}

impl TextFieldPreference<'_> {
    fn show_row(
        mut self,
        ui: &mut Ui,
        password: Option<secure::Password>,
        trailing: Option<secure::Trailing<'_>>,
    ) -> Response {
        let rtl = reading_rtl(ui);
        // Our keyboard filter runs before TextEdit registers its interest
        // in focus. Match egui's modal check here so a covered row cannot
        // consume the foreground editor's input while surrendering focus.
        let enabled =
            ui.is_enabled() && self.enabled && ui.memory(|m| m.allows_interaction(ui.layer_id()));
        let painted = self.enabled && crate::nav::paint_enabled(ui);
        let mut colors = self
            .colors
            .unwrap_or_else(|| TextFieldPreferenceColors::of(ui));
        if let Some(ink) = self.ink {
            colors.text_color = ink;
        }
        if let Some(cursor) = self.cursor {
            colors.cursor_color = cursor;
        }
        let title_color = self
            .title_color
            .unwrap_or_else(|| BasicComponentColors::title(ui))
            .resolve(painted);
        let styles = TextStyles::of(ui);
        let style = styles.headline1.medium();
        let heading = TextStyle {
            font_size: style.font_size,
            ..styles.main
        }
        .medium();

        // The title limit is half of the outer width, before padding.
        // Round each inset separately like Compose's PaddingValues.
        let scale = ui.pixels_per_point();
        let px = |dp: f32| (dp * scale).round();
        let inset = |dp: i8| px(f32::from(dp.max(0)));
        // The action is a sibling of the weighted preference row. It
        // replaces just the end inset, outside the title's width cap.
        let id = self.id.unwrap_or_else(|| ui.next_auto_id());
        let slot = trailing
            .as_ref()
            .map_or(egui::Vec2::ZERO, |_| secure::slot_size(ui, id));
        let left = if trailing.is_some() && rtl {
            0.
        } else {
            inset(self.margin.left)
        };
        let right = if trailing.is_some() && !rtl {
            0.
        } else {
            inset(self.margin.right)
        };
        let top = inset(self.margin.top);
        let bottom = inset(self.margin.bottom);
        let padding = left + right;
        let gap = px(Self::SPACING);
        let full_width = px(ui.available_width().max(0.));
        let slot_width = px(slot.x).min(full_width);
        let available = full_width - slot_width;
        let title_max = (available * 0.5).floor().min((available - padding).max(0.));
        // Align each line to the logical start, including short wrapped rows.
        let title = if rtl {
            let mut job = heading.layout_job(ui, self.title, title_color, title_max / scale);
            job.halign = Align::Max;
            crate::typography::layout_paragraph(ui, job)
        } else {
            heading.layout_galley(ui, self.title, title_color, title_max / scale)
        };
        let title_width = (title.size().x * scale).ceil().min(title_max);
        let width = if available.is_finite() {
            available
        } else {
            let sample = if self.text.is_empty() {
                self.placeholder.into()
            } else if let Some(password) = password {
                // Unbounded layout also populates the host's galley cache.
                // Measure hidden fields without shaping the original value.
                password.measurement_text(self.text)
            } else {
                single_line_value(self.text)
            };
            let natural = style.layout_galley(ui, &sample, colors.text_color, f32::INFINITY);
            (title_width + gap + (natural.size().x * scale).ceil() + padding).max(title_width * 2.)
        };
        let editor_width = (width - padding - gap - title_width).max(0.);
        // epaint snaps each line to pixels before rounding the galley to
        // 1/32 point. Recover that integer height without adding a pixel.
        let title_height = px(title.size().y);
        let line = px(style.line_height_for(ui)).max(1.);
        let body = title_height
            .max(line)
            .max(px(Self::MIN_HEIGHT) - top - bottom);
        let inner_height = top + body + bottom;
        let height = inner_height.max(px(slot.y));
        let (_, row) = ui.allocate_space(vec2(width + slot_width, height) / scale);
        let origin = row.min
            + vec2(
                if rtl { slot_width } else { 0. },
                ((height - inner_height) * 0.5).floor(),
            ) / scale;
        let inner = Rect::from_min_size(origin, vec2(width, inner_height) / scale);
        let place = |w: f32, h: f32, at_right: bool| {
            let x = if at_right { width - right - w } else { left };
            let y = top + ((body - h) * 0.5).floor();
            Rect::from_min_size(origin + vec2(x, y) / scale, vec2(w, h) / scale)
        };
        let label = place(title_width, title_height, rtl);
        let editor = place(editor_width, line, !rtl);
        if label.is_positive() && ui.is_rect_visible(label) {
            let anchor = if rtl {
                label.right_top()
            } else {
                label.left_top()
            };
            let origin = anchor + heading.galley_offset(ui, &title);
            paint_galley(
                &ui.painter_at(label.intersect(inner)),
                origin,
                title,
                title_color,
            );
        }
        let mut group = ui.new_child(UiBuilder::new().max_rect(row));
        if !enabled && group.is_enabled() {
            let opacity = group.opacity();
            group.disable();
            group.set_opacity(opacity);
        }
        let pad = group.interact(
            Rect::from_x_y_ranges(inner.x_range(), row.y_range()),
            id.with("pad"),
            Sense::click().difference(Sense::focusable_noninteractive()),
        );
        let mut field = group.new_child(
            UiBuilder::new()
                .max_rect(editor)
                // TextEdit allocates at least 24 points. Keep its aligned end
                // inside the original clip even when the actual slot is narrower.
                .layout(Layout::top_down(if rtl { Align::Min } else { Align::Max })),
        );
        field.shrink_clip_rect(inner.intersect(editor));
        let viewport = ui.ctx().viewport_id();
        let next = PreferenceKeyboardOptions::next_key(ui);
        let pass = ui.ctx().cumulative_pass_nr_for(viewport);
        if enabled && !self.read_only {
            if let Some(correct) = self.auto_correct_enabled {
                self.keyboard
                    .publish_with_correction(ui.ctx(), id, correct, password.is_some());
            } else {
                self.keyboard.publish(ui.ctx(), id);
            }
        }
        if !enabled {
            ui.memory_mut(|m| m.surrender_focus(id));
        } else if pad.clicked()
            || (!self.read_only && ui.data_mut(|d| d.remove_temp::<u64>(next) == Some(pass)))
        {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let appearance = FieldStyle {
            style,
            colors,
            painted,
            rtl,
        };
        let (mut response, submitted) = self.edit(&mut field, id, appearance, password, ui, row);
        if enabled && pad.clicked() && !response.has_focus() {
            response.request_focus();
        }
        if submitted && response.has_focus() && enabled && !self.read_only {
            if let Some(action) = self.action.take() {
                action();
            }
            if response.has_focus() {
                response.surrender_focus();
                if self.keyboard.ime_action == PreferenceImeAction::Next {
                    if let Some(target) = self.next {
                        ui.memory_mut(|m| m.request_focus(target));
                    } else {
                        ui.data_mut(|d| d.insert_temp(next, pass));
                    }
                }
            }
            ui.output_mut(|o| o.ime = None);
            ui.ctx().request_repaint();
        }
        if let Some(content) = trailing {
            secure::show_slot(&mut group, id, row, rtl, slot, content);
        }
        // Submission and the trailing action can both move focus after
        // TextEdit published its native selection in this pass.
        #[cfg(feature = "accesskit")]
        crate::preferences::accessibility::editor(
            &response,
            pad.rect,
            self.title,
            self.placeholder,
            self.read_only,
        );
        response |= pad;
        response.rect = row;
        response.interact_rect = row.intersect(ui.clip_rect());
        response
    }
}

// TextFieldLineLimits.SingleLine displays LF as a space. The owner can
// supply a multiline value even when typing is disabled. Keep the source
// and scalar indices intact for selection, copying and IME cancellation.
fn single_line_value(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains('\n') {
        text.replace('\n', " ").into()
    } else {
        text.into()
    }
}

#[cfg(test)]
mod tests_edit;
#[cfg(test)]
mod tests_visual;
