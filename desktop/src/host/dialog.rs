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
    pub alignment: Alignment,
}

#[derive(Default)]
pub(super) struct Alignment {
    pub dirty: bool,
    expected: Option<PhysicalPosition<i32>>,
}

impl Alignment {
    pub fn moved(&mut self, from_dialog: bool, position: PhysicalPosition<i32>) {
        // Windows sends WM_WINDOWPOSCHANGED for our own SetWindowPos.
        // Don't repeat the owner's geometry getters for that exact echo.
        if from_dialog && self.expected.take() == Some(position) {
            return;
        }
        self.dirty = true;
    }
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
            alignment: Alignment::default(),
        })
    }

    /// Place before acquisition, even on the first (still hidden) frame.
    /// Position is outer-window based, whereas events and rendering are
    /// client-relative. Account for any residual non-client frame.
    pub fn align(&mut self, owner: &Window, size: [u32; 2]) -> Result<()> {
        if self.active && !self.alignment.dirty {
            return Ok(());
        }
        self.alignment.dirty = false;
        let origin = owner.inner_position()?;
        let moved = self.place(origin)?;
        // Moving across monitors can change DPI and the suggested window
        // size. Apply the owner's physical size after setting the position.
        let size = PhysicalSize::new(size[0], size[1]);
        if self.window.inner_size()? != size {
            self.window.set_size(size)?;
        } else if !moved {
            return Ok(());
        }
        // WM_DPICHANGED can adjust the origin even if its size was correct.
        self.place(origin)?;
        Ok(())
    }

    fn place(&mut self, origin: PhysicalPosition<i32>) -> Result<bool> {
        let inner = self.window.inner_position()?;
        if origin == inner {
            return Ok(false);
        }
        let outer = self.window.outer_position()?;
        let position = PhysicalPosition::new(
            origin.x + (outer.x - inner.x),
            origin.y + (outer.y - inner.y),
        );
        self.window.set_position(position)?;
        if cfg!(windows) {
            self.alignment.expected = Some(position);
        }
        Ok(true)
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
        self.alignment.dirty = true;
        self.alignment.expected = None;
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

pub(super) fn client_cursor(window: &Window) -> Option<PhysicalPosition<f64>> {
    Some(client_position(
        window.cursor_position().ok()?,
        window.inner_position().ok()?,
    ))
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
        position: client_cursor(window)?,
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

/// The owner and its popup form a single keyboard focus group.
pub(super) struct Focus {
    pub focused: bool,
    pub dirty: bool,
    popup_blurred: bool,
}

impl Focus {
    pub fn new() -> Self {
        Self {
            focused: true,
            dirty: true,
            popup_blurred: false,
        }
    }

    pub fn observe(
        &mut self,
        focused: bool,
        from_dialog: bool,
        active: bool,
    ) -> Option<WindowEvent<'static>> {
        // Showing or hiding the popup transfers native focus within the
        // group. Reconcile both handles together after the transfer.
        let popup_blurred =
            std::mem::replace(&mut self.popup_blurred, active && from_dialog && !focused);
        if active || from_dialog {
            self.dirty = true;
            if popup_blurred && active && from_dialog && focused {
                // The same popup lost and regained focus, with no handoff
                // to the owner in between. Cancel capture now, before a
                // release can arrive. Reconciliation restores native focus.
                return self.update(false);
            }
            return None;
        }
        // A standalone owner can lose and regain focus between two paints.
        // Forward both transitions in order so a later release cannot
        // activate a control that was armed before the blur.
        self.update(focused)
    }

    pub fn reconcile(&mut self, owner: bool, dialog: bool) -> Option<WindowEvent<'static>> {
        self.dirty = false;
        self.popup_blurred = false;
        self.update(owner || dialog)
    }

    fn update(&mut self, focused: bool) -> Option<WindowEvent<'static>> {
        (std::mem::replace(&mut self.focused, focused) != focused)
            .then_some(WindowEvent::Focused(focused))
    }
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
    fn only_the_expected_child_move_skips_realignment() {
        let expected = PhysicalPosition::new(-420, 200);
        let mut alignment = Alignment {
            expected: Some(expected),
            ..Default::default()
        };
        alignment.moved(true, expected);
        assert!(!alignment.dirty);
        alignment.moved(true, expected);
        assert!(alignment.dirty);
        alignment.dirty = false;
        alignment.expected = Some(expected);
        alignment.moved(false, expected);
        alignment.moved(true, expected);
        assert!(alignment.dirty, "child echo must not clear a parent move");
        alignment.dirty = false;
        alignment.expected = Some(expected);
        alignment.moved(true, PhysicalPosition::new(-420, 201));
        assert!(alignment.dirty);
    }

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
    fn window_list_owns_frame_padding_until_exit_starts() {
        use egui::{
            CentralPanel, Context, Event, PointerButton, RawInput, Rect, Sense, pos2, vec2,
        };
        for window in [false, true] {
            let ctx = Context::default();
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 600.));
            let bounds = Rect::from_min_max(pos2(20., 56.), pos2(390., 550.));
            let caption = Rect::from_min_size(pos2(50., 12.), vec2(140., 32.));
            let mut open = true;
            let mut active = false;
            let mut dismissals = 0;
            let mut clicks = 0;
            let mut frame = |time, pressed| {
                let mut raw = RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                if let Some(pressed) = pressed {
                    raw.events.push(Event::PointerMoved(caption.center()));
                    raw.events.push(Event::PointerButton {
                        pos: caption.center(),
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let _ = ctx.run(raw, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let button = ui.interact(caption, ui.id().with("caption"), Sense::click());
                        clicks += usize::from(button.clicked());
                        let anchor = ui.interact(
                            Rect::from_center_size(bounds.center(), vec2(60., 28.)),
                            ui.id().with("anchor"),
                            Sense::click(),
                        );
                        let _ = miuix::ListPopup::new(&anchor)
                            .bounds(bounds)
                            .window(window)
                            .open(&mut open)
                            .enable_window_dim(false)
                            .on_dismiss_request(|| dismissals += 1)
                            .position_provider(&|p| {
                                assert_eq!(p.bounds, bounds);
                                p.default_position()
                            })
                            .show(|ui| ui.label("Action"));
                    });
                });
                active = use_surface(&ctx, active, miuix::take_window_popup(&ctx));
                (open, active, dismissals, clicks)
            };
            for n in 0..36 {
                frame(n as f64 * 0.016, None);
            }
            assert_eq!(frame(0.60, Some(true)), (true, window, 0, 0));
            if window {
                assert_eq!(frame(0.62, Some(false)), (false, true, 1, 0));
                // The child still presents the fade. Its hit targets are gone.
                assert_eq!(frame(0.64, Some(true)), (false, true, 1, 0));
                assert_eq!(frame(0.66, Some(false)), (false, true, 1, 1));
                assert_eq!(frame(1.0, None), (false, false, 1, 1));
            } else {
                assert_eq!(frame(0.62, Some(false)), (true, false, 0, 1));
            }
        }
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
    fn owner_refocus_before_redraw_cancels_the_armed_glass_navigation_key() {
        use egui::{CentralPanel, Context, Event, Key, Modifiers, RawInput};

        let ctx = Context::default();
        let mut input = Input::default();
        let mut focus = Focus::new();
        assert!(focus.reconcile(true, false).is_none());
        let key = |key, pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut selected = 1;
        let mut draw = |mut raw: RawInput, keys: &[Event]| {
            raw.events.extend_from_slice(keys);
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.add(miuix::GlassNavigationBar::new(&mut selected, &["A", "B"]));
                });
            });
            selected
        };
        let take = |input: &mut Input, time| input.take([630, 1260], 1.5, time);
        let enter = |pressed| key(Key::Enter, pressed);
        draw(take(&mut input, 0.), &[]);
        draw(
            take(&mut input, 0.1),
            &[key(Key::Tab, true), key(Key::Tab, false)],
        );
        assert_eq!(draw(take(&mut input, 0.2), &[enter(true)]), 1);
        for gained in [false, true] {
            let event = focus.observe(gained, false, false).unwrap();
            input.handle(&event, 1.5);
        }
        assert!(!focus.dirty);
        let raw = take(&mut input, 0.3);
        assert!(raw.focused);
        assert_eq!(
            raw.events,
            [
                Event::WindowFocused(false),
                Event::PointerGone,
                Event::WindowFocused(true)
            ]
        );
        assert_eq!(draw(raw, &[enter(false)]), 1);
        assert_eq!(draw(take(&mut input, 0.4), &[enter(true), enter(false)]), 0);
    }

    #[test]
    fn refocusing_the_same_popup_between_paints_cancels_held_input() {
        let mut focus = Focus::new();
        let mut input = Input::default();
        assert!(focus.reconcile(false, true).is_none());
        input.handle(&WindowEvent::ModifiersChanged(ModifiersState::SHIFT), 1.);
        assert!(focus.observe(false, true, true).is_none());
        input.handle(&focus.observe(true, true, true).unwrap(), 1.);
        input.handle(&focus.reconcile(false, true).unwrap(), 1.);
        let raw = input.take([420, 840], 1., 0.);
        assert!(raw.focused && !raw.modifiers.shift);
        assert_eq!(
            raw.events,
            [
                egui::Event::WindowFocused(false),
                egui::Event::PointerGone,
                egui::Event::WindowFocused(true)
            ]
        );
        // A real transfer through the owner must not cancel the group.
        for (from_dialog, gained) in [(true, false), (false, true), (false, false), (true, true)] {
            assert!(focus.observe(gained, from_dialog, true).is_none());
        }
        assert!(focus.reconcile(false, true).is_none());
    }

    #[test]
    fn internal_focus_handoff_preserves_modifiers_and_commits_text_once() {
        let mut input = Input::default();
        let mut focus = Focus::new();
        assert!(focus.reconcile(true, false).is_none());
        input.handle(&WindowEvent::ModifiersChanged(ModifiersState::SHIFT), 1.5);
        for active in [true, false] {
            assert!(focus.observe(false, !active, active).is_none());
            assert!(focus.observe(true, active, active).is_none());
            assert!(focus.dirty);
            assert!(focus.reconcile(!active, active).is_none());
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
        input.handle(&focus.reconcile(false, false).unwrap(), 1.5);
        let raw = input.take([630, 1260], 1.5, 1.);
        assert!(!raw.focused && !raw.modifiers.shift);
        assert_eq!(raw.events.last(), Some(&egui::Event::PointerGone));
        assert!(focus.reconcile(false, false).is_none());
        assert!(matches!(
            focus.reconcile(false, true),
            Some(WindowEvent::Focused(true))
        ));
    }
}
