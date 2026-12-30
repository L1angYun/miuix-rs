// SPDX-License-Identifier: GPL-3.0-only
// Failed attachment must not alter application windows or invoke UI callbacks.
use miuix_tauri::NativeWindow;
use raw_window_handle::HasWindowHandle;
use std::{
    process::ExitCode,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{App, AppHandle, Manager, RunEvent, Window, window::WindowBuilder};

const STATUS: u8 = 41;
const INVALID: &str = "Expected a finite, positive native window size";
static CALLBACK: AtomicBool = AtomicBool::new(false);

fn existing(app: &App, label: &str) -> tauri::Result<Window> {
    WindowBuilder::new(app, label)
        .title(format!("Original {label}"))
        .visible(false)
        .focused(false)
        .focusable(false)
        .skip_taskbar(true)
        .build()
}

fn unchanged(app: &AppHandle, originals: &[Window]) {
    assert!(
        !CALLBACK.load(Ordering::SeqCst),
        "ran a callback during preflight"
    );
    assert!(app.webviews().is_empty(), "unexpected WebView");
    let windows = app.windows();
    assert_eq!(windows.len(), originals.len(), "unexpected window count");
    for before in originals {
        let label = before.label();
        let after = &windows[label];
        // Tauri's Window equality only compares labels.
        let original = before.window_handle().expect("original handle");
        let registered = after.window_handle().expect("registered handle");
        assert!(original.as_raw() == registered.as_raw(), "replaced {label}");
        assert_eq!(after.title().expect("title"), format!("Original {label}"));
        assert!(!after.is_visible().expect("visibility"), "showed {label}");
        assert!(after.webviews().is_empty());
        assert!(NativeWindow::waker(after).is_none(), "claimed {label}");
    }
}

fn reject(app: &mut App, originals: &[Window], size: (f64, f64), reason: &str) {
    unchanged(app.handle(), originals);
    let result = NativeWindow::new("Must not open")
        .visible(false)
        .system_fonts(false)
        .inner_size(size.0, size.1)
        .configure(|_| CALLBACK.store(true, Ordering::SeqCst))
        .on_error(|_| CALLBACK.store(true, Ordering::SeqCst))
        .attach(app, |_, _| CALLBACK.store(true, Ordering::SeqCst));
    let Err(error) = result else {
        panic!("unexpected successful attachment");
    };
    // A late GPU or window creation error must not satisfy this assertion.
    assert_eq!(error.to_string(), reason);
    unchanged(app.handle(), originals);
}

fn main() -> ExitCode {
    let originals = Arc::new(OnceLock::<[Window; 2]>::new());
    let record = Arc::clone(&originals);
    let app = tauri::Builder::default()
        .setup(move |app| {
            // Neither label exists yet, so a collision cannot mask bad geometry.
            reject(app, &[], (f64::NAN, 740.), INVALID);
            reject(app, &[], (420., 0.), INVALID);

            // Occupy the popup label first. The main label must remain available.
            let popup = existing(app, "miuix-popup")?;
            reject(
                app,
                std::slice::from_ref(&popup),
                (420., 740.),
                r#"Native window label "miuix-popup" is already in use"#,
            );

            // NativeWindow checks the owner first. Keep both host windows alive
            // throughout the test; no destroy/recreate race or sleeps.
            let owner = existing(app, "miuix")?;
            let both = [popup, owner];
            reject(
                app,
                &both,
                (420., 740.),
                r#"Native window label "miuix" is already in use"#,
            );
            reject(app, &both, (420., f64::INFINITY), INVALID);
            assert!(record.set(both).is_ok());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("build rejection fixture");

    let requested = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&requested);
    let code = app.run_return(move |app, event| match event {
        RunEvent::Ready => {
            unchanged(app, originals.get().expect("setup did not run"));
            app.exit(i32::from(STATUS));
        }
        RunEvent::ExitRequested { code, .. } => {
            assert_eq!(code, Some(i32::from(STATUS)));
            unchanged(app, originals.get().expect("lost originals"));
            observed.store(true, Ordering::SeqCst);
        }
        _ => {}
    });
    assert!(requested.load(Ordering::SeqCst), "missing exit request");
    assert_eq!(code, i32::from(STATUS));
    assert!(!CALLBACK.load(Ordering::SeqCst));
    println!("NATIVE_REJECT_OK {code}");
    ExitCode::from(STATUS)
}
