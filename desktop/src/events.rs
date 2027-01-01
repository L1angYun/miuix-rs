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

// Native windows handle text only, even if Cargo also enabled the demo.
// Ignore OpenUrl entirely, including the demo's copy-on-launch-failure path.
fn copy_text_commands(output: &PlatformOutput, mut copy: impl FnMut(&str) -> bool) -> bool {
    let mut success = true;
    for command in &output.commands {
        if let OutputCommand::CopyText(text) = command {
            // A failed write must not suppress a later copy in the same frame.
            success &= copy(text);
        }
    }
    success
}

#[cfg(feature = "demo")]
const PROJECT: &str = "https://github.com/L1angYun/miuix-rs";
#[cfg(feature = "demo")]
const GROUP: &str = "https://t.me/YuKongA13579";

// Allow only the demo's two fixed destinations and the exact package pages
// in the built-in third-party license list.
#[cfg(feature = "demo")]
fn dispatch(
    command: &OutputCommand,
    launch: impl FnOnce(&str) -> std::io::Result<()>,
) -> Option<&str> {
    match command {
        OutputCommand::CopyText(text) => Some(text),
        OutputCommand::OpenUrl(link)
            if matches!(link.url.as_str(), PROJECT | GROUP)
                || crate::settings::listed_crate_url(&link.url) =>
        {
            launch(&link.url).err().map(|_| link.url.as_str())
        }
        _ => None,
    }
}

// Launching the browser and writing to the clipboard both happen after
// egui has painted. Report the outcome to the originating page on redraw.
#[cfg(feature = "demo")]
fn deliver(
    command: &OutputCommand,
    launch: impl FnOnce(&str) -> std::io::Result<()>,
    copy: impl FnOnce(&str) -> bool,
) -> Option<&'static str> {
    let text = dispatch(command, launch)?;
    let copied = copy(text);
    match command {
        OutputCommand::OpenUrl(_) if copied => Some("Could not open the link. Copied its address."),
        OutputCommand::OpenUrl(_) => Some("Could not open or copy the link."),
        OutputCommand::CopyText(_) if !copied && crate::settings::listed_crate_url(text) => {
            Some("Could not copy the link.")
        }
        _ => None,
    }
}

