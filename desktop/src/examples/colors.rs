// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 example/shared ColorPickerSection.kt.

use super::{channel, group};
use egui::{Color32, CursorIcon, Frame, Margin, RichText, Sense, Ui};
use miuix::{
    ColorPalette, ColorPicker, Divider, Hsv, Palette, Preference, SpinnerPreference,
    SwitchPreference, color::ColorSpace,
};

/// Keep straight RGB for the code rows. egui premultiplies Color32, so an
/// alpha-only edit would otherwise round the channels or erase them at zero.
#[derive(Clone, Copy)]
struct Selected {
    rgb: Color32,
    alpha: u8,
}

impl Selected {
    fn new(color: Color32) -> Self {
        let [r, g, b, alpha] = color.to_srgba_unmultiplied();
        Self {
            rgb: Color32::from_rgb(r, g, b),
            alpha,
        }
    }

    fn color(self) -> Color32 {
        Color32::from_rgba_unmultiplied(self.rgb.r(), self.rgb.g(), self.rgb.b(), self.alpha)
    }

    fn update(&mut self, color: Color32) {
        self.alpha = color.a();
        if self.color() != color {
            *self = Self::new(color);
        }
    }

    fn codes(self) -> [String; 3] {
        let [r, g, b, _] = self.rgb.to_array();
        let alpha = self.alpha;
        let hex = if alpha == 255 {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("#{alpha:02X}{r:02X}{g:02X}{b:02X}")
        };
        let opacity = (f32::from(alpha) * 1000. / 255.).round() / 1000.;
        let hsv = Hsv::from(self.rgb);
        let hue = hsv.h.round() as u16 % 360;
        let value = hsv.v / 100.;
        let chroma = value * hsv.s / 100.;
        let lightness = value - chroma * 0.5;
        let saturation = if chroma == 0. {
            0.
        } else {
            chroma / (1. - (2. * lightness - 1.).abs())
        };
        let sat = (100. * saturation).round() as u8;
        let light = (100. * lightness).round() as u8;
        [
            hex,
            format!("{r}, {g}, {b}, {opacity:?}"),
            format!("{hue}°, {sat}%, {light}%"),
        ]
    }
}

pub(super) struct Colors {
    selected: Option<Selected>,
    space: usize,
    preview: bool,
    gray: bool,
    rows: f32,
    hues: f32,
    radius: f32,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            selected: None,
            space: 0,
            preview: false,
            gray: true,
            rows: 7.,
            hues: 12.,
            radius: 16.,
        }
    }
}

