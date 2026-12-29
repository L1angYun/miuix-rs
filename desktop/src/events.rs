// SPDX-License-Identifier: GPL-3.0-only

//! Single-window Tao → egui input and text clipboard integration.

use std::hash::{DefaultHasher, Hash, Hasher};

use arboard::Clipboard;
use egui::{
    Event, Key, Modifiers, MouseWheelUnit, OutputCommand, PlatformOutput, PointerButton, Pos2,
    RawInput, Rect, TouchDeviceId, TouchId, TouchPhase, pos2, vec2,
};
use tauri_runtime_wry::tao::{
    event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase as Phase, WindowEvent},
    keyboard::{Key as TaoKey, KeyCode, ModifiersState},
    window::Theme,
};

const PROJECT: &str = "https://github.com/L1angYun/miuix-rs";
const GROUP: &str = "https://t.me/YuKongA13579";

// Allow only the two destinations offered by the desktop demo. No parsing,
// normalization, prefix or user-provided shell arguments are needed.
fn dispatch(
    command: &OutputCommand,
    launch: impl FnOnce(&str) -> std::io::Result<()>,
) -> Option<&str> {
    match command {
        OutputCommand::CopyText(text) => Some(text),
        OutputCommand::OpenUrl(link) if matches!(link.url.as_str(), PROJECT | GROUP) => {
            launch(&link.url).err().map(|_| link.url.as_str())
        }
        _ => None,
    }
}

#[derive(Default)]
pub struct Input {
    raw: RawInput,
    // Keep the physical position so DPI changes don't move a subsequent click.
    cursor_px: Option<Pos2>,
    pressed: Vec<PointerButton>,
    primary_touch: Option<(TouchDeviceId, TouchId)>,
    // egui keeps every contact until an explicit End or Cancel, including
    // those that never drove the pointer. No allocation for a single finger.
    other_touches: Vec<(TouchDeviceId, TouchId)>,
    #[cfg(windows)]
    composing: bool,
    #[cfg(windows)]
    marked: bool,
    // Keeping the owner alive matters on X11. Open only on user request.
    clipboard: Option<Clipboard>,
}

