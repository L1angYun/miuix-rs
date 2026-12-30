// SPDX-License-Identifier: GPL-3.0-only

//! A stand-alone, native Tauri settings window. In an existing app, call
//! `setup` from its own setup hook and keep its builder and configuration.

use miuix_tauri::{
    NativeWindow, egui,
    miuix::{
        Card, ColorSchemeMode, SwitchPreference, TextFieldPreference, ThemeController, TopAppBar,
    },
    tauri,
};

fn setup(app: &mut tauri::App) -> miuix_tauri::Result<()> {
    let mut nickname = String::new();
    let mut notifications = true;
    let mut follow_system = true;
    let mut dark = false;
    NativeWindow::new("Miuix")
        .inner_size(420., 540.)
        .attach(app, move |ctx, _| {
            let mode = match (follow_system, dark) {
                (true, _) => ColorSchemeMode::System,
                (false, true) => ColorSchemeMode::Dark,
                (false, false) => ColorSchemeMode::Light,
            };
            let palette = ThemeController {
                mode,
                ..Default::default()
            }
            .apply(ctx);
            if follow_system {
                dark = palette.dark;
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(palette.background))
                .show(ctx, |ui| {
                    TopAppBar::new("设置").show(ui, |_| {}, |_| {});
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        egui::Frame::NONE.inner_margin(16).show(ui, |ui| {
                            Card::new().show(ui, |ui| {
                                ui.add(TextFieldPreference::new("昵称", &mut nickname));
                                ui.add(SwitchPreference::new("消息通知", &mut notifications));
                            });
                            ui.add_space(12.);
                            Card::new().show(ui, |ui| {
                                ui.add(SwitchPreference::new("跟随系统", &mut follow_system));
                                ui.add(
                                    SwitchPreference::new("深色模式", &mut dark)
                                        .enabled(!follow_system),
                                );
                            });
                        });
                    });
                });
        })?;
    Ok(())
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .setup(setup)
        .run(tauri::generate_context!())
}
