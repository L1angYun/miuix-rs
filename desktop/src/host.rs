// SPDX-License-Identifier: GPL-3.0-only

//! Native Tauri surfaces sharing one Tao event loop. No WebViews.
#[cfg(windows)]
mod accessibility;
mod dialog;
mod dispatch;
mod external_repaint;
mod native;
mod timer;
use external_repaint::ExternalRepaint;
pub use external_repaint::NativeWake;
pub use native::NativeWindow;
#[cfg(windows)]
mod ime;
#[cfg(test)]
mod isolated_input;
#[cfg(feature = "demo")]
mod smoke;
#[cfg(test)]
mod tests;

#[cfg(feature = "demo")]
use crate::{Gallery, caption};
use crate::{Gpu, Input, Result};
use dialog::Dialog;
#[cfg(feature = "demo")]
use smoke::Smoke;
#[cfg(feature = "demo")]
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use tauri::{EventLoopMessage as AppEvent, Window, window::WindowBuilder};
use tauri_runtime_wry::{
    self as runtime, EventLoopIterationContext, Message, Plugin, PluginBuilder, WebContextStore,
    WindowMessage,
    tao::{
        event::{Event, StartCause, WindowEvent},
        event_loop::{ControlFlow, EventLoopProxy, EventLoopWindowTarget},
    },
};

const MAIN: usize = 0;
const COLORS: usize = 1;
const LABELS: [&str; 2] = ["miuix", "miuix-colors"];
#[cfg(feature = "demo")]
const MIN_WIDTH: f64 = 380.;
#[cfg(feature = "demo")]
const MIN_HEIGHT: f64 = 600.;
#[cfg(any(feature = "demo", test))]
const DEMO_SIZE: (f64, f64) = (420., 840.);
#[cfg(feature = "demo")]
const WINDOW_GAP: f64 = 24.;

#[cfg(feature = "demo")]
pub fn run(
    ctx: egui::Context,
    ui: Gallery,
    smoke: bool,
    observe_idle: bool,
    two_windows: bool,
    custom_caption: bool,
    surface_csv: Option<&std::path::Path>,
) -> Result<()> {
    let destination = surface_csv.map(std::fs::File::create_new).transpose()?;
    let _watchdog = observe_idle.then(smoke::watchdog);
    // Input comes from WindowEvent and the native IME bridge. On Windows
    // subscribing to raw DeviceEvent would also wake Tao for every mouse report.
    let mut app = tauri::Builder::default()
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .build(tauri::generate_context!())?;
    let (mut w, mut h) = if ui.demo.is_some() {
        DEMO_SIZE
    } else {
        (960., 646.)
    };
    let (mut cw, mut ch) = DEMO_SIZE;
    let mut positions = None;
    if let Some(m) = app.primary_monitor()? {
        // Leave room for the system frame and taskbar. Center the pair as a
        // group, allowing overlap only if the two minimum sizes cannot fit.
        let area = m.work_area().size.to_logical::<f64>(m.scale_factor());
        let max_w = (area.width - 32.).max(MIN_WIDTH);
        let max_h = (area.height - 60.).max(MIN_HEIGHT);
        w = w.min(max_w);
        h = h.min(max_h);
        if two_windows {
            cw = cw.min((max_w - MIN_WIDTH - WINDOW_GAP).max(MIN_WIDTH));
            ch = ch.min(max_h);
            w = w.min((max_w - cw - WINDOW_GAP).max(MIN_WIDTH));
            let width = (w + cw + WINDOW_GAP).min(max_w);
            let origin = m.work_area().position.to_logical::<f64>(m.scale_factor());
            let x = origin.x + (area.width - width) / 2.;
            let y = origin.y + (max_h - h.max(ch)) / 2. + 12.;
            positions = Some((x, x + width - cw, y));
        }
    }
    let main = WindowBuilder::new(&app, LABELS[MAIN])
        .title("Miuix  ·  Rust")
        .decorations(!custom_caption)
        .inner_size(w, h)
        .min_inner_size(MIN_WIDTH, MIN_HEIGHT)
        .visible(!smoke && !cfg!(windows));
    let main = if smoke {
        main.focused(false).focusable(false).skip_taskbar(true)
    } else {
        main
    };
    let main = match positions {
        Some((x, _, y)) => main.position(x, y),
        None => main.center(),
    }
    .build()?;

    // Create both windows before entering Wry's event callbacks. On Windows
    // the parent is also the native owner, including minimize and close.
    let child = if two_windows {
        let builder = WindowBuilder::new(&app, LABELS[COLORS])
            .parent(&main)?
            .title("Miuix  ·  Color")
            .decorations(!custom_caption)
            .inner_size(cw, ch)
            .min_inner_size(MIN_WIDTH, MIN_HEIGHT)
            .visible(!smoke && !cfg!(windows));
        let builder = if smoke {
            builder.focused(false).focusable(false).skip_taskbar(true)
        } else {
            builder
        };
        let window = match positions {
            Some((_, x, y)) => builder.position(x, y),
            None => builder,
        }
        .build()?;
        let dark = ctx.style().visuals.dark_mode;
        let color_ctx = egui::Context::default();
        color_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut color_ui = Gallery::new(&color_ctx, dark);
        color_ui.demo = Some(crate::demo::Demo::new(2, dark, false));
        Some(View::new(
            COLORS,
            window,
            color_ctx,
            Content::Demo(Box::new(color_ui)),
            smoke,
            custom_caption,
        )?)
    } else {
        None
    };
    let main = View::new(
        MAIN,
        main,
        ctx,
        Content::Demo(Box::new(ui)),
        smoke,
        custom_caption,
    )?;
    let completed = smoke.then(|| Arc::new(AtomicBool::new(false)));
    let mut views = [Some(main), child];
    // AccessKit's HWND subclass must be installed before the first show.
    #[cfg(windows)]
    if !smoke {
        for view in views.iter().flatten() {
            view.window.show()?;
        }
    }
    let capture = destination.map(|file| {
        let timing = crate::gpu::surface_timing::Capture::new();
        for (view, label) in views.iter_mut().zip(LABELS) {
            if let Some(view) = view {
                view.gpu.surface_timing = Some(timing.stream(label));
            }
        }
        (timing, file)
    });
    app.wry_plugin(Host {
        attached: None,
        views,
        wake: FrameWake::default(),
        smoke: completed.as_ref().map(|done| {
            (
                Smoke::new(two_windows).with_idle(observe_idle),
                Arc::clone(done),
            )
        }),
    });
    let status = app.run_return(|_, _| {});
    if let Some((timing, file)) = capture {
        timing.write(std::io::BufWriter::new(file), smoke)?;
    }
    if status != 0 {
        return Err(format!("Window exited with status {status}").into());
    }
    if completed.is_some_and(|done| !done.load(Ordering::Acquire)) {
        return Err("Tauri exited before the smoke test completed".into());
    }
    Ok(())
}

