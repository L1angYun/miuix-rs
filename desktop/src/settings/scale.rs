// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ThemeSettingsPage.kt, DensityScalePreference and DensityScaleDialog.

use egui::{
    Context, Id, Key, Modifiers, PointerButton, TextEdit,
    text::{CCursor, CCursorRange},
};
use miuix::{GlassDialog, GlassDialogButton, GlassTextField};

pub(super) const POINTS: &[f32] = &[80., 90., 100., 110.];

// Kotlin checks each UTF-16 Char with isDigit(), not isNumeric(). Each
// BMP decimal digit block starts with zero and contains ten code points.
pub(crate) fn digit(c: char) -> Option<u16> {
    const ZERO: &[u16] = &[
        0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66,
        0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
        0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0,
        0xff10,
    ];
    let n = u16::try_from(c as u32).ok()?;
    let block = ZERO.partition_point(|&z| z <= n).checked_sub(1)?;
    let value = n - ZERO[block];
    (value < 10).then_some(value)
}

fn digits(text: &str) -> bool {
    text.chars().all(|ch| digit(ch).is_some())
}

fn percent(text: &str, current: f32) -> f32 {
    let value = if text.is_empty() {
        None
    } else {
        text.chars()
            .try_fold(0u16, |n, c| n.checked_mul(10)?.checked_add(digit(c)?))
    };
    value
        .map(f32::from)
        .unwrap_or(current)
        .round()
        .clamp(80., 110.)
}

pub(super) struct ScaleDialog {
    text: String,
    open: bool,
    focus: bool,
}

impl ScaleDialog {
    pub fn new(current: f32) -> Self {
        Self {
            text: format!("{:.0}", current.round()),
            open: true,
            focus: true,
        }
    }

