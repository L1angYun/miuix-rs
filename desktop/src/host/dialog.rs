// SPDX-License-Identifier: GPL-3.0-only

//! An owned, client-sized presentation surface. The owner retains the only
//! input state, egui context, font atlas, and application state.

use crate::Result;
use tauri::{PhysicalPosition, PhysicalSize, Window, window::WindowBuilder};
use tauri_runtime_wry::tao::event::{ElementState, TouchPhase, WindowEvent};

pub(super) const LABELS: [&str; 2] = ["miuix-popup", "miuix-colors-popup"];

pub(super) struct Dialog {
    pub window: Window,
    /// Last successful presentation target. Hidden smoke windows also use it.
    pub active: bool,
    pub shown: bool,
    pub dirty: bool,
}

impl Dialog {
    pub fn new(owner: &Window, slot: usize, smoke: bool) -> Result<Self> {
        let size = owner.inner_size()?.to_logical::<f64>(owner.scale_factor()?);
        let window = WindowBuilder::new(owner, LABELS[slot])
            .parent(owner)?
            .title("Miuix")
            .decorations(false)
            .shadow(false)
            .resizable(false)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .inner_size(size.width.max(1.), size.height.max(1.));
        let window = if smoke {
            window.focusable(false)
        } else {
            window
        }
        .build()?;
        Ok(Self {
            window,
            active: false,
            shown: false,
            dirty: true,
        })
    }

    /// Place before acquisition, even on the first (still hidden) frame.
    /// Position is outer-window based, whereas events and rendering are
    /// client-relative. Account for any residual non-client frame.
    pub fn align(&mut self, owner: &Window, size: [u32; 2]) -> Result<()> {
        if self.active && !self.dirty {
            return Ok(());
        }
        self.dirty = false;
        let origin = owner.inner_position()?;
        self.place(origin)?;
        // Moving across monitors can change DPI and the suggested window
        // size. Apply the owner's physical size after setting the position.
        let size = PhysicalSize::new(size[0], size[1]);
        if self.window.inner_size()? != size {
            self.window.set_size(size)?;
        }
        // WM_DPICHANGED can adjust the origin even if its size was correct.
        self.place(origin)
    }

    fn place(&self, origin: PhysicalPosition<i32>) -> Result<()> {
        let inner = self.window.inner_position()?;
        if origin != inner {
            let outer = self.window.outer_position()?;
            self.window.set_position(PhysicalPosition::new(
                origin.x + (outer.x - inner.x),
                origin.y + (outer.y - inner.y),
            ))?;
        }
        Ok(())
    }

    pub fn focused(&self) -> bool {
        self.shown && self.window.is_focused().unwrap_or(false)
    }

    /// Keep the prior surface visible until its replacement is presented.
    pub fn presented(&mut self, owner: &Window, active: bool, smoke: bool) -> Result<()> {
        self.active = active;
        if smoke {
            return Ok(());
        }
        if active && !self.shown {
            let focus = owner.is_focused()?;
            self.window.show()?;
            self.shown = true;
            if focus {
                self.window.set_focus()?;
            }
        } else if !active && self.shown {
            // A background dismissal must not steal focus after Alt-Tab.
            let restore = self.focused();
            self.suspend()?;
            if restore {
                owner.set_focus()?;
            }
        }
        Ok(())
    }

    /// Minimize hides the surface without dismissing the logical popup.
    pub fn suspend(&mut self) -> Result<()> {
        self.dirty = true;
        if self.shown {
            self.window.hide()?;
            self.shown = false;
        }
        Ok(())
    }
}

/// Once the visual exit ends, keep native capture until the next press on
/// the exposed page is released. Only the page is drawn during this time.
pub(super) fn use_surface(ctx: &egui::Context, active: bool, requested: bool) -> bool {
    requested || (active && ctx.input(|i| i.pointer.any_down()))
}

fn client_position(
    cursor: PhysicalPosition<f64>,
    origin: PhysicalPosition<i32>,
) -> PhysicalPosition<f64> {
    PhysicalPosition::new(
        cursor.x - f64::from(origin.x),
        cursor.y - f64::from(origin.y),
    )
}

/// Tao on Windows suppresses repeated WM_MOUSEMOVE coordinates per HWND,
/// even after CursorLeft or a focus change. A stationary click or wheel
/// event can arrive without the move that supplies its scroll target.
#[allow(deprecated)] // Tao still requires a modifiers field on CursorMoved.
pub(super) fn recover_cursor(
    event: &WindowEvent<'_>,
    window: &Window,
) -> Option<WindowEvent<'static>> {
    let (WindowEvent::MouseInput {
        device_id,
        state: ElementState::Pressed,
        modifiers,
        ..
    }
    | WindowEvent::MouseWheel {
        device_id,
        modifiers,
        ..
    }) = event
    else {
        return None;
    };
    Some(WindowEvent::CursorMoved {
        device_id: *device_id,
        position: client_position(
            window.cursor_position().ok()?,
            window.inner_position().ok()?,
        ),
        modifiers: *modifiers,
    })
}

