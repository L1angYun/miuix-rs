// SPDX-License-Identifier: GPL-3.0-only
//! Windows IMM and UI Automation bridges for client windows on the event thread.
#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

mod accessibility;
pub use accessibility::{Accessibility, Events};

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ptr::null_mut,
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::InvalidateRect,
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::Ime::{
            CANDIDATEFORM, CFS_EXCLUDE, CFS_POINT, COMPOSITIONFORM, CPS_CANCEL, GCS_COMPSTR,
            GCS_RESULTSTR, HIMC, ISC_SHOWUICOMPOSITIONWINDOW, ImmGetCompositionStringW,
            ImmGetContext, ImmNotifyIME, ImmReleaseContext, ImmSetCandidateWindow,
            ImmSetCompositionWindow, NI_COMPOSITIONSTR,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            DefWindowProcW, GUITHREADINFO, GetGUIThreadInfo, GetWindowThreadProcessId,
            WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_SETCONTEXT, WM_IME_STARTCOMPOSITION,
            WM_KILLFOCUS, WM_NCDESTROY,
        },
    },
};

/// Only the inline composition and result are read. Candidate lists stay with Windows.
#[derive(PartialEq, Eq)]
pub enum Edit {
    Begin,
    Preedit(String),
    Commit(String),
    End,
}

#[derive(Default)]
struct State {
    caret: Cell<Option<[i32; 4]>>,
    composing: Cell<bool>,
    committed: Cell<bool>,
    discarding: Cell<bool>,
    events: RefCell<Vec<Edit>>,
}

// No pointer to Rust memory is stored on the HWND. Lookup copies an Rc and
// releases the borrow before any Win32 call that might re-enter the procedure.
thread_local! {
    static WINDOWS: RefCell<BTreeMap<usize, Rc<State>>> = const { RefCell::new(BTreeMap::new()) };
}

/// Owned by one editor on the same event thread as its HWND. Rc prevents
/// moving the registration, using it, or dropping it on another thread.
pub struct WindowIme {
    hwnd: HWND,
    state: Rc<State>,
}

impl WindowIme {
    /// Returns None for a dead, foreign-thread or already-attached window.
    pub fn attach(handle: isize) -> Option<Self> {
        let hwnd = handle as HWND;
        // SAFETY: handles are opaque to Rust. Windows validates the HWND and
        // accepts null for the optional process id output.
        if unsafe { GetWindowThreadProcessId(hwnd, null_mut()) != GetCurrentThreadId() }
            || lookup(hwnd).is_some()
        {
            return None;
        }
        // SAFETY: this is the window's owning thread. The callback is static,
        // its id is local to the (HWND, procedure) pair and no data is borrowed.
        if unsafe { SetWindowSubclass(hwnd, Some(procedure), 1, 0) } == 0 {
            return None;
        }
        let state = Rc::new(State::default());
        WINDOWS.with_borrow_mut(|all| all.insert(handle as usize, state.clone()));
        Some(Self { hwnd, state })
    }

    /// The caret rectangle is [left, top, right, bottom] in client pixels.
    pub fn set_caret(&self, rect: [i32; 4]) {
        if self.state.caret.get() != Some(rect) && self.attached() {
            self.state.caret.set(Some(rect));
            position(self.hwnd, rect);
        }
    }

    pub fn take_events(&self) -> Vec<Edit> {
        self.state.events.take()
    }

    /// Move focus between editors sharing this HWND. Windows does not send
    /// WM_KILLFOCUS for that transfer. Keep the subclass until the old END
    /// so Tao cannot read its result again into the newly focused editor.
    pub fn retarget(&self) {
        self.state.caret.set(None);
        self.state.events.borrow_mut().clear();
        if !self.state.composing.replace(false) || !self.attached() {
            return;
        }
        // Cancellation can synchronously re-enter the subclass.
        self.state.discarding.set(true);
        self.state.committed.set(false);
        // The default HIMC may be shared by other windows on this thread.
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: info has the required size and is writable for this call.
        if unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &mut info) } != 0
            && info.hwndFocus == self.hwnd
            && let Some(imm) = Context::get(self.hwnd)
        {
            // SAFETY: this thread owns the focused HWND and holds the HIMC
            // until the call completes. No Rust borrow crosses the callback.
            unsafe { ImmNotifyIME(imm.1, NI_COMPOSITIONSTR, CPS_CANCEL, 0) };
        }
    }

    fn attached(&self) -> bool {
        lookup(self.hwnd).is_some_and(|s| Rc::ptr_eq(&s, &self.state))
    }
}

impl Drop for WindowIme {
    fn drop(&mut self) {
        if self.attached() {
            detach(self.hwnd);
        }
    }
}

fn lookup(hwnd: HWND) -> Option<Rc<State>> {
    WINDOWS
        .try_with(|all| all.borrow().get(&(hwnd as usize)).cloned())
        .ok()
        .flatten()
}

fn detach(hwnd: HWND) {
    WINDOWS.with_borrow_mut(|all| all.remove(&(hwnd as usize)));
    // SAFETY: this is the matching callback and id on the original window
    // thread. No stored pointer could dangle even if removal failed.
    unsafe {
        RemoveWindowSubclass(hwnd, Some(procedure), 1);
    }
}

struct Context(HWND, HIMC);

impl Context {
    fn get(hwnd: HWND) -> Option<Self> {
        // SAFETY: called only for a registered window on its owning thread.
        let himc = unsafe { ImmGetContext(hwnd) };
        if himc.is_null() {
            None
        } else {
            Some(Self(hwnd, himc))
        }
    }

