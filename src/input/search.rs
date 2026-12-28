// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/SearchBar.kt.

use super::{
    CLEAR_DIAMETER, CLEAR_END, CLEAR_WIDTH, SEARCH_HEIGHT, SearchClearButton, paint_clear,
};
use crate::{
    Colors, SearchEscape, Symbol,
    geometry::fill_squircle,
    typography::{TextStyle, TextStyles},
};
use egui::{
    Align, Color32, Event, Id, ImeEvent, Key, Layout, Margin, Modifiers, PointerButton, Popup,
    Rect, Response, Sense, TextEdit, Ui, UiBuilder, Vec2, Widget, WidgetInfo, vec2,
};

#[cfg(test)]
mod tests;

/// Result of drawing a [SearchBar]. The response belongs to the text editor,
/// so focus requests and change notifications work like a normal text field.
pub struct SearchBarResponse {
    pub response: Response,
    /// The actual capsule, excluding the wrapper margins and outside action.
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
            outside: None,
            content: None,
        }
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
    composing: bool,
    closing: Option<f64>,
    escape: SearchEscape,
    content_height: f32,
}

// Animatable<Float>.animateTo uses a critically damped spring with the
// default medium stiffness (1500), starting from rest for this fade.
fn exit_alpha(elapsed: f64, animate: bool) -> f32 {
    if elapsed < 0.1 {
        return 1.;
    }
    if !animate {
        return 0.;
    }
    let t = (elapsed as f32 - 0.1) * 1500_f32.sqrt();
    let alpha = (1. + t) * (-t).exp();
    if alpha < 0.01 { 0. } else { alpha }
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

    fn back(&mut self, ui: &Ui, enabled: bool) -> bool {
        let active = self.expanded
            && enabled
            && ui.memory(|m| m.top_modal_layer().is_none_or(|l| l == ui.layer_id()))
            && !Popup::is_any_open(ui.ctx());
        self.escape.released(ui.ctx(), active)
            || (active
                && ui.input_mut(|i| {
                    i.focused
                        && (i.consume_key(Modifiers::NONE, Key::BrowserBack)
                            || i.pointer.button_pressed(PointerButton::Extra1))
                }))
    }

    // IME confirmation and the following Enter can arrive in one batch.
    // Neither that Enter nor one activating a focused clear button submits.
    fn composing(&mut self, ui: &Ui, focused: bool) -> bool {
        if !focused {
            self.composing = false;
            return false;
        }
        let mut composing = self.composing;
        ui.input(|i| {
            for event in &i.events {
                match event {
                    Event::Ime(ImeEvent::Preedit(text)) => self.composing = !text.is_empty(),
                    Event::Ime(ImeEvent::Commit(_) | ImeEvent::Disabled) => self.composing = false,
                    _ => {}
                }
                composing |= self.composing || matches!(event, Event::Ime(ImeEvent::Commit(_)));
            }
        });
        composing
    }
}

// Keep the two glyphs for as long as possible before shrinking them. Split
// spare room proportionally between the 16 and 8 point paddings.
fn geometry(field: Rect, reserve_clear: bool, rtl: bool) -> (Rect, Rect, Rect) {
    let width = field.width();
    let count = if reserve_clear { 2. } else { 1. };
    let slot = CLEAR_WIDTH.min(width / count);
    let size = slot.min(CLEAR_DIAMETER);
    let outer = (slot - size) * CLEAR_END / (CLEAR_WIDTH - CLEAR_DIAMETER);
    let glyph = |right: bool| {
        let offset = outer + size * 0.5;
        let x = if right {
            field.right() - offset
        } else {
            field.left() + offset
        };
        Rect::from_center_size(egui::pos2(x, field.center().y), Vec2::splat(size))
    };
    let mut edit = field;
    let end = if reserve_clear { slot } else { 0. };
    edit.min.x += if rtl { end } else { slot };
    edit.max.x = (edit.max.x - if rtl { slot } else { end }).max(edit.min.x);
    (glyph(rtl), edit, glyph(!rtl))
}

