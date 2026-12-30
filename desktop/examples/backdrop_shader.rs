// SPDX-License-Identifier: GPL-3.0-only

//! `cargo run -p miuix-desktop --example backdrop_shader`
//! The demo feature supplies the standalone Tauri context. The brush and
//! backdrop APIs themselves are also available with default features off.

use miuix_tauri::RuntimeShader;

const LENS: &str = "
    @group(0) @binding(0) var page: texture_2d<f32>;
    @group(0) @binding(1) var bilinear: sampler;
    @group(0) @binding(2) var<uniform> tile: vec4f;
    fn shade(uv: vec2f) -> vec4f {
        let p = tile.xy + uv * tile.zw - 0.5;
        let magnify = 0.5 * (1.0 - smoothstep(0.31, 0.5, length(p)));
        return textureSample(page, bilinear, uv - magnify * p / tile.zw);
    }
";

const FINISH: &str = "
    @group(0) @binding(1) var lens: texture_2d<f32>;
    @group(0) @binding(2) var bilinear: sampler;
    @group(0) @binding(3) var<uniform> tile: vec4f;
    fn shade(uv: vec2f) -> vec4f {
        let p = tile.xy + uv * tile.zw - 0.5;
        let d = length(p);
        let aa = max(fwidth(d), 0.0001);
        let color = textureSample(lens, bilinear, uv);
        let rim = smoothstep(0.465, 0.5, d);
        let light = 0.08 + rim * (0.52 - 0.4 * p.y);
        let rgb = mix(color.rgb, vec3f(0.82, 0.93, 1.) * color.a, light);
        return vec4f(rgb, color.a) * (1. - smoothstep(0.5 - aa, 0.5, d));
    }
";

#[cfg(feature = "demo")]
fn main() -> miuix_tauri::tauri::Result<()> {
    use miuix_tauri::{
        NativeWindow,
        egui::{self, Align2, Color32, FontId, Rect, Vec2, vec2},
        miuix::{BackdropEffects, LayerBackdrop, ThemeController},
        shader::BackdropInput,
        tauri,
    };
    tauri::Builder::default()
        .setup(|app| {
            let mut lens = RuntimeShader::new(LENS)?;
            let mut finish = RuntimeShader::new(FINISH)?;
            let source = LayerBackdrop::new(egui::Id::new("poster"));
            let effects = BackdropEffects::new().blur(Vec2::splat(0.75));
            NativeWindow::new("折射透镜")
                .inner_size(560., 440.)
                .attach(app, move |ctx, _| {
                    ThemeController::default().apply(ctx);
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.inner_margin(20))
                        .show(ctx, |ui| {
                            ui.heading("移动指针查看折射");
                            ui.add_space(14.);
                            let page = ui.available_rect_before_wrap();
                            let side = (page.size().min_elem() * 0.58).min(220.);
                            if side <= 0. {
                                return;
                            }
                            source.record(ui, page, |ui| {
                                let p = ui.painter().with_clip_rect(page);
                                p.rect_filled(page, 0, Color32::from_rgb(23, 45, 96));
                                let colors = [
                                    Color32::from_rgb(66, 175, 230),
                                    Color32::from_rgb(231, 98, 60),
                                    Color32::from_rgb(246, 187, 75),
                                ];
                                let step = page.width() / 10.;
                                for i in 0..14 {
                                    let from =
                                        page.left_bottom() + vec2((i as f32 - 3.) * step, 0.);
                                    let to = from + vec2(3. * step, -page.height());
                                    p.line_segment(
                                        [from, to],
                                        egui::Stroke::new(step * 0.66, colors[i % colors.len()]),
                                    );
                                }
                                p.text(
                                    page.center(),
                                    Align2::CENTER_CENTER,
                                    "Miuix",
                                    FontId::proportional(side * 0.48),
                                    Color32::WHITE,
                                );
                            });
                            let pointer = ctx.pointer_hover_pos().unwrap_or(page.center());
                            let center = page.shrink(side / 2.).clamp(pointer);
                            let panel = Rect::from_center_size(center, Vec2::splat(side));
                            let Some(input) =
                                BackdropInput::capture(ui, &source, panel, &effects, |_| None)
                            else {
                                return;
                            };
                            let draw = lens
                                .set_float("tile", input.surface_uv())
                                .and_then(|_| finish.set_float("tile", input.surface_uv()))
                                .and_then(|_| lens.with_backdrop("page", &input))
                                .and_then(|pass| pass.then("lens", &finish))
                                .and_then(|pass| pass.paint());
                            if let Err(error) = draw {
                                ui.label(error.to_string());
                            }
                        });
                })?;
            Ok(())
        })
        .run(tauri::generate_context!())
}

#[cfg(not(feature = "demo"))]
fn main() -> miuix_tauri::Result<()> {
    RuntimeShader::new(LENS)?;
    RuntimeShader::new(FINISH)?;
    println!("Shader validation passed. Enable demo to open the native window.");
    Ok(())
}