    pub fn show(&mut self, ctx: &Context, scale: &mut f32, blur: bool) -> bool {
        let mut dialog = GlassDialog::new("Global Scale")
            .id(Id::new("settings.global.scale"))
            .summary("Adjust overall UI density scale");
        if blur {
            dialog = dialog
                .backdrop_texture(crate::gpu::OVERLAY_GLASS)
                .capture_backdrop(crate::gpu::dialog_backdrop);
        }
        let active = self.open;
        let response = dialog.show(ctx, &mut self.open, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            // Keep the desktop Enter shortcut on the editor's action path.
            // A key confirming an IME candidate must not confirm the dialog.
            let mut enter = false;
            let edit = ui.add(
                GlassTextField::new(&mut self.text)
                    .single_line(true)
                    .suffix("%")
                    .max_length_reject(3)
                    .accept_edit(|_, _, next, _| digits(next))
                    .done(true)
                    .on_keyboard_action(|| enter = true),
            );
            if active && self.focus && ui.is_enabled() && !ui.is_sizing_pass() {
                edit.request_focus();
                if let Some(mut state) = TextEdit::load_state(ctx, edit.id) {
                    state
                        .cursor
                        .set_char_range(Some(CCursorRange::one(CCursor::new(
                            self.text.chars().count(),
                        ))));
                    state.store(ctx, edit.id);
                }
                self.focus = false;
            }
            let back = active
                && ui.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::BrowserBack)
                        || i.pointer.button_pressed(PointerButton::Extra1)
                });
            ui.add_space(12.);
            ui.spacing_mut().item_spacing.x = 8.;
            ui.horizontal(|ui| {
                let width = ((ui.available_width() - 8.) * 0.5).max(1.);
                let cancel = ui.add(GlassDialogButton::new("Cancel").width(width));
                let confirm = ui.add(GlassDialogButton::new("Confirm").primary().width(width));
                if cancel.clicked() || back {
                    ui.close();
                } else if active && (confirm.clicked() || enter) {
                    *scale = percent(&self.text, *scale);
                    ui.close();
                }
            });
        });
        response.finished
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &Context, dialog: &mut ScaleDialog, value: &mut f32, events: Vec<egui::Event>) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400., 820.),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            dialog.show(ctx, value, true);
        });
    }

    fn key(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            modifiers: Modifiers::NONE,
            pressed: true,
            repeat: false,
        }
    }

    #[test]
    fn paste_rejects_invalid_batches_keeps_selection_and_commits_only_on_confirm() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut dialog = ScaleDialog::new(100.);
        let mut value = 100.;
        for _ in 0..3 {
            frame(&ctx, &mut dialog, &mut value, vec![]);
        }
        let id = ctx
            .memory(|m| m.focused())
            .expect("scale input receives focus");
        let mut state = TextEdit::load_state(&ctx, id).expect("focused editor");
        let range = CCursorRange::two(CCursor::new(0), CCursor::new(3));
        state.cursor.set_char_range(Some(range));
        state.store(&ctx, id);
        for rejected in ["1x9", "1234", "95%", "1\n2", "🐈"] {
            frame(
                &ctx,
                &mut dialog,
                &mut value,
                vec![egui::Event::Paste(rejected.into())],
            );
            assert_eq!(dialog.text, "100");
            assert_eq!(
                TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(),
                Some(range)
            );
            assert_eq!(ctx.memory(|m| m.focused()), Some(id));
        }
        frame(
            &ctx,
            &mut dialog,
            &mut value,
            vec![egui::Event::Paste("１２３".into())],
        );
        assert_eq!(dialog.text, "１２３");
        assert_eq!(value, 100.);
        frame(&ctx, &mut dialog, &mut value, vec![key(Key::Enter)]);
        assert!(!dialog.open);
        assert_eq!(value, 110.);
    }

    #[test]
    fn confirming_an_ime_candidate_never_confirms_the_scale_dialog() {
        use egui::{Event, ImeEvent};

        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut dialog = ScaleDialog::new(100.);
        let mut value = 100.;
        for _ in 0..3 {
            frame(&ctx, &mut dialog, &mut value, vec![]);
        }
        let id = ctx.memory(|m| m.focused()).unwrap();
        let mut state = TextEdit::load_state(&ctx, id).unwrap();
        let range = CCursorRange::two(CCursor::new(3), CCursor::new(0));
        state.cursor.set_char_range(Some(range));
        state.store(&ctx, id);
        for candidate in ["九五", "１２３４", "９５"] {
            frame(
                &ctx,
                &mut dialog,
                &mut value,
                vec![Event::Ime(ImeEvent::Preedit("jiuwu".into()))],
            );
            assert_eq!(dialog.text, "100");
            let mut release = key(Key::Enter);
            if let Event::Key { pressed, .. } = &mut release {
                *pressed = false;
            }
            frame(
                &ctx,
                &mut dialog,
                &mut value,
                vec![
                    Event::Ime(ImeEvent::Commit(candidate.into())),
                    key(Key::Enter),
                    release,
                ],
            );
            assert!(dialog.open && ctx.memory(|m| m.has_focus(id)));
            assert_eq!(value, 100.);
            if candidate != "９５" {
                assert_eq!(dialog.text, "100");
                assert_eq!(
                    TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(),
                    Some(range)
                );
            }
        }
        assert_eq!(dialog.text, "９５");
        frame(&ctx, &mut dialog, &mut value, vec![key(Key::Enter)]);
        assert!(!dialog.open);
        assert_eq!(value, 95.);
    }

    #[test]
    fn hardware_back_cancels_an_uncommitted_scale_edit() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut dialog = ScaleDialog::new(95.);
        let mut value = 100.;
        for _ in 0..3 {
            frame(&ctx, &mut dialog, &mut value, vec![]);
        }
        frame(&ctx, &mut dialog, &mut value, vec![key(Key::BrowserBack)]);
        assert!(!dialog.open);
        assert_eq!(value, 100.);
    }

    #[test]
    fn whole_digits_and_unicode_decimal_digits_match_kotlin_char_semantics() {
        for accepted in ["", "0", "100", "１０５", "١٠٠", "०९५"] {
            assert!(digits(accepted));
        }
        for rejected in ["12a", "+90", "９.０", "Ⅷ", "²", "𝟎", "90%"] {
            assert!(!digits(rejected));
        }
    }

    #[test]
    fn scale_confirm_clamps_out_of_range_values_and_retains_empty_input() {
        assert_eq!(ScaleDialog::new(100.5).text, "101");
        for (text, expected) in [
            ("000", 80.),
            ("120", 110.),
            ("999", 110.),
            ("", 94.),
            ("０８２", 82.),
            ("١٠٠", 100.),
            ("1x", 94.),
        ] {
            assert_eq!(percent(text, 94.), expected);
        }
    }
}