struct PendingFrame {
    output: (egui::FullOutput, bool),
    // The minimum interval starts at acquisition failure, not when a
    // worker's absolute deadline reaches the event thread.
    earliest_retry: Instant,
    retry_at: Instant,
    after_present: Option<Instant>,
    stale: bool,
}

impl PendingFrame {
    fn refresh(self, (mut out, popup): (egui::FullOutput, bool)) -> (egui::FullOutput, bool) {
        // The renderer has not seen the earlier atlas updates. Keep those in
        // order, but only present the current layout, cursor and IME anchor.
        let mut textures = self.output.0.textures_delta;
        // Like epaint's TextureManager::set, a full image supersedes all
        // earlier writes to its ID. Otherwise each DPI change during a run
        // of surface timeouts can retain another complete font atlas.
        // Managed IDs are monotonic. A previous frame's freed masks can
        // never appear in this one, even if no new texture is uploaded.
        // Keep the frees for resources already on the GPU. The *current*
        // frees only take effect after its shapes have been drawn.
        if !textures.set.is_empty()
            && (!textures.free.is_empty() || !out.textures_delta.set.is_empty())
        {
            let obsolete: std::collections::HashSet<_> = out
                .textures_delta
                .set
                .iter()
                .filter_map(|(id, delta)| delta.pos.is_none().then_some(*id))
                .chain(
                    textures
                        .free
                        .iter()
                        .copied()
                        .filter(|id| matches!(id, egui::TextureId::Managed(_))),
                )
                .collect();
            if !obsolete.is_empty() {
                textures.set.retain(|(id, _)| !obsolete.contains(id));
            }
        }
        textures.append(out.textures_delta);
        out.textures_delta = textures;
        (out, popup)
    }
}

#[derive(Default)]
struct Repaint {
    next: Option<Instant>,
    pending: Option<PendingFrame>,
    retry_count: u32,
}

impl Repaint {
    const RETRY: Duration = Duration::from_millis(33);
    const FAST_RETRIES: u32 = 3;
    // Bound the wait for recovery even when there is no new OS event.
    const MAX_RETRY: Duration = Duration::from_secs(1);

    // Never postpone an earlier retry or window check, or wake a suspended view.
    fn advance_retry(&mut self, at: Instant) {
        if let Some(frame) = &mut self.pending {
            frame.retry_at = frame.retry_at.min(at.max(frame.earliest_retry));
            self.next = self.next.map(|next| next.min(frame.retry_at));
        }
    }

    fn activity(&mut self, now: Instant) {
        if self.pending.is_some() {
            self.advance_retry(now + Self::RETRY);
            self.retry_count = 0;
        }
    }

    // A future timer may fall inside a long backoff. Try the saved frame
    // then, without resetting the failure count. Once overdue, the same
    // timer must not keep pulling every subsequent retry forward.
    fn honor_timer(&mut self, now: Instant) {
        if let Some(at) = self.pending.as_ref().and_then(|frame| frame.after_present)
            && at > now
        {
            self.advance_retry(at);
        }
    }

    fn expose(&mut self, now: Instant, from_dialog: bool, popup_shown: bool) {
        // Only the visible surface needs new pixels. Painting the covered
        // owner would redraw the popup again.
        if from_dialog != popup_shown {
            return;
        }
        self.activity(now);
        // A pending presentation already satisfies an OS paint request.
        // A suspended surface has no deadline, so let exposure wake it.
        if self.pending.is_none() || self.next.is_none() {
            self.next = Some(now);
        }
    }

    fn request(&mut self, now: Instant, check_window: bool) {
        self.activity(now);
        if let Some(frame) = &mut self.pending {
            // The pending output predates this input. Draw again after the
            // surface recovers, even if the saved egui output was idle.
            frame.after_present = Some(now);
        }
        // Focus, minimization and close handling must run even during backoff.
        if check_window || !self.wait_for_retry(now) {
            self.next = Some(now);
        }
    }

    fn wait_for_retry(&mut self, now: Instant) -> bool {
        if let Some(frame) = &self.pending
            && frame.retry_at > now
        {
            self.next = Some(frame.retry_at);
            return true;
        }
        false
    }

    fn timed_out(
        &mut self,
        now: Instant,
        output: (egui::FullOutput, bool),
        after_present: Option<Instant>,
    ) {
        // A saved animation deadline or queued input stays on the same frame
        // throughout recovery. Give it a few fast retries, but don't treat
        // that unchanged deadline as new activity forever.
        self.retry_count = self.retry_count.saturating_add(1);
        let fast = if after_present.is_some() {
            Self::FAST_RETRIES
        } else {
            1
        };
        let exponent = self.retry_count.saturating_sub(fast);
        let delay = (Self::RETRY * 2u32.saturating_pow(exponent)).min(Self::MAX_RETRY);
        let retry_at = now + delay;
        self.pending = Some(PendingFrame {
            output,
            earliest_retry: now + Self::RETRY,
            retry_at,
            after_present,
            stale: false,
        });
        self.next = Some(retry_at);
        self.honor_timer(now);
    }

    fn invalidate_layout(&mut self) {
        if let Some(pending) = &mut self.pending {
            pending.stale = true;
        }
    }

