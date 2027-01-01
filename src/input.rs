// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/TextField.kt, SearchBar.kt and SearchClearButton.kt.

//! Miuix text fields and search bars with native egui editing.

use ab_glyph_rasterizer::{Rasterizer, point};
use egui::{
    Color32, ColorImage, CursorIcon, Id, Pos2, Rect, Response, Sense, TextureHandle,
    TextureOptions, Ui, Vec2, Widget, WidgetInfo, WidgetType, emath::GuiRounding, pos2,
};

use crate::theme::{Colors, Palette};

pub(crate) mod autofill;
pub use autofill::{AutofillHighlightBrush, set_autofilled};
mod field;
pub(crate) use field::Offsets;
pub use field::{
    TextField, TextFieldColors, TextFieldLayout, TextFieldOutput, TextObfuscationMode,
};
mod preference;
pub use preference::{
    PreferenceImeAction, PreferenceKeyboardOptions, PreferenceKeyboardType,
    SecureTextFieldPreference, TextFieldPreference, TextFieldPreferenceColors,
};
mod search;
pub use search::{SearchBar, SearchBarResponse, SearchInput};
pub(crate) mod secure;
pub use secure::SecureTextField;
pub(crate) mod transform;
pub use transform::query;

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
    capture_pressed: bool,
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
            capture_pressed: false,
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
        let pressed =
            response.is_pointer_button_down_on() || (self.capture_pressed && response.clicked());
        paint_clear(ui, icon, pressed, opacity);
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, Key, Modifiers, PointerButton, RawInput, vec2};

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
                    assert_eq!(clear.rect.size(), vec2(20., 20.));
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

        let _ = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let field = ui.add(
                    TextField::new(&mut value)
                        .hint(&hint)
                        .width(180.)
                        .password(true),
                );
                assert_eq!(field.rect.width(), 180.);
                let bar = SearchBar::new(&mut value).hint(&hint).width(240.0).show(ui);
                assert_eq!(bar.response.rect.width(), 240.);
            });
        });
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
                let font = crate::typography::TextStyle::new(17.).font_id(ui);
                // Measure a real password glyph. epaint rounds the unscaled
                // font metrics to whole pixels when it lays out each row.
                let mask = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR.to_string();
                let row = ui.painter().layout_no_wrap(mask, font, Color32::WHITE);
                assert_eq!(field.rect.height(), 32. + row.size().y);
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
                let bar = SearchBar::new(query).width(220.0).show(ui);
                result = (
                    bar.field_rect,
                    bar.response.changed(),
                    bar.response.has_focus(),
                );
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
        assert_eq!(focused, !clears);
    }

    #[test]
    fn clear_click_empties_query_without_focusing_the_collapsed_editor() {
        click_search(CLEAR_END + CLEAR_DIAMETER * 0.5, true);
    }

    #[test]
    fn trailing_padding_and_adjacent_editor_focus_without_clearing() {
        click_search(CLEAR_WIDTH + 6., false);
        click_search(4., false);
    }
}
