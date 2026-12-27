// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the input metrics in basic/SearchBar.kt.

//! Single-line text inputs with Miuix surfaces and native egui editing.

use egui::{
    Align, CursorIcon, FontId, Layout, Margin, Rect, Response, RichText, Sense, Stroke, TextEdit,
    Ui, UiBuilder, Widget, vec2,
};

use crate::Symbol;
use crate::geometry::fill_squircle;
use crate::motion::spring;
use crate::theme::Palette;

const HEIGHT: f32 = 44.0;
const SEARCH_HEIGHT: f32 = 45.0;
const CLEAR_WIDTH: f32 = 40.0;

/// A single-line Miuix text field backed by a borrowed string.
///
/// The returned response reports edits and keyboard focus.
#[must_use = "Add the text field to a Ui with ui.add(field)"]
pub struct TextField<'a> {
    text: &'a mut String,
    hint: &'a str,
    width: Option<f32>,
    password: bool,
}

impl<'a> TextField<'a> {
    /// Creates a text field that fills the available width.
    pub fn new(text: &'a mut String) -> Self {
        Self {
            text,
            hint: "",
            width: None,
            password: false,
        }
    }

    /// Sets the placeholder shown when the string is empty.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    /// Sets the desired outer width in logical points.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Enables or disables password masking and egui's password protections.
    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    fn show(self, ui: &mut Ui, search: bool) -> Response {
        let palette = Palette::of(ui);
        let enabled = ui.is_enabled();
        let available = ui.available_width();
        let width = self.width.unwrap_or(available).min(available).max(0.0);
        let height = if search { SEARCH_HEIGHT } else { HEIGHT };
        let (id, rect) = ui.allocate_space(vec2(width, height));
        let edit_id = id.with("edit");

        if !enabled {
            ui.memory_mut(|memory| memory.surrender_focus(edit_id));
        }

        let focused = enabled && ui.memory(|memory| memory.has_focus(edit_id));
        let focus = spring(ui, id.with("focus"), if focused { 1.0 } else { 0.0 }).clamp(0.0, 1.0);

        let radius = if search { height * 0.5 } else { 13.0 };
        let background = if !enabled {
            palette.disabled
        } else if search && !palette.dark {
            palette.surface_container_highest
        } else {
            palette.surface
        };
        let foreground = if enabled {
            palette.on_surface
        } else {
            palette.disabled_text
        };
        let muted = if !enabled {
            palette.disabled_text
        } else if search {
            palette.on_surface_container_high
        } else {
            palette.foreground_variant
        };

        let painter = ui.painter().with_clip_rect(rect);
        let border = if !enabled {
            0.0
        } else if search {
            2.0 * focus
        } else {
            1.0 + focus
        };

        if border > 0.0 {
            fill_squircle(&painter, rect, radius, palette.outline);
            if focus > 0.0 {
                fill_squircle(
                    &painter,
                    rect,
                    radius,
                    palette.primary.gamma_multiply(focus),
                );
            }
        }

        fill_squircle(&painter, rect.shrink(border), radius - border, background);

        let show_lens = search && width >= 72.0;
        let show_clear = search && !self.text.is_empty() && width >= 96.0;
        let mut edit_rect = rect;

        if show_lens {
            let center = rect.left_center() + vec2(26.0, 0.0);
            let lens = Rect::from_center_size(center, vec2(20.0, 20.0));
            Symbol::Search.paint(&painter, lens, muted);
        }

        let clear = if show_clear {
            edit_rect.max.x -= CLEAR_WIDTH;
            let clear_rect = Rect::from_min_max(edit_rect.right_top(), rect.max);
            let response = ui
                .interact(clear_rect, id.with("clear"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);

            let center = clear_rect.center() - vec2(2.0, 0.0);
            let color = if enabled && response.hovered() {
                palette.primary
            } else {
                muted
            };

            painter.circle_filled(center, 8.0, color);
            let stroke = Stroke::new(1.6_f32, background);
            for delta in [vec2(3.0, 3.0), vec2(3.0, -3.0)] {
                painter.line_segment([center - delta, center + delta], stroke);
            }

            Some(response)
        } else {
            None
        };

        let cleared = enabled && clear.as_ref().is_some_and(Response::clicked);
        if cleared {
            self.text.clear();
        }

        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(edit_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(ui.clip_rect().intersect(edit_rect));

        {
            let visuals = child.visuals_mut();
            visuals.selection.bg_fill = palette.primary.gamma_multiply(0.22);
            visuals.selection.stroke.color = palette.primary;
            visuals.text_cursor.stroke.color = palette.primary;
        }

        let margin = Margin {
            left: if show_lens { 44 } else { 14 },
            right: if show_clear { 0 } else { 14 },
            top: 0,
            bottom: 0,
        };

        let mut edit = TextEdit::singleline(self.text)
            .id(edit_id)
            .frame(false)
            .interactive(enabled)
            .password(self.password)
            .hint_text(RichText::new(self.hint).color(muted))
            .text_color(foreground)
            .margin(margin)
            .desired_width(f32::INFINITY)
            .min_size(vec2(0.0, height))
            .vertical_align(Align::Center);
        if search {
            edit = edit.font(FontId::proportional(17.0));
        }
        let mut response = child.add(edit);

        if let Some(clear) = clear {
            response |= clear;
        }

        response.rect = rect;
        response.interact_rect = rect.intersect(ui.clip_rect());

        if cleared {
            response.mark_changed();
            response.request_focus();
            ui.ctx().request_repaint();
        }

        response
    }
}

impl Widget for TextField<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui, false)
    }
}

