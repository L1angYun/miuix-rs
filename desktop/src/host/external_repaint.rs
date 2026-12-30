// SPDX-License-Identifier: GPL-3.0-only

//! One mailbox per externally supplied root UI. A popup shares its owner.
//! No window calls or egui reads from inside egui's locked repaint callback.

use super::{AppEvent, EventLoopProxy, Message, Repaint, Visibility};
use std::{
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, ThreadId},
    time::{Duration, Instant},
};

pub(super) struct ExternalRepaint(Arc<Mailbox>);

/// Worker-side invalidation. Does not keep an egui context or window alive.
#[derive(Clone)]
pub struct NativeWake(Weak<Mailbox>);

impl NativeWake {
    /// Publish the new model first. A resumed window always runs its UI again.
    pub fn request_repaint(&self) {
        self.request_repaint_after(Duration::ZERO);
    }

    /// An earlier frame can satisfy this request. Re-arm periodic timers in the UI.
    pub fn request_repaint_after(&self, delay: Duration) {
        if let Some(state) = self.0.upgrade()
            && let Some(at) = Repaint::deadline(Instant::now(), delay)
        {
            state.request(Request::Paint(at));
        }
    }

    /// Call after main-thread show/hide. Wry may apply these commands inline.
    pub fn visibility_changed(&self) {
        if let Some(state) = self.0.upgrade() {
            state.request(Request::Visibility);
        }
    }
}

#[derive(Clone, Copy)]
enum Request {
    Paint(Instant),
    Visibility,
}

#[derive(Default)]
struct Pending {
    suspended: bool,
    request: Option<Request>,
}

struct Mailbox {
    owner: ThreadId,
    drawing: AtomicBool,
    ready: AtomicBool,
    pending: Mutex<Pending>,
    post: Box<dyn Fn() + Send + Sync>,
}

#[must_use]
pub(super) struct DrawGuard {
    mailbox: Arc<Mailbox>,
    previous: bool,
}

impl Drop for DrawGuard {
    fn drop(&mut self) {
        self.mailbox.drawing.store(self.previous, Ordering::Relaxed);
    }
}

impl ExternalRepaint {
    /// Install once on the event thread before the first run of this context.
    pub(super) fn install(ctx: &egui::Context, proxy: &EventLoopProxy<Message<AppEvent>>) -> Self {
        let proxy = proxy.clone();
        Self::connect(ctx, move || {
            // An empty Wry task only wakes Tao. The owner drains its mailbox
            // at RedrawEventsCleared, even if another event woke it first.
            // A closed event loop has no remaining target for a repaint.
            let _ = proxy.send_event(Message::Task(Box::new(|| {})));
        })
    }

    fn connect(ctx: &egui::Context, post: impl Fn() + Send + Sync + 'static) -> Self {
        let state = Arc::new(Mailbox {
            owner: thread::current().id(),
            drawing: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            pending: Mutex::default(),
            post: Box::new(post),
        });
        let weak = Arc::downgrade(&state);
        ctx.set_request_repaint_callback(move |info| {
            let Some(state) = weak.upgrade() else { return };
            // Only this owner's in-pass repaint is already in FullOutput.
            // A worker can publish a new value while the UI closure is active.
            if info.viewport_id != egui::ViewportId::ROOT
                || (state.drawing.load(Ordering::Relaxed) && state.owner == thread::current().id())
            {
                return;
            }
            if let Some(at) = Repaint::deadline(Instant::now(), info.delay) {
                state.request(Request::Paint(at));
            }
        });
        Self(state)
    }

    pub(super) fn handle(&self) -> NativeWake {
        NativeWake(Arc::downgrade(&self.0))
    }

    /// Keep alive around the entire output call, including all extra passes.
    /// An owned guard allows output to borrow the view mutably.
    pub(super) fn drawing(&self) -> DrawGuard {
        DrawGuard {
            mailbox: self.0.clone(),
            previous: self.0.drawing.swap(true, Ordering::Relaxed),
        }
    }

