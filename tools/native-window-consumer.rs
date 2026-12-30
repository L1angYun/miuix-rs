// SPDX-License-Identifier: GPL-3.0-only
// Standalone downstream app. Neither the original window nor the attached
// window should need a WebView, focus, a redraw, or a user click to exit.
use miuix_tauri::NativeWindow;
use miuix_tauri::egui;
use raw_window_handle::HasWindowHandle;
use std::{
    collections::HashMap,
    process::ExitCode,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU8, Ordering},
    },
};
use tauri::{AppHandle, Manager, RunEvent, Window, window::WindowBuilder};

// Check the caller-facing names and callback signatures without loading fonts,
// posting requests or adding more work to the hidden-window smoke test.
const _: () = {
    use miuix_tauri::{NativeWake, compositor as gpu, miuix, system_fonts};

    fn worker_handle<T: Clone + Send + Sync + 'static>() {}
    let _: fn() = worker_handle::<NativeWake>;
    let _: fn() -> Option<egui::FontDefinitions> = system_fonts;
    let _: fn(&Window) -> Option<NativeWake> = NativeWindow::waker;
    let _: fn(&Window) = NativeWindow::refresh;
    let _: fn(&NativeWake) = NativeWake::request_repaint;
    let _: fn(&NativeWake, std::time::Duration) = NativeWake::request_repaint_after;
    let _: fn(&NativeWake) = NativeWake::visibility_changed;

    let _: miuix::nav::NavFilter = gpu::nav_filter;
    let _: miuix::GlassPopupFilter = gpu::popup_filter;
    let _: miuix::GlassBarFilter = gpu::bar_filter;
    let _: miuix::GlassBarFilter = gpu::trailing_action_filter;
    let _: fn(&egui::Ui, egui::TextureId) -> egui::PaintCallback = gpu::search_capture;
    let _: fn(&egui::Painter, egui::Color32) = gpu::dialog_backdrop;
    let _: fn(&egui::Ui, egui::Rect, f32) -> bool = gpu::begin_search_fade;
    let _: fn(&egui::Ui) = gpu::end_search_fade;
    let _: [egui::TextureId; 6] = [
        gpu::NAV_BLUR,
        gpu::NAV_DOCKED,
        gpu::NAV_FLOATING,
        gpu::NAV_GLASS,
        gpu::OVERLAY_GLASS,
        gpu::SEARCH_GLASS,
    ];
};

const STATUS: u8 = 37;
const HOST_TITLE: &str = "Existing native app";
type Windows = HashMap<String, Window>;

struct ExistingState {
    stage: Arc<AtomicU8>,
}

fn step(app: &AppHandle, expected: u8) {
    let state = app.state::<ExistingState>();
    assert_eq!(state.stage.fetch_add(1, Ordering::SeqCst), expected);
}

fn hidden_windows(app: &AppHandle) -> Windows {
    assert!(app.webviews().is_empty(), "unexpected managed WebView");
    let windows = app.windows();
    for (label, win) in &windows {
        assert!(!win.is_visible().expect("visibility"), "{label} was shown");
        assert!(win.webviews().is_empty(), "{label} owns a WebView");
    }
    assert_eq!(windows["main"].title().expect("host title"), HOST_TITLE);
    windows
}

fn same_window(before: &Window, current: &Windows) {
    let after = &current[before.label()];
    // Tauri Window equality checks only the label.
    let first = before.window_handle().expect("original handle");
    let second = after.window_handle().expect("registered handle");
    assert!(first.as_raw() == second.as_raw(), "window was replaced");
}

fn unchanged(before: &Windows, app: &AppHandle) {
    let current = hidden_windows(app);
    assert_eq!(current.len(), before.len(), "window set changed");
    for window in before.values() {
        same_window(window, &current);
    }
}

