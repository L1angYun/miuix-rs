// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/SearchBar.kt.

use super::{
    CLEAR_DIAMETER, CLEAR_END, CLEAR_WIDTH, SEARCH_HEIGHT, SearchClearButton, paint_clear,
    query::{edit_query, exit_alpha, may_insert, prepare_query_escape, reset_query},
};
use crate::{
    Colors, SearchEscape, Symbol,
    geometry::fill_squircle,
    glass_search::hint,
    typography::{TextStyle, TextStyles},
};
use egui::{
    Align, Color32, Id, Layout, Margin, Popup, Rect, Response, Sense, Ui, UiBuilder, Vec2, Widget,
    WidgetInfo, vec2,
};

mod slot;
use slot::{FieldLayout, InputRow, Visibility};

#[cfg(test)]
mod tests;

/// Arguments passed to [SearchBar::input_field].
pub struct SearchInput<'a> {
    /// The query borrowed by [SearchBar::new]. Custom inputs own their edits,
    /// decorations and clearing policy, including on collapse.
    pub query: &'a mut String,
    /// Supply this ID to the editor for focus and typing on its first frame.
    /// Widgets with an automatic ID receive focus after returning their response.
    pub id: Id,
    /// The current expansion state, before processing this pass's requests.
    pub expanded: bool,
}

/// Result of drawing a [SearchBar]. The response belongs to the text editor,
/// so focus requests and change notifications work like a normal text field.
pub struct SearchBarResponse {
    pub response: Response,
    /// The input slot, excluding the wrapper margins and outside action.
    pub field_rect: Rect,
    pub clear: Option<Response>,
    /// The current value. Controlled bars keep the supplied value until the
    /// caller accepts [Self::expanded_change].
    pub expanded: bool,
    pub expanded_change: Option<bool>,
    /// The editor received a search action. The query is still available.
    pub submitted: bool,
}

type Slot<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;
type InputSlot<'a> = Box<dyn FnOnce(&mut Ui, SearchInput<'_>) -> (Response, bool) + 'a>;

enum Adornment<'a> {
    Icon(Symbol),
    Content(Vec2, Slot<'a>),
}

/// A Miuix search capsule and optional expanding results. Use `ui.add` for
/// local state, or [Self::expanded] and [Self::show] to control the lifecycle.
/// Continue drawing while collapsed so a pending close can finish.
#[must_use = "Add the search bar with ui.add(search_bar) or call search_bar.show(ui)"]
pub struct SearchBar<'a> {
    query: &'a mut String,
    hint: &'a str,
    width: Option<f32>,
    margin: Vec2,
    expanded: Option<bool>,
    enabled: bool,
    style: Option<TextStyle>,
    background: Option<Color32>,
    input: Option<InputSlot<'a>>,
    leading: Adornment<'a>,
    trailing: Option<Adornment<'a>>,
    outside: Option<(f32, Slot<'a>)>,
    content: Option<Slot<'a>>,
}

impl<'a> SearchBar<'a> {
    /// Fill the available width, with 12 points on each side of the field.
    pub fn new(query: &'a mut String) -> Self {
        Self {
            query,
            hint: "",
            width: None,
            margin: vec2(12., 0.),
            expanded: None,
            enabled: true,
            style: None,
            background: None,
            input: None,
            leading: Adornment::Icon(Symbol::Search),
            trailing: None,
            outside: None,
            content: None,
        }
    }