    /// Call only on a Visibility::update transition, before the early return.
    pub(super) fn set_suspended(&self, suspended: bool, repaint: &mut Repaint) {
        let mut pending = self.0.pending.lock().unwrap();
        pending.suspended = suspended;
        if suspended {
            // Preserve a show command racing with the host's visibility check.
            if matches!(pending.request, Some(Request::Paint(_))) {
                pending.request = None;
                self.0.ready.store(false, Ordering::Relaxed);
            }
        } else {
            // A worker may have changed the model while asleep. Refresh the
            // saved layout, keeping PendingFrame's unpublished texture edits.
            repaint.invalidate_layout();
        }
    }

    /// Call before testing the owner's next deadline in Host::render_due.
    pub(super) fn drain(&self, repaint: &mut Repaint, visibility: &mut Visibility) {
        if !self.0.ready.load(Ordering::Acquire) {
            return;
        }
        let next = {
            let mut slot = self.0.pending.lock().unwrap();
            self.0.ready.store(false, Ordering::Relaxed);
            slot.request.take()
        };
        match next {
            Some(Request::Paint(at)) => merge(repaint, Instant::now(), at),
            Some(Request::Visibility) => {
                visibility.checked = false;
                repaint.request(Instant::now(), true);
            }
            None => {}
        }
    }
}

impl Mailbox {
    fn request(&self, request: Request) {
        let first = {
            let mut slot = self.pending.lock().unwrap();
            if slot.suspended && matches!(request, Request::Paint(_)) {
                return;
            }
            let first = slot.request.is_none();
            slot.request = Some(match (slot.request, request) {
                (Some(Request::Visibility), _) | (_, Request::Visibility) => Request::Visibility,
                (Some(Request::Paint(old)), Request::Paint(at)) => Request::Paint(old.min(at)),
                (None, request) => request,
            });
            self.ready.store(true, Ordering::Release);
            first
        };
        if first {
            (self.post)();
        }
    }
}