// Compile another setup hook against the SDK alone. Never install a second
// host or require a visible frame from the lifecycle probe below.
const _: fn(&mut tauri::App) -> miuix_tauri::Result<()> = |app| {
    use miuix_tauri::{RuntimeShader, ShaderBrush, ShaderError};

    let _main = app.get_window("main").ok_or("expected existing window")?;
    let mut shader = RuntimeShader::new(
        "
        struct Style { tint: vec4f, amount: f32, enabled: i32 }
        @group(0) @binding(0) var<uniform> style: Style;
        @group(0) @binding(1) var tile: texture_2d<f32>;
        @group(0) @binding(2) var bilinear: sampler;
        fn shade(uv: vec2f) -> vec4f {
            let src = textureSample(tile, bilinear, uv);
            return mix(src, style.tint, select(0.0, style.amount, style.enabled != 0));
        }",
    )?;
    shader.set_color("tint", egui::Color32::BLUE)?;
    shader.set_float("amount", [0.5])?;
    shader.set_int("enabled", [1])?;
    let pixels = Arc::new(egui::ColorImage::filled([2, 2], egui::Color32::WHITE));
    shader.set_image("tile", pixels)?;
    let child: ShaderBrush = shader.as_brush()?;
    shader.set_input_shader("tile", &child, [8, 8])?;
    let brush = shader.as_brush()?;
    drop(shader);

    NativeWindow::new("Brush")
        .on_error(|reason| eprintln!("native host: {reason}"))
        .attach(app, move |ctx, _| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let result: Result<(), ShaderError> = if RuntimeShader::is_supported(ctx) {
                    brush.paint(ui.painter(), ui.max_rect())
                } else {
                    Err(ShaderError::Unavailable)
                };
                if let Err(error) = result {
                    ui.label(error.to_string());
                }
            });
        })?;
    Ok(())
};

fn main() -> ExitCode {
    let stage = Arc::new(AtomicU8::new(0));
    let attached = Arc::new(OnceLock::<Windows>::new());
    let record = Arc::clone(&attached);
    let app = tauri::Builder::default()
        .manage(ExistingState {
            stage: Arc::clone(&stage),
        })
        .setup(move |app| {
            let main = WindowBuilder::new(&*app, "main")
                .title(HOST_TITLE)
                .visible(false)
                .focused(false)
                .focusable(false)
                .skip_taskbar(true)
                .build()?;
            assert_eq!(hidden_windows(app.handle()).len(), 1);

            let native: Window = NativeWindow::new("附加面板")
                .visible(false)
                .inner_size(420., 740.)
                .attach(app, |ctx: &egui::Context, _win: &tauri::Window| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Native consumer");
                    });
                })
                .expect("first attachment");
            assert_ne!(main.label(), native.label());
            let first = hidden_windows(app.handle());
            same_window(&main, &first);
            same_window(&native, &first);

            let duplicate = NativeWindow::new("另一个标题")
                .visible(false)
                .inner_size(420., 740.)
                .attach(app, |_: &egui::Context, _: &tauri::Window| {});
            assert!(duplicate.is_err(), "duplicate attachment succeeded");
            unchanged(&first, app.handle());
            assert!(record.set(first).is_ok());
            step(app.handle(), 0);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("consumer bootstrap");

    let code = app.run_return(move |app, event| match event {
        RunEvent::Ready => {
            unchanged(attached.get().expect("setup never ran"), app);
            step(app, 1);
            app.exit(i32::from(STATUS));
        }
        RunEvent::ExitRequested { code, .. } => {
            assert_eq!(code, Some(i32::from(STATUS)));
            step(app, 2);
        }
        RunEvent::Exit => step(app, 3),
        _ => {}
    });
    assert_eq!(stage.load(Ordering::SeqCst), 4, "missing lifecycle event");
    assert_eq!(code, i32::from(STATUS), "lost host exit code");
    // A direct process exit from a plugin or AppHandle fallback cannot fake this.
    println!("NATIVE_CONSUMER_OK {code}");
    ExitCode::from(STATUS)
}
