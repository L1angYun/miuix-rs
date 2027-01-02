// SPDX-License-Identifier: GPL-3.0-only

//! Attaching a native surface without taking ownership of the application's event loop.

use super::{
    Content, FrameWake, Host, LABELS, MAIN, Result, View, Window, WindowBuilder, dialog,
    external_repaint::NativeWake,
};
use std::sync::{Arc, OnceLock, Weak};
use tauri::{App, Manager};

type Setup = Box<dyn FnOnce(&egui::Context)>;
pub(super) type Draw = Box<dyn FnMut(&egui::Context, &Window) + Send>;
type Failure = Box<dyn FnOnce(&str) + Send>;

// Keep the one-installation marker for the app's lifetime. A later, unrelated
// window reusing the owner label must not receive the retired owner's waker.
struct Installed(Weak<OnceLock<NativeWake>>);

#[derive(Clone, Copy, Default)]
struct PendingZoom(f32);

pub(super) fn contact_active(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.pointer.any_down() || i.any_touches())
}

/// One additional egui window in a Tauri application.
///
/// Uses the application's existing Wry loop. The application keeps its windows,
/// setup callback, plugins, state and exit policy. The extra window has a native
/// system frame, a wgpu surface and a hidden popup surface. No WebView is created.
/// Use `default-features = false` to omit the bundled gallery and its build script.
#[must_use = "Call attach in your application's setup callback"]
pub struct NativeWindow {
    title: String,
    size: (f64, f64),
    visible: bool,
    render_hidden: bool,
    fonts: bool,
    setup: Option<Setup>,
    failed: Option<Failure>,
}