    /// Replace the whole capsule, including its background, icons, hint and
    /// clear button. Return the editor response and its submission signal.
    /// The closure runs once per layout pass. Its measured height determines
    /// the row, and only the returned widget activates search on click or focus.
    /// The bar still handles margins, expansion, Back and animated slots.
    ///
    /// ```
    /// # fn example(ui: &mut egui::Ui, query: &mut String) {
    /// let result = miuix::SearchBar::new(query)
    ///     .input_field(|ui, field| {
    ///         let mut submitted = false;
    ///         let editor = miuix::TextField::new(field.query)
    ///             .id(field.id)
    ///             .label("Filter")
    ///             .single_line(true)
    ///             .on_keyboard_action(|| submitted = true);
    ///         (ui.add(editor), submitted)
    ///     })
    ///     .show(ui);
    /// # }
    /// ```
    pub fn input_field(
        mut self,
        input: impl FnOnce(&mut Ui, SearchInput<'_>) -> (Response, bool) + 'a,
    ) -> Self {
        self.input = Some(Box::new(input));
        self
    }

    /// The placeholder appears only while collapsed with an empty query.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    /// Desired outer width, including margins and the outside action.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The wrapper's horizontal and vertical insets on each side. Set to
    /// `Vec2::ZERO` to embed the input in an already padded container.
    pub fn inside_margin(mut self, margin: Vec2) -> Self {
        self.margin = margin.max(Vec2::ZERO);
        self
    }

    /// Control expansion externally. Accept the returned request to open on
    /// focus or dismiss on Back. Enter reports submission independently.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Override the surface-container-high background, e.g. with transparent
    /// for an input over a caller-supplied backdrop.
    pub fn color(mut self, color: Color32) -> Self {
        self.background = Some(color);
        self
    }

    /// Replace the search glyph, retaining its padding and tap-to-focus behavior.
    pub fn leading_icon(mut self, icon: Symbol) -> Self {
        self.leading = Adornment::Icon(icon);
        self
    }

    /// Replace the automatic clear button with a persistent, decorative glyph.
    /// For a clickable action use [Self::trailing_content].
    pub fn trailing_icon(mut self, icon: Symbol) -> Self {
        self.trailing = Some(Adornment::Icon(icon));
        self
    }

    /// Replace the search glyph with content in the standard icon slot.
    pub fn leading_content(self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.leading_content_sized(vec2(CLEAR_WIDTH, SEARCH_HEIGHT), content)
    }

    /// Replace the clear button even for an empty query, e.g. with a voice
    /// search action. The action owns its clicks and supplies its own padding.
    pub fn trailing_content(self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.trailing_content_sized(vec2(CLEAR_WIDTH, SEARCH_HEIGHT), content)
    }

    /// Reserve a custom width and minimum height inside the leading edge.
    /// Both slots shrink on narrow screens and follow the reading direction.
    pub fn leading_content_sized(mut self, size: Vec2, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.leading = Adornment::Content(size.max(Vec2::ZERO), Box::new(content));
        self
    }

    /// Reserve a custom width and minimum height in place of the clear button.
    pub fn trailing_content_sized(
        mut self,
        size: Vec2,
        content: impl FnOnce(&mut Ui) + 'a,
    ) -> Self {
        self.trailing = Some(Adornment::Content(size.max(Vec2::ZERO), Box::new(content)));
        self
    }

    /// Show an action such as Cancel beside the expanded field. The reserved
    /// width includes any padding supplied by the action.
    pub fn outside_end_action(mut self, width: f32, action: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.outside = Some((width.max(0.), Box::new(action)));
        self
    }

    /// Show suggestions or results below the expanded field. Supply the
    /// closure on every frame, including during the exit animation.
    pub fn content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.content = Some(Box::new(content));
        self
    }
}

impl Widget for SearchBar<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    frame: u64,
    expanded: bool,
    focus_pending: bool,
    had_focus: bool,
    closing: Option<f64>,
    escape: SearchEscape,
    content_height: f32,
    scope: Option<Rect>,
    custom_editor: Option<Id>,
    visibility: Visibility,
    clear_visibility: Option<Visibility>,
    clear_pressed: bool,
}

// On the first frame of focus egui may clear focus on Escape before it
// installs the editor's focus-lock filter. Remember which search owned it.
#[derive(Clone, Copy)]
struct BackOwner {
    editor: Id,
    frame: u64,
}

impl State {
    fn transition(&mut self, next: bool, focused: bool, now: f64) {
        if next == self.expanded {
            return;
        }
        self.expanded = next;
        self.focus_pending = next;
        self.escape = SearchEscape::default();
        self.closing = (!next && focused).then_some(now);
    }

