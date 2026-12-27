// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/TextField.kt, SearchBar.kt and SearchClearButton.kt.

//! Single-line text inputs with Miuix surfaces and native egui editing.

use ab_glyph_rasterizer::{Rasterizer, point};
use egui::{
    Align, Color32, ColorImage, CursorIcon, FontId, Id, Layout, Margin, Pos2, Rect, Response,
    RichText, Sense, TextEdit, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, Widget,
    WidgetInfo, WidgetType, emath::GuiRounding, pos2, vec2,
};

use crate::Symbol;
use crate::geometry::fill_squircle;
use crate::motion::spring;
use crate::theme::{Colors, Palette};

pub(crate) mod transform;

const HEIGHT: f32 = 44.0;
const SEARCH_HEIGHT: f32 = 45.0;
const CLEAR_DIAMETER: f32 = 20.0;
const CLEAR_START: f32 = 8.0;
const CLEAR_END: f32 = 16.0;
const CLEAR_WIDTH: f32 = CLEAR_START + CLEAR_DIAMETER + CLEAR_END;

/// A translucent search clear action with a transparent, rounded cross.
///
/// Use `ui.add(SearchClearButton::new()).clicked()` to clear a custom query.
/// The default target is 20 points square. With `ui.add_sized([44., 44.], …)`
/// the whole target responds while the glyph remains 20 points across.
#[must_use = "Add the clear button to a Ui and handle its clicked() response"]
pub struct SearchClearButton<'a> {
    content_description: &'a str,
}

impl Default for SearchClearButton<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> SearchClearButton<'a> {
    /// Creates a button with the accessibility label "Clear".
    pub const fn new() -> Self {
        Self {
            content_description: "Clear",
        }
    }

    /// Sets the accessible name of this action.
    pub fn content_description(mut self, description: &'a str) -> Self {
        self.content_description = description;
        self
    }

    pub(crate) fn show_at(
        self,
        ui: &Ui,
        id: Id,
        target: Rect,
        center: Pos2,
        opacity: f32,
    ) -> Response {
        let response = ui
            .interact(target, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                response.enabled(),
                self.content_description,
            )
        });
        let side = CLEAR_DIAMETER.min(target.width()).min(target.height());
        let icon = Rect::from_center_size(center, Vec2::splat(side));
        paint_clear(ui, icon, response.is_pointer_button_down_on(), opacity);
        if response.enabled() && response.has_focus() && side > 0.0 {
            ui.painter()
                .circle_stroke(center, side * 0.5 + 1.5, (1.0, Palette::of(ui).primary));
        }
        response
    }
}

impl Widget for SearchClearButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let size = Vec2::splat(CLEAR_DIAMETER)
            .min(ui.available_size())
            .max(Vec2::ZERO);
        let (id, rect) = ui.allocate_space(size);
        self.show_at(ui, id, rect, rect.center(), 1.0)
    }
}

fn clear_tint(tint: Color32, pressed: bool) -> Color32 {
    // The upstream alpha replaces the role's alpha. Average its straight RGB.
    let [r, g, b, _] = tint.to_srgba_unmultiplied();
    let gray = ((u16::from(r) + u16::from(g) + u16::from(b) + 1) / 3) as u8;
    Color32::from_rgba_unmultiplied(gray, gray, gray, if pressed { 102 } else { 77 })
}

fn clear_mask(side: usize) -> ColorImage {
    let mut raster = Rasterizer::new(side, side);
    let unit = side as f32 / CLEAR_DIAMETER;
    // The two outlines wind in opposite directions. Their coverage cancels
    // inside the X even over a translucent, textured or moving background.
    for turns in 0..4 {
        let p = |mut x: f32, mut y: f32| {
            for _ in 0..turns {
                (x, y) = (CLEAR_DIAMETER - y, x);
            }
            point(x * unit, y * unit)
        };
        raster.draw_cubic(
            p(20., 10.),
            p(20., 4.477_152_3),
            p(15.522_847, 0.),
            p(10., 0.),
        );
        raster.draw_quad(p(14.3, 5.98), p(14.58, 6.31), p(14.3, 6.64));
        raster.draw_line(p(14.3, 6.64), p(10.94, 10.));
        raster.draw_line(p(10.94, 10.), p(14.3, 13.36));
        raster.draw_quad(p(14.3, 13.36), p(14.58, 13.69), p(14.3, 14.02));
        raster.draw_line(p(14.3, 14.02), p(14.02, 14.3));
    }
    let mut mask = ColorImage::filled([side; 2], Color32::TRANSPARENT);
    raster.for_each_pixel(|index, coverage| {
        mask.pixels[index] = Color32::from_white_alpha((coverage * 255.).round() as u8);
    });
    mask
}

