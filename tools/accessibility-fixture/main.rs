// SPDX-License-Identifier: GPL-3.0-only
//! Standalone consumer. Do not enable or populate AccessKit from this fixture.

mod client;
mod edits;

use miuix_tauri::{NativeWindow, egui, miuix::Button};
use std::{sync::mpsc, thread, time::Duration};
use tauri::Manager;

const INVOKE: &str = "Miuix apply";
const FOCUS: &str = "Miuix focus target";
const READY: &str = "Miuix ready";
const APPLIED: &str = "Miuix applied once";
const FOCUSED: &str = "Miuix logical focus";
const BAD: &str = "Miuix unexpected action";

// The only handle passed to the UIA worker comes from our own first paint.
struct Owner {
    hwnd: isize,
    button_width_px: i32,
}

fn main() {
    // Never format provider errors, panic payloads or editor contents.
    std::panic::set_hook(Box::new(|_| eprintln!("Hidden UIA fixture panicked")));
    let (ready, first_frame) = mpsc::channel();
    let app = tauri::Builder::default()
        .setup(move |app| {
            let mut ready = Some(ready);
            let mut clicks = 0_u32;
            let mut edits = edits::Fixture::new();
            NativeWindow::new("Miuix hidden accessibility fixture")
                .visible(false)
                .render_when_hidden(true)
                .inner_size(460., 640.)
                .system_fonts(false)
                .configure(|ctx| NativeWindow::request_zoom(ctx, 1.25))
                .attach(app, move |ctx, window| {
                    let hidden = |w: &tauri::Window| w.is_visible().ok() == Some(false);
                    let popup_hidden = window
                        .get_window("miuix-popup")
                        .as_ref()
                        .is_some_and(|w| hidden(w) && w.is_focused().ok() == Some(false));
                    // Invoke must leave this hidden window unfocused. The
                    // explicit UIA SetFocus later grants keyboard focus as
                    // documented, so only require it before the first click.
                    if !hidden(window)
                        || (clicks == 0 && window.is_focused().ok() != Some(false))
                        || !popup_hidden
                        || !window.webviews().is_empty()
                    {
                        eprintln!("Expected hidden native windows without WebViews");
                        window.app_handle().exit(3);
                        return;
                    }
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let apply = ui.add(Button::new(INVOKE).width(208.).primary());
                        let target = ui.add(Button::new(FOCUS).width(208.));
                        if apply.clicked() {
                            clicks += 1;
                        }
                        // Response::has_focus also requires OS keyboard focus, so
                        // track the logical egui focus owner directly.
                        let focused = ctx.memory(|memory| memory.has_focus(target.id));
                        let state = match (clicks, focused, target.clicked()) {
                            (0, false, false) => READY,
                            (1, false, false) => APPLIED,
                            (1, true, false) => FOCUSED,
                            _ => BAD,
                        };
                        ui.add(Button::new(state).width(280.).enabled(false));
                        edits.show(ui);
                        if let Some(tx) = ready.take() {
                            let _ = tx.send(Owner {
                                hwnd: window.hwnd().expect("native HWND").0 as isize,
                                button_width_px: (apply.rect.width() * ctx.pixels_per_point())
                                    .round()
                                    as i32,
                            });
                        }
                    });
                })
                .map_err(|error| error.to_string())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("build hidden consumer");
    let handle = app.handle().clone();
    let worker = thread::spawn(move || {
        let status = match first_frame.recv_timeout(Duration::from_secs(25)) {
            Ok(owner) => match client::probe(owner) {
                Ok(true) => 0,
                Ok(false) => 4,
                Err(_) => 2,
            },
            Err(_) => 2,
        };
        handle.exit(status);
        status
    });
    let status = app.run_return(|_, _| {});
    if worker.join().ok() != Some(status) {
        std::process::exit(2);
    }
    match status {
        0 => println!("HIDDEN_UIA_OK"),
        4 => println!("HIDDEN_UIA_UNOBSERVABLE"),
        _ => {}
    }
    if status != 0 {
        std::process::exit(status);
    }
}