    fn cleanup(&mut self, ui: &Ui, now: f64, empty: bool) -> (f32, bool) {
        let Some(start) = self.closing else {
            return (1., false);
        };
        let elapsed = now - start;
        if elapsed < 0.1 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(0.1 - elapsed));
            return (1., false);
        }
        let alpha = exit_alpha(elapsed, ui.style().animation_time > 0.);
        let finished = empty || alpha == 0.;
        if finished {
            self.closing = None;
        } else {
            ui.ctx().request_repaint();
        }
        (alpha, finished)
    }

    // NavigationBackHandler also wraps the outside action and suggestions.
    // Those slots supply their own IDs, so test the focused widget against
    // this bar's visible bounds on its own layer, never the whole column.
    fn contains_focus(&self, ui: &Ui, id: Id, edit_id: Id, clear_id: Id) -> bool {
        id == edit_id
            || id == clear_id
            || self.scope.is_some_and(|scope| {
                ui.ctx().read_response(id).is_some_and(|r| {
                    r.layer_id == ui.layer_id()
                        && r.interact_rect.is_positive()
                        && scope.contains(r.interact_rect.center())
                })
            })
    }

    fn back(&mut self, ui: &Ui, eligible: bool, edit_id: Id, clear_id: Id, owner_id: Id) -> bool {
        if !eligible {
            self.escape = SearchEscape::default();
            return false;
        }
        prepare_query_escape(ui.ctx(), edit_id);
        let active = match ui.memory(|m| m.focused()) {
            Some(id) => self.contains_focus(ui, id, edit_id, clear_id),
            None => ui
                .data(|d| d.get_temp::<BackOwner>(owner_id))
                .is_none_or(|owner| {
                    owner.editor == edit_id || self.frame.wrapping_sub(owner.frame) > 1
                }),
        };
        let escape = self.escape.released(ui.ctx(), active);
        if !active {
            return false;
        }
        SearchEscape::consume_system_back(ui.ctx()) || escape
    }
}

impl Adornment<'_> {
    fn size(&self) -> Vec2 {
        match self {
            Self::Icon(_) => vec2(CLEAR_WIDTH, 0.),
            Self::Content(size, _) => *size,
        }
    }

    fn show(self, ui: &mut Ui, rect: Rect, trailing: bool, enabled: bool, tint: Color32) {
        let rtl = ui.layout().prefer_right_to_left();
        if !rect.is_positive() {
            ui.skip_ahead_auto_ids(1);
            return;
        }
        match self {
            Self::Icon(icon) => {
                ui.skip_ahead_auto_ids(1);
                icon.paint(ui.painter(), glyph(rect, trailing != rtl), tint);
            }
            Self::Content(_, content) => {
                let layout = if rtl {
                    Layout::right_to_left(Align::Center)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                let mut slot = ui.new_child(
                    UiBuilder::new()
                        .id_salt(("search-slot", trailing))
                        .max_rect(rect)
                        .layout(layout),
                );
                slot.shrink_clip_rect(rect);
                if !enabled {
                    slot.disable();
                }
                content(&mut slot);
            }
        }
    }
}

// Keep the glyph as long as possible before shrinking it. Split spare room
// proportionally between the standard outer and inner paddings.
fn glyph(slot: Rect, right: bool) -> Rect {
    let size = slot.width().min(CLEAR_DIAMETER);
    let outer = (slot.width() - size) * CLEAR_END / (CLEAR_WIDTH - CLEAR_DIAMETER);
    let offset = outer + size * 0.5;
    let x = if right {
        slot.right() - offset
    } else {
        slot.left() + offset
    };
    Rect::from_center_size(egui::pos2(x, slot.center().y), Vec2::splat(size))
}

fn geometry(field: Rect, start: f32, end: f32, rtl: bool) -> (Rect, Rect, Rect) {
    let width = field.width();
    // If a side fits into less than half, let the other side use the rest.
    let start = start.min((width - end).max(width * 0.5));
    let end = end.min(width - start);
    let (left, right) = if rtl { (end, start) } else { (start, end) };
    let mut edit = field;
    edit.min.x += left;
    edit.max.x = (edit.max.x - right).max(edit.min.x);
    let left = Rect::from_min_max(field.min, edit.left_bottom());
    let right = Rect::from_min_max(edit.right_top(), field.max);
    if rtl {
        (right, edit, left)
    } else {
        (left, edit, right)
    }
}