    // A future timer is real idle work to measure. Never wait for it to
    // disappear before starting the sample, or a periodic repaint can hide.
    #[cfg(any(feature = "demo", test))]
    fn can_observe_idle(&self, now: Instant) -> bool {
        self.pending.is_none() && self.next.is_none_or(|at| at > now)
    }

    fn deadline(started: Instant, delay: Duration) -> Option<Instant> {
        // Keep the original egui deadline across presentation and retries.
        if delay == Duration::MAX {
            None
        } else {
            started.checked_add(delay)
        }
    }
}

#[derive(Default)]
struct Visibility {
    checked: bool,
    suspended: bool,
}

impl Visibility {
    fn update(
        &mut self,
        size: [u32; 2],
        smoke: bool,
        hidden: impl FnOnce() -> Result<bool>,
    ) -> Result<bool> {
        // Tao sends WM_SIZE on minimize and restore. Avoid a synchronous
        // Wry getter on every Windows animation frame between state changes.
        // A sleeping window must always recheck on its first new wake.
        let check = !cfg!(windows) || !self.checked || self.suspended;
        self.suspended = size.contains(&0) || (!smoke && check && hidden()?);
        self.checked = true;
        Ok(self.suspended)
    }
}

enum Content {
    #[cfg(feature = "demo")]
    Demo(Box<Gallery>),
    Native(native::Draw),
}

struct View {
    external: Option<ExternalRepaint>,
    render_hidden: bool,
    window: Window,
    #[cfg(feature = "demo")]
    caption: caption::State,
    dialog: Option<Dialog>,
    ctx: egui::Context,
    ui: Content,
    gpu: Gpu,
    size: [u32; 2],
    scale: f32,
    input: Input,
    #[cfg(windows)]
    ime: ime::Bridge,
    #[cfg(windows)]
    accessibility: accessibility::Bridge,
    focus: dialog::Focus,
    visibility: Visibility,
    escape: bool,
    // Remember the actual surface even if an active popup was destroyed.
    cursor: (bool, egui::CursorIcon),
    start: Instant,
    repaint: Repaint,
    close_requested: bool,
    closing: bool,
    smoke: bool,
    #[cfg(feature = "demo")]
    probe: smoke::Probe,
    frames: u64,
}

impl View {
    fn new(
        slot: usize,
        window: Window,
        ctx: egui::Context,
        ui: Content,
        smoke: bool,
        custom_caption: bool,
    ) -> Result<Box<Self>> {
        #[cfg(not(feature = "demo"))]
        debug_assert!(!custom_caption);
        // Wry cannot synchronously create a new native window from a plugin
        // callback. Prebuild its hidden surface before entering the event loop.
        let dialog = Dialog::new(&window, slot, smoke)?;
        #[cfg(feature = "demo")]
        if smoke {
            smoke::check_hidden(&window)?;
            smoke::check_hidden(&dialog.window)?;
        }
        let mut gpu = pollster::block_on(Gpu::new(Some(window.clone())))?;
        gpu.attach_dialog(dialog.window.clone())?;
        gpu.install(&ctx);
        let mut ui = ui;
        let input = match &mut ui {
            #[cfg(feature = "demo")]
            Content::Demo(gallery) => {
                if let Some(demo) = &mut gallery.demo {
                    demo.native_launch();
                    Input::for_window(window.theme().ok())
                } else {
                    Input::default()
                }
            }
            Content::Native(_) => Input::for_window(window.theme().ok()),
        };
        let start = Instant::now();
        Ok(Box::new(Self {
            size: window.inner_size()?.into(),
            scale: window.scale_factor()? as f32,
            #[cfg(windows)]
            accessibility: accessibility::Bridge::new(&window, &dialog.window, smoke),
            window,
            external: None,
            render_hidden: false,
            #[cfg(feature = "demo")]
            caption: caption::State::new(custom_caption),
            dialog: Some(dialog),
            ctx,
            ui,
            gpu,
            input,
            #[cfg(windows)]
            ime: ime::Bridge(slot),
            focus: dialog::Focus::new(),
            visibility: Visibility::default(),
            escape: false,
            cursor: (false, egui::CursorIcon::Default),
            start,
            repaint: Repaint {
                next: Some(start),
                ..Default::default()
            },
            close_requested: false,
            closing: false,
            smoke,
            #[cfg(feature = "demo")]
            probe: smoke::Probe::new(),
            frames: 0,
        }))
    }

    fn redraw(&mut self) {
        if !self.closing {
            let check_window = self.focus.dirty || self.close_requested || !self.visibility.checked;
            self.repaint.request(Instant::now(), check_window);
        }
    }

    fn stop(&mut self) {
        #[cfg(windows)]
        {
            self.ime.clear(&mut self.input);
            self.accessibility.stop(&self.ctx);
        }
        self.closing = true;
        self.repaint.next = None;
    }

    fn dialog_active(&self) -> bool {
        self.dialog.as_ref().is_some_and(|d| d.active)
    }

    fn dismiss(&mut self) {
        self.escape = true;
        self.redraw();
    }

    fn remove_dialog(&mut self) -> Option<Dialog> {
        let dialog = self.dialog.take()?;
        #[cfg(windows)]
        if dialog.active {
            self.ime.clear(&mut self.input);
        }
        #[cfg(windows)]
        self.accessibility.remove_dialog(&self.ctx);
        self.gpu.detach_dialog();
        if dialog.active && !self.closing {
            self.focus.dirty = true;
            self.dismiss();
        }
        Some(dialog)
    }

    fn apply_focus(&mut self, event: &WindowEvent<'_>) {
        self.repaint.invalidate_layout();
        self.input.handle(event, self.scale);
    }

