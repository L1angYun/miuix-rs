// SPDX-License-Identifier: GPL-3.0-only

//! 运行 `cargo run -p miuix-desktop --example scoped_shader`。
//! 加 `--no-default-features` 只在 CPU 上检查两组参数和可信的内置 WGSL。
#![forbid(unsafe_code)]

use miuix_tauri::{RuntimeShader, ShaderBrush, ShaderError, egui::Color32};

const SKY: &str = "
    struct Sky { zenith: vec4f, horizon: vec4f, altitude: f32, aspect: f32 }
    @group(0) @binding(0) var<uniform> sky: Sky;

    fn shade(uv: vec2f) -> vec4f {
        let base = mix(sky.zenith.rgb, sky.horizon.rgb, smoothstep(0., 0.85, uv.y));
        let sun = vec2f(0.64, 0.80 - 0.66 * sky.altitude);
        let d = length((uv - sun) * vec2f(sky.aspect, 1.));
        let glow = 0.52 * (1. - smoothstep(0., 0.36, d));
        let disk = 1. - smoothstep(0.078, 0.086, d);
        let light = mix(base, vec3f(1., 0.97, 0.78), max(glow, disk));
        let ridge = 0.77 + 0.06 * sin(uv.x * 6.) + 0.035 * cos(uv.x * 15.);
        let land = smoothstep(ridge, ridge + 0.008, uv.y);
        return vec4f(mix(light, sky.zenith.rgb * 0.36, land), 1.);
    }
";

struct Sky {
    title: &'static str,
    zenith: Color32,
    horizon: Color32,
    altitude: f32,
}

fn scenes() -> [Sky; 2] {
    [
        Sky {
            title: "晨光",
            zenith: Color32::from_rgb(34, 99, 172),
            horizon: Color32::from_rgb(255, 222, 162),
            altitude: 0.65,
        },
        Sky {
            title: "晚霞",
            zenith: Color32::from_rgb(61, 40, 112),
            horizon: Color32::from_rgb(255, 131, 76),
            altitude: 0.28,
        },
    ]
}

impl Sky {
    fn brush(&self, mut shader: RuntimeShader, aspect: f32) -> Result<ShaderBrush, ShaderError> {
        shader.set_color("zenith", self.zenith)?;
        shader.set_color("horizon", self.horizon)?;
        shader.set_float("altitude", [self.altitude])?;
        shader.set_float("aspect", [aspect])?;
        shader.as_brush()
    }

    #[cfg(feature = "demo")]
    fn show(
        &mut self,
        ui: &mut miuix_tauri::egui::Ui,
        source: &std::sync::Arc<str>,
    ) -> Result<(), ShaderError> {
        use miuix_tauri::{egui, miuix::Slider};

        ui.heading(self.title);
        let width = ui.available_width().max(0.);
        let size = egui::vec2(width, (width * 0.62).min(240.));
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        ui.label("太阳高度");
        ui.add(Slider::new(&mut self.altitude, 0.0..=1.0));
        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return Ok(());
        }
        // 两个面板各取一次模板，只在自己的副本上写入参数。
        let shader = RuntimeShader::cached(ui, source.clone())?;
        self.brush(shader, rect.width() / rect.height())?
            .paint(ui.painter(), rect)
    }
}

#[cfg(feature = "demo")]
fn main() -> miuix_tauri::tauri::Result<()> {
    use miuix_tauri::{
        NativeWindow, egui,
        miuix::{LocalRuntimeShaderCache, ThemeController},
        tauri,
    };
    use std::sync::Arc;

    tauri::Builder::default()
        .setup(|app| {
            // 每个预览区创建一次。把这两项留在绘制回调之外，供后续帧复用。
            let programs = LocalRuntimeShaderCache::<Arc<str>, RuntimeShader>::default();
            let source = Arc::<str>::from(SKY);
            let mut panels = scenes();
            let mut failure: Option<ShaderError> = None;

            NativeWindow::new("山间日色")
                .inner_size(720., 380.)
                .on_error(|error| eprintln!("预览窗口停止绘制。{error}"))
                .attach(app, move |ctx, _| {
                    let palette = ThemeController::default().apply(ctx);
                    let frame = egui::Frame::NONE.fill(palette.background).inner_margin(20);
                    egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            if let Some(error) = &failure {
                                ui.heading("无法绘制预览");
                                ui.label(error.to_string());
                                if ui.button("重试").clicked() {
                                    failure = None;
                                    ctx.request_repaint();
                                }
                                return;
                            }
                            let draw = programs.scope(ui, |ui| {
                                if ui.available_width() < 480. {
                                    panels[0].show(ui, &source)?;
                                    ui.add_space(16.);
                                    panels[1].show(ui, &source)
                                } else {
                                    ui.columns(2, |columns| {
                                        panels[0].show(&mut columns[0], &source)?;
                                        panels[1].show(&mut columns[1], &source)
                                    })
                                }
                            });
                            if let Err(error) = draw.inner {
                                // 避免每次重绘都重新尝试失败的 GPU 操作。
                                failure = Some(error);
                                ctx.request_repaint();
                            }
                        });
                    });
                })?;
            Ok(())
        })
        .run(tauri::generate_context!())
}

#[cfg(not(feature = "demo"))]
fn main() -> miuix_tauri::Result<()> {
    let shader = RuntimeShader::new(SKY)?;
    for panel in scenes() {
        panel.brush(shader.clone(), 1.6)?;
        println!("{}画刷校验通过。", panel.title);
    }
    Ok(())
}
