// SPDX-License-Identifier: GPL-3.0-only

//! Run `cargo run --locked --example host_theme` with no window or graphics device.
//! Optionally pass `-- path/to/font.ttf` to supply a font with Chinese glyphs.

use miuix::{Card, ColorSchemeMode, Colors, SwitchPreference, ThemeController, egui};

fn main() -> std::io::Result<()> {
    let ctx = egui::Context::default();
    // Register a trusted font once, before egui begins its first pass.
    if let Some(path) = std::env::args_os().nth(1) {
        let mut fonts = egui::FontDefinitions::default();
        let face = egui::FontData::from_owned(std::fs::read(path)?);
        fonts.font_data.insert("Host".into(), face.into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "Host".into());
        ctx.set_fonts(fonts);
    }

    let theme = ThemeController {
        mode: ColorSchemeMode::MonetSystem,
        key_color: Some(egui::Color32::from_rgb(52, 130, 255)),
        ..Default::default()
    };
    let mut enabled = true;
    // An integration normally fills in RawInput from the operating system.
    for appearance in [egui::Theme::Light, egui::Theme::Dark, egui::Theme::Light] {
        let input = egui::RawInput {
            system_theme: Some(appearance),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            // The current system appearance is available here, before the first panel.
            let palette = theme.apply(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                assert_eq!(ui.visuals().panel_fill, palette.background);
                assert_eq!(ColorSchemeMode::of(ui), Some(theme.mode));
                assert_eq!(Colors::of(ui).dark, appearance == egui::Theme::Dark);

                let supports_chinese = ui.fonts(|fonts| {
                    fonts.has_glyphs(&egui::FontId::proportional(16.0), "通知接收应用消息")
                });
                let (title, summary) = if supports_chinese {
                    ("通知", "接收应用消息")
                } else {
                    ("Notifications", "Receive app messages")
                };
                Card::new().show(ui, |ui| {
                    ui.add(SwitchPreference::new(title, &mut enabled).summary(summary));
                });
            });
        });
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        assert!(!primitives.is_empty());
        println!("{appearance:?} produced {} primitives", primitives.len());
    }
    Ok(())
}