#[derive(Default)]
pub struct Input {
    raw: RawInput,
    // Last density scale applied to this owner. A newly created context is 1x.
    zoom: Option<f32>,
    // Keep the physical position so DPI changes don't move a subsequent click.
    cursor_px: Option<Pos2>,
    // A captured release may still need the old position after the native
    // surface changes. A new press or wheel must query the current surface.
    cursor_stale: bool,
    #[cfg(windows)]
    dpi_hover_pending: bool,
    pressed: Vec<PointerButton>,
    primary_touch: Option<(TouchDeviceId, TouchId)>,
    // Unzoomed, like the event queue. Only valid for the active primary.
    primary_pos: Pos2,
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
    // Tao reports ThemeChanged only on a transition. Seed RawInput once
    // from the native owner. RawInput::take retains it between redraws.
    pub(crate) fn for_window(theme: Option<tauri::Theme>) -> Self {
        let system_theme = match theme {
            Some(tauri::Theme::Light) => Some(egui::Theme::Light),
            Some(tauri::Theme::Dark) => Some(egui::Theme::Dark),
            _ => None,
        };
        Self {
            raw: RawInput {
                system_theme,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    pub(crate) fn invalidate_cursor(&mut self) {
        self.cursor_stale = true;
    }

    pub(crate) fn needs_cursor(&self) -> bool {
        self.cursor_stale || self.cursor_px.is_none()
    }

    // Tao sends ScaleFactorChanged before placing the Windows frame. Recover
    // an existing mouse hover once the final client origin is available.
    #[cfg(windows)]
    pub(crate) fn refresh_dpi_hover(
        &mut self,
        ctx: &egui::Context,
        size: [u32; 2],
        scale: f32,
        read: impl FnOnce() -> Option<tauri::PhysicalPosition<f64>>,
    ) {
        if !std::mem::take(&mut self.dpi_hover_pending)
            || !self.needs_cursor()
            || !self.pressed.is_empty()
            || self.primary_touch.is_some()
            || !self.other_touches.is_empty()
        {
            return;
        }
        // A first move can still be waiting for its first egui pass. A
        // leave, capture cancellation or touch release supersedes that move.
        let hover = self.raw.events.iter().rev().find_map(|event| match event {
            Event::PointerMoved(_) => Some(true),
            Event::PointerGone | Event::Touch { .. } | Event::PointerButton { .. } => Some(false),
            _ => None,
        });
        if !hover.unwrap_or_else(|| ctx.input(|i| i.pointer.has_pointer())) {
            return;
        }
        if let Some(px) = read()
            && (0.0..f64::from(size[0])).contains(&px.x)
            && (0.0..f64::from(size[1])).contains(&px.y)
        {
            self.cursor_moved(pos2(px.x as f32, px.y as f32), valid_scale(scale));
        } else {
            self.cursor_px = None;
            self.raw.events.push(Event::PointerGone);
        }
    }

    pub(crate) fn dpi_changed(&mut self, scale: f32) {
        // egui retains press origins in the previous point space.
        // Reprojecting a held button would turn a DPI change into a
        // drag. Touch contacts may have no new position until End.
        if !self.pressed.is_empty()
            || self.primary_touch.is_some()
            || !self.other_touches.is_empty()
        {
            self.cancel_pointer_capture();
        } else if !self.cursor_stale
            && let Some(px) = self.cursor_px
        {
            self.raw
                .events
                .push(Event::PointerMoved(px / valid_scale(scale)));
        }
    }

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
            WindowEvent::MouseWheel { delta, .. } => return self.wheel(*delta, scale),
            WindowEvent::ModifiersChanged(state) => {
                let next = modifiers(*state);
                return std::mem::replace(&mut self.raw.modifiers, next) != next;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                return self.keyboard(
                    event.state,
                    *is_synthetic,
                    event.repeat,
                    event.physical_key,
                    &event.logical_key,
                    event.text,
                );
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
                    self.cancel_pointer_capture();
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                #[cfg(windows)]
                {
                    // A DPI transition cancels capture below, so no release
                    // needs the old client pixels. Drop them before a new
                    // button press can fall back to a stale caption target.
                    self.dpi_hover_pending |= self.cursor_px.take().is_some();
                }
                self.dpi_changed(*scale_factor as f32);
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

    /// Tao's queue is in native points until the frame boundary. Apply the
    /// committed user scale to the entire batch, including events queued
    /// after a scale edit and before the next redraw.
    pub fn take_zoomed(
        &mut self,
        ctx: &egui::Context,
        size: [u32; 2],
        native: f32,
        time: f64,
        zoom: f32,
    ) -> RawInput {
        let zoom = valid_scale(zoom);
        let mut raw = self.take(size, native, time);
        if self.zoom.unwrap_or(1.) != zoom {
            // Set the option between runs. In egui 0.32 set_zoom_factor
            // replaces the next screen_rect with the previous frame's
            // scaled dimensions, losing a simultaneous resize or DPI change.
            ctx.options_mut(|options| options.zoom_factor = zoom);
            self.zoom = Some(zoom);
            // A wheel event may arrive without a new CursorMoved. Reproject
            // stationary hover, but never resurrect a released touch pointer.
            if let Some(px) = self.cursor_px
                && !self.cursor_stale
                && self.primary_touch.is_none()
                && ctx.input(|i| i.pointer.has_pointer())
                && !raw.events.iter().any(|event| {
                    matches!(
                        event,
                        Event::PointerMoved(_) | Event::PointerButton { .. } | Event::PointerGone
                    )
                })
            {
                raw.events
                    .push(Event::PointerMoved(px / valid_scale(native)));
            }
        }
        if zoom != 1. {
            let ppp = valid_scale(native) * zoom;
            raw.screen_rect = Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(size[0] as f32, size[1] as f32) / ppp,
            ));
            for event in &mut raw.events {
                match event {
                    Event::PointerMoved(pos)
                    | Event::PointerButton { pos, .. }
                    | Event::Touch { pos, .. } => *pos = *pos / zoom,
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta,
                        ..
                    } => *delta /= zoom,
                    _ => {}
                }
            }
        }
        raw
    }

    /// NativeWindow uses this in every feature configuration. Returns false
    /// if any requested text copy failed. No other command has side effects.
    pub(crate) fn clipboard_output(&mut self, output: &PlatformOutput) -> bool {
        copy_text_commands(output, |text| {
            self.clipboard().is_some_and(|c| c.set_text(text).is_ok())
        })
    }

    /// Demo host only. Copy the exact trusted address on launch failure.
    #[cfg(feature = "demo")]
    pub(crate) fn output(&mut self, output: &PlatformOutput) -> Option<&'static str> {
        let mut feedback = None;
        for command in &output.commands {
            let result = deliver(
                command,
                |url| open::that_detached(url),
                |text| self.clipboard().is_some_and(|c| c.set_text(text).is_ok()),
            );
            feedback = result.or(feedback);
        }
        feedback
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

    fn keyboard(
        &mut self,
        state: ElementState,
        synthetic: bool,
        repeat: bool,
        code: KeyCode,
        logical: &TaoKey<'_>,
        text: Option<&str>,
    ) -> bool {
        // Tao can synthesize key-up before Focused(false). It must not
        // activate release-driven controls. egui clears held keys on blur,
        // and transfers within the owner/popup group keep the real press.
        if synthetic {
            return false;
        }
        let pressed = state == ElementState::Pressed;
        // VK_PROCESSKEY has a physical letter/arrow code, but the IME owns it.
        #[cfg(windows)]
        if *logical == TaoKey::Process || (pressed && self.composing) {
            return false;
        }
        let physical = physical_key(code);
        let logical = match logical {
            TaoKey::Character(s) => Key::from_name(s),
            other => Key::from_name(&format!("{other:?}")),
        };
        if let Some(key) = logical.or(physical) {
            self.key(key, physical, pressed, repeat);
        }
        // GTK and AppKit already report ordinary text via ReceivedImeText.
        // On Windows KeyEvent supplies it, with IME commits separately.
        if let Some(text) = text.filter(|_| pressed && cfg!(target_os = "windows")) {
            self.text(text);
        }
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

    fn wheel(&mut self, delta: MouseScrollDelta, scale: f32) -> bool {
        let (unit, mut delta) = match delta {
            MouseScrollDelta::LineDelta(x, y) => (MouseWheelUnit::Line, vec2(x, y)),
            MouseScrollDelta::PixelDelta(p) => {
                (MouseWheelUnit::Point, vec2(p.x as f32, p.y as f32) / scale)
            }
            _ => return false,
        };
        if delta == egui::Vec2::ZERO || !delta.is_finite() {
            // Tao can send phase-only reports or a zero system scroll
            // setting. A recovered pointer position can still need a frame.
            return !self.raw.events.is_empty();
        }
        // Windows reports motion toward the right of the document, while
        // egui's delta describes movement of its content.
        if cfg!(target_os = "windows") {
            delta.x = -delta.x;
        }
        // Tao's macOS scrollWheel sends CursorMoved before every sample,
        // even at a stationary pointer. Merge only adjacent precise reports
        // which egui 0.32 will still treat as immediate (<8 points). Joining
        // line deltas can turn sub-notch input into a pager fling.
        if unit == MouseWheelUnit::Point
            && self.raw.modifiers.is_none()
            && self.pressed.is_empty()
            && self.primary_touch.is_none()
            && let [
                ..,
                Event::PointerMoved(at),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: pending,
                    modifiers,
                },
                Event::PointerMoved(here),
            ] = self.raw.events.as_mut_slice()
            && at == here
            && modifiers.is_none()
            && pending.x.signum() == delta.x.signum()
            && pending.y.signum() == delta.y.signum()
            && (*pending + delta).length() < 8.
        {
            *pending += delta;
            self.raw.events.pop();
            return true;
        }
        self.raw.events.push(Event::MouseWheel {
            unit,
            delta,
            modifiers: self.raw.modifiers,
        });
        true
    }

    fn cursor_moved(&mut self, px: Pos2, scale: f32) {
        self.cursor_px = Some(px);
        self.cursor_stale = false;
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

    /// End native pointer capture without changing the group's keyboard or IME state.
    pub(crate) fn cancel_pointer_capture(&mut self) {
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

    pub(crate) fn touch(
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
                self.primary_pos = pos;
                self.raw.events.push(Event::PointerMoved(pos));
                self.button(pos, PointerButton::Primary, true);
            }
            TouchPhase::Move => {
                self.primary_pos = pos;
                self.raw.events.push(Event::PointerMoved(pos));
            }
            TouchPhase::End | TouchPhase::Cancel => {
                self.primary_touch = None;
                if phase == TouchPhase::Cancel {
                    self.cancel_buttons();
                } else {
                    // Tao permits zero Move reports. egui only checks the
                    // click distance on PointerMoved, before button-up.
                    if self.primary_pos != pos {
                        self.raw.events.push(Event::PointerMoved(pos));
                    }
                    self.button(pos, PointerButton::Primary, false);
                }
                // PointerGone also removes the hover target of a stationary
                // mouse. Restore it on the next physical click or wheel.
                self.invalidate_cursor();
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
    fn native_output_ignores_links_and_only_copies_explicit_text_in_order() {
        let mut input = Input::default();
        let mut out = PlatformOutput::default();
        let link = "https://github.com/L1angYun/miuix-rs";
        out.commands
            .push(OutputCommand::OpenUrl(egui::OpenUrl::new_tab(link)));
        assert!(input.clipboard_output(&out));
        assert!(input.clipboard.is_none());

        out.commands.extend([
            OutputCommand::CopyText("甲".into()),
            OutputCommand::OpenUrl(egui::OpenUrl::same_tab("https://example.org")),
            OutputCommand::CopyText(link.into()),
        ]);
        let mut writes = Vec::new();
        assert!(!copy_text_commands(&out, |text| {
            writes.push(text.to_owned());
            writes.len() != 1
        }));
        assert_eq!(writes, ["甲", link]);
        assert!(copy_text_commands(&out, |_| true));
    }

    #[cfg(feature = "demo")]
    #[test]
    fn only_explicit_trusted_links_dispatch_and_failed_launch_copies() {
        let mut package = include_str!("settings/licenses/windows.tsv")
            .lines()
            .next()
            .unwrap()
            .split('\t')
            .skip(1);
        let name = package.next().unwrap();
        let version = package.next().unwrap();
        let listed = format!("https://crates.io/crates/{name}/{version}");
        for trusted in [PROJECT, GROUP, listed.as_str()] {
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
            let fail = |_: &str| Err(std::io::Error::other("no handler"));
            assert_eq!(
                deliver(&command, fail, |text| text == trusted),
                Some("Could not open the link. Copied its address.")
            );
            assert_eq!(
                deliver(&command, fail, |_| false),
                Some("Could not open or copy the link.")
            );
            assert_eq!(
                deliver(&command, |_| Ok(()), |_| panic!("unexpected copy")),
                None
            );
            let copy = OutputCommand::CopyText(trusted.into());
            if trusted == listed.as_str() {
                assert_eq!(
                    deliver(&copy, |_| panic!("unexpected launch"), |_| false),
                    Some("Could not copy the link.")
                );
                assert_eq!(
                    deliver(&copy, |_| panic!("unexpected launch"), |_| true),
                    None
                );
            }
            assert_eq!(dispatch(&copy, |_| panic!("plain copy")), Some(trusted));
        }
        for other in [
            format!("{PROJECT}/issues"),
            format!("{GROUP}?x=1"),
            format!("{listed}?x=1"),
            format!("{listed}/"),
            format!("{listed}#more"),
            format!("https://crates.io/crates/{name}/0.0.0-unknown"),
            format!("https://crates.io/crates/unlisted-package/{version}"),
            format!("https://crates.io.example/crates/{name}/{version}"),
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
    fn stationary_trackpad_bursts_remain_immediate_and_end_without_a_tail() {
        let mut input = Input::default();
        for _ in 0..16 {
            input.cursor_moved(pos2(120., 80.), 2.);
            assert!(input.wheel(
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(0., -2.)),
                2.,
            ));
        }
        let raw = input.take([600, 400], 2., 0.01);
        // 7 + 7 + 2 points, each with its original hover position.
        assert_eq!(raw.events.len(), 6);
        let ctx = egui::Context::default();
        let _ = ctx.run(raw, |ctx| {
            ctx.input(|i| {
                assert_eq!(i.pointer.hover_pos(), Some(pos2(60., 40.)));
                assert_eq!(i.raw_scroll_delta, vec2(0., -16.));
                assert_eq!(i.smooth_scroll_delta, i.raw_scroll_delta);
            });
        });
        assert!(!input.wheel(MouseScrollDelta::LineDelta(0., 0.), 2.));
        let raw = input.take([600, 400], 2., 0.02);
        assert!(raw.events.is_empty());
        let _ = ctx.run(raw, |ctx| {
            assert_eq!(ctx.input(|i| i.smooth_scroll_delta), egui::Vec2::ZERO);
        });
    }

    #[test]
    fn wheel_batches_keep_reversals_new_targets_modifiers_and_fractional_lines() {
        let mut input = Input::default();
        let point = |y| MouseScrollDelta::PixelDelta(PhysicalPosition::new(0., y));
        for (x, delta, shift) in [
            (50., point(1.), false),
            (50., point(-1.), false),
            (80., point(-1.), false),
            (80., point(-1.), true),
            (80., MouseScrollDelta::LineDelta(0., 0.5), false),
            (80., MouseScrollDelta::LineDelta(0., 0.5), false),
        ] {
            input.raw.modifiers.shift = shift;
            input.cursor_moved(pos2(x, 80.), 1.);
            assert!(input.wheel(delta, 1.));
        }
        assert_eq!(input.take([600, 400], 1., 0.).events.len(), 12);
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
    fn active_popup_blur_cancels_a_late_release_before_group_focus_is_known() {
        for touch in [false, true] {
            let ctx = egui::Context::default();
            let mut input = Input::default();
            let frame = |input: &mut Input| {
                let mut hit = None;
                let time = ctx.cumulative_frame_nr() as f64 / 60.;
                let _ = ctx.run(input.take([420, 840], 1., time), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        hit = Some(ui.button("Confirm"));
                    });
                });
                hit.unwrap()
            };
            let pos = frame(&mut input).rect.center();
            let pointer = |input: &mut Input, pressed| {
                if touch {
                    let phase = if pressed {
                        TouchPhase::Start
                    } else {
                        TouchPhase::End
                    };
                    input.touch(TouchDeviceId(1), TouchId(1), phase, pos, None)
                } else {
                    input.cursor_moved(pos, 1.);
                    input.button(pos, PointerButton::Primary, pressed)
                }
            };
            input.handle(&WindowEvent::ModifiersChanged(ModifiersState::SHIFT), 1.);
            assert!(pointer(&mut input, true));
            assert!(frame(&mut input).is_pointer_button_down_on());
            // Focused(false) on the active child precedes release. Reconciliation
            // with the owner runs only afterwards, when the peer has gained focus.
            input.cancel_pointer_capture();
            assert!(input.raw.focused && input.raw.modifiers.shift);
            assert!(!pointer(&mut input, false));
            input.handle(&WindowEvent::Focused(false), 1.);
            assert!(!frame(&mut input).clicked());
            assert!(ctx.input(|i| !i.pointer.any_down() && !i.any_touches()));
            input.handle(&WindowEvent::Focused(true), 1.);
            frame(&mut input);
            assert!(pointer(&mut input, true));
            frame(&mut input);
            assert!(pointer(&mut input, false));
            assert!(frame(&mut input).clicked());
        }
    }

    #[test]
    fn dpi_round_trip_cancels_capture_without_dragging_and_accepts_the_next_tap() {
        let px = pos2(280., 140.);
        let scales = [1.25_f32, 1.75, 2., 1.75, 1.25];
        for touch in [false, true] {
            let ctx = egui::Context::default();
            let mut input = Input::default();
            for (step, native) in scales.into_iter().enumerate() {
                let mut size =
                    tauri::LogicalSize::new(420., 740.).to_physical::<u32>(native.into());
                let physical = [size.width, size.height];
                assert!(input.handle(
                    &WindowEvent::ScaleFactorChanged {
                        scale_factor: native.into(),
                        new_inner_size: &mut size,
                    },
                    native
                ));
                let frame = |input: &mut Input| {
                    let time = ctx.cumulative_frame_nr() as f64 / 60.;
                    let raw = input.take_zoomed(&ctx, physical, native, time, 0.8);
                    let mut hit = None;
                    let out = ctx.run(raw, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            hit = Some(ui.interact(
                                ui.max_rect(),
                                ui.id().with("target"),
                                egui::Sense::click_and_drag(),
                            ));
                        });
                    });
                    assert_eq!(out.pixels_per_point, native * 0.8);
                    hit.unwrap()
                };
                let contact = |input: &mut Input, down| {
                    if touch {
                        let phase = if down {
                            TouchPhase::Start
                        } else {
                            TouchPhase::End
                        };
                        input.touch(TouchDeviceId(1), TouchId(7), phase, px / native, None)
                    } else {
                        if down {
                            input.cursor_moved(px, native);
                        }
                        input.button(px / native, PointerButton::Primary, down)
                    }
                };
                let hit = frame(&mut input);
                assert!(!hit.dragged() && !hit.clicked());
                assert!(ctx.input(|i| !i.pointer.any_down() && !i.any_touches()));
                if step != 0 {
                    assert!(!contact(&mut input, false), "late up from the previous DPI");
                }
                assert!(contact(&mut input, true));
                assert!(frame(&mut input).is_pointer_button_down_on());
                let actual = ctx.pointer_hover_pos().unwrap() * ctx.pixels_per_point();
                assert!(actual.distance(px) < 0.001);
                assert!(contact(&mut input, false));
                assert!(frame(&mut input).clicked());
                // Hold the next press across the scale transition with no move.
                if step + 1 < scales.len() {
                    assert!(contact(&mut input, true));
                    assert!(frame(&mut input).is_pointer_button_down_on());
                }
            }
        }
    }