    fn handle(&mut self, event: &WindowEvent<'_>, dialog: bool) {
        if self.closing {
            return;
        }
        #[cfg(feature = "demo")]
        if self.smoke && !smoke::accepts_event(event) {
            return;
        }
        #[cfg(feature = "demo")]
        if self.caption.observe(event, dialog) {
            self.repaint.invalidate_layout();
        }
        #[cfg(windows)]
        if self.ime.drain(&mut self.input) {
            self.redraw();
        }
        let active = self.dialog_active();
        match event {
            WindowEvent::Focused(focused) => {
                if let Some(event) = self.focus.observe(*focused, dialog, active) {
                    self.apply_focus(&event);
                } else if dialog && active && !*focused {
                    // A release may arrive before render reconciles the two
                    // native handles. A normal handoff hides the child only
                    // after marking it inactive, so its releases still pass.
                    self.input.cancel_pointer_capture();
                }
                self.visibility.checked = false;
                self.redraw();
                return;
            }
            WindowEvent::DecorationsClick if !dialog && active => {
                self.dismiss();
                return;
            }
            WindowEvent::Moved(position) => {
                // WM_WINDOWPOSCHANGED supplies an outer origin. A button or
                // wheel event need not carry a new client-relative mouse move.
                // Recover against the input HWND on demand, keeping the last
                // coordinates for any release still under capture.
                #[cfg(windows)]
                if !dialog || active {
                    self.input.invalidate_cursor();
                }
                // Moving a client-sized popup changes only its native
                // origin. Coalesce those notifications in render_due without
                // bringing forward an animation timer or replaying input.
                if let Some(child) = &mut self.dialog {
                    child.alignment.moved(dialog, *position);
                }
                return;
            }
            WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Resumed => {
                if let Some(child) = &mut self.dialog {
                    child.alignment.dirty = true;
                }
                if dialog {
                    if active && !self.visibility.suspended {
                        self.redraw();
                    }
                    return;
                }
                if dispatch::update_viewport(dialog, event, &mut self.size, &mut self.scale) {
                    self.repaint.invalidate_layout();
                }
                #[cfg(target_os = "linux")]
                if matches!(event, WindowEvent::Resized(_))
                    && let Ok(observed) = self.window.scale_factor()
                    && dispatch::sync_gtk_scale(&mut self.input, &mut self.scale, observed)
                {
                    self.repaint.invalidate_layout();
                }
                self.visibility.checked = false;
            }
            WindowEvent::ThemeChanged(_) if !dialog => {}
            _ if !dialog::accepts_input(event, dialog, active) => return,
            #[cfg(windows)]
            WindowEvent::ReceivedImeText(text) if self.ctx.wants_keyboard_input() => {
                ime::fallback_commit(&mut self.input, text);
                self.redraw();
                return;
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. }
                if self.input.needs_cursor() =>
            {
                let window = self
                    .dialog
                    .as_ref()
                    .filter(|_| dialog)
                    .map_or(&self.window, |d| &d.window);
                if let Some(moved) = dialog::recover_cursor(event, window) {
                    self.input.handle(&moved, self.scale);
                }
            }
            _ => {}
        }
        if self.input.handle(event, self.scale) {
            self.redraw();
        }
    }

    fn output(&mut self, probe: bool) -> Result<(egui::FullOutput, bool)> {
        let _drawing = self.external.as_ref().map(ExternalRepaint::drawing);
        let (zoom, deferred_zoom) = match &self.ui {
            #[cfg(feature = "demo")]
            Content::Demo(gallery) => (
                gallery
                    .demo
                    .as_ref()
                    .map_or(1., crate::demo::Demo::density_scale),
                false,
            ),
            Content::Native(_) => NativeWindow::zoom_for_input(&self.ctx),
        };
        #[cfg(windows)]
        if !self.smoke {
            // The popup is aligned to this same client origin after layout.
            self.input
                .refresh_dpi_hover(&self.ctx, self.size, self.scale, || {
                    dialog::client_cursor(&self.window)
                });
        }
        let mut raw = self.input.take_zoomed(
            &self.ctx,
            self.size,
            self.scale,
            self.start.elapsed().as_secs_f64(),
            zoom,
        );
        if std::mem::take(&mut self.escape) {
            dialog::send_escape(&mut raw);
        }
        #[cfg(windows)]
        {
            let popup = self.dialog_active();
            self.accessibility.input(&mut raw, popup);
        }
        #[cfg(windows)]
        let out = ime::dispatch(raw, |input| self.draw(input, probe))?;
        #[cfg(not(windows))]
        let out = self.draw(raw, probe)?;
        let mut out = out;
        // A release must finish in its original coordinate space. Repaint
        // once after it, without polling while a contact is held.
        if deferred_zoom
            && !native::contact_active(&self.ctx)
            && let Some(root) = out.viewport_output.get_mut(&egui::ViewportId::ROOT)
        {
            root.repaint_delay = Duration::ZERO;
        }
        let popup = miuix::take_window_popup(&self.ctx);
        #[cfg(feature = "demo")]
        if self.smoke {
            // No clipboard writes or external links, including the owner-only
            // frames before and after the popup probe.
            smoke::check_output(&out.platform_output)?;
        }
        if !self.smoke {
            match &mut self.ui {
                Content::Native(_) => {
                    if !self.input.clipboard_output(&out.platform_output) {
                        eprintln!("Native clipboard copy failed");
                    }
                }
                #[cfg(feature = "demo")]
                Content::Demo(gallery) => {
                    if let Some(message) = self.input.output(&out.platform_output)
                        && let Some(demo) = &mut gallery.demo
                    {
                        demo.link_feedback(message);
                        if let Some(root) = out.viewport_output.get_mut(&egui::ViewportId::ROOT) {
                            root.repaint_delay = Duration::ZERO;
                        }
                    }
                }
            }
        }
        Ok((out, popup))
    }

