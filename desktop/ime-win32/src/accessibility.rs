// SPDX-License-Identifier: GPL-3.0-only
//! Lazy UI Automation support for a single native client window.

use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use accesskit_windows::{HWND as WinHwnd, QueuedEvents, SubclassingAdapter};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::null_mut,
    rc::{Rc, Weak as LocalWeak},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND},
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        GUITHREADINFO, GetGUIThreadInfo, GetPropW, GetWindowThreadProcessId, IsWindowVisible,
    },
};

struct Inbox {
    active: AtomicBool,
    actions: Mutex<Vec<ActionRequest>>,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Inbox {
    fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            active: AtomicBool::new(false),
            actions: Mutex::default(),
            wake: Box::new(wake),
        }
    }

    fn notify(&self) {
        // Both the window procedure and COM can enter here. Never unwind a
        // caller-supplied notification through a native callback boundary.
        let _ = catch_unwind(AssertUnwindSafe(|| (self.wake)()));
    }

    fn take(&self) -> Vec<ActionRequest> {
        std::mem::take(&mut *self.actions.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

// COM can deliver an action on a worker. It must never access the window,
// egui, or a new occupant of the same window slot through this registration.
#[derive(Clone)]
struct Handler(Weak<Inbox>);

impl ActivationHandler for Handler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        if let Some(inbox) = self.0.upgrade() {
            inbox.active.store(true, Ordering::Release);
            inbox.notify();
        }
        // AccessKit supplies its temporary Window node until the next frame.
        None
    }
}

impl ActionHandler for Handler {
    fn do_action(&mut self, request: ActionRequest) {
        let Some(inbox) = self.0.upgrade() else {
            return;
        };
        let first = {
            let mut batch = inbox.actions.lock().unwrap_or_else(|e| e.into_inner());
            let first = batch.is_empty();
            batch.push(request);
            first
        };
        if first {
            inbox.notify();
        }
    }
}

fn installed_adapter(hwnd: HWND) -> HANDLE {
    // AccessKit Windows 0.27 stores its registration in this property.
    // A second installation would overwrite the first procedure's state.
    // SAFETY: Windows validates the opaque HWND. The key is a static UTF-16
    // string. We only compare the returned identity, never dereference it.
    unsafe { GetPropW(hwnd, windows_sys::w!("AccessKitAdapter")) }
}

struct Registration {
    hwnd: HWND,
    identity: HANDLE,
}

impl Registration {
    fn attached(&self) -> bool {
        installed_adapter(self.hwnd) == self.identity
    }
}

/// Owning-thread registration. Install before showing or focusing the HWND,
/// and before attaching any per-editor [super::WindowIme]. Release those
/// later subclasses first if detaching while the window is still live.
/// The adapter itself tracks WM_NCDESTROY and native focus/menu changes.
pub struct Accessibility {
    // Rc also pins attachment, updates, and destruction to the window thread.
    window: Rc<Registration>,
    inbox: Arc<Inbox>,
    adapter: SubclassingAdapter,
}

/// Raise on the owner thread after releasing host locks and TLS borrows.
/// Raising UIA events can synchronously re-enter the window procedure.
#[must_use = "deliver UI Automation notifications outside host locks"]
pub struct Events {
    window: LocalWeak<Registration>,
    events: QueuedEvents,
}

impl Events {
    pub fn raise(self) {
        if self
            .window
            .upgrade()
            .is_some_and(|window| window.attached())
        {
            self.events.raise();
        }
    }
}

impl Accessibility {
    /// Attach once to a newly created hidden window on its owning thread.
    /// `wake` must only post an asynchronous event. It can run during
    /// WM_GETOBJECT or under AccessKit's action-handler lock on another thread.
    pub fn attach(handle: isize, wake: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        let hwnd = handle as HWND;
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the process-ID output is optional. info is initialized and
        // writable. Reject foreign threads before inspecting local state.
        let eligible = unsafe {
            let thread = GetCurrentThreadId();
            GetWindowThreadProcessId(hwnd, null_mut()) == thread
                && IsWindowVisible(hwnd) == 0
                && GetGUIThreadInfo(thread, &mut info) != 0
                && info.hwndFocus != hwnd
        };
        if !eligible || !installed_adapter(hwnd).is_null() || super::lookup(hwnd).is_some() {
            return None;
        }
        let inbox = Arc::new(Inbox::new(wake));
        let handler = Handler(Arc::downgrade(&inbox));
        let adapter = SubclassingAdapter::new(WinHwnd(hwnd), handler.clone(), handler);
        let identity = installed_adapter(hwnd);
        if identity.is_null() {
            return None;
        }
        Some(Self {
            window: Rc::new(Registration { hwnd, identity }),
            inbox,
            adapter,
        })
    }