    #[cfg(windows)]
    fn configure_dpi(input: &mut Input, native: f32) -> [u32; 2] {
        let mut size = tauri::LogicalSize::new(400., 800.).to_physical::<u32>(native.into());
        assert!(input.handle(
            &WindowEvent::ScaleFactorChanged {
                scale_factor: native.into(),
                new_inner_size: &mut size,
            },
            native
        ));
        // The following WM_WINDOWPOSCHANGED reports the outer frame origin.
        input.invalidate_cursor();
        [size.width, size.height]
    }

    #[cfg(windows)]
    #[test]
    fn stationary_dpi_hover_and_click_use_the_new_caption_target() {
        let ctx = egui::Context::default();
        let mut input = Input::default();
        let draw = |raw| {
            let mut action = None;
            let output = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        action = miuix::MiuixCaptionBar::new()
                            .show(ui, |_| {})
                            .unwrap()
                            .action;
                    });
            });
            (action, output)
        };
        input.cursor_moved(pos2(250., 90.), 1.25);
        assert_eq!(draw(input.take([500, 1000], 1.25, 0.)).0, None);
        let size = configure_dpi(&mut input, 1.5);
        assert!(input.needs_cursor() && input.cursor_px.is_none());
        // Same screen point, but the new client origin puts it over Close.
        input.refresh_dpi_hover(&ctx, size, 1.5, || Some(PhysicalPosition::new(570., 30.)));
        assert!(!input.needs_cursor());
        input.refresh_dpi_hover(&ctx, size, 1.5, || panic!("duplicate query"));
        let (action, out) = draw(input.take_zoomed(&ctx, size, 1.5, 0.02, 1.));
        assert_eq!(action, None);
        let here = ctx.pointer_hover_pos().unwrap();
        assert_eq!(here, pos2(380., 20.));
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.rect.contains(here) && r.fill == egui::Color32::from_rgb(229, 57, 53)))
        );
        assert!(!ctx.input(|i| i.pointer.any_down() || i.pointer.any_click()));
        for (down, time, expected) in [
            (true, 0.04, None),
            (false, 0.06, Some(miuix::WindowAction::Close)),
        ] {
            assert!(input.button(input.cursor_px.unwrap() / 1.5, PointerButton::Primary, down));
            assert_eq!(
                draw(input.take_zoomed(&ctx, size, 1.5, time, 1.)).0,
                expected
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn first_queued_hover_survives_coalesced_dpi_changes_and_zoom() {
        let ctx = egui::Context::default();
        let mut input = Input::default();
        input.cursor_moved(pos2(250., 90.), 1.25);
        configure_dpi(&mut input, 1.75);
        let size = configure_dpi(&mut input, 1.5);
        input.refresh_dpi_hover(&ctx, size, 1.5, || Some(PhysicalPosition::new(598., 3.)));
        let raw = input.take_zoomed(&ctx, size, 1.5, 0., 0.8);
        assert!(matches!(raw.events.as_slice(), [Event::PointerMoved(_)]));
        let _ = ctx.run(raw, |ctx| {
            let point = ctx.pointer_hover_pos().unwrap();
            assert!((point * ctx.pixels_per_point()).distance(pos2(598., 3.)) < 0.001);
            assert_eq!(
                miuix::WindowResizeEdge::hit_test(ctx.screen_rect(), point, 5. / ctx.zoom_factor()),
                miuix::WindowResizeEdge::TopRight,
            );
        });
        let size = configure_dpi(&mut input, 1.25);
        input.cursor_moved(pos2(140., 28.), 1.25);
        input.refresh_dpi_hover(&ctx, size, 1.25, || panic!("real move wins"));
        let _ = ctx.run(input.take_zoomed(&ctx, size, 1.25, 0.02, 0.8), |_| {});
        assert!(ctx.pointer_hover_pos().unwrap().distance(pos2(140., 28.)) < 0.001);
    }

    #[cfg(windows)]
    #[test]
    fn dpi_refresh_drops_outside_hover_and_never_revives_cancelled_capture() {
        for point in [
            None,
            Some(PhysicalPosition::new(600., 10.)),
            Some(PhysicalPosition::new(10., -1.)),
        ] {
            let ctx = egui::Context::default();
            let mut input = Input::default();
            input.cursor_moved(pos2(200., 12.), 1.);
            let _ = ctx.run(input.take([400, 800], 1., 0.), |_| {});
            let size = configure_dpi(&mut input, 1.5);
            input.refresh_dpi_hover(&ctx, size, 1.5, || point);
            let _ = ctx.run(input.take(size, 1.5, 0.02), |_| {});
            assert!(ctx.pointer_hover_pos().is_none() && input.needs_cursor());
        }
        for touch in [false, true] {
            let ctx = egui::Context::default();
            let mut input = Input::default();
            let point = pos2(200., 12.);
            input.cursor_moved(point, 1.);
            if touch {
                input.touch(TouchDeviceId(1), TouchId(2), TouchPhase::Start, point, None);
            } else {
                input.button(point, PointerButton::Primary, true);
            }
            let _ = ctx.run(input.take([400, 800], 1., 0.), |_| {});
            let size = configure_dpi(&mut input, 1.5);
            input.refresh_dpi_hover(&ctx, size, 1.5, || panic!("capture was cancelled"));
            let _ = ctx.run(input.take(size, 1.5, 0.02), |_| {});
            assert!(
                ctx.input(|i| !i.pointer.has_pointer()
                    && !i.pointer.any_click()
                    && !i.any_touches())
            );
        }
    }

    #[test]
    fn zoom_keeps_the_stationary_cursor_and_bottom_corner_click_in_client_pixels() {
        let ctx = egui::Context::default();
        let mut input = Input::default();
        for (size, native) in [([420, 840], 1.), ([735, 1470], 1.75)] {
            let physical = vec2(size[0] as f32, size[1] as f32);
            let px = (physical - vec2(20., 20.) * native).to_pos2();
            input.cursor_moved(px, native);
            for zoom in [1., 1.1, 0.8, 1.] {
                for pressed in [None, None, None, Some(true), Some(false)] {
                    if let Some(down) = pressed {
                        assert!(input.button(px / native, PointerButton::Primary, down));
                    }
                    let time = ctx.cumulative_frame_nr() as f64 / 60.;
                    let raw = input.take_zoomed(&ctx, size, native, time, zoom);
                    assert_eq!(raw.viewport().native_pixels_per_point, Some(native));
                    let mut clicked = false;
                    let out = ctx.run(raw, |ctx| {
                        let screen = ctx.screen_rect();
                        let target = Rect::from_min_max(screen.max - vec2(40., 40.), screen.max);
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                let hit = ui.interact(
                                    target,
                                    ui.id().with("corner"),
                                    egui::Sense::click(),
                                );
                                clicked |= hit.clicked();
                            });
                    });
                    assert_eq!(out.pixels_per_point, native * zoom);
                    assert_eq!(
                        (ctx.screen_rect().size() * out.pixels_per_point).round(),
                        physical
                    );
                    let cursor = ctx.pointer_hover_pos().unwrap() * out.pixels_per_point;
                    assert!(cursor.distance(px) < 0.001);
                    assert_eq!(clicked, pressed == Some(false));
                }
            }
        }
    }

    #[test]
    fn native_zoom_matches_the_first_pointer_wheel_and_touch_batch() {
        use crate::NativeWindow;
        let ctx = egui::Context::default();
        let mut input = Input::default();
        let size = [960, 1440];
        let _ = ctx.run(input.take(size, 1., 0.), |ctx| {
            NativeWindow::request_zoom(ctx, 2.);
            assert_eq!(ctx.zoom_factor(), 1.);
        });
        let native = 1.5;
        let px = pos2(300., 420.);
        input.cursor_moved(px, native);
        input.wheel(
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(0., 12.)),
            native,
        );
        input.wheel(MouseScrollDelta::LineDelta(0., 2.), native);
        let ime = Event::Ime(egui::ImeEvent::Commit("字".into()));
        input.raw.events.push(ime.clone());
        let touch = |input: &mut Input, phase| {
            input.touch(TouchDeviceId(1), TouchId(2), phase, px / native, None)
        };
        assert!(touch(&mut input, TouchPhase::Start));
        let (zoom, deferred) = NativeWindow::zoom_for_input(&ctx);
        assert!(!deferred);
        let raw = input.take_zoomed(&ctx, size, native, 0.01, zoom);
        let _ = ctx.run(raw, |ctx| {
            let ppp = ctx.pixels_per_point();
            assert_eq!(ppp, 3.);
            let pos = px / ppp;
            assert_eq!(ctx.pointer_hover_pos(), Some(pos));
            ctx.input(|i| {
                let events = &i.raw.events;
                assert_eq!(events.len(), 7);
                assert_eq!(events[0], Event::PointerMoved(pos));
                assert!(matches!(events[1], Event::MouseWheel { unit: MouseWheelUnit::Point, delta, .. } if delta.y * ppp == 12.));
                assert!(matches!(events[2], Event::MouseWheel { unit: MouseWheelUnit::Line, delta, .. } if delta.y == 2.));
                assert_eq!(events[3], ime);
                assert!(matches!(events[4], Event::Touch { pos: p, .. } if p == pos));
                assert_eq!(events[5], Event::PointerMoved(pos));
                assert!(matches!(events[6], Event::PointerButton { pos: p, pressed: true, .. } if p == pos));
            });
        });
        NativeWindow::request_zoom(&ctx, 1.);
        NativeWindow::request_zoom(&ctx, f32::NAN);
        assert!(touch(&mut input, TouchPhase::End));
        let (zoom, deferred) = NativeWindow::zoom_for_input(&ctx);
        assert_eq!((zoom, deferred), (2., true));
        let release = input.take_zoomed(&ctx, size, native, 0.02, zoom);
        assert!(matches!(release.events[0], Event::Touch { pos, .. } if pos * 3. == px));
        let _ = ctx.run(release, |_| {});
        assert_eq!(NativeWindow::zoom_for_input(&ctx), (1., false));
    }

    #[test]
    fn zoom_rescales_touch_pointer_and_pixel_wheel_but_preserves_lines() {
        let ctx = egui::Context::default();
        let mut input = Input::default();
        let native = 1.25;
        let px = pos2(240., 540.);
        input.wheel(MouseScrollDelta::LineDelta(0., 2.), native);
        input.wheel(
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(0., 20.)),
            native,
        );
        input.touch(
            TouchDeviceId(1),
            TouchId(2),
            TouchPhase::Start,
            px / native,
            None,
        );
        let raw = input.take_zoomed(&ctx, [600, 900], native, 0., 0.8);
        // 1.25 native pixels/point at 80% yields one physical pixel per UI point.
        assert!(
            matches!(raw.events[0], Event::MouseWheel {unit: MouseWheelUnit::Line, delta, ..} if delta.y == 2.)
        );
        assert!(
            matches!(raw.events[1], Event::MouseWheel {unit: MouseWheelUnit::Point, delta, ..} if delta.y == 20.)
        );
        assert!(matches!(raw.events[2], Event::Touch { pos, .. } if pos == px));
        assert_eq!(raw.events[3], Event::PointerMoved(px));
        assert!(matches!(raw.events[4], Event::PointerButton {pos, pressed:true, ..} if pos == px));
        let _ = ctx.run(raw, |ctx| assert_eq!(ctx.pointer_hover_pos(), Some(px)));
        input.touch(
            TouchDeviceId(1),
            TouchId(2),
            TouchPhase::End,
            px / native,
            None,
        );
        let release = input.take_zoomed(&ctx, [600, 900], native, 0.01, 0.8);
        assert!(
            matches!(release.events[0], Event::Touch { pos, phase:TouchPhase::End, .. } if pos == px)
        );
        assert!(
            matches!(release.events[1], Event::PointerButton {pos, pressed:false, ..} if pos == px)
        );
        assert_eq!(release.events.last(), Some(&Event::PointerGone));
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
    fn synthetic_focus_keys_never_commit_armed_navigation() {
        for internal_transfer in [false, true] {
            let ctx = egui::Context::default();
            let mut input = Input::default();
            let mut selected = 1;
            let mut draw = |input: &mut Input| {
                let time = ctx.cumulative_frame_nr() as f64 / 60.;
                let _ = ctx.run(input.take([630, 1260], 1.5, time), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add(miuix::GlassNavigationBar::new(&mut selected, &["A", "B"]));
                    });
                });
                selected
            };
            let enter = |input: &mut Input, state, synthetic| {
                input.keyboard(
                    state,
                    synthetic,
                    false,
                    KeyCode::Enter,
                    &TaoKey::Enter,
                    Some("\r"),
                )
            };
            draw(&mut input);
            for pressed in [true, false] {
                input.key(Key::Tab, Some(Key::Tab), pressed, false);
            }
            draw(&mut input);
            let tab = ctx
                .memory(|m| m.focused())
                .expect("Tab focuses the first item");
            assert!(enter(&mut input, ElementState::Pressed, false));
            assert_eq!(draw(&mut input), 1);

            // WM_KILLFOCUS synthesizes releases before the focus callback.
            // The owner and its popup share focus; a different owner does not.
            assert!(!enter(&mut input, ElementState::Released, true));
            if !internal_transfer {
                input.handle(&WindowEvent::Focused(false), 1.5);
            }
            assert!(!enter(&mut input, ElementState::Pressed, true));
            if !internal_transfer {
                input.handle(&WindowEvent::Focused(true), 1.5);
            }
            assert_eq!(draw(&mut input), 1);
            assert!(ctx.input(|i| i.focused));
            assert_eq!(ctx.memory(|m| m.focused()), Some(tab));
            assert_eq!(ctx.input(|i| i.key_down(Key::Enter)), internal_transfer);
            assert!(enter(&mut input, ElementState::Released, false));
            assert_eq!(draw(&mut input), usize::from(!internal_transfer));
            assert!(!ctx.input(|i| i.key_down(Key::Enter)));
        }
    }

    #[test]
    fn final_touch_displacement_cancels_click_without_an_intermediate_move() {
        let ctx = egui::Context::default();
        let mut input = Input::default();
        let start = pos2(30., 40.);
        let slop = ctx.options(|o| o.input_options.max_click_dist);
        let mut tap = |finger, end| {
            let id = TouchId(finger);
            assert!(input.touch(TouchDeviceId(1), id, TouchPhase::Start, start, None));
            assert!(input.touch(TouchDeviceId(1), id, TouchPhase::End, end, None));
            let time = ctx.cumulative_frame_nr() as f64 / 60.;
            let _ = ctx.run(input.take([420, 840], 1., time), |_| {});
            ctx.input(|i| {
                (
                    i.pointer.primary_clicked(),
                    i.pointer.button_double_clicked(PointerButton::Primary),
                )
            })
        };
        assert_eq!(tap(1, start + vec2(slop + 1., 0.)), (false, false));
        assert_eq!(tap(2, start), (true, false));
        assert_eq!(tap(3, start), (true, true));
    }

    #[test]
    fn a_tap_at_the_touch_threshold_cannot_also_fling_the_list() {
        let zoom = 1.25;
        for (touch, distance, expected) in [(true, 6., 0.), (true, 7., 1.), (false, 7., 7.)] {
            let ctx = egui::Context::default();
            ctx.options_mut(|o| o.input_options.max_click_dist = 6.);
            let mut input = Input::default();
            let mut frame = |time, contact: Option<(TouchPhase, f32)>| {
                if let Some((phase, dy)) = contact {
                    let pos = pos2(100., 300. - dy) * zoom;
                    if touch {
                        assert!(input.touch(TouchDeviceId(1), TouchId(1), phase, pos, None));
                    } else {
                        input.cursor_moved(pos, 1.);
                        let pressed = phase == TouchPhase::Start;
                        assert!(input.button(pos, PointerButton::Primary, pressed));
                    }
                }
                let raw = input.take_zoomed(&ctx, [500, 750], 1., time, zoom);
                let mut result = None;
                let _ = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let out = miuix::OverscrollArea::vertical()
                                .show(ui, |list| list.set_min_height(1600.));
                            result = Some((out.scroll.state.offset.y, out.scrolling));
                        });
                });
                result.unwrap()
            };
            frame(0., None);
            frame(0.01, Some((TouchPhase::Start, 0.)));
            // Tao can report the final displacement only on UP.
            let released = frame(0.02, Some((TouchPhase::End, distance)));
            assert_eq!(ctx.input(|i| i.pointer.primary_clicked()), distance <= 6.);
            assert_eq!(released, (expected, expected > 0.));
            assert_eq!(frame(0.03, None).0 > expected, expected > 0.);
        }
    }

    #[test]
    fn endpoint_tracks_the_primary_device_even_with_a_shared_contact_id() {
        let mut input = Input::default();
        let first = TouchDeviceId(1);
        let second = TouchDeviceId(2);
        let id = TouchId(7);
        let start = pos2(30., 40.);
        let moved = pos2(70., 40.);
        assert!(input.touch(first, id, TouchPhase::Start, start, None));
        assert!(input.touch(first, id, TouchPhase::Move, moved, None));
        assert!(input.touch(second, id, TouchPhase::Start, start, None));
        assert!(input.touch(second, id, TouchPhase::End, start, None));
        let _ = input.take([420, 840], 1., 0.);
        assert!(input.touch(first, id, TouchPhase::End, moved, None));
        let release = input.take([420, 840], 1., 1. / 60.);
        assert!(matches!(release.events.as_slice(), [
            Event::Touch { device_id, id: contact, phase: TouchPhase::End, .. },
            Event::PointerButton { pos, pressed: false, .. },
            Event::PointerGone,
        ] if *device_id == first && *contact == id && *pos == moved));
    }

    #[test]
    fn stationary_wheel_recovers_its_mouse_target_after_touch_or_surface_change() {
        let ctx = egui::Context::default();
        let mut input = Input::default();
        let mouse = pos2(120., 160.);
        let finger = pos2(30., 40.);
        input.cursor_moved(mouse, 2.);
        for phase in [TouchPhase::End, TouchPhase::Cancel] {
            assert!(!input.needs_cursor());
            for event in [TouchPhase::Start, phase] {
                assert!(input.touch(TouchDeviceId(1), TouchId(1), event, finger, None));
            }
            let draw = |input: &mut Input| {
                let time = ctx.cumulative_frame_nr() as f64 / 60.;
                let raw = input.take_zoomed(&ctx, [600, 900], 2., time, 0.8);
                let _ = ctx.run(raw, |_| {});
            };
            draw(&mut input);
            assert_eq!(ctx.input(|i| i.pointer.hover_pos()), None);
            assert!(input.needs_cursor());
            // The host queries the current surface before forwarding the wheel.
            input.cursor_moved(mouse, 2.);
            assert!(input.wheel(MouseScrollDelta::LineDelta(0., -1.), 2.));
            draw(&mut input);
            assert_eq!(ctx.input(|i| i.pointer.hover_pos()), Some(mouse / 2. / 0.8));
            assert!(ctx.input(|i| i.raw_scroll_delta.y < 0.));
        }
        input.invalidate_cursor();
        assert!(input.needs_cursor());
        assert_eq!(input.cursor_px, Some(mouse));
        let raw = input.take_zoomed(&ctx, [600, 900], 2., 1., 1.1);
        assert!(
            raw.events.is_empty(),
            "zoom must not replay a stale position"
        );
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