    fn draw(&mut self, raw: egui::RawInput, _probe: bool) -> Result<egui::FullOutput> {
        #[cfg(feature = "demo")]
        let covered = self.dialog_active() || self.smoke;
        match &mut self.ui {
            Content::Native(draw) => Ok(native::run(&self.ctx, raw, |ctx| draw(ctx, &self.window))),
            #[cfg(feature = "demo")]
            Content::Demo(gallery) => {
                let probe = _probe;
                let mut raw = raw;
                if self.frames == 0
                    && let Some(demo) = &gallery.demo
                {
                    demo.prime_font_coverage(&self.ctx, raw.system_theme);
                }
                if covered {
                    // Draw the same client area, but leave drag, resize and caption
                    // actions to the owner after the popup has fully disappeared.
                    let maximized = self.caption.maximized_if_visible(&self.window)?;
                    if probe {
                        self.probe.begin(&mut raw);
                    }
                    Ok(self.ctx.run(raw, |ctx| {
                        if let Some(maximized) = maximized {
                            let _ = caption::show(ctx, gallery, maximized);
                        } else {
                            gallery.show(ctx);
                        }
                        if probe {
                            self.probe.show(ctx);
                        }
                    }))
                } else {
                    caption::render(&self.window, &self.ctx, raw, gallery, &mut self.caption)
                }
            }
        }
    }

    fn render(
        &mut self,
        #[cfg(feature = "demo")] slot: usize,
        #[cfg(feature = "demo")] mut counts: Option<&mut smoke::Idle>,
    ) -> Result<()> {
        let smoke = self.smoke;
        let started = Instant::now();
        self.repaint.next = None;
        // A Tauri close listener may veto the request. An accepted request
        // drops the runtime's native handle before Tao delivers Destroyed.
        if std::mem::take(&mut self.close_requested) && self.window.is_visible().is_err() {
            self.stop();
            return Ok(());
        }
        let was_suspended = self.visibility.suspended;
        let suspended = self
            .visibility
            .update(self.size, smoke || self.render_hidden, || {
                Ok(self.window.is_minimized()?
                    || ((self.external.is_some() || cfg!(windows)) && !self.window.is_visible()?))
            })?;
        if was_suspended != suspended
            && let Some(wake) = &self.external
        {
            wake.set_suspended(suspended, &mut self.repaint);
        }
        if !smoke && (self.focus.dirty || suspended) {
            let owner = !suspended && self.window.is_focused()?;
            let child = !suspended && self.dialog.as_ref().is_some_and(Dialog::focused);
            if let Some(event) = self.focus.reconcile(owner, child) {
                self.apply_focus(&event);
            }
            if owner
                && !child
                && let Some(d) = self.dialog.as_ref().filter(|d| d.shown)
            {
                d.window.set_focus()?;
            }
        }
        if suspended {
            // A hidden or zero-sized view can sleep indefinitely without
            // submitting the next frame that would retire its full-size targets.
            if !was_suspended {
                self.gpu.release_blur_targets();
            }
            #[cfg(feature = "demo")]
            self.caption.invalidate();
            #[cfg(windows)]
            {
                self.ime.clear(&mut self.input);
                self.accessibility.suspend();
            }
            self.focus.dirty = true;
            if let Some(d) = &mut self.dialog {
                d.suspend()?;
            }
            return Ok(());
        }
        if self.repaint.wait_for_retry(started) {
            return Ok(());
        }
        // The three counted frames belong to the owner: initial, after the
        // instant menu, and after the animated dialog. Popup presentations
        // never advance the owner or trigger early destruction of its peer.
        let probe = smoke && matches!(self.frames, 1 | 2);
        let was_dialog = self.dialog_active();
        #[cfg(feature = "demo")]
        if probe && self.probe.waiting_for_close() && !self.escape && self.repaint.pending.is_none()
        {
            // Wait for the native Close message to become an Escape press.
            return Ok(());
        }
        let ((out, requested), after_present) = match self.repaint.pending.take() {
            Some(saved) if !saved.stale || smoke => (saved.output, saved.after_present),
            stale => {
                let mut frame = self.output(probe)?;
                if let Some(saved) = stale {
                    frame = saved.refresh(frame);
                }
                let delay = frame.0.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                #[cfg(feature = "demo")]
                if let Some(counts) = counts.as_mut() {
                    counts.request(delay);
                }
                (frame, Repaint::deadline(started, delay))
            }
        };
        let popup = self.dialog.is_some() && dialog::use_surface(&self.ctx, was_dialog, requested);
        if probe && (self.dialog.is_none() || requested != popup) {
            return Err("Window popup request and native presentation target disagree".into());
        }
        let target = if let Some(d) = self.dialog.as_mut().filter(|_| popup) {
            #[cfg(feature = "demo")]
            let waiting = probe && self.probe.waiting_for_alignment();
            #[cfg(not(feature = "demo"))]
            let waiting = false;
            if !waiting {
                d.align(&self.window, self.size)?;
            }
            #[cfg(feature = "demo")]
            if probe
                && !self
                    .probe
                    .check_popup(&self.window, &d.window, self.size, self.scale)?
            {
                // Keep the frame and texture delta together. A retry checks
                // geometry without resending the resize or advancing egui.
                // Geometry probes retain their fixed cadence.
                self.repaint.retry_count = 0;
                self.repaint
                    .timed_out(Instant::now(), (out, requested), after_present);
                return Ok(());
            }
            self.gpu.acquire_dialog(self.size)?
        } else {
            self.gpu.acquire(self.size)?
        };
        let Some(frame) = target else {
            self.repaint
                .timed_out(Instant::now(), (out, requested), after_present);
            return Ok(());
        };
        self.repaint.retry_count = 0;
        if smoke {
            let texture = frame.texture.size();
            let physical = self.ctx.screen_rect().size() * out.pixels_per_point;
            let layout = [physical.x.round() as u32, physical.y.round() as u32];
            if [texture.width, texture.height] != self.size || layout != self.size {
                return Err(format!(
                    "Smoke presentation size mismatch: client {:?}, texture {texture:?}, layout {layout:?}",
                    self.size
                ).into());
            }
        }
        let cursor = out.platform_output.cursor_icon;
        let target = self
            .dialog
            .as_ref()
            .filter(|_| popup)
            .map_or(&self.window, |d| &d.window);
        #[cfg(windows)]
        if self.focus.focused && !smoke {
            self.ime
                .update(&mut self.input, &self.ctx, &out, target, popup);
        } else {
            self.ime.clear(&mut self.input);
        }
        if !smoke && self.cursor != (popup, cursor) {
            let (previous_popup, previous_icon) = self.cursor;
            if let Some(icon) = native_cursor(cursor) {
                // The incoming window may still have its cursor hidden.
                // Tao on GTK restores the default icon when showing a cursor.
                if previous_popup != popup || previous_icon == egui::CursorIcon::None {
                    target.set_cursor_visible(true)?;
                }
                target.set_cursor_icon(icon)?;
            } else {
                target.set_cursor_visible(false)?;
            }
            self.cursor = (popup, cursor);
        }
        // Keep a timed-out frame's tree with the saved output until acquisition.
        #[cfg(windows)]
        let (out, tree) = {
            let mut out = out;
            let tree = out.platform_output.accesskit_update.take();
            (out, tree)
        };
        self.gpu.present(frame, self.size, &self.ctx, out)?;
        #[cfg(feature = "demo")]
        if let Some(counts) = counts {
            counts.submits[slot] += 1;
        }
        if popup != was_dialog {
            self.input.invalidate_cursor();
        }
        if let Some(d) = &mut self.dialog {
            // Hidden prewarming can still produce modal layers. Composite them
            // offscreen without activating a separate, visible desktop window.
            let hidden =
                self.render_hidden && (self.window.is_minimized()? || !self.window.is_visible()?);
            if hidden && d.shown {
                d.suspend()?;
            }
            d.presented(&self.window, popup, smoke || hidden)?;
            #[cfg(feature = "demo")]
            if smoke {
                smoke::check_hidden(&self.window)?;
                smoke::check_hidden(&d.window)?;
            }
        }
        #[cfg(windows)]
        if let Some(tree) = tree {
            self.accessibility
                .presented(&self.ctx, popup, requested, tree);
        }
        #[cfg(feature = "demo")]
        if probe {
            let d = self.dialog.as_ref().ok_or("Missing smoke popup window")?;
            match self.probe.presented(&self.ctx, d.active)? {
                smoke::Action::Close => {
                    // Exercise real Wry routing without exposing the window.
                    d.window.close()?;
                    return Ok(());
                }
                smoke::Action::Animate => {
                    self.repaint.next = Some(Instant::now() + Duration::from_millis(16));
                    return Ok(());
                }
                smoke::Action::Restored => {
                    let kind = if self.frames == 1 {
                        "menu"
                    } else {
                        "animated dialog"
                    };
                    println!(
                        "Tauri native smoke test: {} dismissed its hidden {kind} and restored the owner",
                        self.window.label()
                    );
                }
            }
        }
        self.frames += 1;
        self.repaint.next = after_present;
        Ok(())
    }
}