    fn string(&self, flag: u32) -> Option<String> {
        // SAFETY: null and zero query the byte count for this live HIMC.
        let size = unsafe { ImmGetCompositionStringW(self.1, flag, null_mut(), 0) };
        let bytes = u32::try_from(size).ok()?;
        if !bytes.is_multiple_of(2) || bytes > 1024 * 1024 {
            return None;
        }
        if bytes == 0 {
            return Some(String::new());
        }
        let mut units = vec![0u16; bytes as usize / 2];
        // SAFETY: units is aligned and writable up to the queried byte count.
        let read =
            unsafe { ImmGetCompositionStringW(self.1, flag, units.as_mut_ptr().cast(), bytes) };
        (read == size)
            .then(|| String::from_utf16(&units).ok())
            .flatten()
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: release the exact HWND/HIMC pair once, including early returns.
        unsafe {
            ImmReleaseContext(self.0, self.1);
        }
    }
}

fn forms([left, top, right, bottom]: [i32; 4]) -> (COMPOSITIONFORM, CANDIDATEFORM) {
    let caret = RECT {
        left,
        top,
        right,
        bottom,
    };
    let composition = COMPOSITIONFORM {
        dwStyle: CFS_POINT,
        ptCurrentPos: POINT { x: left, y: bottom },
        rcArea: caret,
    };
    let candidates = CANDIDATEFORM {
        dwIndex: 0,
        dwStyle: CFS_EXCLUDE,
        ptCurrentPos: POINT { x: left, y: top },
        rcArea: caret,
    };
    (composition, candidates)
}

fn position(hwnd: HWND, rect: [i32; 4]) {
    let Some(imm) = Context::get(hwnd) else {
        return;
    };
    let (composition, candidates) = forms(rect);
    // SAFETY: IMM copies the initialized structures during each synchronous
    // call. Drop releases the context even when a language service declines
    // positioning. In that case keep its defaults and retry on the next START.
    unsafe {
        ImmSetCompositionWindow(imm.1, &composition);
        ImmSetCandidateWindow(imm.1, &candidates);
    }
}

impl State {
    fn emit(&self, hwnd: HWND, event: Edit) {
        let wake = {
            let mut events = self.events.borrow_mut();
            let wake = events.is_empty();
            events.push(event);
            wake
        };
        // The first queued edit already requested a paint for this batch.
        if !wake {
            return;
        }
        // SAFETY: no memory is passed. Wake Tao even without keyboard events.
        unsafe {
            InvalidateRect(hwnd, null_mut(), 0);
        }
    }

    fn commit(&self, hwnd: HWND, value: String) {
        if !value.is_empty() {
            self.committed.set(true);
            self.emit(hwnd, Edit::Commit(value));
        }
    }

    fn update(&self, hwnd: HWND, flags: u32) -> bool {
        if flags == 0 {
            self.emit(hwnd, Edit::Preedit(String::new()));
            return true;
        }
        let Some(imm) = Context::get(hwnd) else {
            return false;
        };
        // Japanese IMEs can commit the previous segment and start another
        // within one message. Preserve that order and never compare text.
        let mut handled = false;
        if flags & GCS_RESULTSTR != 0
            && let Some(text) = imm.string(GCS_RESULTSTR)
        {
            self.commit(hwnd, text);
            handled = true;
        }
        if flags & GCS_COMPSTR != 0
            && let Some(text) = imm.string(GCS_COMPSTR)
        {
            self.emit(hwnd, Edit::Preedit(text));
            handled = true;
        }
        handled
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    mut l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if let Some(state) = lookup(hwnd) {
        match message {
            WM_NCDESTROY => detach(hwnd),
            WM_IME_SETCONTEXT => l &= !(ISC_SHOWUICOMPOSITIONWINDOW as isize),
            WM_IME_STARTCOMPOSITION => {
                state.discarding.set(false);
                state.composing.set(true);
                state.committed.set(false);
                if let Some(rect) = state.caret.get() {
                    position(hwnd, rect);
                }
                state.emit(hwnd, Edit::Begin);
            }
            WM_IME_COMPOSITION if state.discarding.get() => return 0,
            WM_IME_COMPOSITION if state.composing.get() && state.update(hwnd, l as u32) => {
                // The inline editor owns the text. Default handling would
                // also synthesize WM_IME_CHAR / WM_CHAR.
                return 0;
            }
            WM_KILLFOCUS if state.composing.replace(false) => {
                state.emit(hwnd, Edit::End);
            }
            WM_IME_ENDCOMPOSITION => {
                if state.composing.replace(false) {
                    // Some IMEs leave their result available only at END.
                    if !state.committed.get()
                        && let Some(text) =
                            Context::get(hwnd).and_then(|imm| imm.string(GCS_RESULTSTR))
                    {
                        state.commit(hwnd, text);
                    }
                    state.emit(hwnd, Edit::End);
                }
                if state.discarding.replace(false) || state.committed.replace(false) {
                    // Tao 0.38 reads GCS_RESULTSTR again on END. Complete the
                    // system IME lifecycle without delivering a second commit.
                    // SAFETY: forwarding this original message on its HWND.
                    return unsafe { DefWindowProcW(hwnd, message, w, l) };
                }
            }
            _ => {}
        }
    }
    // SAFETY: forward all unhandled events, including any failed IMM reads,
    // to the remaining window procedures with their original parameters.
    unsafe { DefSubclassProc(hwnd, message, w, l) }
}

#[cfg(test)]
mod tests;