/// A rounded Miuix search input with a drawn lens and clear button.
///
/// Clearing the query reports a change and restores keyboard focus.
#[must_use = "Add the search bar to a Ui with ui.add(search_bar)"]
pub struct SearchBar<'a>(TextField<'a>);

impl<'a> SearchBar<'a> {
    /// Creates a search bar that fills the available width.
    pub fn new(text: &'a mut String) -> Self {
        Self(TextField::new(text))
    }

    /// Sets the placeholder shown when the query is empty.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.0 = self.0.hint(hint);
        self
    }

    /// Sets the desired outer width in logical points.
    pub fn width(mut self, width: f32) -> Self {
        self.0 = self.0.width(width);
        self
    }
}

impl Widget for SearchBar<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.0.show(ui, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, Modifiers, PointerButton, RawInput};

    #[test]
    fn builders_accept_borrowed_hints() {
        let hint = String::from("Account");
        let mut value = String::new();

        let field = TextField::new(&mut value)
            .hint(&hint)
            .width(180.0)
            .password(true);
        assert_eq!(field.hint, "Account");
        assert_eq!(field.width, Some(180.0));
        assert!(field.password);

        let search = SearchBar::new(&mut value).hint(&hint).width(240.0);
        assert_eq!(search.0.hint, "Account");
        assert_eq!(search.0.width, Some(240.0));
        assert!(!search.0.password);
    }

    #[test]
    fn widgets_preserve_text_and_respect_disabled_state() {
        let mut value = String::from("private");
        let mut query = String::from("搜索");

        let _ = Context::default().run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let field = ui.add(TextField::new(&mut value).width(180.0).password(true));
                let search = ui.add_enabled(false, SearchBar::new(&mut query).width(210.0));

                assert_eq!(field.rect.width(), 180.0);
                assert_eq!(field.rect.height(), 44.0);
                assert_eq!(search.rect.width(), 210.0);
                assert_eq!(search.rect.height(), 45.0);
                assert!(!search.enabled());
                assert_ne!(field.id, search.id);
            });
        });

        assert_eq!(value, "private");
        assert_eq!(query, "搜索");
    }

    fn search_frame(ctx: &Context, query: &mut String, events: Vec<Event>) -> (Rect, bool, bool) {
        let mut result = (Rect::NOTHING, false, false);
        let input = RawInput {
            events,
            ..Default::default()
        };

        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let response = ui.add(SearchBar::new(query).width(220.0));
                result = (response.rect, response.changed(), response.has_focus());
            });
        });

        result
    }

    #[test]
    fn clear_click_empties_query_and_restores_focus() {
        let ctx = Context::default();
        let mut query = String::from("miuix");
        let (rect, _, _) = search_frame(&ctx, &mut query, vec![]);
        let pos = rect.right_center() - vec2(CLEAR_WIDTH * 0.5, 0.0);

        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };

        search_frame(
            &ctx,
            &mut query,
            vec![Event::PointerMoved(pos), button(true)],
        );
        let (_, changed, focused) = search_frame(&ctx, &mut query, vec![button(false)]);

        assert!(query.is_empty());
        assert!(changed);
        assert!(focused);
    }
}
