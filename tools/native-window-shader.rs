// SPDX-License-Identifier: GPL-3.0-only

//! Hidden Tauri consumer. Neither this app nor its SDK dependency enables demo.

use miuix_tauri::{NativeWindow, RuntimeShader, ShaderError, egui, miuix::LocalRuntimeShaderCache};
use std::sync::{Arc, Weak, mpsc};
use tauri::Manager;

type Programs = LocalRuntimeShaderCache<Arc<str>, RuntimeShader>;

// The name "tint" belongs to each program, not to the shared cache.
const COLOR: &str = "
    @group(0) @binding(0) var<uniform> tint: vec4f;
    fn shade(uv: vec2f) -> vec4f { return tint * uv.x; }
";
const INTEGER: &str = "
    @group(0) @binding(0) var<uniform> tint: i32;
    fn shade(uv: vec2f) -> vec4f { return vec4f(uv, f32(tint), 1.); }
";
const AMBIGUOUS: &str = "
    struct Layer { tint: vec4f }
    @group(0) @binding(0) var<uniform> a: Layer;
    @group(0) @binding(1) var<uniform> b: Layer;
    fn shade(uv: vec2f) -> vec4f { return mix(a.tint, b.tint, uv.x); }
";

struct Keys {
    context: Weak<str>,
    scoped: Weak<str>,
}

fn tile(ui: &mut egui::Ui) -> egui::Rect {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(48., 24.), egui::Sense::hover());
    assert!(ui.is_rect_visible(rect));
    rect
}

fn color(ui: &mut egui::Ui, tint: egui::Color32) -> Result<Weak<str>, ShaderError> {
    // Give equal source strings different allocations. Only the relevant
    // cache can retain this exact key after the call returns.
    let source = Arc::<str>::from(COLOR);
    let key = Arc::downgrade(&source);
    let mut shader = RuntimeShader::cached(ui, source)?;
    shader.set_color("tint", tint)?;
    let rect = tile(ui);
    shader.as_brush()?.paint(ui.painter(), rect)?;
    Ok(key)
}

fn draw(ui: &mut egui::Ui, programs: &Programs) -> Result<Keys, ShaderError> {
    let context = color(ui, egui::Color32::BLUE)?;
    programs
        .scope(ui, |ui| {
            let scoped = color(ui, egui::Color32::RED)?;
            let fallback = tile(ui);
            match RuntimeShader::cached(ui, AMBIGUOUS) {
                Err(ShaderError::Source(message)) if message.contains("ambiguous uniform tint") => {
                    ui.painter().rect_filled(fallback, 0., egui::Color32::GRAY);
                }
                Err(other) => return Err(other),
                Ok(_) => panic!("duplicate uniform names were accepted"),
            }
            // A bad source must not disable subsequent programs in this scope.
            let mut shader = RuntimeShader::cached(ui, INTEGER)?;
            assert!(matches!(
                shader.set_color("tint", egui::Color32::RED),
                Err(ShaderError::Uniform(_))
            ));
            shader.set_int("tint", [1])?;
            let rect = tile(ui);
            shader.as_brush()?.paint(ui.painter(), rect)?;
            Ok(Keys { context, scoped })
        })
        .inner
}

fn main() {
    let (complete, result) = mpsc::channel();
    let (failed, errors) = mpsc::channel();
    let app = tauri::Builder::default()
        .setup(move |app| {
            let programs = Programs::default();
            let mut first = None;
            let mut finished = false;
            NativeWindow::new("Scoped shader probe")
                .visible(false)
                .render_when_hidden(true)
                .system_fonts(false)
                .inner_size(250., 240.)
                .configure(|ctx| assert!(!RuntimeShader::is_supported(ctx)))
                .on_error(move |reason| failed.send(reason.to_owned()).expect("error receiver"))
                .attach(app, move |ctx, window| {
                    if finished {
                        return;
                    }
                    assert!(RuntimeShader::is_supported(ctx));
                    assert!(window.app_handle().webviews().is_empty());
                    for label in ["miuix", "miuix-popup"] {
                        let win = window.get_window(label).expect("native window");
                        assert!(!win.is_visible().expect("visibility"));
                    }
                    let keys = egui::CentralPanel::default()
                        .show(ctx, |ui| draw(ui, &programs))
                        .inner
                        .expect("shader draw");
                    let frame = ctx.cumulative_frame_nr();
                    let (initial, keys) = first.get_or_insert((frame, keys));
                    if *initial == frame {
                        // Another layout pass in the same frame is not a redraw.
                        ctx.request_repaint();
                        return;
                    }
                    assert!(keys.scoped.upgrade().is_some(), "lost the scoped program");
                    programs.try_lock().expect("provider still locked").clear();
                    assert!(keys.scoped.upgrade().is_none(), "scoped key retained");
                    assert!(keys.context.upgrade().is_some(), "cleared a sibling cache");
                    complete.send(keys.context.clone()).expect("test receiver");
                    finished = true;
                    window.app_handle().exit(0);
                })
                .map_err(|error| error.to_string())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("consumer bootstrap");
    let exit = app.run_return(|_, _| {});
    assert_eq!(errors.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    assert_eq!(exit, 0);
    let key = result.try_recv().expect("missing second frame");
    assert!(
        key.upgrade().is_none(),
        "context retained the default cache"
    );
    println!("HIDDEN_SCOPED_SHADER_OK");
}