    /// Inactive frames need only an atomic load, with no tree or native query.
    pub fn active(&self) -> bool {
        self.inbox.active.load(Ordering::Acquire) && self.window.attached()
    }

    pub fn take_actions(&self) -> Vec<ActionRequest> {
        if self.active() {
            self.inbox.take()
        } else {
            Vec::new()
        }
    }

    /// Submit the final frame's complete tree. egui's root transform already
    /// maps points to client pixels. AccessKit queries the current client
    /// origin when UIA needs screen coordinates, including after a move.
    pub fn update(&mut self, tree: TreeUpdate) -> Option<Events> {
        if !self.active() {
            return None;
        }
        self.adapter.update_if_active(|| tree).map(|events| Events {
            window: Rc::downgrade(&self.window),
            events,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::{Action, Node, NodeId, Role, Tree};
    use std::sync::atomic::AtomicUsize;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE, OBJID_CLIENT, SendMessageW, WM_GETOBJECT,
        WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION,
    };

    fn request(id: u64) -> ActionRequest {
        ActionRequest {
            action: Action::Click,
            target: NodeId(id),
            data: None,
        }
    }

    #[test]
    fn activation_and_worker_actions_wake_without_holding_the_batch_lock() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let inbox = Arc::new_cyclic(|weak: &Weak<Inbox>| {
            let weak = weak.clone();
            let wakes = wakes.clone();
            Inbox::new(move || {
                if weak.upgrade().is_some_and(|i| i.actions.try_lock().is_ok()) {
                    wakes.fetch_add(1, Ordering::Relaxed);
                }
            })
        });
        let mut handler = Handler(Arc::downgrade(&inbox));
        assert!(!inbox.active.load(Ordering::Acquire));
        assert!(handler.request_initial_tree().is_none());
        assert!(inbox.active.load(Ordering::Acquire));
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
        let mut worker = handler.clone();
        std::thread::spawn(move || {
            worker.do_action(request(10));
            worker.do_action(request(11));
        })
        .join()
        .unwrap();
        assert_eq!(wakes.load(Ordering::Relaxed), 2);
        assert_eq!(inbox.take(), [request(10), request(11)]);
        assert!(inbox.take().is_empty());
        handler.do_action(request(12));
        assert_eq!(inbox.take(), [request(12)]);
        drop(inbox);
        handler.do_action(request(13));
        assert_eq!(wakes.load(Ordering::Relaxed), 3);
    }

    struct Window(HWND);

    impl Window {
        fn new() -> Self {
            // SAFETY: a system class with a static name and no creation data.
            // HWND_MESSAGE creates a private, never visible test window.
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

        fn send(&self, message: u32, arg: isize) {
            // SAFETY: synchronous, payload-free messages to our own HWND.
            unsafe { SendMessageW(self.0, message, 0, arg) };
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            // SAFETY: unique owner on the creating thread.
            unsafe { DestroyWindow(self.0) };
        }
    }

    fn tree() -> TreeUpdate {
        let root = NodeId(1);
        TreeUpdate {
            nodes: vec![(root, Node::new(Role::Window))],
            tree: Some(Tree::new(root)),
            focus: root,
        }
    }

    #[test]
    fn native_registration_is_lazy_unique_and_survives_editor_subclasses() {
        let window = Window::new();
        let handle = window.0 as isize;
        assert!(Accessibility::attach(0, || {}).is_none());
        assert!(
            std::thread::spawn(move || Accessibility::attach(handle, || {}).is_none())
                .join()
                .unwrap()
        );
        let mut bridge = Accessibility::attach(handle, || {}).unwrap();
        assert!(Accessibility::attach(handle, || {}).is_none());
        assert!(!bridge.active());
        assert!(bridge.update(tree()).is_none());
        let ime = crate::WindowIme::attach(handle).unwrap();
        window.send(WM_IME_STARTCOMPOSITION, 0);
        window.send(WM_IME_ENDCOMPOSITION, 0);
        assert!(ime.take_events() == [crate::Edit::Begin, crate::Edit::End]);
        drop(ime);
        window.send(WM_GETOBJECT, OBJID_CLIENT as isize);
        assert!(bridge.active());
        if let Some(events) = bridge.update(tree()) {
            events.raise();
        }
        let events = bridge.update(tree()).unwrap();
        drop(bridge);
        assert!(installed_adapter(window.0).is_null());
        let next = Accessibility::attach(handle, || {}).unwrap();
        events.raise();
        assert!(!next.active());
        window.send(WM_GETOBJECT, OBJID_CLIENT as isize);
        assert!(next.active());
        drop(window);
        assert!(!next.active());
        drop(next);
    }
}