impl Colors {
    pub(super) fn show(&mut self, ui: &mut Ui, palette: bool) -> Option<String> {
        let mut copied = None;
        let selected = self
            .selected
            .get_or_insert_with(|| Selected::new(Palette::of(ui).primary));
        ui.add_space(12.);
        group(ui, "", 16, |ui| {
            let mut color = selected.color();
            let response = if palette {
                ui.add(
                    ColorPalette::grid(&mut color)
                        .rows(self.rows.round() as usize)
                        .hue_columns(self.hues.round() as usize)
                        .include_gray_column(self.gray)
                        .corner_radius(self.radius)
                        .show_preview(self.preview),
                )
            } else {
                ui.add(
                    ColorPicker::new(&mut color)
                        .color_space(ColorSpace::ALL[self.space])
                        .show_preview(self.preview),
                )
            };
            if response.changed() {
                selected.update(color);
            }
        });
        group(ui, "Color Code", 0, |ui| {
            for (key, value) in ["HEX", "RGBA", "HSL"].into_iter().zip(selected.codes()) {
                let row = Preference::new(key).clickable().show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&value)
                                .size(14.)
                                .color(Palette::of(ui).foreground_variant),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(CursorIcon::Copy)
                    .on_hover_text(format!("Copy {key}"))
                });
                if row.response.clicked() || row.inner.clicked() || row.inner.long_touched() {
                    ui.ctx().copy_text(value.clone());
                    copied = Some(format!("Copied {value}"));
                }
            }
        });
        group(ui, "Settings", 0, |ui| {
            if palette {
                ui.add(SwitchPreference::new("Grayscale Column", &mut self.gray));
            } else {
                ui.add(SpinnerPreference::new(
                    "Color Space",
                    &mut self.space,
                    &ColorSpace::LABELS,
                ));
            }
            ui.add(SwitchPreference::new("Color Preview", &mut self.preview));
            if palette {
                Frame::NONE
                    .inner_margin(Margin::symmetric(16, 0))
                    .show(ui, |ui| {
                        ui.add(Divider);
                    });
                channel(ui, "Rows", &mut self.rows, 3, 12, "");
                channel(ui, "Hue Columns", &mut self.hues, 6, 18, "");
                channel(ui, "Corner Radius", &mut self.radius, 0, 32, " dp");
            }
        });
        copied
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    #[test]
    fn palette_and_copy_formats() {
        assert_eq!(
            Selected::new(Color32::RED).codes(),
            ["#FF0000", "255, 0, 0, 1.0", "0°, 100%, 50%"]
        );
        assert_eq!(Selected::new(Color32::WHITE).codes()[2], "0°, 0%, 100%");
        let mut blue = Selected::new(Color32::BLUE);
        blue.update(Color32::TRANSPARENT);
        assert_eq!(blue.codes()[0], "#000000FF");
        let mut tint = Selected::new(Color32::from_rgb(52, 130, 255));
        for alpha in [128, 1, 0, 255] {
            tint.update(Color32::from_rgba_unmultiplied(52, 130, 255, alpha));
            assert_eq!(tint.rgb, Color32::from_rgb(52, 130, 255));
        }
    }

    fn frame(
        ctx: &Context,
        state: &mut Colors,
        palette: bool,
        click: Option<Pos2>,
    ) -> Option<String> {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(386., 940.))),
            ..Default::default()
        };
        if let Some(pos) = click {
            input.events.push(Event::PointerMoved(pos));
            for pressed in [true, false] {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        let mut message = None;
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = vec2(12., 0.);
                    ui.style_mut().animation_time = 0.;
                    if let Some(copied) = state.show(ui, palette) {
                        message = Some(copied);
                    }
                });
        });
        if let Some(message) = &message {
            assert!(output.platform_output.commands.iter().any(|command|
                matches!(command, egui::OutputCommand::CopyText(text) if message == &format!("Copied {text}"))));
        }
        message
    }

    #[test]
    fn picker_uses_four_spaces_and_copies_the_current_alpha() {
        let ctx = Context::default();
        let mut demo = Colors {
            selected: Some(Selected::new(Color32::RED)),
            ..Default::default()
        };
        for space in 0..ColorSpace::ALL.len() {
            demo.space = space;
            frame(&ctx, &mut demo, false, None);
            assert_eq!(demo.selected.unwrap().color(), Color32::RED);
        }
        // With the preview hidden the alpha channel is the fourth 26dp track.
        frame(&ctx, &mut demo, false, Some(pos2(193., 155.)));
        assert_eq!(demo.selected.unwrap().codes()[0], "#80FF0000");
        let message = frame(&ctx, &mut demo, false, Some(pos2(48., 257.)));
        assert_eq!(message.as_deref(), Some("Copied #80FF0000"));
    }

    #[test]
    fn palette_grid_and_preview_follow_settings() {
        let ctx = Context::default();
        let mut demo = Colors::default();
        frame(&ctx, &mut demo, true, None);
        frame(&ctx, &mut demo, true, Some(pos2(40., 117.)));
        assert_eq!(demo.selected.unwrap().color(), Color32::from_rgb(187, 0, 0));
        demo.preview = true;
        demo.rows = 3.;
        demo.hues = 6.;
        demo.gray = false;
        frame(&ctx, &mut demo, true, None);
        // Six hues, no grayscale, two 16dp insets plus 12dp outer margins.
        frame(&ctx, &mut demo, true, Some(pos2(165., 148.)));
        assert_eq!(demo.selected.unwrap().color(), Color32::from_rgb(0, 187, 0));
    }
}