fn native_cursor(cursor: egui::CursorIcon) -> Option<tauri::CursorIcon> {
    use egui::CursorIcon as E;
    use tauri::CursorIcon as T;
    Some(match cursor {
        E::Default => T::Default,
        E::None => return None,
        E::ContextMenu => T::ContextMenu,
        E::Help => T::Help,
        E::PointingHand => T::Hand,
        E::Progress => T::Progress,
        E::Wait => T::Wait,
        E::Cell => T::Cell,
        E::Crosshair => T::Crosshair,
        E::Text => T::Text,
        E::VerticalText => T::VerticalText,
        E::Alias => T::Alias,
        E::Copy => T::Copy,
        E::Move => T::Move,
        E::NoDrop => T::NoDrop,
        E::NotAllowed => T::NotAllowed,
        E::Grab => T::Grab,
        E::Grabbing => T::Grabbing,
        E::AllScroll => T::AllScroll,
        E::ResizeHorizontal => T::EwResize,
        E::ResizeVertical => T::NsResize,
        E::ResizeNeSw => T::NeswResize,
        E::ResizeNwSe => T::NwseResize,
        E::ResizeEast => T::EResize,
        E::ResizeNorthEast => T::NeResize,
        E::ResizeNorth => T::NResize,
        E::ResizeNorthWest => T::NwResize,
        E::ResizeWest => T::WResize,
        E::ResizeSouthWest => T::SwResize,
        E::ResizeSouth => T::SResize,
        E::ResizeSouthEast => T::SeResize,
        E::ResizeColumn => T::ColResize,
        E::ResizeRow => T::RowResize,
        E::ZoomIn => T::ZoomIn,
        E::ZoomOut => T::ZoomOut,
    })
}

// One Tao pump per UI thread. Coalesce wakes for all its surfaces until
// Wry actually drains the task. The acknowledgement captures no heap state.
thread_local! {
    static FRAME_QUEUED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Default)]
struct FrameWake {
    frame_poll: bool,
    animating: bool,
}

impl FrameWake {
    fn schedule(
        &mut self,
        next: Instant,
        now: Instant,
        post: impl FnOnce(Message<AppEvent>) -> bool,
    ) -> ControlFlow {
        let immediate = cfg!(windows) && next <= now;
        let continuing = std::mem::replace(&mut self.animating, immediate);
        self.frame_poll = false;
        if !immediate {
            return ControlFlow::WaitUntil(next);
        }
        // Tao 0.38's Windows Poll handler sends CancelWaitUntil to the
        // timer thread. Keep the first Poll to cancel any outstanding timer.
        // For successive vsynced frames a user event already drives Tao
        // through RedrawEventsCleared, without another timer-thread wake.
        if continuing {
            if FRAME_QUEUED.replace(true)
                || post(Message::Task(Box::new(|| FRAME_QUEUED.set(false))))
            {
                return ControlFlow::Wait;
            }
            FRAME_QUEUED.set(false);
        }
        self.frame_poll = true;
        ControlFlow::Poll
    }

    fn consume_poll(&mut self, cause: &StartCause, flow: &mut ControlFlow) -> bool {
        // Wry maps NewEvents(Poll) to RunEvent::Resumed. Consume only our
        // own one-shot wake, leaving lifecycle and external events to Wry.
        if std::mem::take(&mut self.frame_poll)
            && matches!(cause, StartCause::Poll)
            && matches!(flow, ControlFlow::Poll)
        {
            *flow = ControlFlow::Wait;
            return true;
        }
        false
    }
}

