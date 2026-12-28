// SPDX-License-Identifier: GPL-3.0-only

//! Native Tauri surfaces sharing one Tao event loop. No WebViews.
mod dialog;
#[cfg(windows)]
mod ime;
#[cfg(test)]
mod isolated_input;
mod smoke;
#[cfg(test)]
mod tests;

use crate::{Gallery, Gpu, Input, Result, caption};
use dialog::Dialog;
use smoke::Smoke;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{EventLoopMessage as AppEvent, Window, window::WindowBuilder};
use tauri_runtime_wry::{
    self as runtime, EventLoopIterationContext, Message, Plugin, PluginBuilder, WebContextStore,
    WindowMessage,
    tao::{
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopProxy, EventLoopWindowTarget},
    },
};

const MAIN: usize = 0;
const COLORS: usize = 1;
const LABELS: [&str; 2] = ["miuix", "miuix-colors"];
const MIN_WIDTH: f64 = 380.;
const MIN_HEIGHT: f64 = 600.;
const DEMO_SIZE: (f64, f64) = (420., 840.);
const WINDOW_GAP: f64 = 24.;

pub fn run(
    ctx: egui::Context,
    ui: Gallery,
    smoke: bool,
    two_windows: bool,
    custom_caption: bool,
) -> Result<()> {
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
        .visible(!smoke);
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
            .visible(!smoke);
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
            color_ui,
            smoke,
            custom_caption,
        )?)
    } else {
        None
    };
    let main = View::new(MAIN, main, ctx, ui, smoke, custom_caption)?;
    let completed = smoke.then(|| Arc::new(AtomicBool::new(false)));
    app.wry_plugin(Host {
        views: [Some(main), child],
        smoke: completed
            .as_ref()
            .map(|done| (Smoke::new(two_windows), Arc::clone(done))),
    });
    let status = app.run_return(|_, _| {});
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
    retry_at: Instant,
    after_present: Option<Instant>,
    stale: bool,
}

impl PendingFrame {
    fn refresh(self, (mut out, popup): (egui::FullOutput, bool)) -> (egui::FullOutput, bool) {
        // The renderer has not seen the earlier atlas updates. Keep those in
        // order, but only present the current layout, cursor and IME anchor.
        let mut textures = self.output.0.textures_delta;
        textures.append(out.textures_delta);
        out.textures_delta = textures;
        (out, popup)
    }
}

#[derive(Default)]
struct Repaint {
    next: Option<Instant>,
    pending: Option<PendingFrame>,
}

impl Repaint {
    fn expose(&mut self, now: Instant) {
        // A pending presentation already satisfies an OS paint request.
        // A suspended surface has no deadline, so let exposure wake it.
        if self.pending.is_none() || self.next.is_none() {
            self.next = Some(now);
        }
    }

    fn request(&mut self, now: Instant, check_window: bool) {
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
        let retry_at = now + Duration::from_millis(33);
        self.pending = Some(PendingFrame {
            output,
            retry_at,
            after_present,
            stale: false,
        });
        self.next = Some(retry_at);
    }

