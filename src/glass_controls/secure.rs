// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of GlassSecureTextField.kt (Apache-2.0).

use super::GlassTextField;
use crate::{TextFieldColors, TextObfuscationMode, input::secure::SecureKeyboard};
use egui::{Color32, Response, TextureId, Ui, Widget};

/// A single-line password editor with the translucent fill and label colors
/// of [GlassTextField]. The caller owns the password and should keep it out
/// of persisted UI state. Copy and Cut stay disabled while the text is visible.
///
/// ```
/// # fn form(ui: &mut egui::Ui, password: &mut String, visible: &mut bool) {
/// use miuix::{GlassSecureTextField, TextObfuscationMode};
/// let mode = if *visible {
///     TextObfuscationMode::Visible
/// } else {
///     TextObfuscationMode::System
/// };
/// ui.add(GlassSecureTextField::new(password)
///     .hint("Password")
///     .text_obfuscation_mode(mode)
///     .trailing_content(|ui| {
///         if ui.button(if *visible { "Hide" } else { "Show" }).clicked() {
///             *visible = !*visible;
///         }
///     }));
/// # }
/// ```
#[must_use = "Add the glass password field with ui.add(...)"]
pub struct GlassSecureTextField<'a> {
    field: GlassTextField<'a>,
    keyboard: SecureKeyboard,
}

impl<'a> GlassSecureTextField<'a> {
    pub const CORNER_RADIUS: f32 = GlassTextField::CORNER_RADIUS;
    pub const INSIDE_MARGIN: [i8; 2] = GlassTextField::INSIDE_MARGIN;
    pub const OBFUSCATION_CHARACTER: char = crate::TextField::OBFUSCATION_CHARACTER;

    pub fn new(text: &'a mut String) -> Self {
        Self {
            field: GlassTextField::new(text).text_obfuscation_mode(TextObfuscationMode::System),
            keyboard: SecureKeyboard::default(),
        }
    }

    crate::input::secure::secure_field_methods!();

    /// Draw a prefiltered full-screen backdrop under the tonal fill.
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.field = self.field.backdrop_texture(texture);
        self
    }

    /// Override all three decoration colors. The default cursor follows
    /// the border unless [Self::cursor_color] is supplied.
    pub fn colors(self, colors: TextFieldColors) -> Self {
        self.background_color(colors.background_color)
            .label_color(colors.label_color)
            .border_color(colors.border_color)
    }

    pub fn background_color(mut self, color: Color32) -> Self {
        self.field = self.field.background_color(color);
        self
    }

    pub fn label_color(mut self, color: Color32) -> Self {
        self.field = self.field.label_color(color);
        self
    }

    pub fn border_color(mut self, color: Color32) -> Self {
        self.field = self.field.border_color(color);
        self
    }
}

