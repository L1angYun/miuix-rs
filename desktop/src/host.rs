// SPDX-License-Identifier: GPL-3.0-only

//! Native Tauri surfaces sharing one Tao event loop. No WebViews.
mod smoke;

use crate::{Gallery, Gpu, Input, Result};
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
    let mut app = tauri::Builder::default().build(tauri::generate_context!())?;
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
        Some(View::new(window, color_ctx, color_ui)?)
    } else {
        None
    };
    let main = View::new(main, ctx, ui)?;
    let completed = smoke.then(|| Arc::new(AtomicBool::new(false)));
    app.wry_plugin(Host {
        views: [Some(main), child],
        custom_caption,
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

struct View {
    window: Window,
    ctx: egui::Context,
    ui: Gallery,
    gpu: Gpu,
    size: [u32; 2],
    scale: f32,
    input: Input,
    cursor: egui::CursorIcon,
    start: Instant,
    next: Option<Instant>,
    closing: bool,
    frames: u64,
}

impl View {
    fn new(window: Window, ctx: egui::Context, ui: Gallery) -> Result<Box<Self>> {
        let gpu = pollster::block_on(Gpu::new(Some(window.clone())))?;
        let start = Instant::now();
        Ok(Box::new(Self {
            size: window.inner_size()?.into(),
            scale: window.scale_factor()? as f32,
            window,
            ctx,
            ui,
            gpu,
            input: Input::default(),
            cursor: egui::CursorIcon::Default,
            start,
            next: Some(start),
            closing: false,
            frames: 0,
        }))
    }

    fn redraw(&mut self) {
        if !self.closing {
            self.next = Some(Instant::now());
        }
    }

    fn stop(&mut self) {
        self.closing = true;
        self.next = None;
    }

    fn handle(&mut self, event: &WindowEvent<'_>) {
        if self.closing {
            return;
        }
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
        if self.input.handle(event, self.scale) {
            self.redraw();
        }
    }

    fn render(&mut self, custom_caption: bool) -> Result<()> {
        self.next = None;
        if self.size.contains(&0) {
            return Ok(());
        }
        let Some(frame) = self.gpu.acquire(self.size)? else {
            self.next = Some(Instant::now() + Duration::from_millis(33));
            return Ok(());
        };
        let raw = self
            .input
            .take(self.size, self.scale, self.start.elapsed().as_secs_f64());
        let out =
            crate::caption::render(&self.window, &self.ctx, raw, &mut self.ui, custom_caption)?;
        self.input.output(&out.platform_output);
        let cursor = out.platform_output.cursor_icon;
        if cursor != self.cursor {
            self.window.set_cursor_icon(native_cursor(cursor))?;
            self.cursor = cursor;
        }
        let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        self.gpu.present(frame, self.size, &self.ctx, out);
        self.frames += 1;
        if delay != Duration::MAX {
            self.next = Instant::now().checked_add(delay);
        }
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
    custom_caption: bool,
    smoke: Option<(Smoke, Arc<AtomicBool>)>,
}

impl Host {
    fn render_due(&mut self) -> Result<Option<Instant>> {
        let target = self
            .smoke
            .as_ref()
            .map_or(u64::MAX, |(test, _)| test.target());
        for view in self.views.iter_mut().flatten() {
            if view.closing || view.frames >= target {
                view.next = None;
                continue;
            }
            if view.next.is_some_and(|t| t <= Instant::now()) {
                let before = view.frames;
                view.render(self.custom_caption)?;
                if self.smoke.is_some() && view.frames != before {
                    view.next = (view.frames < target).then(Instant::now);
                }
            }
        }
        if let Some((test, _)) = &mut self.smoke {
            if Instant::now() >= test.deadline {
                return Err("Tauri native smoke test stalled".into());
            }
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
            .filter_map(|view| view.next)
            .chain(self.smoke.as_ref().map(|(test, _)| test.deadline))
            .min())
    }

    fn destroyed(&mut self, slot: usize) {
        // Drop the surface, egui textures and input before Wry forgets this ID.
        self.views[slot] = None;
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
                WindowMessage::Close | WindowMessage::Destroy,
            )) => Some(*id),
            _ => None,
        };
        let slot = id.and_then(|id| {
            let windows = iteration.windows.0.borrow();
            let label = windows.get(&id)?.label();
            LABELS.iter().position(|l| *l == label)
        });
        let Some(slot) = slot else { return false };
        if let Some(view) = &mut self.views[slot] {
            match event {
                Event::WindowEvent {
                    event: WindowEvent::Destroyed,
                    ..
                } => self.destroyed(slot),
                Event::WindowEvent {
                    event: WindowEvent::CloseRequested,
                    ..
                }
                | Event::UserEvent(_) => view.stop(),
                Event::WindowEvent { event, .. } => view.handle(event),
                Event::RedrawRequested(_) => view.redraw(),
                _ => {}
            }
        }
        // Tauri must still dispatch close listeners and remove destroyed windows.
        false
    }
}