impl NativeWindow {
    /// Start with a 420 × 740 logical pixel client area.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            size: (420., 740.),
            visible: true,
            render_hidden: false,
            fonts: true,
            setup: None,
            failed: None,
        }
    }

    /// Initial client size in logical pixels. Invalid sizes fail before creating a window.
    pub fn inner_size(mut self, width: f64, height: f64) -> Self {
        self.size = (width, height);
        self
    }

    /// Hidden windows normally stop drawing. Call [`Self::refresh`] after showing
    /// the window directly from the main thread.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Keep drawing while hidden. Useful for prewarming UI and testing the real
    /// surface without showing a window or giving it keyboard focus.
    /// This does not trigger continuous repainting.
    pub fn render_when_hidden(mut self, enabled: bool) -> Self {
        self.render_hidden = enabled;
        self
    }

    /// By default, use [`crate::system_fonts`] when available. Disable this if
    /// the application installs its own fonts in [`Self::configure`].
    pub fn system_fonts(mut self, enabled: bool) -> Self {
        self.fonts = enabled;
        self
    }

    /// Customize the egui context once, before the first layout.
    /// The host reserves the repaint callback for background invalidation.
    pub fn configure(mut self, configure: impl FnOnce(&egui::Context) + 'static) -> Self {
        self.setup = Some(Box::new(configure));
        self
    }

    /// Request a UI scale for the next native input batch, after any held
    /// buttons and touches are released. The last finite positive request wins.
    /// Use this in configure or the draw callback instead of mixing it with
    /// egui's set_zoom_factor, which commits after input conversion.
    pub fn request_zoom(ctx: &egui::Context, zoom: f32) {
        if !zoom.is_finite() || zoom <= 0. {
            return;
        }
        let changed = ctx.memory_mut(|m| {
            if m.options.zoom_factor == zoom {
                m.data.remove::<PendingZoom>(egui::Id::NULL);
                return false;
            }
            if m.data
                .get_temp::<PendingZoom>(egui::Id::NULL)
                .is_some_and(|z| z.0 == zoom)
            {
                return false;
            }
            m.data.insert_temp(egui::Id::NULL, PendingZoom(zoom));
            true
        });
        if changed {
            ctx.request_repaint();
        }
    }

    // Resolve once before take_zoomed, including when IME splits a frame.
    pub(crate) fn zoom_for_input(ctx: &egui::Context) -> (f32, bool) {
        let (current, pending) = ctx.memory(|m| {
            (
                m.options.zoom_factor,
                m.data.get_temp::<PendingZoom>(egui::Id::NULL),
            )
        });
        if pending.is_none() {
            return (current, false);
        }
        if contact_active(ctx) {
            return (current, true);
        }
        let zoom = ctx.memory_mut(|m| {
            if let Some(next) = m.data.remove_temp::<PendingZoom>(egui::Id::NULL) {
                m.options.zoom_factor = next.0;
            }
            m.options.zoom_factor
        });
        (zoom, false)
    }

    /// Receive a runtime rendering error on the main thread. The additional
    /// window is torn down without explicitly exiting the rest of the app.
    /// Initialization errors are returned directly by [`Self::attach`].
    pub fn on_error(mut self, failed: impl FnOnce(&str) + Send + 'static) -> Self {
        self.failed = Some(Box::new(failed));
        self
    }

    /// Get a lightweight repaint handle after the event loop starts. Unlike
    /// cloning the context, this does not retain the UI's font atlas or state.
    pub fn waker(window: &Window) -> Option<NativeWake> {
        if window.label() != LABELS[MAIN] {
            return None;
        }
        window.try_state::<Installed>()?.0.upgrade()?.get().cloned()
    }

    /// Recheck visibility after a main-thread show or hide command. Model changes
    /// can instead request a frame through a cloned `egui::Context`.
    pub fn refresh(window: &Window) {
        if let Some(wake) = Self::waker(window) {
            wake.visibility_changed();
        }
    }

    /// Add the window from the application's original `setup` callback.
    ///
    /// This registers one Wry event handler per application. The window labels
    /// `miuix` and `miuix-popup` must be free. In a pure native application, set
    /// `app.windows` to an empty list in the application's Tauri configuration.
    /// Other configured windows are left alone. The UI runs on the event thread.
    /// Do not block it or create windows from within the draw callback.
    ///
    /// ```no_run
    /// use miuix_tauri::{NativeWindow, egui, miuix::Switch, tauri};
    ///
    /// fn setup(app: &mut tauri::App) -> miuix_tauri::Result<()> {
    ///     let mut enabled = true;
    ///     NativeWindow::new("Settings").attach(app, move |ctx, _window| {
    ///         egui::CentralPanel::default().show(ctx, |ui| {
    ///             ui.horizontal(|ui| {
    ///                 ui.label("Notifications");
    ///                 ui.add(Switch::new(&mut enabled));
    ///             });
    ///         });
    ///     })?;
    ///     Ok(())
    /// }
    /// ```
    pub fn attach(
        self,
        app: &mut App,
        draw: impl FnMut(&egui::Context, &Window) + Send + 'static,
    ) -> Result<Window> {
        let (width, height) = self.size;
        if !valid_size(width, height) {
            return Err("Expected a finite, positive native window size".into());
        }
        if app.try_state::<Installed>().is_some() {
            return Err("A native Miuix host is already installed in this application".into());
        }
        for label in [LABELS[MAIN], dialog::LABELS[MAIN]] {
            if app.get_window(label).is_some() {
                return Err(format!("Native window label {label:?} is already in use").into());
            }
        }
        let ctx = egui::Context::default();
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        miuix::typography::set_platform_metrics(&ctx, true);
        miuix::symbols::set_desktop_coverage(&ctx, true);
        miuix::set_popup_filter(&ctx, crate::gpu::nav_filter);
        miuix::set_glass_popup_filter(&ctx, crate::gpu::popup_filter);
        if self.fonts
            && let Some(fonts) = crate::system_fonts()
        {
            ctx.set_fonts(fonts);
        }
        if let Some(setup) = self.setup {
            setup(&ctx);
        }
        let builder = WindowBuilder::new(&*app, LABELS[MAIN])
            .title(self.title)
            .inner_size(width, height)
            .visible(self.visible && !cfg!(windows))
            .focused(self.visible);
        let owner = builder.build()?;
        let mut view = match View::new(
            MAIN,
            owner.clone(),
            ctx,
            Content::Native(Box::new(draw)),
            false,
            false,
        ) {
            Ok(view) => view,
            Err(error) => {
                if let Some(popup) = app.get_window(dialog::LABELS[MAIN]) {
                    let _ = popup.destroy();
                }
                let _ = owner.destroy();
                return Err(error);
            }
        };
        view.render_hidden = self.render_hidden;
        // Install the HWND subclass before first show. Prewarming stays hidden.
        #[cfg(windows)]
        if self.visible
            && let Err(error) = owner.show()
        {
            view.stop();
            if let Some(popup) = view.remove_dialog() {
                let _ = popup.window.destroy();
            }
            let _ = owner.destroy();
            return Err(error.into());
        }
        let handle = Arc::new(OnceLock::new());
        if !app.manage(Installed(Arc::downgrade(&handle))) {
            if let Some(popup) = view.remove_dialog() {
                let _ = popup.window.destroy();
            }
            let _ = owner.destroy();
            return Err("Native Miuix host registration conflict".into());
        }
        app.wry_plugin(Host {
            views: [Some(view), None],
            #[cfg(feature = "demo")]
            smoke: None,
            wake: FrameWake::default(),
            attached: Some(Attached {
                handle,
                timer: None,
                failed: self.failed,
            }),
        });
        Ok(owner)
    }
}

fn valid_size(width: f64, height: f64) -> bool {
    [width, height]
        .into_iter()
        .all(|n| n.is_finite() && n >= 1. && n <= i32::MAX as f64)
}

pub(super) fn run(
    ctx: &egui::Context,
    raw: egui::RawInput,
    draw: impl FnMut(&egui::Context),
) -> egui::FullOutput {
    // egui 0.32 applies a pending set_zoom_factor by scaling the previous
    // input rect, ignoring the new one. Supply the current client size at the
    // committed zoom, including the first pass and concurrent DPI changes.
    if let Some(rect) = raw.screen_rect {
        ctx.input_mut_for(raw.viewport_id, |input| input.screen_rect = rect);
    }
    ctx.run(raw, draw)
}

