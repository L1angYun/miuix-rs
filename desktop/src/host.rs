// SPDX-License-Identifier: GPL-3.0-only

//! Tauri 2 single-window native host. No WebView or frontend assets.
use crate::{Gallery, Gpu, Input, Result};
use std::time::{Duration, Instant};
use tauri::{EventLoopMessage as AppEvent, Window};
use tauri_runtime_wry::{
    self as runtime, EventLoopIterationContext, Message, Plugin, PluginBuilder, WebContextStore,
    tao::{
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopProxy, EventLoopWindowTarget},
    },
};

pub fn run(ctx: egui::Context, ui: Gallery, smoke: bool) -> Result<()> {
    let mut app = tauri::Builder::default().build(tauri::generate_context!())?;
    // Account for taskbar, DPI and the system window frame. The floating bar
    // should be reachable without moving the window on shorter displays.
    let (mut w, mut h): (f64, f64) = if ui.demo.is_some() {
        (420., 840.)
    } else {
        (960., 646.)
    };
    if let Some(m) = app.primary_monitor()? {
        let area = m.work_area().size.to_logical::<f64>(m.scale_factor());
        w = w.min((area.width - 32.).max(320.));
        h = h.min((area.height - 60.).max(480.));
    }
    let window = tauri::window::WindowBuilder::new(&app, "miuix")
        .title("Miuix  ·  Rust")
        .inner_size(w, h)
        .min_inner_size(320.0, 480.0)
        .center()
        .visible(!smoke)
        .build()?;
    let gpu = pollster::block_on(Gpu::new(Some(window.clone())))?;
    let now = Instant::now();
    app.wry_plugin(Host {
        size: window.inner_size()?.into(),
        scale: window.scale_factor()? as f32,
        ctx,
        ui,
        gpu,
        window,
        input: Input::default(),
        start: now,
        next: Some(now),
        cursor: egui::CursorIcon::Default,
        smoke,
        frames: 0,
    });
    let status = app.run_return(|_, _| {});
    if status != 0 {
        return Err(format!("Window exited with status {status}").into());
    }
    Ok(())
}

struct Host {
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
    smoke: bool,
    frames: u64,
}

impl Host {
    fn render(&mut self) -> Result<()> {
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
        let out = self.ctx.run(raw, |ctx| self.ui.show(ctx));
        self.input.output(&out.platform_output);
        let cursor = out.platform_output.cursor_icon;
        if cursor != self.cursor {
            use tauri::CursorIcon;
            self.cursor = cursor;
            self.window.set_cursor_icon(match cursor {
                egui::CursorIcon::PointingHand => CursorIcon::Hand,
                egui::CursorIcon::Text => CursorIcon::Text,
                egui::CursorIcon::Grab => CursorIcon::Grab,
                egui::CursorIcon::Grabbing => CursorIcon::Grabbing,
                _ => CursorIcon::Default,
            })?;
        }
        let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        self.gpu.present(frame, self.size, &self.ctx, out);
        self.frames += 1;
        if self.smoke {
            if self.frames == 3 {
                println!(
                    "Tauri native smoke test: presented 3 frames at {:?}, scale {}",
                    self.size, self.scale
                );
                self.window.close()?;
            } else {
                self.next = Some(Instant::now());
            }
        } else if delay != Duration::MAX {
            self.next = Instant::now().checked_add(delay);
        }
        Ok(())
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
        _: EventLoopIterationContext<'_, AppEvent>,
        _: &WebContextStore,
    ) -> bool {
        if matches!(flow, ControlFlow::ExitWithCode(_)) {
            return false;
        }
        match event {
            Event::WindowEvent { event, .. } => {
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
                    WindowEvent::Destroyed => {
                        self.size = [0, 0];
                        self.next = None;
                        return false;
                    }
                    _ => {}
                }
                if self.input.handle(event, self.scale)
                    || matches!(
                        event,
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
                    )
                {
                    self.next = Some(Instant::now());
                }
            }
            Event::RedrawRequested(_) => self.next = Some(Instant::now()),
            Event::RedrawEventsCleared => {
                if self.next.is_some_and(|t| t <= Instant::now())
                    && let Err(err) = self.render()
                {
                    eprintln!("Render failed: {err}");
                    *flow = ControlFlow::ExitWithCode(1);
                    return true;
                }
                // Wry otherwise resets ControlFlow to Wait on every event.
                if let Some(deadline) = self.next {
                    *flow = ControlFlow::WaitUntil(deadline);
                    return true;
                }
            }
            _ => {}
        }
        false
    }
}