impl Input {
    /// Queue an event. Returns true if a frame should be scheduled.
    pub fn handle(&mut self, event: &WindowEvent<'_>, scale: f32) -> bool {
        let scale = valid_scale(scale);
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_moved(pos2(position.x as f32, position.y as f32), scale);
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor_px = None;
                self.raw.events.push(Event::PointerGone);
            }
            WindowEvent::MouseInput { button, state, .. } => {
                let button = match button {
                    MouseButton::Left => PointerButton::Primary,
                    MouseButton::Right => PointerButton::Secondary,
                    MouseButton::Middle => PointerButton::Middle,
                    MouseButton::Other(1 | 3 | 8) => PointerButton::Extra1,
                    MouseButton::Other(2 | 4 | 9) => PointerButton::Extra2,
                    _ => return false,
                };
                let Some(px) = self.cursor_px else {
                    // Some platforms retain capture after CursorLeft, but
                    // report the release with no further position updates.
                    if *state == ElementState::Released && self.pressed.contains(&button) {
                        self.cancel_buttons();
                        self.raw.events.push(Event::PointerGone);
                        return true;
                    }
                    return false;
                };
                return self.button(px / scale, button, *state == ElementState::Pressed);
            }
            WindowEvent::MouseWheel { delta, .. } => self.wheel(*delta, scale),
            WindowEvent::ModifiersChanged(state) => {
                let next = modifiers(*state);
                return std::mem::replace(&mut self.raw.modifiers, next) != next;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let pressed = event.state == ElementState::Pressed;
                if pressed && *is_synthetic {
                    // Focus restoration must not retype keys or trigger paste.
                    return false;
                }
                // VK_PROCESSKEY has a physical letter/arrow code, but the
                // IME owns it. Never fall back to the underlying accelerator.
                #[cfg(windows)]
                if event.logical_key == TaoKey::Process || (pressed && self.composing) {
                    return false;
                }
                let physical = physical_key(event.physical_key);
                let logical = match &event.logical_key {
                    TaoKey::Character(s) => Key::from_name(s),
                    other => Key::from_name(&format!("{other:?}")),
                };
                if let Some(key) = logical.or(physical) {
                    self.key(key, physical, pressed, event.repeat);
                }
                // GTK and AppKit already report ordinary text via ReceivedImeText.
                // On Windows KeyEvent supplies it, with IME commits separately.
                if let Some(text) = event
                    .text
                    .filter(|_| pressed && cfg!(target_os = "windows"))
                {
                    self.text(text);
                }
            }
            WindowEvent::ReceivedImeText(text) => {
                // Fallback when IMM is unavailable. A handled native result
                // does not re-enter Tao's END composition path.
                return self.text(text);
            }
            WindowEvent::Focused(focused) => {
                self.raw.focused = *focused;
                self.raw.events.push(Event::WindowFocused(*focused));
                if !focused {
                    #[cfg(windows)]
                    if self.composing {
                        self.ime(miuix_ime_win32::Edit::End);
                    }
                    self.raw.modifiers = Modifiers::NONE;
                    self.cursor_px = None;
                    for (device_id, id) in self
                        .primary_touch
                        .take()
                        .into_iter()
                        .chain(self.other_touches.drain(..))
                    {
                        self.raw.events.push(Event::Touch {
                            device_id,
                            id,
                            phase: TouchPhase::Cancel,
                            pos: Pos2::ZERO,
                            force: None,
                        });
                    }
                    self.cancel_buttons();
                    self.raw.events.push(Event::PointerGone);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(px) = self.cursor_px {
                    self.raw
                        .events
                        .push(Event::PointerMoved(px / valid_scale(*scale_factor as f32)));
                }
            }
            WindowEvent::Resized(_) | WindowEvent::Resumed => {}
            WindowEvent::ThemeChanged(Theme::Light) => {
                self.raw.system_theme = Some(egui::Theme::Light)
            }
            WindowEvent::ThemeChanged(Theme::Dark) => {
                self.raw.system_theme = Some(egui::Theme::Dark)
            }
            WindowEvent::Touch(touch) => {
                let mut hash = DefaultHasher::new();
                touch.device_id.hash(&mut hash);
                let phase = match touch.phase {
                    Phase::Started => TouchPhase::Start,
                    Phase::Moved => TouchPhase::Move,
                    Phase::Ended => TouchPhase::End,
                    Phase::Cancelled => TouchPhase::Cancel,
                    _ => return false,
                };
                let pos = pos2(touch.location.x as f32, touch.location.y as f32) / scale;
                let force = touch.force.map(|f| f.normalized().clamp(0.0, 1.0) as f32);
                return self.touch(
                    TouchDeviceId(hash.finish()),
                    TouchId(touch.id),
                    phase,
                    pos,
                    force,
                );
            }
            _ => return false,
        }
        true
    }

    #[cfg(windows)]
    pub fn ime(&mut self, edit: miuix_ime_win32::Edit) {
        use egui::ImeEvent;
        use miuix_ime_win32::Edit;
        let events = &mut self.raw.events;
        match edit {
            Edit::Begin => {
                if !self.composing {
                    events.push(Event::Ime(ImeEvent::Enabled));
                    self.composing = true;
                }
            }
            Edit::Preedit(text) => {
                if text.is_empty() && !self.marked {
                    // An empty initial prediction must not delete a selection.
                    return;
                }
                if !self.composing {
                    events.push(Event::Ime(ImeEvent::Enabled));
                    self.composing = true;
                }
                self.marked = !text.is_empty();
                events.push(Event::Ime(ImeEvent::Preedit(text)));
            }
            Edit::Commit(text) => {
                if text.is_empty() || text.chars().any(char::is_control) {
                    return;
                }
                if !self.composing || self.marked {
                    // egui checks the secondary cursor at commit. With a
                    // backwards selection the first preedit moved that anchor.
                    events.push(Event::Ime(ImeEvent::Enabled));
                }
                events.push(Event::Ime(ImeEvent::Commit(text)));
                self.reset_ime();
            }
            Edit::End => {
                if self.marked {
                    events.push(Event::Ime(ImeEvent::Preedit(String::new())));
                }
                events.push(Event::Ime(ImeEvent::Disabled));
                self.reset_ime();
            }
        }
    }

    #[cfg(windows)]
    pub fn reset_ime(&mut self) {
        self.composing = false;
        self.marked = false;
    }

    /// Drain one frame while retaining keyboard focus, modifiers and theme.
    pub fn take(&mut self, size: [u32; 2], scale: f32, time: f64) -> RawInput {
        let scale = valid_scale(scale);
        let mut raw = self.raw.take();
        raw.time = Some(time);
        let logical_size = vec2(size[0] as f32, size[1] as f32) / scale;
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, logical_size));
        let viewport = raw.viewports.entry(raw.viewport_id).or_default();
        viewport.native_pixels_per_point = Some(scale);
        viewport.focused = Some(raw.focused);
        viewport.minimized = Some(size.contains(&0));
        raw
    }

    /// Only explicit egui output commands can launch a link. If handing it
    /// off to the OS fails, copy the exact trusted address instead.
    pub fn output(&mut self, output: &PlatformOutput) {
        for command in &output.commands {
            if let Some(text) = dispatch(command, |url| open::that_detached(url))
                && let Some(clipboard) = self.clipboard()
            {
                let _ = clipboard.set_text(text);
            }
        }
    }

    fn clipboard(&mut self) -> Option<&mut Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }

    fn text(&mut self, text: &str) -> bool {
        let m = self.raw.modifiers;
        // Allow AltGr (Ctrl+Alt) as well as macOS Option characters.
        if m.mac_cmd || (m.ctrl && !m.alt) || text.is_empty() || text.chars().any(char::is_control)
        {
            return false;
        }
        self.raw.events.push(Event::Text(text.to_owned()));
        true
    }

    fn key(&mut self, key: Key, physical_key: Option<Key>, pressed: bool, repeat: bool) {
        let modifiers = self.raw.modifiers;
        let command = modifiers.command && !modifiers.alt;
        let shift = modifiers.shift && !modifiers.alt && !modifiers.command;
        if pressed {
            if key == Key::Copy || (command && matches!(key, Key::C | Key::Insert)) {
                self.raw.events.push(Event::Copy);
                return;
            }
            if key == Key::Cut || (command && key == Key::X) || (shift && key == Key::Delete) {
                self.raw.events.push(Event::Cut);
                return;
            }
            if key == Key::Paste || (command && key == Key::V) || (shift && key == Key::Insert) {
                let text = self.clipboard().and_then(|c| c.get_text().ok());
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    self.raw
                        .events
                        .push(Event::Paste(text.replace("\r\n", "\n")));
                }
                return;
            }
        }
        self.raw.events.push(Event::Key {
            key,
            physical_key,
            pressed,
            repeat,
            modifiers,
        });
    }

    fn wheel(&mut self, delta: MouseScrollDelta, scale: f32) {
        let (unit, mut delta) = match delta {
            MouseScrollDelta::LineDelta(x, y) => (MouseWheelUnit::Line, vec2(x, y)),
            MouseScrollDelta::PixelDelta(p) => {
                (MouseWheelUnit::Point, vec2(p.x as f32, p.y as f32) / scale)
            }
            _ => return,
        };
        // Windows reports motion toward the right of the document, while
        // egui's delta describes movement of its content.
        if cfg!(target_os = "windows") {
            delta.x = -delta.x;
        }
        self.raw.events.push(Event::MouseWheel {
            unit,
            delta,
            modifiers: self.raw.modifiers,
        });
    }

    fn cursor_moved(&mut self, px: Pos2, scale: f32) {
        self.cursor_px = Some(px);
        let pos = px / scale;
        // egui samples hover velocity once per frame. A burst of adjacent
        // hover reports only needs its final position. During a drag, an
        // intermediate excursion can cross the slop threshold or a slider stop.
        if self.pressed.is_empty()
            && self.primary_touch.is_none()
            && let Some(Event::PointerMoved(last)) = self.raw.events.last_mut()
        {
            *last = pos;
        } else {
            self.raw.events.push(Event::PointerMoved(pos));
        }
    }

    fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) -> bool {
        if self.pressed.contains(&button) == pressed {
            return false;
        }
        if pressed {
            self.pressed.push(button);
        } else {
            self.pressed.retain(|b| *b != button);
        }
        self.raw.events.push(Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: self.raw.modifiers,
        });
        true
    }

    fn cancel_buttons(&mut self) {
        // PointerGone alone leaves buttons pressed in egui. Release outside
        // the client area to avoid activating a button on focus loss.
        if !self.pressed.is_empty() {
            let outside = pos2(-100.0, -100.0);
            self.raw.events.push(Event::PointerMoved(outside));
            while let Some(&button) = self.pressed.last() {
                self.button(outside, button, false);
            }
        }
    }

    fn touch(
        &mut self,
        device_id: TouchDeviceId,
        id: TouchId,
        phase: TouchPhase,
        pos: Pos2,
        force: Option<f32>,
    ) -> bool {
        let contact = (device_id, id);
        if phase == TouchPhase::Start {
            if self.primary_touch == Some(contact) || self.other_touches.contains(&contact) {
                return false;
            }
            if self.primary_touch.is_none() {
                self.primary_touch = Some(contact);
            } else {
                self.other_touches.push(contact);
            }
        } else if self.primary_touch != Some(contact) {
            let Some(index) = self.other_touches.iter().position(|c| *c == contact) else {
                // Capture can still deliver a late move or end after blur.
                return false;
            };
            if matches!(phase, TouchPhase::End | TouchPhase::Cancel) {
                self.other_touches.swap_remove(index);
            }
        }
        self.raw.events.push(Event::Touch {
            device_id,
            id,
            phase,
            pos,
            force,
        });
        if self.primary_touch != Some(contact) {
            return true;
        }
        match phase {
            TouchPhase::Start => {
                self.raw.events.push(Event::PointerMoved(pos));
                self.button(pos, PointerButton::Primary, true);
            }
            TouchPhase::Move => self.raw.events.push(Event::PointerMoved(pos)),
            TouchPhase::End | TouchPhase::Cancel => {
                self.primary_touch = None;
                if phase == TouchPhase::Cancel {
                    self.cancel_buttons();
                } else {
                    self.button(pos, PointerButton::Primary, false);
                }
                self.raw.events.push(Event::PointerGone);
            }
        }
        true
    }
}

