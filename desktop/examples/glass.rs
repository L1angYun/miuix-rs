// SPDX-License-Identifier: GPL-3.0-only

//! Glass compositing with an opaque fallback on unsupported surfaces.

use miuix_tauri::{
    NativeWindow,
    compositor::OVERLAY_GLASS,
    egui,
    miuix::{GlassSurface, Palette, RenderCapabilities, SwitchPreference},
    tauri,
};

fn setup_glass(app: &mut tauri::App) -> miuix_tauri::Result<()> {
    let mut enabled = true;
    NativeWindow::new("玻璃面板")
        .inner_size(420., 260.)
        .attach(app, move |ctx, _| {
            Palette::LIGHT.apply(ctx);
            let px = (ctx.screen_rect().size() * ctx.pixels_per_point()).round();
            let supported = RenderCapabilities::current(ctx)
                .is_some_and(|caps| caps.can_capture([px.x as u32, px.y as u32]));

            let frame = egui::Frame::NONE
                .fill(egui::Color32::from_rgb(96, 162, 245))
                .inner_margin(24);
            egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                let area = ui.max_rect();
                ui.painter().circle_filled(
                    area.center(),
                    area.size().min_elem() * 0.45,
                    egui::Color32::from_rgb(255, 184, 106),
                );
                ui.add_space((area.height() * 0.5 - 40.).max(0.));
                let mut panel = GlassSurface::new().padding(8);
                if supported && enabled {
                    panel = panel.backdrop_texture(OVERLAY_GLASS);
                }
                panel.show(ui, |ui| {
                    if supported {
                        ui.add(SwitchPreference::new("背景模糊", &mut enabled));
                    } else {
                        ui.label("当前窗口无法模糊背景，已使用纯色。");
                    }
                });
            });
        })?;
    Ok(())
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .setup(setup_glass)
        .run(tauri::generate_context!())
}
