// SPDX-License-Identifier: GPL-3.0-only

//! Resolve native events and Wry requests through the same owner table.

use super::{AppEvent, Event, LABELS, Message, WindowEvent, WindowMessage, dialog};
use tauri_runtime::window::WindowId;
use tauri_runtime_wry::TaoWindowId;

pub(super) enum Signal<'a> {
    Input(&'a WindowEvent<'a>),
    Expose,
    Close,
    Destroy,
    Destroyed,
    Visibility,
    #[cfg(feature = "demo")]
    Caption,
}

impl<'a> Signal<'a> {
    pub fn native(event: &'a WindowEvent<'a>) -> Self {
        match event {
            WindowEvent::CloseRequested => Self::Close,
            WindowEvent::Destroyed => Self::Destroyed,
            _ => Self::Input(event),
        }
    }

    // Programmatic Wry commands already carry a runtime ID. Only native
    // windows and exposure events require a Tao ID lookup.
    pub fn decode(
        event: &'a Event<'a, Message<AppEvent>>,
        runtime_id: impl FnOnce(&TaoWindowId) -> Option<WindowId>,
    ) -> Option<(WindowId, Self)> {
        match event {
            Event::WindowEvent {
                window_id, event, ..
            } => Some((runtime_id(window_id)?, Self::native(event))),
            Event::RedrawRequested(id) => Some((runtime_id(id)?, Self::Expose)),
            Event::UserEvent(Message::Window(id, message)) => {
                let signal = match message {
                    WindowMessage::Close => Self::Close,
                    WindowMessage::Destroy => Self::Destroy,
                    WindowMessage::Show
                    | WindowMessage::Hide
                    | WindowMessage::Minimize
                    | WindowMessage::Unminimize => Self::Visibility,
                    #[cfg(feature = "demo")]
                    _ if crate::caption::changes_mode(message) => Self::Caption,
                    _ => return None,
                };
                Some((*id, signal))
            }
            _ => None,
        }
    }
}

pub(super) fn route<'a, V>(
    views: &'a mut [Option<V>; 2],
    label: &str,
) -> Option<(usize, bool, &'a mut V)> {
    let (slot, dialog) = if let Some(slot) = LABELS.iter().position(|l| *l == label) {
        (slot, false)
    } else {
        (dialog::LABELS.iter().position(|l| *l == label)?, true)
    };
    Some((slot, dialog, views[slot].as_mut()?))
}

/// A close aimed at a retained child must never reach the native
/// destruction path, even if another request already dismissed it.
pub(super) fn close(dialog: bool, active: bool, escape: &mut bool) -> bool {
    *escape |= active;
    dialog || active
}

/// Child configure events never resize the owner's logical viewport.
pub(super) fn update_viewport(
    dialog: bool,
    event: &WindowEvent<'_>,
    size: &mut [u32; 2],
    scale: &mut f32,
) -> bool {
    if dialog {
        return false;
    }
    let previous = (*size, *scale);
    match event {
        WindowEvent::Resized(s) => *size = [s.width, s.height],
        WindowEvent::ScaleFactorChanged {
            scale_factor,
            new_inner_size,
            ..
        } => {
            *scale = *scale_factor as f32;
            *size = [new_inner_size.width, new_inner_size.height];
        }
        _ => return false,
    }
    previous != (*size, *scale)
}