struct Host {
    attached: Option<native::Attached>,
    views: [Option<Box<View>>; 2],
    wake: FrameWake,
    #[cfg(feature = "demo")]
    smoke: Option<(Smoke, Arc<AtomicBool>)>,
}

impl Host {
    fn render_due(&mut self) -> Result<Option<Instant>> {
        #[cfg(feature = "demo")]
        let target = self
            .smoke
            .as_ref()
            .map_or(u64::MAX, |(test, _)| test.target());
        let mut owner_visibility_changed = false;
        for slot in [MAIN, COLORS] {
            let Some(view) = &mut self.views[slot] else {
                continue;
            };
            #[cfg(feature = "demo")]
            let waiting = self
                .smoke
                .as_ref()
                .is_some_and(|(test, _)| test.waiting_for_resize(slot));
            #[cfg(feature = "demo")]
            let paused = view.frames >= target || waiting;
            #[cfg(not(feature = "demo"))]
            let paused = false;
            if view.closing || paused {
                view.repaint.next = None;
                continue;
            }
            if owner_visibility_changed {
                // Windows may hide or show the owned Color window without
                // changing its size or giving it keyboard focus.
                view.visibility.checked = false;
                view.redraw();
            }
            #[cfg(windows)]
            if view.ime.drain(&mut view.input) {
                view.redraw();
            }
            #[cfg(windows)]
            view.accessibility.drain(&view.ctx, &mut view.repaint);
            if let Some(wake) = &view.external {
                wake.drain(&mut view.repaint, &mut view.visibility);
            }
            if view.repaint.next.is_some_and(|t| t <= Instant::now()) {
                #[cfg(feature = "demo")]
                let before = view.frames;
                let suspended = view.visibility.suspended;
                #[cfg(feature = "demo")]
                let counts = self
                    .smoke
                    .as_mut()
                    .and_then(|(test, _)| test.counts(Instant::now()));
                #[cfg(feature = "demo")]
                view.render(slot, counts)?;
                #[cfg(not(feature = "demo"))]
                view.render()?;
                owner_visibility_changed = cfg!(windows) && view.visibility.suspended != suspended;
                #[cfg(feature = "demo")]
                if view.frames != before
                    && self
                        .smoke
                        .as_ref()
                        .is_some_and(|(test, _)| test.force_pacing(view.frames))
                {
                    view.repaint.next = (view.frames < target).then(Instant::now);
                }
            } else if view.repaint.pending.is_none()
                && let Some(d) = view
                    .dialog
                    .as_mut()
                    .filter(|d| d.shown && d.alignment.dirty)
            {
                // No new client pixels are needed for a pure move. When a
                // frame is already due, render() handles alignment itself.
                d.align(&view.window, view.size)?;
            }
        }
        #[cfg(feature = "demo")]
        if let Some((test, _)) = &mut self.smoke {
            if Instant::now() >= test.deadline {
                return Err("Tauri native smoke test stalled".into());
            }
            test.check_resize(&self.views)?;
            let frames = self
                .views
                .each_ref()
                .map(|v| v.as_ref().map_or(0, |view| view.frames));
            let close = test.after_present(frames).or_else(|| {
                let now = Instant::now();
                let sleeping = self.views.each_ref().map(|view| {
                    view.as_deref().is_some_and(|v| {
                        !v.closing && !v.visibility.suspended && v.repaint.can_observe_idle(now)
                    })
                });
                test.observe(now, sleeping, frames[MAIN])
            });
            if let Some(slot) = close {
                let view = self.views[slot]
                    .as_mut()
                    .ok_or("Missing smoke test window")?;
                view.stop();
                view.window.close()?;
                match slot {
                    COLORS if test.observing_idle() => println!(
                        "Tauri native smoke test: closing Color after paired idle observation"
                    ),
                    COLORS => println!(
                        "Tauri native smoke test: both windows presented 3 frames, closing Color"
                    ),
                    _ if test.observing_idle() => (),
                    _ if view.frames == 4 => println!(
                        "Tauri native smoke test: main presented frame 4 after Color was destroyed"
                    ),
                    _ => println!(
                        "Tauri native smoke test: presented 3 frames at {:?}, scale {}",
                        view.size, view.scale
                    ),
                }
            }
        }
        let deadlines = self
            .views
            .iter()
            .flatten()
            .filter_map(|view| view.repaint.next);
        #[cfg(feature = "demo")]
        let deadlines = deadlines.chain(self.smoke.as_ref().map(|(test, _)| test.next_deadline()));
        Ok(deadlines.min())
    }

    fn render_attached(&mut self, proxy: &EventLoopProxy<Message<AppEvent>>) -> Result<()> {
        let next = self.render_due()?;
        let Some(a) = &mut self.attached else {
            return Ok(());
        };
        if let Some(deadline) = next
            && deadline <= Instant::now()
        {
            if let Some(t) = &mut a.timer {
                t.schedule(None)?;
            }
            let _ = proxy.send_event(Message::Task(Box::new(|| {})));
        } else {
            if next.is_some() && a.timer.is_none() {
                a.timer = Some(timer::Timer::new(proxy)?);
            }
            if let Some(t) = &mut a.timer {
                t.schedule(next)?;
            }
        }
        Ok(())
    }

    fn destroyed(&mut self, slot: usize) {
        if slot == MAIN {
            // The plugin can outlive the window in the caller's application.
            // Release its timer, wake registration and callback captures.
            self.attached = None;
        }
        // Some platforms destroy owned windows first. On others explicitly
        // destroy surviving transients so the hidden popup cannot keep Wry alive.
        if let Some(mut view) = self.views[slot].take() {
            view.stop();
            if let Some(d) = view.remove_dialog()
                && let Err(err) = d.window.destroy()
            {
                eprintln!("Failed to release popup window: {err}");
            }
        }
        #[cfg(feature = "demo")]
        if let Some((test, done)) = &mut self.smoke {
            test.destroyed(slot);
            if test.complete() {
                done.store(true, Ordering::Release);
            }
        }
        if slot == MAIN {
            // Linux transient windows can survive their parent.
            if let Some(child) = &mut self.views[COLORS]
                && !child.closing
            {
                child.stop();
                if let Err(err) = child.window.destroy() {
                    eprintln!("Failed to close Color window: {err}");
                }
            }
        } else if let Some(main) = &mut self.views[MAIN] {
            main.redraw();
        }
    }
}