impl Widget for GlassSecureTextField<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        crate::input::secure::secure_field_ui!(self, ui)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Colors, PreferenceImeAction, PreferenceKeyboardOptions, PreferenceKeyboardType};
    use egui::{
        CentralPanel, Context, Event, Frame, FullOutput, Id, OutputCommand, Pos2, RawInput, Rect,
        Sense, Shape, ViewportId,
        epaint::Primitive,
        text::{CCursor, CCursorRange},
        text_edit::TextEditState,
        vec2,
    };

    fn frame(
        ctx: &Context,
        events: Vec<Event>,
        mut draw: impl FnMut(&mut Ui) -> Response,
    ) -> (Response, FullOutput) {
        let mut response = None;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 360.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    response = Some(draw(ui));
                });
            },
        );
        (response.unwrap(), output)
    }

    fn text_color(output: &FullOutput, value: &str) -> Option<Color32> {
        output.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == value => {
                Some(t.galley.job.sections[0].format.color)
            }
            _ => None,
        })
    }

    #[test]
    fn system_mask_uses_the_glass_fill_floating_label_and_backdrop() {
        let texture = TextureId::User(19);
        for dark in [false, true] {
            let ctx = Context::default();
            let colors = Colors::fixed(dark);
            colors.apply(&ctx);
            let mut password = "A😀B".to_owned();
            let (_, output) = frame(&ctx, vec![], |ui| {
                ui.add(
                    GlassSecureTextField::new(&mut password)
                        .label("Password")
                        .backdrop_texture(texture),
                )
            });
            let tone = colors.on_background.to_opaque();
            let fill = tone.gamma_multiply_u8(if dark { 26 } else { 24 });
            let label = tone.gamma_multiply(if dark { 0.5 } else { 0.45 });
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Path(p) if p.fill == fill))
            );
            assert_eq!(text_color(&output, "Password"), Some(label));
            assert_eq!(text_color(&output, &password), None);
            assert!(text_color(&output, "•••").is_some());
            let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
            assert!(
                jobs.iter()
                    .any(|j| matches!(&j.primitive, Primitive::Mesh(m) if m.texture_id == texture))
            );
        }
    }

    #[test]
    fn placeholder_disappears_on_transformed_paste_between_slots() {
        let ctx = Context::default();
        let mut password = String::new();
        let colors = TextFieldColors {
            background_color: Color32::from_black_alpha(16),
            label_color: Color32::from_rgb(70, 80, 90),
            border_color: Color32::from_rgb(10, 20, 30),
        };
        let mut run = |events| {
            let mut layout = None;
            let (response, output) = frame(&ctx, events, |ui| {
                ui.add(
                    GlassSecureTextField::new(&mut password)
                        .width(180.)
                        .label("Passcode")
                        .use_label_as_placeholder(true)
                        .colors(colors)
                        .leading_content(|ui| {
                            ui.allocate_exact_size(vec2(32., 24.), Sense::hover());
                        })
                        .trailing_content(|ui| {
                            ui.allocate_exact_size(vec2(40., 24.), Sense::click());
                        })
                        .input_transformation(str::to_uppercase)
                        .text_obfuscation_character('*')
                        .on_text_layout(|l| layout = Some(l)),
                )
            });
            (response, output, layout.unwrap())
        };
        let (empty, output, _) = run(vec![]);
        assert_eq!(text_color(&output, "Passcode"), Some(colors.label_color));
        assert!(
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Path(p) if p.fill == colors.background_color))
        );
        empty.request_focus();
        let (edited, output, layout) = run(vec![Event::Paste("a\nb".into())]);
        assert!(edited.changed());
        assert_eq!(password, "A B");
        assert_eq!(text_color(&output, "Passcode"), None);
        assert_eq!(layout.galley.text(), "***");
        assert_eq!(layout.galley.rows.len(), 1);
        assert_eq!(layout.text_clip_rect.left(), edited.rect.left() + 32.);
        assert_eq!(layout.text_clip_rect.right(), edited.rect.right() - 40.);
    }

    #[test]
    fn visible_mode_preserves_password_keyboard_and_blocks_cut_and_copy() {
        let ctx = Context::default();
        let id = Id::new("glass-password");
        let mut password = "秘密".to_owned();
        let mut state = TextEditState::default();
        let range = CCursorRange::two(CCursor::new(0), CCursor::new(2));
        state.cursor.set_char_range(Some(range));
        let mut run = |events, mode, read_only| {
            frame(&ctx, events, |ui| {
                ui.add(
                    GlassSecureTextField::new(&mut password)
                        .id(id)
                        .state(&mut state)
                        .read_only(read_only)
                        .keyboard_options(PreferenceKeyboardOptions {
                            ime_action: PreferenceImeAction::Next,
                            ..Default::default()
                        })
                        .text_obfuscation_mode(mode),
                )
            })
        };
        run(vec![], TextObfuscationMode::Hidden, false)
            .0
            .request_focus();
        let (response, output) = run(
            vec![Event::Copy, Event::Cut],
            TextObfuscationMode::Visible,
            false,
        );
        assert_eq!(response.id, id);
        assert!(response.has_focus() && !response.changed());
        assert!(text_color(&output, "秘密").is_some());
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c, OutputCommand::CopyText(_)))
        );
        let hints = || PreferenceKeyboardOptions::after_run(&ctx, ViewportId::ROOT);
        let keyboard = hints().unwrap();
        assert_eq!(keyboard.keyboard_type, PreferenceKeyboardType::Password);
        assert_eq!(keyboard.ime_action, PreferenceImeAction::Next);
        assert!(!keyboard.auto_correct_enabled());
        let (_, hidden) = run(
            vec![Event::Text("x".into())],
            TextObfuscationMode::Hidden,
            true,
        );
        assert!(text_color(&hidden, "••").is_some());
        assert_eq!(hints(), None);
        assert_eq!(password, "秘密");
        assert_eq!(state.cursor.char_range(), Some(range));
    }
}
