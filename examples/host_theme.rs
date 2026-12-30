// SPDX-License-Identifier: GPL-3.0-only

//! Run `cargo run --locked --example host_theme` with no window or graphics device.
//! Optionally pass `-- path/to/font.ttf` to supply a font with Chinese glyphs.
//! The IME events below are synthetic. No system input method is required.

use miuix::{
    Card, ColorSchemeMode, Colors, SwitchPreference, TextFieldPreference, ThemeController,
    egui::{self, ImeEvent, Theme},
};

fn main() -> std::io::Result<()> {
    let ctx = egui::Context::default();
    // Register a trusted font once, before egui begins its first pass.
    if let Some(path) = std::env::args_os().nth(1) {
        let mut fonts = egui::FontDefinitions::default();
        let face =
            miuix::typography::font_from_bytes(std::fs::read(path)?, 0).ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Cannot read font face at index 0",
                )
            })?;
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
    let mut name = String::new();
    let id = egui::Id::new("nickname");
    ctx.memory_mut(|m| m.request_focus(id));
    // Preedit changes only the visible text. Commit inserts the result once.
    for (appearance, events, expected) in [
        (Theme::Light, vec![], ""),
        (
            Theme::Dark,
            vec![ImeEvent::Enabled, ImeEvent::Preedit("mi".into())],
            "",
        ),
        (
            Theme::Light,
            vec![ImeEvent::Commit("米".into()), ImeEvent::Disabled],
            "米",
        ),
    ] {
        let input = egui::RawInput {
            events: events.into_iter().map(egui::Event::Ime).collect(),
            system_theme: Some(appearance),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            // The current system appearance is available here, before the first panel.
            let palette = theme.apply(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                assert_eq!(ui.visuals().panel_fill, palette.background);
                assert_eq!(ColorSchemeMode::of(ui), Some(theme.mode));
                assert_eq!(Colors::of(ui).dark, appearance == Theme::Dark);

                let supports_chinese = ui.fonts(|fonts| {
                    fonts.has_glyphs(&egui::FontId::proportional(16.0), "昵称通知接收应用消息")
                });
                let (label, title, summary) = if supports_chinese {
                    ("昵称", "通知", "接收应用消息")
                } else {
                    ("Nickname", "Notifications", "Receive app messages")
                };
                Card::new().show(ui, |ui| {
                    ui.add(TextFieldPreference::new(label, &mut name).id(id));
                    ui.add(SwitchPreference::new(title, &mut enabled).summary(summary));
                });
            });
        });
        assert_eq!(name, expected);
        assert!(output.platform_output.ime.is_some());
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        assert!(!primitives.is_empty());
        println!("{appearance:?} produced {} primitives", primitives.len());
    }
    Ok(())
}