pub(super) fn send_escape(raw: &mut egui::RawInput) {
    for pressed in [true, false] {
        raw.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: Some(egui::Key::Escape),
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
}

/// The owner and the dialog are a single keyboard focus group. Only a
/// genuine blur should clear held modifiers and cancel pointer capture.
pub(super) fn focus_event(
    previous: &mut bool,
    owner: bool,
    dialog: bool,
) -> Option<WindowEvent<'static>> {
    let focused = owner || dialog;
    (std::mem::replace(previous, focused) != focused).then_some(WindowEvent::Focused(focused))
}

/// A real release can be delivered to the window that captured the press.
/// Ignore synthetic key releases generated by an internal focus transfer.
pub(super) fn accepts_input(event: &WindowEvent<'_>, from_dialog: bool, active: bool) -> bool {
    if from_dialog == active {
        return true;
    }
    match event {
        WindowEvent::MouseInput {
            state: ElementState::Released,
            ..
        } => true,
        WindowEvent::Touch(touch) => {
            matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled)
        }
        WindowEvent::KeyboardInput {
            event,
            is_synthetic: false,
            ..
        } => event.state == ElementState::Released,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Input;
    use tauri_runtime_wry::tao::keyboard::ModifiersState;

    #[test]
    fn recovered_stationary_click_uses_physical_client_coordinates() {
        // A left-hand monitor and a 150% owner, with its title bar excluded.
        let position = client_position(
            PhysicalPosition::new(-1180., 321.),
            PhysicalPosition::new(-1480, 141),
        );
        assert_eq!(
            position.to_logical::<f64>(1.5),
            tauri::LogicalPosition::new(200., 120.)
        );
    }

    #[test]
    fn next_page_click_at_dismissed_row_keeps_capture_through_exit() {
        use egui::{CentralPanel, Context, Event, PointerButton, RawInput, Rect, Sense, vec2};
        for hold in [false, true] {
            let ctx = Context::default();
            let mut open = true;
            let mut active = false;
            let mut row = egui::Pos2::ZERO;
            let mut clicks = 0;
            let mut frame = |time, press: Option<bool>| {
                let mut raw = RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 840.))),
                    ..Default::default()
                };
                if let Some(pressed) = press {
                    assert!(active, "the dialog owns both ends of the click");
                    if ctx.input(|i| i.pointer.latest_pos().is_none()) {
                        raw.events.push(Event::PointerMoved(row));
                    }
                    raw.events.push(Event::PointerButton {
                        pos: row,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let _ = ctx.run(raw, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let anchor = ui.button("Open");
                        if ui
                            .allocate_response(ui.available_size(), Sense::click())
                            .clicked()
                        {
                            clicks += 1;
                        }
                        let _ = miuix::ListPopup::new(&anchor)
                            .open(&mut open)
                            .window(true)
                            .show(|ui| {
                                let response =
                                    ui.allocate_response(vec2(180., 44.), Sense::click());
                                row = response.rect.center();
                                if response.clicked() {
                                    ui.close();
                                }
                            });
                    });
                });
                let requested = miuix::take_window_popup(&ctx);
                active = use_surface(&ctx, active, requested);
                (open, requested, active, clicks)
            };
            for n in 0..36 {
                frame(n as f64 * 0.016, None);
            }
            frame(0.60, Some(true));
            assert_eq!(frame(0.62, Some(false)), (false, true, true, 0));
            assert_eq!(frame(0.64, Some(true)), (false, true, true, 0));
            if hold {
                // The fade has finished with the second button still down.
                assert_eq!(frame(0.84, None), (false, false, true, 0));
                assert_eq!(frame(0.86, Some(false)), (false, false, false, 1));
            } else {
                assert_eq!(frame(0.66, Some(false)), (false, true, true, 1));
                assert_eq!(frame(0.84, None), (false, false, false, 1));
            }
        }
    }

    #[test]
    fn internal_focus_handoff_preserves_modifiers_and_commits_text_once() {
        let mut input = Input::default();
        let mut focused = true;
        input.handle(&WindowEvent::ModifiersChanged(ModifiersState::SHIFT), 1.5);
        for active in [true, false] {
            assert!(focus_event(&mut focused, !active, active).is_none());
            let text = WindowEvent::ReceivedImeText("澎湃".into());
            for from_dialog in [false, true] {
                if accepts_input(&text, from_dialog, active) {
                    input.handle(&text, 1.5);
                }
            }
            let raw = input.take([630, 1260], 1.5, 0.);
            assert!(raw.focused && raw.modifiers.shift);
            assert_eq!(raw.events, [egui::Event::Text("澎湃".into())]);
        }
        input.handle(&focus_event(&mut focused, false, false).unwrap(), 1.5);
        let raw = input.take([630, 1260], 1.5, 1.);
        assert!(!raw.focused && !raw.modifiers.shift);
        assert_eq!(raw.events.last(), Some(&egui::Event::PointerGone));
        assert!(focus_event(&mut focused, false, false).is_none());
        assert!(matches!(
            focus_event(&mut focused, false, true),
            Some(WindowEvent::Focused(true))
        ));
    }
}