    fn invalidate_layout(&mut self) {
        if let Some(pending) = &mut self.pending {
            pending.stale = true;
        }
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

struct View {
    window: Window,
    caption: caption::State,
    dialog: Option<Dialog>,
    ctx: egui::Context,
    ui: Gallery,
    gpu: Gpu,
    size: [u32; 2],
    scale: f32,
    input: Input,
    #[cfg(windows)]
    ime: ime::Bridge,
    cursor_known: bool,
    focused: bool,
    focus_dirty: bool,
    visibility: Visibility,
    escape: bool,
    cursor: egui::CursorIcon,
    start: Instant,
    repaint: Repaint,
    close_requested: bool,
    closing: bool,
    smoke: bool,
    probe: smoke::Probe,
    frames: u64,
}

impl View {
    fn new(
        slot: usize,
        window: Window,
        ctx: egui::Context,
        ui: Gallery,
        smoke: bool,
        custom_caption: bool,
    ) -> Result<Box<Self>> {
        // Wry cannot synchronously create a new native window from a plugin
        // callback. Prebuild its hidden surface before entering the event loop.
        let dialog = Dialog::new(&window, slot, smoke)?;
        if smoke {
            smoke::check_hidden(&window)?;
            smoke::check_hidden(&dialog.window)?;
        }
        let mut gpu = pollster::block_on(Gpu::new(Some(window.clone())))?;
        gpu.attach_dialog(dialog.window.clone())?;
        let start = Instant::now();
        Ok(Box::new(Self {
            size: window.inner_size()?.into(),
            scale: window.scale_factor()? as f32,
            window,
            caption: caption::State::new(custom_caption),
            dialog: Some(dialog),
            ctx,
            ui,
            gpu,
            input: Input::default(),
            #[cfg(windows)]
            ime: ime::Bridge(slot),
            cursor_known: false,
            focused: true,
            focus_dirty: true,
            visibility: Visibility::default(),
            escape: false,
            cursor: egui::CursorIcon::Default,
            start,
            repaint: Repaint {
                next: Some(start),
                pending: None,
            },
            close_requested: false,
            closing: false,
            smoke,
            probe: smoke::Probe::new(),
            frames: 0,
        }))
    }

    fn redraw(&mut self) {
        if !self.closing {
            let check_window = self.focus_dirty || self.close_requested || !self.visibility.checked;
            self.repaint.request(Instant::now(), check_window);
        }
    }

    fn stop(&mut self) {
        #[cfg(windows)]
        self.ime.clear(&mut self.input);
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
        self.gpu.detach_dialog();
        if dialog.active && !self.closing {
            self.focus_dirty = true;
            self.dismiss();
        }
        Some(dialog)
    }

    fn handle(&mut self, event: &WindowEvent<'_>, dialog: bool) {
        if self.closing || (self.smoke && !smoke::accepts_event(event)) {
            return;
        }
        if self.caption.observe(event, dialog) {
            self.repaint.invalidate_layout();
        }
        #[cfg(windows)]
        if self.ime.drain(&mut self.input) {
            self.redraw();
        }
        let active = self.dialog_active();
        match event {
            WindowEvent::Focused(_) => {
                // Coalesce the owner's blur and its dialog's focus events.
                self.focus_dirty = true;
                self.visibility.checked = false;
                self.redraw();
                return;
            }
            WindowEvent::DecorationsClick if !dialog && active => {
                self.dismiss();
                return;
            }
            WindowEvent::Resized(_)
            | WindowEvent::Moved(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Resumed => {
                if let Some(child) = &mut self.dialog {
                    child.dirty = true;
                }
                if active {
                    self.redraw();
                }
                // Only the owner sets the logical viewport, even while the
                // dialog is visible on a monitor with another scale factor.
                if dialog {
                    return;
                }
                if !matches!(event, WindowEvent::Moved(_)) {
                    self.visibility.checked = false;
                }
                let previous = (self.size, self.scale);
                match event {
                    WindowEvent::Resized(s) => self.size = [s.width, s.height],
                    WindowEvent::ScaleFactorChanged {
                        scale_factor,
                        new_inner_size,
                        ..
                    } => {
                        self.scale = *scale_factor as f32;
                        self.size = [new_inner_size.width, new_inner_size.height];
                    }
                    _ => {}
                }
                if previous != (self.size, self.scale) {
                    self.repaint.invalidate_layout();
                }
            }
            WindowEvent::ThemeChanged(_) if !dialog => {}
            _ if !dialog::accepts_input(event, dialog, active) => return,
            #[cfg(windows)]
            WindowEvent::ReceivedImeText(text) if self.ctx.wants_keyboard_input() => {
                ime::fallback_commit(&mut self.input, text);
                self.redraw();
                return;
            }
            WindowEvent::CursorMoved { .. } => self.cursor_known = true,
            WindowEvent::CursorLeft { .. } => self.cursor_known = false,
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. }
                if !self.cursor_known =>
            {
                let window = self
                    .dialog
                    .as_ref()
                    .filter(|_| dialog)
                    .map_or(&self.window, |d| &d.window);
                if let Some(moved) = dialog::recover_cursor(event, window) {
                    self.cursor_known = self.input.handle(&moved, self.scale);
                }
            }
            _ => {}
        }
        if self.input.handle(event, self.scale) {
            self.redraw();
        }
    }

    fn output(&mut self, probe: bool) -> Result<(egui::FullOutput, bool)> {
        let mut raw = self
            .input
            .take(self.size, self.scale, self.start.elapsed().as_secs_f64());
        if std::mem::take(&mut self.escape) {
            dialog::send_escape(&mut raw);
        }
        #[cfg(windows)]
        let out = ime::dispatch(raw, |input| self.draw(input, probe))?;
        #[cfg(not(windows))]
        let out = self.draw(raw, probe)?;
        let popup = miuix::take_window_popup(&self.ctx);
        if self.smoke {
            // No clipboard writes or external links, including the owner-only
            // frames before and after the popup probe.
            smoke::check_output(&out.platform_output)?;
        } else {
            self.input.output(&out.platform_output);
        }
        Ok((out, popup))
    }

    fn draw(&mut self, mut raw: egui::RawInput, probe: bool) -> Result<egui::FullOutput> {
        if self.dialog_active() || self.smoke {
            // Draw the same client area, but leave drag, resize and caption
            // actions to the owner after the popup has fully disappeared.
            let maximized = self.caption.maximized_if_visible(&self.window)?;
            if probe {
                self.probe.begin(&mut raw);
            }
            Ok(self.ctx.run(raw, |ctx| {
                if let Some(maximized) = maximized {
                    let _ = caption::show(ctx, &mut self.ui, maximized);
                } else {
                    self.ui.show(ctx);
                }
                if probe {
                    self.probe.show(ctx);
                }
            }))
        } else {
            caption::render(
                &self.window,
                &self.ctx,
                raw,
                &mut self.ui,
                &mut self.caption,
            )
        }
    }

    fn render(&mut self) -> Result<()> {
        let smoke = self.smoke;
        let started = Instant::now();
        self.repaint.next = None;
        // A Tauri close listener may veto the request. An accepted request
        // drops the runtime's native handle before Tao delivers Destroyed.
        if std::mem::take(&mut self.close_requested) && self.window.is_visible().is_err() {
            self.stop();
            return Ok(());
        }
        let suspended = self.visibility.update(self.size, smoke, || {
            Ok(self.window.is_minimized()? || (cfg!(windows) && !self.window.is_visible()?))
        })?;
        if !smoke && (std::mem::take(&mut self.focus_dirty) || suspended) {
            let owner = !suspended && self.window.is_focused()?;
            let child = !suspended && self.dialog.as_ref().is_some_and(Dialog::focused);
            if let Some(event) = dialog::focus_event(&mut self.focused, owner, child) {
                self.repaint.invalidate_layout();
                if !self.focused {
                    self.cursor_known = false;
                }
                self.input.handle(&event, self.scale);
            }
            if owner
                && !child
                && let Some(d) = self.dialog.as_ref().filter(|d| d.shown)
            {
                d.window.set_focus()?;
            }
        }
        if suspended {
            self.caption.invalidate();
            #[cfg(windows)]
            self.ime.clear(&mut self.input);
            self.focus_dirty = true;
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
                (frame, Repaint::deadline(started, delay))
            }
        };
        let popup = self.dialog.is_some() && dialog::use_surface(&self.ctx, was_dialog, requested);
        if probe && (self.dialog.is_none() || requested != popup) {
            return Err("Window popup request and native presentation target disagree".into());
        }
        let target = if let Some(d) = self.dialog.as_mut().filter(|_| popup) {
            d.align(&self.window, self.size)?;
            if probe {
                smoke::check_popup(&self.window, &d.window, self.size, self.scale)?;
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
        if self.focused && !smoke {
            self.ime
                .update(&mut self.input, &self.ctx, &out, target, popup);
        } else {
            self.ime.clear(&mut self.input);
        }
        if !smoke && (cursor != self.cursor || popup != was_dialog) {
            target.set_cursor_icon(native_cursor(cursor))?;
            self.cursor = cursor;
        }
        self.gpu.present(frame, self.size, &self.ctx, out);
        if popup != was_dialog {
            self.cursor_known = false;
        }
        if let Some(d) = &mut self.dialog {
            d.presented(&self.window, popup, smoke)?;
            if smoke {
                smoke::check_hidden(&self.window)?;
                smoke::check_hidden(&d.window)?;
            }
        }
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

fn native_cursor(cursor: egui::CursorIcon) -> tauri::CursorIcon {
    use egui::CursorIcon as E;
    use tauri::CursorIcon as T;
    match cursor {
        E::PointingHand => T::Hand,
        E::Text => T::Text,
        E::Grab => T::Grab,
        E::Grabbing => T::Grabbing,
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
        _ => T::Default,
    }
}

struct Host {
    views: [Option<Box<View>>; 2],
    smoke: Option<(Smoke, Arc<AtomicBool>)>,
}

impl Host {
    fn render_due(&mut self) -> Result<Option<Instant>> {
        let target = self
            .smoke
            .as_ref()
            .map_or(u64::MAX, |(test, _)| test.target());
        let mut owner_visibility_changed = false;
        for (slot, view) in self.views.iter_mut().enumerate() {
            let Some(view) = view else { continue };
            let waiting = self
                .smoke
                .as_ref()
                .is_some_and(|(test, _)| test.waiting_for_resize(slot));
            if view.closing || view.frames >= target || waiting {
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
            if view.repaint.next.is_some_and(|t| t <= Instant::now()) {
                let before = view.frames;
                let suspended = view.visibility.suspended;
                view.render()?;
                owner_visibility_changed = cfg!(windows) && view.visibility.suspended != suspended;
                if self.smoke.is_some() && view.frames != before {
                    view.repaint.next = (view.frames < target).then(Instant::now);
                }
            }
        }
        if let Some((test, _)) = &mut self.smoke {
            if Instant::now() >= test.deadline {
                return Err("Tauri native smoke test stalled".into());
            }
            test.check_resize(&self.views)?;
            let frames = self
                .views
                .each_ref()
                .map(|v| v.as_ref().map_or(0, |view| view.frames));
            if let Some(slot) = test.after_present(frames) {
                let view = self.views[slot]
                    .as_mut()
                    .ok_or("Missing smoke test window")?;
                view.stop();
                view.window.close()?;
                match slot {
                    COLORS => println!(
                        "Tauri native smoke test: both windows presented 3 frames, closing Color"
                    ),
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
        Ok(self
            .views
            .iter()
            .flatten()
            .filter_map(|view| view.repaint.next)
            .chain(self.smoke.as_ref().map(|(test, _)| test.deadline))
            .min())
    }

    fn destroyed(&mut self, slot: usize) {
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
    fn build(self, _: runtime::Context<AppEvent>) -> Self {
        self
    }
}

impl Plugin<AppEvent> for Host {
    fn on_event(
        &mut self,
        event: &Event<Message<AppEvent>>,
        _: &EventLoopWindowTarget<Message<AppEvent>>,
        _: &EventLoopProxy<Message<AppEvent>>,
        flow: &mut ControlFlow,
        iteration: EventLoopIterationContext<'_, AppEvent>,
        _: &WebContextStore,
    ) -> bool {
        if matches!(event, Event::LoopDestroyed) {
            for view in self.views.iter_mut().flatten() {
                view.stop();
            }
            self.views = [None, None];
            return false;
        }
        if matches!(flow, ControlFlow::ExitWithCode(_)) {
            return false;
        }
        if matches!(event, Event::RedrawEventsCleared) {
            // Wry resets ControlFlow to Wait in its default handler. Only take
            // over this final event and only if a deadline or exit is pending.
            match self.render_due() {
                Ok(Some(next)) => *flow = ControlFlow::WaitUntil(next),
                Ok(None) => return false,
                Err(err) => {
                    eprintln!("Render failed: {err}");
                    *flow = ControlFlow::ExitWithCode(1);
                }
            }
            return true;
        }

        // Tao IDs and runtime IDs are distinct. Native events use the former,
        // programmatic close/destroy messages already carry the latter.
        let id = match event {
            Event::WindowEvent { window_id, .. } | Event::RedrawRequested(window_id) => {
                iteration.window_id_map.get(window_id)
            }
            Event::UserEvent(Message::Window(
                id,
                WindowMessage::Close
                | WindowMessage::Destroy
                | WindowMessage::Show
                | WindowMessage::Hide
                | WindowMessage::Minimize
                | WindowMessage::Unminimize,
            )) => Some(*id),
            Event::UserEvent(Message::Window(id, message)) if caption::changes_mode(message) => {
                Some(*id)
            }
            _ => None,
        };
        let route = id.and_then(|id| {
            let windows = iteration.windows.0.borrow();
            let label = windows.get(&id)?.label();
            LABELS
                .iter()
                .position(|l| *l == label)
                .map(|slot| (slot, false))
                .or_else(|| {
                    dialog::LABELS
                        .iter()
                        .position(|l| *l == label)
                        .map(|slot| (slot, true))
                })
        });
        let Some((slot, dialog)) = route else {
            return false;
        };
        if let Some((test, _)) = &mut self.smoke
            && let Event::WindowEvent { event, .. } = event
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
        if let Some(view) = &mut self.views[slot] {
            match event {
                Event::WindowEvent {
                    event: WindowEvent::Destroyed,
                    ..
                }
                | Event::UserEvent(Message::Window(_, WindowMessage::Destroy))
                    if dialog =>
                {
                    drop(view.remove_dialog());
                }
                Event::WindowEvent {
                    event: WindowEvent::Destroyed,
                    ..
                } => self.destroyed(slot),
                Event::WindowEvent {
                    event: WindowEvent::CloseRequested,
                    ..
                }
                | Event::UserEvent(Message::Window(_, WindowMessage::Close)) => {
                    if dialog || view.dialog_active() {
                        if view.dialog_active() {
                            view.dismiss();
                        }
                        // The retained popup closes logically, not natively.
                        return true;
                    }
                    view.close_requested = true;
                    view.redraw();
                }
                Event::UserEvent(Message::Window(_, WindowMessage::Destroy)) => view.stop(),
                Event::UserEvent(Message::Window(
                    _,
                    WindowMessage::Show
                    | WindowMessage::Hide
                    | WindowMessage::Minimize
                    | WindowMessage::Unminimize,
                )) if !dialog => {
                    view.visibility.checked = false;
                    if view.caption.invalidate() {
                        view.repaint.invalidate_layout();
                    }
                    view.redraw();
                }
                Event::UserEvent(Message::Window(_, message))
                    if !dialog && caption::changes_mode(message) =>
                {
                    if view.caption.invalidate() {
                        view.repaint.invalidate_layout();
                        view.redraw();
                    }
                }
                Event::WindowEvent { event, .. } => view.handle(event, dialog),
                Event::RedrawRequested(_) if !view.closing && (!dialog || view.dialog_active()) => {
                    view.repaint.expose(Instant::now());
                }
                _ => {}
            }
        }
        // Tauri must still dispatch close listeners and remove destroyed windows.
        false
    }
}