fn valid_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

fn modifiers(state: ModifiersState) -> Modifiers {
    let mac = cfg!(target_os = "macos");
    Modifiers {
        shift: state.shift_key(),
        ctrl: state.control_key(),
        alt: state.alt_key(),
        mac_cmd: mac && state.super_key(),
        command: if mac {
            state.super_key()
        } else {
            state.control_key()
        },
    }
}

fn physical_key(code: KeyCode) -> Option<Key> {
    // Tao's Display uses standard KeyboardEvent.code names. egui already
    // recognizes the digits, function keys, navigation keys and punctuation.
    Some(match code {
        KeyCode::NumpadEnter => Key::Enter,
        KeyCode::NumpadAdd => Key::Plus,
        KeyCode::NumpadSubtract => Key::Minus,
        KeyCode::NumpadDivide => Key::Slash,
        KeyCode::NumpadDecimal => Key::Period,
        KeyCode::NumpadComma => Key::Comma,
        KeyCode::NumpadBackspace => Key::Backspace,
        KeyCode::BracketLeft => Key::OpenBracket,
        KeyCode::BracketRight => Key::CloseBracket,
        _ => {
            let name = code.to_string();
            Key::from_name(name.strip_prefix("Key").unwrap_or(&name))?
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri_runtime_wry::tao::dpi::PhysicalPosition;

    #[test]
    fn only_explicit_trusted_links_dispatch_and_failed_launch_copies() {
        for trusted in [PROJECT, GROUP] {
            let command = OutputCommand::OpenUrl(egui::OpenUrl::new_tab(trusted));
            let mut called = false;
            assert_eq!(
                dispatch(&command, |url| {
                    called = true;
                    assert_eq!(url, trusted);
                    Ok(())
                }),
                None
            );
            assert!(called);
            assert_eq!(
                dispatch(&command, |_| Err(std::io::Error::other("no handler"))),
                Some(trusted)
            );
            let copy = OutputCommand::CopyText(trusted.into());
            assert_eq!(dispatch(&copy, |_| panic!("plain copy")), Some(trusted));
        }
        for other in [
            format!("{PROJECT}/issues"),
            format!("{GROUP}?x=1"),
            format!("{PROJECT}\n"),
            "http://github.com/L1angYun/miuix-rs".into(),
            "https://github.com.example/L1angYun/miuix-rs".into(),
            "file:///example".into(),
        ] {
            let command = OutputCommand::OpenUrl(egui::OpenUrl::same_tab(other));
            assert_eq!(dispatch(&command, |_| panic!("unexpected link")), None);
        }
    }

    #[test]
    fn adjacent_hover_reports_collapse_without_crossing_wheel_or_text_input() {
        let mut input = Input::default();
        for x in 1..=1024 {
            input.cursor_moved(pos2(x as f32, 80.), 2.);
        }
        input.wheel(MouseScrollDelta::LineDelta(0., 1.), 2.);
        input.cursor_moved(pos2(200., 100.), 2.);
        input.cursor_moved(pos2(240., 100.), 2.);
        assert!(input.handle(&WindowEvent::ReceivedImeText("文".into()), 2.));
        input.cursor_moved(pos2(42., 24.), 2.);
        assert_eq!(input.cursor_px, Some(pos2(42., 24.)));
        let frame = input.take([1200, 800], 2., 1.);
        assert_eq!(frame.events.len(), 5);
        assert_eq!(frame.events[0], Event::PointerMoved(pos2(512., 40.)));
        assert!(matches!(frame.events[1], Event::MouseWheel { .. }));
        assert_eq!(frame.events[2], Event::PointerMoved(pos2(120., 50.)));
        assert_eq!(frame.events[3], Event::Text("文".into()));
        assert_eq!(frame.events[4], Event::PointerMoved(pos2(21., 12.)));
    }

    #[test]
    fn a_drag_returning_to_its_origin_in_one_frame_still_cancels_the_click() {
        for drag in [false, true] {
            let mut input = Input::default();
            let start = pos2(50., 60.);
            input.cursor_moved(start, 1.);
            assert!(input.button(start, PointerButton::Primary, true));
            assert!(!input.button(start, PointerButton::Primary, true));
            if drag {
                input.cursor_moved(start + vec2(90., 0.), 1.);
                input.cursor_moved(start, 1.);
            }
            assert!(input.button(start, PointerButton::Primary, false));
            assert!(!input.button(start, PointerButton::Primary, false));
            let ctx = egui::Context::default();
            let _ = ctx.run(input.take([400, 300], 1., 1.), |ctx| {
                assert_eq!(ctx.input(|i| i.pointer.any_click()), !drag);
            });
        }
    }

    #[test]
    fn scale_and_frame_lifetime() {
        let mut input = Input::default();
        let shift = WindowEvent::ModifiersChanged(ModifiersState::SHIFT);
        assert!(input.handle(&shift, 1.5));
        assert!(!input.handle(&shift, 1.5));
        assert!(input.handle(&WindowEvent::ReceivedImeText("澎湃".into()), 1.5));
        assert!(!input.handle(&WindowEvent::ReceivedImeText("\r".into()), 1.5));
        let frame = input.take([1200, 900], 1.5, 0.25);
        assert_eq!(frame.screen_rect.unwrap().size(), vec2(800.0, 600.0));
        assert_eq!(frame.viewport().native_pixels_per_point, Some(1.5));
        assert_eq!(frame.time, Some(0.25));
        assert_eq!(frame.events, [Event::Text("澎湃".into())]);
        let next = input.take([1600, 1200], 2.0, 0.5);
        assert!(next.events.is_empty());
        assert!(next.modifiers.shift);
        assert_eq!(next.viewport().native_pixels_per_point, Some(2.0));
    }

    #[test]
    fn shortcut_keys_do_not_insert_text() {
        let mut input = Input::default();
        let command = if cfg!(target_os = "macos") {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };
        input.handle(&WindowEvent::ModifiersChanged(command), 1.0);
        input.key(Key::C, physical_key(KeyCode::KeyC), true, false);
        input.text("c");
        input.key(Key::X, physical_key(KeyCode::KeyX), true, false);
        assert_eq!(input.raw.events, [Event::Copy, Event::Cut]);
        assert!(input.clipboard.is_none());
        assert_eq!(physical_key(KeyCode::KeyV), Some(Key::V));
        assert_eq!(physical_key(KeyCode::ArrowRight), Some(Key::ArrowRight));
        assert_eq!(physical_key(KeyCode::NumpadEnter), Some(Key::Enter));
    }

    #[test]
    fn wheel_units_and_focus_loss() {
        let mut input = Input::default();
        input.wheel(MouseScrollDelta::LineDelta(0.0, 3.0), 2.0);
        input.wheel(
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 12.0)),
            2.0,
        );
        input.button(pos2(8.0, 12.0), PointerButton::Primary, true);
        input.handle(&WindowEvent::ModifiersChanged(ModifiersState::ALT), 2.0);
        input.handle(&WindowEvent::Focused(false), 2.0);
        let frame = input.take([600, 400], 2.0, 1.0);
        assert!(
            matches!(frame.events[0], Event::MouseWheel { unit: MouseWheelUnit::Line, delta, .. } if delta.y == 3.0)
        );
        assert!(
            matches!(frame.events[1], Event::MouseWheel { unit: MouseWheelUnit::Point, delta, .. } if delta.y == 6.0)
        );
        assert!(!frame.focused);
        assert_eq!(frame.viewport().focused, Some(false));
        assert!(input.pressed.is_empty());
        assert_eq!(frame.modifiers, Modifiers::NONE);
        assert_eq!(frame.events.last(), Some(&Event::PointerGone));
    }

    #[test]
    fn refocus_cancels_all_touch_devices_and_ignores_late_releases() {
        let ctx = egui::Context::default();
        let mut input = Input::default();
        let finger = |input: &mut Input, device, id, phase| {
            input.touch(
                TouchDeviceId(device),
                TouchId(id),
                phase,
                pos2(40., 80.),
                None,
            )
        };
        for (device, id) in [(1, 1), (1, 2), (2, 1)] {
            assert!(finger(&mut input, device, id, TouchPhase::Start));
        }
        let _ = ctx.run(input.take([420, 840], 1., 0.), |ctx| {
            assert!(ctx.input(|i| i.any_touches() && i.pointer.primary_down()));
        });
        assert!(finger(&mut input, 1, 2, TouchPhase::End));
        for gained in [false, true] {
            input.handle(&WindowEvent::Focused(gained), 1.);
        }
        let raw = input.take([420, 840], 1., 0.1);
        assert_eq!(
            raw.events
                .iter()
                .filter(|e| matches!(
                    e,
                    Event::Touch {
                        phase: TouchPhase::Cancel,
                        ..
                    }
                ))
                .count(),
            2
        );
        let _ = ctx.run(raw, |ctx| {
            assert!(ctx.input(|i| i.focused && !i.any_touches() && !i.pointer.any_down()));
        });
        for phase in [TouchPhase::Move, TouchPhase::End, TouchPhase::Cancel] {
            assert!(!finger(&mut input, 2, 1, phase));
        }
        assert!(input.raw.events.is_empty());
        assert!(finger(&mut input, 2, 1, TouchPhase::Start));
        assert_eq!(input.pressed, [PointerButton::Primary]);
    }

    #[test]
    fn only_first_contact_drives_pointer() {
        let mut input = Input::default();
        let mut touch = |finger, phase| {
            input.touch(
                TouchDeviceId(1),
                TouchId(finger),
                phase,
                pos2(10.0, 20.0),
                None,
            )
        };
        touch(1, TouchPhase::Start);
        touch(2, TouchPhase::Start);
        touch(2, TouchPhase::End);
        touch(1, TouchPhase::End);
        let events = &input.raw.events;
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, Event::PointerButton { .. }))
                .count(),
            2
        );
        assert!(matches!(
            events[events.len() - 2],
            Event::PointerButton { pressed: false, .. }
        ));
        assert_eq!(events.last(), Some(&Event::PointerGone));
    }
}