fn paint_clear(ui: &Ui, rect: Rect, pressed: bool, opacity: f32) {
    if opacity <= 0.0 || !rect.is_positive() || !ui.is_rect_visible(rect) {
        return;
    }
    let ppp = ui.painter().pixels_per_point();
    let pixels = (rect.width() * ppp).round().max(1.);
    let side = (pixels as usize).min(ui.input(|i| i.max_texture_side));
    // Keep one mask per physical size, shared by every button and both themes.
    let id = Id::new(("miuix::SearchClearButton", side));
    let texture = ui
        .data(|d| d.get_temp::<TextureHandle>(id))
        .unwrap_or_else(|| {
            let handle = ui.ctx().load_texture(
                "miuix::SearchClearButton",
                clear_mask(side),
                TextureOptions::LINEAR,
            );
            ui.data_mut(|d| d.insert_temp(id, handle.clone()));
            handle
        });
    let size = Vec2::splat(pixels / ppp);
    let origin = (rect.center() - size * 0.5).round_to_pixels(ppp);
    let tint = clear_tint(Colors::of(ui).on_surface_variant_actions, pressed);
    ui.painter().image(
        texture.id(),
        Rect::from_min_size(origin, size),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        tint.gamma_multiply(opacity),
    );
}

/// A single-line Miuix text field backed by a borrowed string.
///
/// The returned response reports edits and keyboard focus.
#[must_use = "Add the text field to a Ui with ui.add(field)"]
pub struct TextField<'a> {
    text: &'a mut String,
    hint: &'a str,
    floating_label: bool,
    width: Option<f32>,
    password: bool,
    read_only: bool,
    max_length: Option<usize>,
    accept: Option<fn(&str) -> bool>,
}

impl<'a> TextField<'a> {
    /// Creates a text field that fills the available width.
    pub fn new(text: &'a mut String) -> Self {
        Self {
            text,
            hint: "",
            floating_label: false,
            width: None,
            password: false,
            read_only: false,
            max_length: None,
            accept: None,
        }
    }

