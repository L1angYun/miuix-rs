// SPDX-License-Identifier: GPL-3.0-only

//! Run with `cargo run -p miuix-desktop --example runtime_shader`.
//! Only the example's wallpaper decoder and Tauri app setup require demo.

use miuix_tauri::{
    NativeWindow, RuntimeShader, egui,
    miuix::{Slider, ThemeController},
    tauri,
};

const SOURCE: &str = "
    struct Style { amount: f32, shadow: vec4f, light: vec4f }
    @group(0) @binding(0) var<uniform> style: Style;
    @group(0) @binding(1) var wallpaper: texture_2d<f32>;
    @group(0) @binding(2) var bilinear: sampler;

    fn shade(uv: vec2f) -> vec4f {
        let src = textureSample(wallpaper, bilinear, uv);
        if uv.x < 0.5 || src.a == 0.0 { return src; }
        let value = saturate(dot(src.rgb / src.a, vec3f(0.299, 0.587, 0.114)));
        let duo = mix(style.shadow, style.light, value);
        return mix(src, duo * src.a, style.amount);
    }
";

fn setup(app: &mut tauri::App) -> miuix_tauri::Result<()> {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(include_bytes!(
        "../assets/blur_test.webp"
    )))?;
    let (w, h) = decoder.dimensions();
    let mut pixels = vec![0; decoder.output_buffer_size().ok_or("Image too large")?];
    decoder.read_image(&mut pixels)?;
    let size = [w as usize, h as usize];
    let image = if decoder.has_alpha() {
        egui::ColorImage::from_rgba_unmultiplied(size, &pixels)
    } else {
        egui::ColorImage::from_rgb(size, &pixels)
    };
    let mut shader = RuntimeShader::new(SOURCE)?;
    shader.set_image("wallpaper", image)?;
    shader.set_color("shadow", egui::Color32::from_rgb(20, 28, 89))?;
    shader.set_color("light", egui::Color32::from_rgb(255, 207, 128))?;
    let mut amount = 0.85;
    NativeWindow::new("双色壁纸预览")
        .inner_size(576., 500.)
        .attach(app, move |ctx, _| {
            let palette = ThemeController::default().apply(ctx);
            let frame = egui::Frame::NONE.fill(palette.background).inner_margin(20);
            egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("原图");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.heading(format!("双色强度 {:.0}%", amount * 100.));
                    });
                });
                ui.add(Slider::new(&mut amount, 0.0..=1.0));
                ui.add_space(8.);
                let extent = egui::vec2(w as f32, h as f32);
                let scale = (ui.available_size() / extent).min_elem();
                if scale <= 0. {
                    return;
                }
                let rect = egui::Rect::from_center_size(
                    ui.available_rect_before_wrap().center(),
                    extent * scale,
                );
                let draw = shader
                    .set_float("amount", [amount])
                    .and_then(|_| shader.as_brush())
                    .and_then(|brush| brush.paint(ui.painter(), rect));
                if let Err(error) = draw {
                    ui.label(error.to_string());
                    return;
                }
                ui.painter().vline(
                    rect.center().x,
                    rect.y_range(),
                    egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(160)),
                );
            });
        })?;
    Ok(())
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .setup(setup)
        .run(tauri::generate_context!())
}