fn clear_value(query: &mut String, response: &mut Response, hint: &str) {
    if !query.is_empty() {
        response.output_event(egui::output::OutputEvent::ValueChanged(
            WidgetInfo::text_edit(response.enabled(), query.as_str(), "", hint),
        ));
        query.clear();
        response.mark_changed();
    }
    TextEdit::store_state(&response.ctx, response.id, Default::default());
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

    fn show_inner(self, ui: &mut Ui, key: Id, edit_id: Id, clear_id: Id) -> SearchBarResponse {
        // Leaving composition cancels the delayed clear. A later bar at the
        // same layout position may be editing a different hoisted value.
        let frame = ui.ctx().cumulative_frame_nr();
        let previous = ui
            .data(|d| d.get_temp::<State>(key))
            .filter(|state| frame.wrapping_sub(state.frame) <= 1);
        let mut state = previous.unwrap_or_default();
        state.frame = frame;
        let enabled = self.enabled && ui.is_enabled();
        let animate = ui.style().animation_time > 0. && previous.is_some();
        let now = ui.input(|i| i.time);
        let focused = ui.memory(|m| m.has_focus(edit_id));
        if let Some(expanded) = self.expanded {
            state.transition(expanded, focused, now);
        }
        if !enabled {
            ui.memory_mut(|m| {
                m.surrender_focus(edit_id);
                m.surrender_focus(clear_id);
            });
            state.focus_pending = state.expanded;
            state.closing = None;
        } else if state.focus_pending && !ui.is_sizing_pass() {
            ui.memory_mut(|m| m.request_focus(edit_id));
            state.focus_pending = false;
        }
        let back = state.back(ui, enabled);
        let composing = state.composing(ui, ui.memory(|m| m.has_focus(edit_id)));
        let empty = self.query.is_empty();
        let (alpha, finish) = state.cleanup(ui, now, empty);
        if finish {
            ui.memory_mut(|m| m.surrender_focus(edit_id));
        }

        let colors = Colors::of(ui);
        let rtl = ui.layout().prefer_right_to_left();
        let ctx = ui.ctx().clone();
        let fade = |id: Id, show: bool| {
            ctx.animate_bool_with_time(id, show, if animate { 0.22 } else { 0. })
        };
        let progress = fade(key.with("visibility"), state.expanded);
        let clear_opacity = fade(clear_id.with("visibility"), !empty);
        let reserve_clear = !empty || clear_opacity > 0.;
        let width = self
            .width
            .unwrap_or(ui.available_width())
            .min(ui.available_width())
            .max(0.);
        let action_width = self.outside.as_ref().map_or(0., |s| s.0.min(width));
        let outside = progress * action_width;
        let margin = self.margin.x.min((width - outside) * 0.5);
        let field_width = (width - margin * 2. - outside).max(0.);
        let default_style = TextStyles::of(ui).main.medium();
        let style = self.style.unwrap_or(default_style);
        let label_style = self.style.unwrap_or(TextStyle {
            font_size: 17.,
            ..default_style
        });
        let font = style.font_id(ui);
        let label_font = label_style.font_id(ui);
        let tint = colors.on_surface_container_high;
        let hint = if !state.expanded && empty {
            self.hint
        } else {
            ""
        };
        let label = (!hint.is_empty() && field_width > 0.).then(|| {
            let dummy = Rect::from_min_size(egui::Pos2::ZERO, vec2(field_width, SEARCH_HEIGHT));
            let (_, edit, _) = geometry(dummy, reserve_clear, rtl);
            ui.painter().layout(
                hint.to_owned(),
                label_font.clone(),
                tint,
                edit.width().max(1.),
            )
        });
        let height = crate::typography::platform_dp(ui, SEARCH_HEIGHT)
            .max(style.line_height_for(ui))
            .max(label_style.line_height_for(ui))
            .max(ui.fonts(|fonts| fonts.row_height(&font)))
            .max(label.as_ref().map_or(0., |g| g.size().y));
        let (_, row) = ui.allocate_space(vec2(width, height + 2. * self.margin.y));
        let field = Rect::from_min_size(
            row.min + vec2(margin + if rtl { outside } else { 0. }, self.margin.y),
            vec2(field_width, height),
        );
        let (lens, edit_rect, target) = geometry(field, reserve_clear, rtl);
        let background = self.background.unwrap_or(colors.surface_container_high);
        if field.is_positive() {
            fill_squircle(ui.painter(), field, height * 0.5, background);
            Symbol::Search.paint(ui.painter(), lens, tint);
        }

        // The surrounding padding and lens can focus the editor. Neither is
        // another keyboard destination. Register the actual clear button last.
        let pad = ui.interact(
            field,
            key.with("pad"),
            Sense::click().difference(Sense::focusable_noninteractive()),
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
        let wrapped = label.filter(|galley| galley.rows.len() > 1);
        let foreground = ui
            .visuals()
            .override_text_color
            .unwrap_or(colors.on_surface);
        let visuals = edit.visuals_mut();
        visuals.selection.bg_fill = colors.primary.gamma_multiply(0.22);
        visuals.selection.stroke.color = colors.primary;
        visuals.text_cursor.stroke.color = colors.primary;
        edit.multiply_opacity(alpha);
        let mut response = edit.add(
            TextEdit::singleline(self.query)
                .id(edit_id)
                .frame(false)
                .hint_text(
                    egui::RichText::new(if wrapped.is_some() { "" } else { hint })
                        .font(label_font)
                        .color(tint),
                )
                .font(font)
                .text_color(foreground)
                .interactive(enabled)
                .margin(Margin::ZERO)
                .min_size(vec2(0., height))
                .desired_width(f32::INFINITY)
                .vertical_align(Align::Center)
                .horizontal_align(if rtl { Align::Max } else { Align::Min })
                .return_key(None),
        );
        if self.query.is_empty()
            && let Some(label) = wrapped
        {
            let align = if rtl {
                egui::Align2::RIGHT_CENTER
            } else {
                egui::Align2::LEFT_CENTER
            };
            let pos = align.align_size_within_rect(label.size(), edit_rect).min;
            edit.painter().galley(pos, label, tint);
        }
        if finish {
            clear_value(self.query, &mut response, self.hint);
        }
        // A press and release may arrive together. TextEdit has already
        // processed the press outside its own bounds by this point.
        if enabled && pad.clicked() {
            response.request_focus();
        }
        let submitted = enabled
            && !composing
            && response.has_focus()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        // Keep the action and suggestion IDs stable on the first keystroke.
        // The editor can add text on the very frame the pointer targets Cancel.
        let (target, clear_opacity) = if empty && !self.query.is_empty() {
            (
                geometry(field, true, rtl).2,
                fade(clear_id.with("visibility"), true),
            )
        } else {
            (target, clear_opacity)
        };
        let mut button_ui = ui.new_child(
            UiBuilder::new()
                .id_salt(key.with("clear-area"))
                .max_rect(target),
        );
        let clear = if !self.query.is_empty() && target.is_positive() {
            if !enabled {
                button_ui.disable();
            }
            let clear = SearchClearButton::new()
                .content_description("Search Cleanup")
                .show_at(&button_ui, clear_id, target, target.center(), clear_opacity);
            if clear.clicked() {
                clear_value(self.query, &mut response, self.hint);
                state.composing = false;
                response.request_focus();
            }
            response |= clear.clone();
            Some(clear)
        } else {
            ui.memory_mut(|m| m.surrender_focus(clear_id));
            if reserve_clear {
                paint_clear(ui, target, false, clear_opacity);
            }
            None
        };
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
        }
        let request = if back {
            Some(false)
        } else if enabled
            && !state.expanded
            && response.has_focus()
            && (!state.had_focus || response.clicked() || pad.clicked())
        {
            Some(true)
        } else {
            None
        };
        if self.expanded.is_none()
            && let Some(next) = request
        {
            state.transition(next, response.has_focus() || state.had_focus, now);
            state.focus_pending = false;
            ui.ctx().request_repaint();
        }
        state.had_focus = response.has_focus();
        if progress > 0. {
            self.show_slots(ui, row, &mut state, progress);
        }
        ui.data_mut(|d| d.insert_temp(key, state));
        SearchBarResponse {
            response,
            field_rect: field,
            clear,
            expanded: state.expanded,
            expanded_change: request,
            submitted,
        }
    }

    fn show_slots(self, ui: &mut Ui, row: Rect, state: &mut State, progress: f32) {
        let rtl = ui.layout().prefer_right_to_left();
        let width = row.width();
        let action_width = self.outside.as_ref().map_or(0., |s| s.0.min(width));
        let outside = progress * action_width;
        if let Some((_, action)) = self.outside {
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
            if !state.expanded {
                let opacity = slot.opacity();
                slot.disable();
                slot.set_opacity(opacity);
            }
            action(&mut slot);
        }
        if let Some(content) = self.content {
            let mut rect = ui.available_rect_before_wrap();
            rect.min.x = row.left();
            rect.max.x = row.right();
            rect.min.y = row.bottom();
            let mut body = ui.new_child(UiBuilder::new().max_rect(rect));
            body.multiply_opacity(progress);
            if !state.expanded {
                let opacity = body.opacity();
                body.disable();
                body.set_opacity(opacity);
            }
            if progress < 1. {
                rect.set_height(progress * state.content_height);
            }
            body.shrink_clip_rect(rect);
            content(&mut body);
            state.content_height = body.min_rect().height();
            rect.set_height(progress * state.content_height);
            ui.advance_cursor_after_rect(rect);
        }
    }
}
