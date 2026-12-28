// SPDX-License-Identifier: GPL-3.0-only
//! Real Win32 message dispatch against private message-only HWNDs. No UI,
//! focus change, keyboard injection or installed language pack is required.

use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, SendMessageW,
};

struct MessageWindow(HWND);

impl MessageWindow {
    fn new() -> Self {
        // SAFETY: STATIC is a system class, the name is NUL terminated and the
        // HWND_MESSAGE parent prevents the window from being displayed.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        Self(hwnd)
    }

    fn send(&self, message: u32) -> LRESULT {
        // SAFETY: synchronous dispatch to this test's own HWND. The IME
        // lifecycle messages used here take no borrowed payloads.
        unsafe { SendMessageW(self.0, message, 0, 0) }
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        // SAFETY: destroy our own HWND once on the creating thread.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

#[test]
fn thread_and_window_lifetime_are_checked_by_the_registration() {
    let window = MessageWindow::new();
    let handle = window.0 as isize;
    assert!(WindowIme::attach(0).is_none());
    assert!(
        std::thread::spawn(move || WindowIme::attach(handle).is_none())
            .join()
            .unwrap()
    );
    let ime = WindowIme::attach(handle).unwrap();
    assert!(WindowIme::attach(handle).is_none());
    window.send(WM_IME_STARTCOMPOSITION);
    window.send(WM_IME_COMPOSITION);
    window.send(WM_KILLFOCUS);
    assert!(ime.take_events() == [Edit::Begin, Edit::Preedit(String::new()), Edit::End]);
    assert!(ime.take_events().is_empty());
    drop(ime);
    let next = WindowIme::attach(handle).unwrap();
    drop(window);
    assert!(!next.attached());
    next.set_caret([2, 3, 4, 5]);
    assert!(next.state.caret.get().is_none());
}

// Simulate Tao's END handler under the bridge. A result already read at
// COMPOSITION must bypass this handler, while ordinary fallback reaches it.
unsafe extern "system" fn fallback(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_IME_ENDCOMPOSITION {
        return 47;
    }
    // SAFETY: unmodified parameters from the native subclass dispatch.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

#[test]
fn only_handled_compositions_bypass_the_second_tao_commit() {
    let window = MessageWindow::new();
    // SAFETY: static callback, local id and no ref data on this thread's HWND.
    assert_ne!(
        unsafe { SetWindowSubclass(window.0, Some(fallback), 2, 0) },
        0
    );
    let ime = WindowIme::attach(window.0 as isize).unwrap();
    assert_eq!(window.send(WM_IME_ENDCOMPOSITION), 47);
    for lose_focus in [false, true] {
        window.send(WM_IME_STARTCOMPOSITION);
        // Only the IMM return value is simulated. The HWND, subclass chain,
        // Begin, focus loss, END and forwarding are all real.
        ime.state.commit(window.0, "好".into());
        if lose_focus {
            window.send(WM_KILLFOCUS);
        }
        assert_ne!(window.send(WM_IME_ENDCOMPOSITION), 47);
        assert!(ime.take_events() == [Edit::Begin, Edit::Commit("好".into()), Edit::End]);
    }
    drop(ime);
    assert_eq!(window.send(WM_IME_ENDCOMPOSITION), 47);
    // SAFETY: unregister the test's own procedure and id before destruction.
    unsafe {
        RemoveWindowSubclass(window.0, Some(fallback), 2);
    }
}

#[test]
fn switching_editors_swallows_only_the_previous_ime_tail() {
    let window = MessageWindow::new();
    let other = MessageWindow::new();
    // SAFETY: both the fallback and the bridge belong to this test thread.
    assert_ne!(
        unsafe { SetWindowSubclass(window.0, Some(fallback), 2, 0) },
        0
    );
    let ime = WindowIme::attach(window.0 as isize).unwrap();
    let peer = WindowIme::attach(other.0 as isize).unwrap();
    other.send(WM_IME_STARTCOMPOSITION);
    for committed in [false, true] {
        window.send(WM_IME_STARTCOMPOSITION);
        ime.state.emit(window.0, Edit::Preedit("ni".into()));
        if committed {
            ime.state.commit(window.0, "你".into());
        }
        let batch = ime.take_events();
        assert_eq!(batch.len(), if committed { 3 } else { 2 });
        // The click was processed in the same native window. No KILLFOCUS
        // intervenes between the two editors, and END can arrive later.
        ime.retarget();
        window.send(WM_IME_COMPOSITION);
        assert_ne!(window.send(WM_IME_ENDCOMPOSITION), 47);
        assert!(ime.take_events().is_empty());
        assert_eq!(window.send(WM_IME_ENDCOMPOSITION), 47);
        window.send(WM_IME_STARTCOMPOSITION);
        ime.state.commit(window.0, "新".into());
        assert_ne!(window.send(WM_IME_ENDCOMPOSITION), 47);
        assert!(ime.take_events() == [Edit::Begin, Edit::Commit("新".into()), Edit::End]);
    }
    other.send(WM_IME_COMPOSITION);
    other.send(WM_KILLFOCUS);
    assert!(peer.take_events() == [Edit::Begin, Edit::Preedit(String::new()), Edit::End]);
    drop(ime);
    // SAFETY: remove the fallback before its private HWND is destroyed.
    unsafe {
        RemoveWindowSubclass(window.0, Some(fallback), 2);
    }
}

#[test]
fn private_imm_context_is_acquired_and_released_on_its_window_thread() {
    use windows_sys::Win32::UI::Input::Ime::{
        ImmAssociateContext, ImmCreateContext, ImmDestroyContext,
    };
    let window = MessageWindow::new();
    let ime = WindowIme::attach(window.0 as isize).unwrap();
    // SAFETY: create a test-only input context on the window thread.
    let private = unsafe { ImmCreateContext() };
    assert!(!private.is_null(), "Windows IMM unavailable on this runner");
    // SAFETY: associate only the test's own message-only HWND and context.
    let previous = unsafe { ImmAssociateContext(window.0, private) };
    let attached = Context::get(window.0).is_some_and(|imm| imm.1 == private);
    ime.set_caret([24, 32, 25, 58]);
    // SAFETY: restore the original association before destroying the private context.
    let released = unsafe {
        ImmAssociateContext(window.0, previous);
        ImmDestroyContext(private)
    };
    assert_ne!(released, 0);
    assert!(attached);
}

#[test]
fn composition_and_candidates_use_the_physical_caret_as_exclusion_area() {
    let (composition, candidates) = forms([24, 32, 25, 58]);
    assert_eq!(candidates.dwStyle, CFS_EXCLUDE);
    assert_eq!(composition.dwStyle, CFS_POINT);
    let area = candidates.rcArea;
    assert_eq!(
        [area.left, area.top, area.right, area.bottom],
        [24, 32, 25, 58]
    );
    assert_eq!(composition.ptCurrentPos.y, 58);
}