fn merge(repaint: &mut Repaint, now: Instant, at: Instant) {
    if at <= now {
        // Keep visibility and focus checks due even during a surface retry.
        let due = repaint.next.is_some_and(|t| t <= now);
        repaint.request(now, due);
    } else {
        // A retry presents saved output without running egui. Keep a delayed
        // external request with that frame, not in place of the retry timer.
        let next = match &mut repaint.pending {
            Some(frame) => &mut frame.after_present,
            None => &mut repaint.next,
        };
        *next = Some(next.map_or(at, |old| old.min(at)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn owner() -> (egui::Context, ExternalRepaint, Arc<AtomicUsize>) {
        let ctx = egui::Context::default();
        let posts = Arc::new(AtomicUsize::new(0));
        let count = posts.clone();
        let wake = ExternalRepaint::connect(&ctx, move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        (ctx, wake, posts)
    }

    #[test]
    fn own_animation_uses_frame_output_only_but_peer_requests_wake_the_peer() {
        let (ctx, wake, posts) = owner();
        let (peer, other, other_posts) = owner();
        for _ in 0..4 {
            let _guard = wake.drawing();
            let out = ctx.run(Default::default(), |ctx| {
                ctx.request_repaint();
                peer.request_repaint();
            });
            assert_eq!(
                out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
                Duration::ZERO
            );
        }
        assert_eq!(posts.load(Ordering::Relaxed), 0);
        assert_eq!(other_posts.load(Ordering::Relaxed), 1);
        let mut main = Repaint::default();
        let mut child = Repaint::default();
        wake.drain(&mut main, &mut Visibility::default());
        other.drain(&mut child, &mut Visibility::default());
        assert!(main.next.is_none());
        assert!(child.next.unwrap() <= Instant::now());
    }

    #[test]
    fn worker_shortens_timer_during_draw_and_only_posts_once() {
        let (ctx, wake, posts) = owner();
        let _guard = wake.drawing();
        thread::spawn(move || {
            ctx.request_repaint_after(Duration::from_secs(30));
            ctx.request_repaint_after(Duration::from_secs(2));
            for _ in 0..64 {
                ctx.request_repaint();
            }
        })
        .join()
        .unwrap();
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        let mut repaint = Repaint::default();
        wake.drain(&mut repaint, &mut Visibility::default());
        assert!(repaint.next.take().unwrap() <= Instant::now());
        wake.drain(&mut repaint, &mut Visibility::default());
        assert!(repaint.next.is_none());
        wake.handle().request_repaint();
        assert_eq!(posts.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn sleeping_workers_stay_quiet_and_resume_invalidates_saved_layout() {
        let (_ctx, wake, posts) = owner();
        let handle = wake.handle();
        let mut repaint = Repaint::default();
        repaint.timed_out(Instant::now(), (Default::default(), false), None);
        repaint.next = None;
        wake.set_suspended(true, &mut repaint);
        let worker = handle.clone();
        thread::spawn(move || {
            for _ in 0..64 {
                worker.request_repaint();
            }
        })
        .join()
        .unwrap();
        assert_eq!(posts.load(Ordering::Relaxed), 0);
        let mut visibility = Visibility {
            checked: true,
            suspended: true,
        };
        handle.visibility_changed();
        wake.drain(&mut repaint, &mut visibility);
        assert!(!visibility.checked);
        assert!(repaint.next.unwrap() <= Instant::now());
        wake.set_suspended(false, &mut repaint);
        assert!(repaint.pending.as_ref().unwrap().stale);
        handle.request_repaint_after(Duration::MAX);
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        handle.request_repaint_after(Duration::from_secs(1));
        assert_eq!(posts.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn racing_show_survives_suspension_and_supersedes_a_deferred_paint() {
        let (_ctx, wake, posts) = owner();
        let handle = wake.handle();
        let mut repaint = Repaint::default();
        let mut visibility = Visibility {
            checked: true,
            suspended: true,
        };
        handle.request_repaint_after(Duration::from_secs(60));
        handle.visibility_changed();
        handle.request_repaint();
        wake.set_suspended(true, &mut repaint);
        wake.drain(&mut repaint, &mut visibility);
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        assert!(!visibility.checked);
        assert!(repaint.next.unwrap() <= Instant::now());
    }

    #[test]
    fn delayed_deadline_neither_slips_nor_replaces_a_surface_retry() {
        let now = Instant::now();
        let first = now + Duration::from_secs(1);
        let later = now + Duration::from_secs(3);
        let mut repaint = Repaint::default();
        merge(&mut repaint, now, first);
        merge(&mut repaint, now, later);
        assert_eq!(repaint.next, Some(first));
        repaint.timed_out(now, (Default::default(), false), Some(later));
        let retry = repaint.next;
        merge(&mut repaint, now, first);
        assert_eq!(repaint.next, retry);
        assert_eq!(repaint.pending.as_ref().unwrap().after_present, Some(first));
        merge(&mut repaint, now, now);
        assert_eq!(repaint.next, retry);
        assert_eq!(repaint.pending.as_ref().unwrap().after_present, Some(now));
    }

    #[test]
    fn dropping_owner_disconnects_retained_context_and_other_viewports_are_ignored() {
        let (ctx, wake, posts) = owner();
        ctx.request_repaint_of(egui::ViewportId::from_hash_of("unowned"));
        assert_eq!(posts.load(Ordering::Relaxed), 0);
        let weak = Arc::downgrade(&wake.0);
        let handle = wake.handle();
        drop(wake);
        assert!(weak.upgrade().is_none());
        handle.request_repaint();
        handle.visibility_changed();
        ctx.request_repaint();
        assert_eq!(posts.load(Ordering::Relaxed), 0);
    }
}
