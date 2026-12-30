// SPDX-License-Identifier: GPL-3.0-only
// Standalone consumer main.rs. The native surface and all its popups must stay hidden.
use miuix_tauri::NativeWindow;
use miuix_tauri::{egui, miuix::Dialog};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};
use tauri::Manager;

type Sample = Result<(egui::Context, Instant, u8, u64), &'static str>;

fn probe(rx: Receiver<Sample>, model: Arc<AtomicU8>) -> Result<(), &'static str> {
    let (ctx, ..) = rx
        .recv_timeout(Duration::from_secs(30))
        .map_err(|_| "no first frame")??;
    for (tag, delay_ms) in [(1, 0), (2, 900), (3, 0), (4, 0)] {
        // Consume startup and egui settling frames. Never sleep the event thread.
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            if Instant::now() >= deadline {
                return Err("continuous drawing");
            }
            match rx.recv_timeout(Duration::from_millis(750)) {
                Ok(sample) => {
                    sample?;
                }
                Err(RecvTimeoutError::Timeout) => {
                    if !ctx.has_requested_repaint() {
                        break;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return Err("window closed"),
            }
        }
        let next = ctx.cumulative_frame_nr();
        model.store(tag, Ordering::Release);
        if tag == 3 {
            // Updating a data model alone must not make the event loop spin.
            if !matches!(
                rx.recv_timeout(Duration::from_millis(950)),
                Err(RecvTimeoutError::Timeout)
            ) {
                return Err("frame arrived without a repaint request");
            }
            println!("HIDDEN_IDLE_OK");
        }
        let start = Instant::now();
        if delay_ms == 0 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(delay_ms));
        }
        let (_, at, observed, frame) = rx
            .recv_timeout(Duration::from_secs(4))
            .map_err(|_| "wake timeout")??;
        let elapsed = at.checked_duration_since(start).ok_or("unrelated frame")?;
        if observed != tag
            || frame != next
            || (delay_ms > 0 && elapsed < Duration::from_millis(650))
        {
            return Err("wrong model or premature frame");
        }
        println!(
            "worker tag={tag} frame={frame} requested_ms={delay_ms} observed_ms={}",
            elapsed.as_millis()
        );
    }
    Ok(())
}

fn main() {
    let (tx, rx) = mpsc::channel();
    let model = Arc::new(AtomicU8::new(0));
    let ui_model = model.clone();
    let app = tauri::Builder::default()
        .setup(move |app| {
            let mut checked_tag = 0;
            let mut expected_zoom = 1.25;
            NativeWindow::new("Worker wake probe")
                .visible(false)
                .render_when_hidden(true)
                .inner_size(420., 740.)
                .configure(|ctx| NativeWindow::request_zoom(ctx, 1.25))
                .attach(app, move |ctx: &egui::Context, win: &tauri::Window| {
                    let at = Instant::now();
                    let tag = ui_model.load(Ordering::Acquire);
                    ctx.debug_painter().circle_filled(
                        egui::pos2(30., 30.),
                        5. + f32::from(tag),
                        egui::Color32::BLUE,
                    );
                    if tag == 3 {
                        Dialog::new("Hidden popup")
                            .window(true)
                            .show(ctx, |ui| ui.label("Prewarm only"));
                    }
                    if ctx.current_pass_index() != 0 {
                        return;
                    }
                    // Include the initial layout and the first frame after each request.
                    if ctx.zoom_factor() != expected_zoom
                        || ctx.native_pixels_per_point().map(|n| n * expected_zoom)
                            != Some(ctx.pixels_per_point())
                    {
                        let _ = tx.send(Err("native input batch used the wrong zoom"));
                        return;
                    }
                    // Each worker wake follows a quiet interval. Check the actual
                    // client pixels, independent of the platform's window sizing.
                    if tag != checked_tag {
                        let client = win
                            .inner_size()
                            .ok()
                            .map(|s| egui::vec2(s.width as f32, s.height as f32));
                        let painted = (ctx.screen_rect().size() * ctx.pixels_per_point()).round();
                        if client != Some(painted) {
                            let _ = tx.send(Err("physical client extent mismatch"));
                            return;
                        }
                        checked_tag = tag;
                        if matches!(tag, 1 | 3) {
                            let next = if tag == 1 { 0.8 } else { 1.25 };
                            NativeWindow::request_zoom(ctx, next);
                            if ctx.zoom_factor() != expected_zoom {
                                let _ = tx.send(Err("zoom changed inside the current batch"));
                                return;
                            }
                            expected_zoom = next;
                        }
                    }
                    let hidden = |w: &tauri::Window| {
                        w.is_visible().ok() == Some(false) && w.is_focused().ok() == Some(false)
                    };
                    let sample = if hidden(win)
                        && win.get_window("miuix-popup").as_ref().is_some_and(hidden)
                    {
                        Ok((ctx.clone(), at, tag, ctx.cumulative_frame_nr()))
                    } else {
                        Err("hidden window became visible, focused or unavailable")
                    };
                    let _ = tx.send(sample);
                })
                .map_err(|e| e.to_string())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("build");
    let handle = app.handle().clone();
    let worker = thread::spawn(move || {
        let result = probe(rx, model);
        handle.exit(if result.is_ok() { 0 } else { 2 });
        result
    });
    let code = app.run_return(|_, _| {});
    worker.join().expect("worker").expect("wake probe");
    assert_eq!(code, 0);
    println!("HIDDEN_WAKE_OK");
}