    /// Sets the placeholder shown when the string is empty.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self.floating_label = false;
        self
    }

    /// Use a label that moves above the value when the field is populated.
    /// Use [Self::hint] for a placeholder that disappears instead.
    pub fn label(mut self, label: &'a str) -> Self {
        self.hint = label;
        self.floating_label = !label.is_empty();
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

    /// Reject a complete insertion or replacement that would exceed this many
    /// UTF-16 code units. Pasting never truncates a value or deletes the
    /// selection on rejection. Programmatic changes are left untouched.
    pub fn max_length_reject(mut self, length: usize) -> Self {
        self.max_length = Some(length);
        self
    }

    /// Reject an entire insertion or paste if the predicate returns false.
    /// Deletions, cursor movement and selection are independent of this filter.
    pub fn accept_insertion(mut self, predicate: fn(&str) -> bool) -> Self {
        self.accept = Some(predicate);
        self
    }

    /// Retain focus, selection and copying, but prevent changes by the user.
    /// Password fields keep their usual clipboard restrictions.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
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
        let clear_id = id.with("clear");
        let fits_clear = search && width >= 96.0;
        let was_empty = self.text.is_empty();
        let show_clear = fits_clear && !was_empty;
        let clear_opacity = if fits_clear {
            ui.ctx()
                .animate_bool(clear_id.with("visibility"), show_clear)
        } else {
            0.0
        };
        let reserve_clear = show_clear || clear_opacity > 0.0;
        let mut edit_rect = rect;

        if show_lens {
            let center = rect.left_center() + vec2(26.0, 0.0);
            let lens = Rect::from_center_size(center, vec2(20.0, 20.0));
            Symbol::Search.paint(&painter, lens, muted);
        }

        if reserve_clear {
            edit_rect.max.x -= CLEAR_WIDTH;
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

        let inset = if self.floating_label { 16 } else { 14 };
        let margin = Margin {
            left: if show_lens { 44 } else { inset },
            right: if reserve_clear { 0 } else { inset },
            // A 16-point top margin shifts the centered value down by 8.
            top: if self.floating_label && !was_empty {
                16
            } else {
                0
            },
            bottom: 0,
        };

        let original =
            if enabled && (self.read_only || self.max_length.is_some() || self.accept.is_some()) {
                transform::filter(
                    &child,
                    edit_id,
                    self.text,
                    self.read_only,
                    self.max_length,
                    self.accept,
                )
            } else {
                None
            };
        let mut immutable;
        let buffer: &mut dyn egui::TextBuffer = if self.read_only {
            immutable = self.text.as_str();
            &mut immutable
        } else {
            self.text
        };
        let mut hint = RichText::new(self.hint).color(muted);
        if self.floating_label {
            hint = hint.font(crate::typography::TextStyle::new(17.).medium().font_id(ui));
        }
        let mut edit = TextEdit::singleline(buffer)
            .id(edit_id)
            .frame(false)
            .interactive(enabled)
            .password(self.password)
            .hint_text(hint)
            .text_color(foreground)
            .margin(margin)
            .desired_width(f32::INFINITY)
            .min_size(vec2(0.0, height))
            .vertical_align(Align::Center);
        if search {
            edit = edit.font(FontId::proportional(17.0));
        }
        let mut response = child.add(edit);
        if let Some(events) = original {
            ui.input_mut(|input| input.events = events);
        }
        if self.floating_label {
            let populated = !self.text.is_empty();
            let float = spring(ui, id.with("label"), f32::from(populated)).clamp(0., 1.);
            if was_empty == populated {
                ui.ctx().request_repaint();
            }
            if populated && !was_empty {
                let style = crate::typography::TextStyle::new(17. - 7. * float).medium();
                let area = rect.shrink2(vec2(16., 0.));
                painter.with_clip_rect(area).text(
                    area.left_center() - vec2(0., 11. * float),
                    egui::Align2::LEFT_CENTER,
                    self.hint,
                    style.font_id(ui),
                    muted,
                );
            }
        }

        // Register the action after the editor so Tab follows reading order.
        // During fade-out the old icon is decoration only.
        if search {
            if fits_clear && was_empty != self.text.is_empty() {
                // Measure again with the updated query to start the transition.
                ui.ctx().request_repaint();
            }
            let active = show_clear && !self.text.is_empty();
            if !active || !enabled {
                ui.memory_mut(|memory| memory.surrender_focus(clear_id));
            }
            let target = Rect::from_min_max(edit_rect.right_top(), rect.max);
            let center = rect.right_center() - vec2(CLEAR_END + CLEAR_DIAMETER * 0.5, 0.);
            if active {
                let clear = SearchClearButton::new()
                    .content_description("Search Cleanup")
                    .show_at(ui, clear_id, target, center, clear_opacity);
                if clear.clicked() {
                    // The native editor already reported its value for this pass.
                    response.output_event(egui::output::OutputEvent::ValueChanged(
                        WidgetInfo::text_edit(enabled, self.text.as_str(), "", self.hint),
                    ));
                    self.text.clear();
                    TextEdit::store_state(ui.ctx(), edit_id, Default::default());
                    response.mark_changed();
                    response.request_focus();
                    ui.ctx().request_repaint();
                }
                response |= clear;
            } else if reserve_clear {
                paint_clear(
                    ui,
                    Rect::from_center_size(center, Vec2::splat(CLEAR_DIAMETER)),
                    false,
                    clear_opacity,
                );
            }
        }

        response.rect = rect;
        response.interact_rect = rect.intersect(ui.clip_rect());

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
    use egui::{CentralPanel, Context, Event, Key, Modifiers, PointerButton, RawInput};

    #[test]
    fn clear_mask_punches_a_transparent_x_through_the_circle() {
        let mask = clear_mask(80);
        for (x, y) in [(0, 0), (40, 40), (28, 28), (51, 28), (51, 51), (28, 51)] {
            assert_eq!(mask[(x, y)], Color32::TRANSPARENT);
        }
        for (x, y) in [(40, 8), (8, 40), (71, 40), (40, 71)] {
            assert_eq!(mask[(x, y)], Color32::WHITE);
        }
        assert!(
            mask.pixels
                .iter()
                .any(|pixel| (1..255).contains(&pixel.a()))
        );
    }

    #[test]
    fn clear_tint_neutralizes_the_action_role_and_replaces_its_alpha() {
        let light = Colors::fixed(false).on_surface_variant_actions;
        let dark = Colors::fixed(true).on_surface_variant_actions;
        assert_eq!(clear_tint(light, false), Color32::from_black_alpha(77));
        assert_eq!(clear_tint(dark, true), Color32::from_white_alpha(102));
        let custom = Color32::from_rgb(30, 60, 180);
        assert_eq!(
            clear_tint(custom, false),
            Color32::from_rgba_unmultiplied(90, 90, 90, 77)
        );
    }

    fn press_key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn standalone_clear_supports_sizing_keyboard_and_accessible_names() {
        let ctx = Context::default();
        let label = String::from("Clear recent searches");
        for key in [None, Some(Key::Space)] {
            let input = RawInput {
                events: key.into_iter().map(press_key).collect(),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let small = ui.add(SearchClearButton::default());
                    assert_eq!(small.rect.size(), Vec2::splat(20.));
                    let large = ui.add_sized(
                        [44., 44.],
                        SearchClearButton::new().content_description(&label),
                    );
                    assert_eq!(large.rect.size(), Vec2::splat(44.));
                    if key.is_none() {
                        large.request_focus();
                    }
                    assert_eq!(large.clicked(), key.is_some());
                    let disabled = ui.add_enabled(false, SearchClearButton::new());
                    assert!(!disabled.enabled() && !disabled.clicked());
                });
            });
            if key.is_some() {
                assert!(output.platform_output.events.iter().any(|event| {
                    let info = event.widget_info();
                    info.typ == WidgetType::Button && info.label.as_deref() == Some(label.as_str())
                }));
            }
        }
    }

    #[test]
    fn tab_reaches_search_cleanup_and_enter_returns_focus_to_the_editor() {
        let ctx = Context::default();
        let mut query = "搜索".to_owned();
        for key in [None, Some(Key::Tab), Some(Key::Enter)] {
            let input = RawInput {
                events: key.into_iter().map(press_key).collect(),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let clear_id = ui.auto_id_with("clear");
                    let field = ui.add(SearchBar::new(&mut query).width(220.));
                    let clear = ctx.read_response(clear_id).unwrap();
                    assert_eq!(clear.rect.size(), vec2(44., 45.));
                    match key {
                        None => field.request_focus(),
                        Some(Key::Tab) => assert!(clear.has_focus()),
                        _ => assert!(field.changed() && field.has_focus()),
                    }
                });
            });
            if key == Some(Key::Enter) {
                assert!(output.platform_output.events.iter().any(|event| {
                    event.widget_info().label.as_deref() == Some("Search Cleanup")
                }));
                assert!(output.platform_output.events.iter().any(|event| {
                    let info = event.widget_info();
                    info.prev_text_value.as_deref() == Some("搜索")
                        && info.current_text_value.as_deref() == Some("")
                }));
            }
        }
        assert!(query.is_empty());
        search_frame(&ctx, &mut query, vec![Event::Text("next".into())]);
        assert_eq!(query, "next");
    }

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

    fn click_search(distance_from_end: f32, clears: bool) {
        let ctx = Context::default();
        let mut query = String::from("miuix");
        let (rect, _, _) = search_frame(&ctx, &mut query, vec![]);
        let pos = rect.right_center() - vec2(distance_from_end, 0.0);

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

        assert_eq!(query.is_empty(), clears);
        assert_eq!(changed, clears);
        assert!(focused);
    }

    #[test]
    fn clear_click_empties_query_and_restores_focus() {
        click_search(CLEAR_END + CLEAR_DIAMETER * 0.5, true);
    }

    #[test]
    fn trailing_padding_activates_clear_but_the_adjacent_editor_does_not() {
        click_search(CLEAR_WIDTH + 6., false);
        click_search(4., true);
    }
}