impl PluginBuilder<AppEvent> for Host {
    type Plugin = Self;
    fn build(self, _context: runtime::Context<AppEvent>) -> Self {
        #[cfg(windows)]
        for view in self.views.iter().flatten() {
            view.accessibility.connect(&_context.proxy);
        }
        self
    }
}

impl Plugin<AppEvent> for Host {
    fn on_event(
        &mut self,
        event: &Event<Message<AppEvent>>,
        _: &EventLoopWindowTarget<Message<AppEvent>>,
        proxy: &EventLoopProxy<Message<AppEvent>>,
        flow: &mut ControlFlow,
        iteration: EventLoopIterationContext<'_, AppEvent>,
        _: &WebContextStore,
    ) -> bool {
        if matches!(event, Event::LoopDestroyed) {
            FRAME_QUEUED.set(false);
            for view in self.views.iter_mut().flatten() {
                view.stop();
            }
            self.views = [None, None];
            self.attached = None;
            return false;
        }
        if matches!(flow, ControlFlow::ExitWithCode(_)) || self.views.iter().all(Option::is_none) {
            return false;
        }
        if let Some(attach) = &self.attached
            && let Some(view) = &mut self.views[MAIN]
            && view.external.is_none()
        {
            let mailbox = ExternalRepaint::install(&view.ctx, proxy);
            let _ = attach.handle.set(mailbox.handle());
            view.external = Some(mailbox);
        }
        if let Event::NewEvents(cause) = event {
            #[cfg(feature = "demo")]
            if let Some(counts) = self
                .smoke
                .as_mut()
                .and_then(|(test, _)| test.counts(Instant::now()))
            {
                counts.wakes += 1;
            }
            if self.wake.consume_poll(cause, flow) {
                return true;
            }
        }
        if matches!(event, Event::RedrawEventsCleared) {
            if self.attached.is_some() {
                // Do not intercept RedrawEventsCleared or replace the surrounding
                // application's ControlFlow. Only post a wake for the next frame.
                if let Err(err) = self.render_attached(proxy) {
                    let owner = self.views[MAIN].as_ref().map(|view| view.window.clone());
                    let failed = self.attached.as_mut().and_then(|a| a.failed.take());
                    self.destroyed(MAIN);
                    if let Some(owner) = owner {
                        let _ = owner.destroy();
                    }
                    if let Some(callback) = failed {
                        callback(&err.to_string());
                    } else {
                        eprintln!("Native Miuix window stopped: {err}");
                    }
                }
                return false;
            }
            // Wry resets ControlFlow to Wait in its default handler. Let it
            // handle idle loops, and override the flow only for a wake or exit.
            match self.render_due() {
                Ok(Some(next)) => {
                    *flow = self.wake.schedule(next, Instant::now(), |event| {
                        proxy.send_event(event).is_ok()
                    });
                }
                Ok(None) => {
                    self.wake = FrameWake::default();
                    return false;
                }
                Err(err) => {
                    eprintln!("Render failed: {err}");
                    *flow = ControlFlow::ExitWithCode(1);
                }
            }
            return true;
        }

        use dispatch::Signal;

        let Some((id, signal)) = Signal::decode(event, |id| iteration.window_id_map.get(id)) else {
            return false;
        };
        // Drop the Wry windows borrow before callbacks that issue commands.
        let target = {
            let windows = iteration.windows.0.borrow();
            windows
                .get(&id)
                .and_then(|window| dispatch::route(&mut self.views, window.label()))
        };
        let Some((slot, dialog, view)) = target else {
            return false;
        };
        // A formerly owned popup label may have been reused by the host.
        if dialog && view.dialog.is_none() {
            return false;
        }
        #[cfg(feature = "demo")]
        if let Some((test, _)) = &mut self.smoke
            && let Signal::Input(event) = &signal
        {
            match event {
                WindowEvent::Focused(true) => {
                    eprintln!("A hidden smoke window received native focus");
                    *flow = ControlFlow::ExitWithCode(1);
                    return true;
                }
                WindowEvent::Resized(size) => test.resized(slot, dialog, [size.width, size.height]),
                _ => {}
            }
        }
        match signal {
            Signal::Destroyed | Signal::Destroy if dialog => drop(view.remove_dialog()),
            Signal::Destroyed => self.destroyed(slot),
            Signal::Close => {
                #[cfg(feature = "demo")]
                if dialog && view.smoke && !view.probe.receive_close() {
                    return true;
                }
                if dispatch::close(dialog, view.dialog_active(), &mut view.escape) {
                    if view.escape {
                        view.redraw();
                    }
                    return true;
                }
                view.close_requested = true;
                view.redraw();
            }
            Signal::Destroy => view.stop(),
            Signal::Visibility if !dialog => {
                view.visibility.checked = false;
                #[cfg(feature = "demo")]
                if view.caption.invalidate() {
                    view.repaint.invalidate_layout();
                }
                view.redraw();
            }
            #[cfg(feature = "demo")]
            Signal::Caption if !dialog => {
                if view.caption.invalidate() {
                    view.repaint.invalidate_layout();
                    view.redraw();
                }
            }
            Signal::Input(event) => view.handle(event, dialog),
            Signal::Expose if !view.closing => {
                let popup_shown = view.dialog.as_ref().is_some_and(|d| d.shown);
                let now = Instant::now();
                #[cfg(feature = "demo")]
                if dialog == popup_shown
                    && let Some(counts) = self.smoke.as_mut().and_then(|(test, _)| test.counts(now))
                {
                    counts.exposes += 1;
                }
                view.repaint.expose(now, dialog, popup_shown);
            }
            _ => {}
        }
        // Tauri must still dispatch close listeners and remove destroyed windows.
        false
    }
}