pub(super) struct Attached {
    pub handle: Arc<OnceLock<NativeWake>>,
    pub timer: Option<super::timer::Timer>,
    pub failed: Option<Failure>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn zoom_requested_during_an_ime_commit_waits_for_the_whole_input_batch() {
        use egui::{Event, ImeEvent, TouchDeviceId, TouchId, TouchPhase, pos2};
        let ctx = egui::Context::default();
        let mut input = crate::Input::default();
        NativeWindow::request_zoom(&ctx, 2.);
        let (zoom, _) = NativeWindow::zoom_for_input(&ctx);
        let px = pos2(300., 420.);
        input.touch(TouchDeviceId(1), TouchId(2), TouchPhase::Start, px, None);
        let mut raw = input.take_zoomed(&ctx, [960, 1440], 1., 0., zoom);
        let commit = Event::Ime(ImeEvent::Commit("字".into()));
        raw.events.insert(0, commit.clone());
        let mut calls = 0;
        let out = super::super::ime::dispatch(raw, |part| {
            calls += 1;
            if calls == 1 {
                assert_eq!(part.events.as_slice(), std::slice::from_ref(&commit));
            } else {
                let [
                    Event::Touch { pos, .. },
                    Event::PointerMoved(cursor),
                    Event::PointerButton { pos: press, .. },
                ] = part.events.as_slice()
                else {
                    panic!("unexpected post-commit batch");
                };
                assert_eq!((*pos * 2., *cursor * 2., *press * 2.), (px, px, px));
            }
            Ok(run(&ctx, part, |ctx| {
                assert_eq!(ctx.pixels_per_point(), 2.);
                if calls == 1 {
                    NativeWindow::request_zoom(ctx, 1.);
                }
            }))
        })
        .unwrap();
        assert_eq!((calls, out.pixels_per_point), (2, 2.));
    }

    #[test]
    fn pending_zoom_uses_current_client_on_first_layout_and_monitor_changes() {
        let ctx = egui::Context::default();
        let family = egui::FontFamily::Name("custom".into());
        let mut fonts = egui::FontDefinitions::default();
        let names = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(family.clone(), names);
        ctx.set_fonts(fonts);
        let insets = miuix::WindowInsets::new([0, 36, 0, 0], [0; 4]);
        let mut input = crate::Input::default();
        let mut time = 0.;
        for (size, native, zoom) in [
            ([420, 740], 1., 1.25),
            ([900, 1260], 1.5, 0.8),
            ([420, 740], 1., 1.25),
        ] {
            ctx.set_zoom_factor(zoom);
            // Check the transition frame as well as the settled frame.
            for _ in 0..2 {
                let raw = input.take_zoomed(&ctx, size, native, time, ctx.zoom_factor());
                time += 0.016;
                let _ = run(&ctx, raw, |ctx| {
                    assert_eq!(ctx.pixels_per_point(), native * zoom);
                    assert_eq!(
                        (ctx.screen_rect().size() * ctx.pixels_per_point()).round(),
                        egui::vec2(size[0] as f32, size[1] as f32)
                    );
                    egui::CentralPanel::default().show(ctx, |ui| {
                        insets.scope(ui, |ui| {
                            let top = miuix::WindowInsets::safe_insets(ui).top;
                            assert!((top * ui.pixels_per_point() - 36.).abs() < 0.001);
                            ui.label(egui::RichText::new("SDK").family(family.clone()));
                        });
                    });
                });
            }
        }
    }

    #[test]
    fn removing_the_owner_retires_the_waker_and_unused_error_handler() {
        let handle = Arc::new(OnceLock::new());
        let installed = Installed(Arc::downgrade(&handle));
        let model = Arc::new(());
        let observed = Arc::downgrade(&model);
        let mut host = Host {
            views: [None, None],
            #[cfg(feature = "demo")]
            smoke: None,
            wake: FrameWake::default(),
            attached: Some(Attached {
                handle,
                timer: None,
                failed: Some(Box::new(move |_| {
                    drop(model);
                    panic!("ordinary teardown must not call on_error");
                })),
            }),
        };
        assert!(installed.0.upgrade().is_some() && observed.upgrade().is_some());
        host.destroyed(MAIN);
        // The Wry plugin and installed marker both remain in the application.
        assert!(installed.0.upgrade().is_none() && observed.upgrade().is_none());
        assert!(super::super::dispatch::route(&mut host.views, LABELS[MAIN]).is_none());
    }

    #[test]
    fn invalid_geometry_fails_before_attaching_a_window() {
        for invalid in [-1., 0., f64::NAN, f64::INFINITY, f64::MAX] {
            assert!(!valid_size(invalid, 720.) && !valid_size(420., invalid));
        }
        assert!(valid_size(420.5, 740.5));
    }
}
