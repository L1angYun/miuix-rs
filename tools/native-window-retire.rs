// SPDX-License-Identifier: GPL-3.0-only
// Standalone consumer. Destroy the attachment, then exercise the app's close policy.
use miuix_tauri::NativeWindow;
use raw_window_handle::HasWindowHandle;
use std::{
    process::ExitCode,
    sync::{
        Arc, OnceLock,
        mpsc::{self, TryRecvError},
    },
    thread,
    time::Duration,
};
use tauri::{Manager, RunEvent, Window, WindowEvent, window::WindowBuilder};

const STATUS: u8 = 43;

#[derive(Debug, PartialEq, Eq)]
enum Phase {
    Starting,
    Ready,
    Destroying,
    ClosingMain,
    Vetoed,
    Exiting,
    ExitRequested,
}

fn main() -> ExitCode {
    // A stalled event loop cannot service app.exit(). Bound standalone runs too.
    let (finish, done) = mpsc::channel();
    let watchdog = thread::spawn(move || {
        if let Err(mpsc::RecvTimeoutError::Timeout) = done.recv_timeout(Duration::from_secs(35)) {
            std::process::exit(124);
        }
    });
    // The sole sender belongs to on_error. Empty means live, Disconnected means
    // dropped unused, and a message means the callback was incorrectly invoked.
    let (failed, errors) = mpsc::channel();
    let original = Arc::new(OnceLock::<(Window, Window)>::new());
    let record = original.clone();
    let app = tauri::Builder::default()
        .setup(move |app| {
            let main = WindowBuilder::new(&*app, "main")
                .visible(false)
                .focused(false)
                .focusable(false)
                .skip_taskbar(true)
                .build()?;
            let owner = NativeWindow::new("Retire hidden panel")
                .visible(false)
                .system_fonts(false)
                .on_error(move |reason| failed.send(reason.to_owned()).expect("error receiver"))
                .attach(app, |_, _| {})
                .expect("attach");
            assert!(record.set((main, owner)).is_ok());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("consumer bootstrap");

    let (exited, exit_seen) = mpsc::channel();
    let mut phase = Phase::Starting;
    let mut destroyed = std::collections::HashSet::new();
    let code = app.run_return(move |app, event| match event {
        RunEvent::Ready => {
            assert_eq!(phase, Phase::Starting);
            assert!(app.webviews().is_empty());
            assert_eq!(app.windows().len(), 3);
            for label in ["main", "miuix", "miuix-popup"] {
                let win = app.get_window(label).expect("missing window");
                assert!(!win.is_visible().expect("visibility"), "{label} was shown");
            }
            phase = Phase::Ready;
        }
        RunEvent::MainEventsCleared if phase == Phase::Ready => {
            let (_, owner) = original.get().expect("setup");
            assert!(NativeWindow::waker(owner).is_some());
            assert_eq!(errors.try_recv(), Err(TryRecvError::Empty));
            phase = Phase::Destroying;
            owner.destroy().expect("destroy owner");
        }
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::Destroyed,
            ..
        } => {
            assert_eq!(phase, Phase::Destroying);
            assert!(matches!(label.as_str(), "miuix" | "miuix-popup"));
            assert!(app.get_window(&label).is_none());
            assert!(destroyed.insert(label), "duplicate destruction");
            // The OS may destroy the owned popup before its owner.
            if destroyed.len() == 2 {
                let (main, owner) = original.get().expect("setup");
                assert!(NativeWindow::waker(owner).is_none());
                assert_eq!(errors.try_recv(), Err(TryRecvError::Disconnected));
                phase = Phase::ClosingMain;
                main.close().expect("request host close");
            }
        }
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::CloseRequested { api, .. },
            ..
        } => {
            assert_eq!(label, "main");
            assert_eq!(phase, Phase::ClosingMain);
            api.prevent_close();
            phase = Phase::Vetoed;
        }
        RunEvent::MainEventsCleared if phase == Phase::Vetoed => {
            assert_eq!(app.windows().len(), 1);
            let (main, _) = original.get().expect("setup");
            let current = app.get_window("main").expect("host lost");
            assert!(!current.is_visible().expect("host visibility"));
            assert!(
                main.window_handle().unwrap().as_raw() == current.window_handle().unwrap().as_raw()
            );
            phase = Phase::Exiting;
            app.exit(i32::from(STATUS));
        }
        RunEvent::ExitRequested { code, .. } => {
            assert_eq!(phase, Phase::Exiting);
            assert_eq!(code, Some(i32::from(STATUS)));
            phase = Phase::ExitRequested;
        }
        RunEvent::Exit => {
            assert_eq!(phase, Phase::ExitRequested);
            exited.send(()).expect("exit receiver");
        }
        _ => {}
    });
    exit_seen.try_recv().expect("missing Exit");
    assert_eq!(code, i32::from(STATUS));
    finish.send(()).expect("watchdog");
    watchdog.join().expect("watchdog");
    println!("NATIVE_RETIRE_OK {code}");
    ExitCode::from(STATUS)
}