fn clear_value(query: &mut String, response: &mut Response, hint: &str) {
    if !query.is_empty() {
        response.output_event(egui::output::OutputEvent::ValueChanged(
            WidgetInfo::text_edit(response.enabled(), query.as_str(), "", hint),
        ));
        query.clear();
        response.mark_changed();
    }
    reset_query(&response.ctx, response.id);
    response.ctx.request_repaint();
}

impl SearchBar<'_> {
    /// Draw the bar and return the expansion request and submission separately.
    pub fn show(self, ui: &mut Ui) -> SearchBarResponse {
        let key = ui.auto_id_with("search");
        let edit_id = ui.auto_id_with("edit");
        let clear_id = ui.auto_id_with("clear");
        // The optional clear action and results must not change the editor ID
        // (and therefore the focus) of the next bar in the same column.
        ui.scope_builder(UiBuilder::new().id_salt(key), |ui| {
            self.show_inner(ui, key, edit_id, clear_id)
        })
        .inner
    }

    fn show_inner(mut self, ui: &mut Ui, key: Id, edit_id: Id, clear_id: Id) -> SearchBarResponse {
        // Leaving composition cancels the delayed clear. A later bar at the
        // same layout position may be editing a different hoisted value.
        let frame = ui.ctx().cumulative_frame_nr();
        let previous = ui
            .data(|d| d.get_temp::<State>(key))
            .filter(|state| frame.wrapping_sub(state.frame) <= 1);
        let mut state = previous.unwrap_or_default();
        state.frame = frame;
        let custom = self.input.is_some();
        let custom_id = edit_id.with("custom");
        if let Some(previous) = previous {
            if custom != previous.custom_editor.is_some() {
                // Replacing the input cancels any pending default cleanup.
                // A hidden editor must not capture the next key or IME event.
                let old = previous.custom_editor.unwrap_or(edit_id);
                ui.memory_mut(|m| {
                    state.focus_pending |= state.expanded && m.has_focus(old);
                    m.surrender_focus(old);
                    m.surrender_focus(clear_id);
                });
                state.had_focus = false;
                state.closing = None;
                state.clear_visibility = None;
                state.clear_pressed = false;
                state.escape = SearchEscape::default();
                reset_query(ui.ctx(), edit_id);
            }
        } else {
            reset_query(ui.ctx(), edit_id);
        }
        let edit_id = if custom {
            state.custom_editor.unwrap_or(custom_id)
        } else {
            edit_id
        };
        let enabled = self.enabled && ui.is_enabled();
        let animate = ui.style().animation_time > 0. && previous.is_some();
        let now = ui.input(|i| i.time);
        let focused = ui.memory(|m| m.has_focus(edit_id));
        if let Some(expanded) = self.expanded {
            state.transition(expanded, focused, now);
        }
        if custom && state.closing.take().is_some() {
            ui.memory_mut(|m| m.surrender_focus(edit_id));
        }
        let uncovered = ui.memory(|m| m.top_modal_layer().is_none_or(|l| l == ui.layer_id()))
            && !Popup::is_any_open(ui.ctx());
        let active = state.expanded && enabled && uncovered;
        // During InputField's delayed exit the editor can still own focus.
        // A covering popup owns its whole input batch, including Enter.
        // A bar hosted inside the popup can still edit. The popup owns Back.
        let interactive = enabled
            && (uncovered
                || ui.stack().contained_in(egui::UiKind::Popup)
                || ui.stack().contained_in(egui::UiKind::Menu));
        if enabled && !interactive {
            // TextEdit's interactive flag alone does not cover keyboard
            // activation of Clear, the outside action or a suggestion.
            state.focus_pending |= state.expanded && focused;
            let opacity = ui.opacity();
            ui.disable();
            ui.set_opacity(opacity);
        }
        if !enabled {
            if custom && ui.is_enabled() {
                ui.disable();
            }
            ui.memory_mut(|m| {
                m.surrender_focus(edit_id);
                m.surrender_focus(clear_id);
            });
            state.focus_pending = state.expanded;
            state.closing = None;
        } else if interactive && state.focus_pending && !ui.is_sizing_pass() {
            ui.memory_mut(|m| m.request_focus(edit_id));
            state.focus_pending = false;
        }
        let owner_id = Id::new(("search-back-owner", ui.ctx().viewport_id()));
        let back = state.back(ui, active, edit_id, clear_id, owner_id);
        let has_slots = self.outside.is_some() || self.content.is_some();
        let progress = state
            .visibility
            .sample(ui, now, state.expanded, animate && has_slots);
        let width = self
            .width
            .unwrap_or(ui.available_width())
            .min(ui.available_width())
            .max(0.);
        let action_width = self.outside.as_ref().map_or(0., |s| s.0.min(width));
        let outside = progress * action_width;
        let margin = self.margin.x.min((width - outside) * 0.5);
        let layout = FieldLayout {
            key,
            edit_id,
            clear_id,
            width,
            outside,
            margin: vec2(margin, self.margin.y),
            rtl: ui.layout().prefer_right_to_left(),
            animate,
            interactive,
        };
        let outside = self.outside.take();
        let content = self.content.take();
        let controlled = self.expanded.is_some();
        let InputRow {
            row,
            field,
            response,
            clear,
            submitted,
            activated,
        } = if let Some(input) = self.input.take() {
            layout.custom(
                ui,
                input,
                SearchInput {
                    query: self.query,
                    id: custom_id,
                    expanded: state.expanded,
                },
            )
        } else {
            self.default_field(ui, &mut state, layout, now)
        };
        let edit_id = response.id;
        state.custom_editor = custom.then_some(edit_id);
        let request = if back {
            Some(false)
        } else if interactive
            && !state.expanded
            && response.has_focus()
            && (!state.had_focus || activated)
        {
            Some(true)
        } else {
            None
        };
        if !controlled && let Some(next) = request {
            state.transition(next, response.has_focus() || state.had_focus, now);
            if custom && !next {
                state.closing = None;
                response.surrender_focus();
            }
            state.focus_pending = false;
            ui.ctx().request_repaint();
        }
        state.had_focus = response.has_focus();
        if progress > 0. || state.expanded {
            Self::show_slots(ui, row, &mut state, progress, outside, content, enabled);
        }
        state.scope = state
            .expanded
            .then(|| ui.min_rect().intersect(ui.clip_rect()));
        let owns_back = state.expanded
            && ui
                .memory(|m| m.focused())
                .is_some_and(|id| state.contains_focus(ui, id, edit_id, clear_id));
        ui.data_mut(|d| {
            d.insert_temp(key, state);
            if owns_back {
                d.insert_temp(
                    owner_id,
                    BackOwner {
                        editor: edit_id,
                        frame,
                    },
                );
            }
        });
        SearchBarResponse {
            response,
            field_rect: field,
            clear,
            expanded: state.expanded,
            expanded_change: request,
            submitted,
        }
    }

    fn default_field(
        self,
        ui: &mut Ui,
        state: &mut State,
        layout: FieldLayout,
        now: f64,
    ) -> InputRow {
        let FieldLayout {
            key,
            edit_id,
            clear_id,
            animate,
            interactive,
            ..
        } = layout;
        // Child Uis already inherit a disabled parent or a covering popup.
        let enabled = self.enabled;
        let (alpha, finish) = state.cleanup(ui, now, self.query.is_empty());
        if finish {
            ui.memory_mut(|m| m.surrender_focus(edit_id));
        }
        // The editor response carries the value-change event below. Measure
        // the restored label and start the clear icon exit in this same pass.
        let empty = finish || self.query.is_empty();

        let colors = Colors::of(ui);
        let rtl = layout.rtl;
        // SearchCleanupEnterTransition / ExitTransition use fadeIn and
        // fadeOut with the same default spring as the expanding slots.
        let default_clear = self.trailing.is_none();
        let clear_opacity = if default_clear {
            let moving = animate && state.clear_visibility.is_some();
            state
                .clear_visibility
                .get_or_insert_default()
                .sample(ui, now, !empty, moving)
        } else {
            state.clear_visibility = None;
            state.clear_pressed = false;
            0.
        };
        let reserve_clear = default_clear && (!empty || clear_opacity > 0.);
        let start = self.leading.size();
        let end = self.trailing.as_ref().map_or_else(
            || vec2(if reserve_clear { CLEAR_WIDTH } else { 0. }, 0.),
            Adornment::size,
        );
        let field_width = layout.field_width();
        let default_style = TextStyles::of(ui).main.medium();
        let style = self.style.unwrap_or(default_style);
        let label_style = self.style.unwrap_or(TextStyle {
            font_size: 17.,
            ..default_style
        });
        let font = style.font_id(ui);
        let tint = colors.on_surface_container_high;
        let hint = if !state.expanded && empty {
            self.hint
        } else {
            ""
        };
        let label = if !hint.is_empty() && field_width > 0. {
            let dummy = Rect::from_min_size(egui::Pos2::ZERO, vec2(field_width, SEARCH_HEIGHT));
            let (_, edit, _) = geometry(dummy, start.x, end.x, rtl);
            (edit.width() > 0.).then(|| label_style.layout_galley(ui, hint, tint, edit.width()))
        } else {
            None
        };
        let height = crate::typography::platform_dp(ui, SEARCH_HEIGHT)
            .max(start.y)
            .max(end.y)
            .max(style.line_height_for(ui))
            .max(label_style.line_height_for(ui))
            .max(ui.fonts(|fonts| fonts.row_height(&font)))
            .max(label.as_ref().map_or(0., |g| g.size().y));
        let (_, row) = ui.allocate_space(vec2(layout.width, height + 2. * self.margin.y));
        let field = layout.field(row, height);
        let background = self.background.unwrap_or(colors.surface_container_high);
        if field.is_positive() {
            fill_squircle(ui.painter(), field, height * 0.5, background);
        }

        // The surrounding padding and lens can focus the editor. Neither is
        // another keyboard destination. Register the actual clear button last.
        let pad = ui.interact(
            field,
            key.with("pad"),
            Sense::click().difference(Sense::focusable_noninteractive()),
        );
        // The release can share a frame with the first keystroke or IME
        // commit. Restore focus before TextEdit reads that batch.
        if interactive && pad.clicked() {
            ui.memory_mut(|m| m.request_focus(edit_id));
        }
        let first_insert = default_clear
            && !reserve_clear
            && interactive
            && ui.memory(|m| m.has_focus(edit_id))
            && may_insert(ui);
        let (leading, edit_rect, trailing) = geometry(
            field,
            start.x,
            if first_insert { CLEAR_WIDTH } else { end.x },
            rtl,
        );
        let mut edit = ui.new_child(
            UiBuilder::new()
                .max_rect(edit_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        edit.shrink_clip_rect(edit_rect);
        if !enabled {
            edit.disable();
        }
        // Only the editable text fades during cleanup. The decorator uses
        // its own theme tint and the same measured line box as the parent.
        let decoration =
            label.map(|label| hint::paint(&edit, edit_rect, rtl, label_style, tint, label));
        let foreground = crate::text::content_color(ui);
        let visuals = edit.visuals_mut();
        visuals.selection.bg_fill = colors.primary.gamma_multiply(0.22);
        visuals.selection.stroke.color = colors.primary;
        visuals.text_cursor.stroke.color = colors.primary;
        edit.multiply_opacity(alpha);
        // Only the decoration disappears while editing. Retain the field's
        // identity in focus and value-change events throughout the session.
        let hint = hint::semantics(&edit, self.hint);
        // BasicTextField expands on a completed tap. egui selects text on
        // pointer-down, even in an empty field. Preserve the click identity
        // through release without activating search while a drag is undecided.
        let holding = !state.expanded
            && empty
            && ui.input(|i| i.pointer.primary_down())
            && !ui.memory(|m| m.has_focus(edit_id))
            && ui
                .ctx()
                .read_response(edit_id)
                .is_some_and(|r| r.is_pointer_button_down_on());
        let restore_hint = !state.expanded && !self.hint.is_empty();
        let editor_start =
            ((default_clear || restore_hint) && !empty && ui.input(|i| !i.events.is_empty()))
                .then(|| hint::next(&edit));
        let (mut response, submitted, preediting) = edit_query(
            &mut edit,
            edit_id,
            self.query,
            interactive && !holding,
            Margin::ZERO,
            font,
            |editor| {
                editor
                    // TextEdit otherwise scrolls against a 24-point minimum
                    // even when the decorator leaves a narrower text slot.
                    .desired_width(edit_rect.width())
                    .hint_text(hint)
                    .text_color(foreground)
                    .min_size(vec2(0., height))
                    .vertical_align(Align::Center)
                    .horizontal_align(if rtl { Align::Max } else { Align::Min })
            },
        );
        let mut editor_commands = editor_start.map(|start| start..hint::next(&edit));
        if finish {
            clear_value(self.query, &mut response, self.hint);
        }
        if (preediting || !self.query.is_empty())
            && let Some(commands) = decoration
        {
            hint::hide(&edit, commands);
        }
        // A press and release may arrive together. TextEdit has already
        // processed the press outside its own bounds by this point.
        if interactive && pad.clicked() && !response.has_focus() {
            response.request_focus();
        }
        // Keep the action and suggestion IDs stable on the first keystroke.
        // The editor can add text on the very frame the pointer targets Cancel.
        let (leading, trailing, clear_opacity) = if default_clear && empty && !self.query.is_empty()
        {
            let (leading, _, trailing) = geometry(field, start.x, CLEAR_WIDTH, rtl);
            // The action is immediately interactive. The first clock tick
            // after this edit starts the fade, matching an external change.
            (leading, trailing, if animate { clear_opacity } else { 1. })
        } else {
            (leading, trailing, clear_opacity)
        };
        self.leading.show(ui, leading, false, enabled, tint);
        let target = glyph(trailing, !rtl);
        let clear = if let Some(content) = self.trailing {
            ui.memory_mut(|m| m.surrender_focus(clear_id));
            content.show(ui, trailing, true, enabled, tint);
            None
        } else if !self.query.is_empty() && target.is_positive() {
            let mut button_ui = ui.new_child(
                UiBuilder::new()
                    .id_salt(key.with("clear-area"))
                    .max_rect(target),
            );
            if !enabled {
                button_ui.disable();
            }
            let button_start = (!animate && editor_commands.is_some()).then(|| hint::next(ui));
            let clear = SearchClearButton {
                content_description: "Search Cleanup",
                capture_pressed: state.clear_pressed,
            }
            .show_at(&button_ui, clear_id, target, target.center(), clear_opacity);
            // CapturedAnimatedVisibility fades the last visible icon. Retain
            // the pressed tint on dismissal without retaining the hit target.
            state.clear_pressed =
                clear.is_pointer_button_down_on() || (clear.clicked() && state.clear_pressed);
            if clear.clicked() {
                // Remove only the previous editor ink. Leading content
                // and the clear button's own exit animation stay visible.
                if let Some(commands) = editor_commands.take() {
                    hint::hide(&edit, commands);
                }
                if let Some(first) = button_start {
                    hint::hide(ui, first..hint::next(ui));
                }
                clear_value(self.query, &mut response, self.hint);
                // Compose Desktop drops editor focus on a mouse click. Keep
                // keyboard activation and touch usable for the next query.
                let mouse = clear.clicked_by(egui::PointerButton::Primary)
                    && !ui.input(|input| {
                        input.any_touches()
                            || input.events.iter().any(|e| {
                                matches!(
                                    e,
                                    egui::Event::Touch {
                                        phase: egui::TouchPhase::End,
                                        ..
                                    }
                                )
                            })
                    });
                if mouse {
                    response.surrender_focus();
                } else {
                    response.request_focus();
                }
            }
            response |= clear.clone();
            Some(clear)
        } else {
            // Keep the outside action and results on their original IDs
            // without constructing a child Ui for an absent clear button.
            ui.skip_ahead_auto_ids(1);
            ui.memory_mut(|m| m.surrender_focus(clear_id));
            if reserve_clear && animate {
                paint_clear(ui, target, state.clear_pressed, clear_opacity);
            } else {
                state.clear_pressed = false;
            }
            None
        };
        // The last character can disappear inside TextEdit or on a later
        // Clear click. Restore the collapsed label behind the caret now.
        // Only an animated clear still occupies its trailing slot.
        if restore_hint && !empty && self.query.is_empty() && (!preediting || clear.is_some()) {
            let slot = if default_clear && !animate {
                geometry(field, start.x, 0., rtl).1
            } else {
                edit_rect
            };
            if slot.is_positive() && ui.is_rect_visible(slot) {
                let label = label_style.layout_galley(ui, self.hint, tint, slot.width());
                hint::paint(ui, slot, rtl, label_style, tint, label);
                if let Some(commands) = editor_commands {
                    hint::raise_editor(ui, commands);
                }
            }
        }
        if empty != self.query.is_empty() {
            ui.ctx().request_repaint();
        }
        response.rect = row;
        response.interact_rect = field.intersect(ui.clip_rect());
        if response.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    edit_id,
                    egui::EventFilter {
                        escape: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
        } else if ui.memory(|m| m.has_focus(edit_id)) {
            // egui still writes the logically focused editor's cursor
            // while the window is inactive. Keep focus for its return.
            ui.output_mut(|o| o.ime = None);
        }
        let activated = response.clicked() || pad.clicked();
        InputRow {
            row,
            field,
            response,
            clear,
            submitted,
            activated,
        }
    }

    fn show_slots(
        ui: &mut Ui,
        row: Rect,
        state: &mut State,
        progress: f32,
        action: Option<(f32, Slot<'_>)>,
        content: Option<Slot<'_>>,
        enabled: bool,
    ) {
        let rtl = ui.layout().prefer_right_to_left();
        let width = row.width();
        let action_width = action.as_ref().map_or(0., |s| s.0.min(width));
        let outside = progress * action_width;
        if let Some((_, action)) = action {
            let x = if rtl {
                row.left() + outside - action_width
            } else {
                row.right() - outside
            };
            let bounds =
                Rect::from_min_size(egui::pos2(x, row.top()), vec2(action_width, row.height()));
            let mut slot = ui.new_child(UiBuilder::new().max_rect(bounds).layout(if rtl {
                Layout::right_to_left(Align::Center)
            } else {
                Layout::left_to_right(Align::Center)
            }));
            slot.shrink_clip_rect(row.intersect(bounds));
            if !enabled || !state.expanded || progress <= 0. {
                let opacity = slot.opacity();
                slot.disable();
                slot.set_opacity(opacity);
            }
            action(&mut slot);
        }
        if let Some(content) = content {
            let mut rect = ui.available_rect_before_wrap();
            rect.min.x = row.left();
            rect.max.x = row.right();
            rect.min.y = row.bottom();
            // ColumnScope.AnimatedVisibility expands from the bottom. Move
            // the full layout (including hit targets) behind a stationary
            // clip so the last results appear first. The zero-opacity frame
            // measures the body before the transition starts.
            let height = state.content_height;
            let mut bounds = rect;
            if progress < 1. {
                let visible = progress * height;
                bounds = rect.translate(vec2(0., visible - height));
                rect.set_height(visible);
            }
            let mut body = ui.new_child(UiBuilder::new().max_rect(bounds));
            body.multiply_opacity(progress);
            if !enabled || !state.expanded || progress <= 0. {
                let opacity = body.opacity();
                body.disable();
                body.set_opacity(opacity);
            }
            body.shrink_clip_rect(rect);
            content(&mut body);
            state.content_height = body.min_rect().height();
            if progress > 0.
                && progress < 1.
                && (state.content_height - height).abs() * ui.pixels_per_point() >= 0.5
            {
                // Results may change while typing during the transition.
                ui.ctx().request_discard("Align resized search results");
            }
            rect.set_height(progress * state.content_height);
            ui.advance_cursor_after_rect(rect);
        }
    }
}
