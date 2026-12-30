// SPDX-License-Identifier: GPL-3.0-only

//! Run with `cargo run -p miuix-desktop --example runtime_shader`.
//! Only the example's wallpaper decoder and Tauri app setup require demo.

use miuix_tauri::{
    NativeWindow, RuntimeShader, ShaderError, egui,
    miuix::{RenderCapabilities, Slider, ThemeController},
    tauri,
};
use std::sync::Arc;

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

fn duotone(image: Arc<egui::ColorImage>) -> Result<RuntimeShader, ShaderError> {
    let mut shader = RuntimeShader::new(SOURCE)?;
    shader.set_image("wallpaper", image)?;
    shader.set_color("shadow", egui::Color32::from_rgb(20, 28, 89))?;
    shader.set_color("light", egui::Color32::from_rgb(255, 207, 128))?;
    Ok(shader)
}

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
    let image = Arc::new(image);
    let mut effect = duotone(image.clone());
    let mut original = None;
    let mut amount = 0.85;
    let handle = app.handle().clone();
    NativeWindow::new("双色壁纸预览")
        .inner_size(576., 500.)
        .on_error(move |error| {
            eprintln!("壁纸预览窗口停止绘制。{error}");
            handle.exit(1);
        })
        .attach(app, move |ctx, _| {
            let palette = ThemeController::default().apply(ctx);
            let frame = egui::Frame::NONE.fill(palette.background).inner_margin(20);
            egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                let shader = match &mut effect {
                    Ok(shader) => shader,
                    Err(error) => {
                        ui.heading("双色效果不可用");
                        ui.collapsing("查看错误详情", |ui| ui.label(error.to_string()));
                        // Backend failures include out-of-memory errors. Do not
                        // attempt a fresh wallpaper upload after such a failure.
                        if !matches!(error, ShaderError::Backend(_))
                            && RenderCapabilities::current(ctx)
                                .is_some_and(|c| c.texture_fits([w, h]))
                            && size[0].max(size[1]) <= ctx.input(|i| i.max_texture_side)
                        {
                            let texture = original.get_or_insert_with(|| {
                                ctx.load_texture(
                                    "原图",
                                    image.clone(),
                                    egui::TextureOptions::LINEAR,
                                )
                            });
                            ui.add(egui::Image::new(&*texture).max_size(ui.available_size()));
                        }
                        return;
                    }
                };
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
                    // The first visible paint can still fail on this device.
                    // Keep the diagnostic instead of recompiling on every redraw.
                    effect = Err(error);
                    ctx.request_repaint();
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
        .setup(|app| {
            if let Err(error) = setup(app) {
                eprintln!("无法启动双色壁纸预览。{error}");
                app.handle().exit(1);
            }
            Ok(())
        })
        .run(tauri::generate_context!())
}
