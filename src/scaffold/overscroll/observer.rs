// SPDX-License-Identifier: GPL-3.0-only
// Adapted from utils/Overscroll.kt in compose-miuix-ui (Apache-2.0).

use super::OverscrollAreaOutput;
use egui::{Context, Id, IdMap, Ui, ViewportId, ViewportIdMap, mutex::Mutex};
use std::{collections::VecDeque, sync::Arc};

type Callback = dyn Fn(Option<&Context>, f32) + Send + Sync;

/// A stable receiver for [OverscrollAreaOutput::on_offset_changed].
/// Keep one per list in application state. Clones share receiver identity.
#[derive(Clone)]
pub struct OverscrollObserver(Arc<Callback>);

impl OverscrollObserver {
    /// Receives signed, unrounded physical pixels after layout. Use the
    /// supplied context for repaint requests to avoid retaining it in itself.
    /// Call [Self::detach_all] before closing a host that needs a final
    /// callback with its live context, or use [Self::from_pixels].
    pub fn new(callback: impl Fn(&Context, f32) + Send + Sync + 'static) -> Self {
        Self(Arc::new(move |ctx, pixels| {
            if let Some(ctx) = ctx {
                callback(ctx, pixels);
            }
        }))
    }

    /// Receive physical pixels without borrowing the context. A nonzero
    /// report is cleared even if the last context handle is dropped without
    /// another layout. The final call runs on the thread dropping that
    /// handle. Avoid capturing the context in the callback.
    pub fn from_pixels(callback: impl Fn(f32) + Send + Sync + 'static) -> Self {
        Self(Arc::new(move |_, pixels| callback(pixels)))
    }

    /// After the last frame, clear all observers across this context's
    /// viewports while the original context is available. Calling this
    /// again without registering new observers has no effect. Inside an
    /// observer, pending notifications are cancelled immediately and resets
    /// are delivered after the callback returns.
    pub fn detach_all(ctx: &Context) {
        let registry = registry(ctx);
        detach(ctx, &registry, |_| true);
    }
}

// Disabled overscroll removes the modifier, including its receiver. Preserve
// the public output type and isolate this marker by viewport and layout pass.
#[derive(Default)]
struct Disabled(Option<u64>);

// A copy of Memory in another context can start at the same pass number.
impl Clone for Disabled {
    fn clone(&self) -> Self {
        Self::default()
    }
}

pub(super) fn mark_disabled(ui: &Ui, id: Id) {
    let key = crate::list_popup::viewport_key(ui.ctx(), id);
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| data.insert_temp(key, Disabled(Some(pass))));
}

impl<R> OverscrollAreaOutput<R> {
    /// Observe the damped edge translation, including spring frames. Register
    /// after each `show`. Only a change of rounded physical pixel is delivered.
    /// Returning to rest also clears a previously reported fractional value.
    ///
    /// Replacing a receiver resets the old one if nonzero and replays the
    /// last reported value to the new one. Pass `None` to keep tracking
    /// without a receiver. Omitting this call for a frame detaches the list
    /// and clears any nonzero report at the end of that viewport's pass.
    /// Disabled overscroll detaches the receiver even if this call is made.
    /// Registrations made during end-of-pass delivery are pending for the
    /// next pass, just like any registration after layout has finished.
    ///
    /// ```
    /// # use miuix::{OverscrollArea, OverscrollObserver};
    /// // Construct once, outside the frame loop.
    /// let observer = OverscrollObserver::new(|_, pixels| println!("{pixels} px"));
    /// # fn frame(ui: &mut egui::Ui, observer: &OverscrollObserver) {
    /// let list = OverscrollArea::vertical().show(ui, |ui| ui.set_min_height(1200.));
    /// list.on_offset_changed(ui, observer);
    /// # }
    /// ```
    pub fn on_offset_changed<'a>(
        &self,
        ui: &Ui,
        receiver: impl Into<Option<&'a OverscrollObserver>>,
    ) {
        let ctx = ui.ctx();
        let key = crate::list_popup::viewport_key(ctx, self.scroll.id);
        let pass = ctx.cumulative_pass_nr();
        if ui.data_mut(|data| data.get_temp_mut_or_default::<Disabled>(key).0 == Some(pass)) {
            return;
        }
        let sample = Sample {
            receiver: receiver.into().cloned(),
            pixels: self.overscroll_offset * ui.pixels_per_point(),
        };
        let viewport = ctx.viewport_id();
        let registry = registry(ctx);
        let (install, watch, _replaced) = {
            let mut state = registry.lock();
            let view = state.views.entry(viewport).or_default();
            let replaced = view.pending.insert(self.scroll.id, sample);
            let install = !std::mem::replace(&mut state.installed, true);
            let watch =
                viewport != ViewportId::ROOT && !std::mem::replace(&mut state.children, true);
            if state.dispatching {
                state.repaint = true;
            }
            (install, watch, replaced)
        };
        if install {
            let registry = registry.clone();
            ctx.on_end_pass(
                "miuix::overscroll_offsets",
                Arc::new(move |ctx| finish(ctx, &registry)),
            );
        }
        if watch {
            ctx.on_begin_pass(
                "miuix::overscroll_viewports",
                Arc::new(move |ctx| release_closed(ctx, &registry)),
            );
        }
    }
}

#[derive(Clone)]
struct Sample {
    receiver: Option<OverscrollObserver>,
    pixels: f32,
}

impl Sample {
    fn same_receiver(&self, other: &Self) -> bool {
        match (&self.receiver, &other.receiver) {
            (Some(a), Some(b)) => Arc::ptr_eq(&a.0, &b.0),
            (None, None) => true,
            _ => false,
        }
    }
}

enum Notice {
    Reset(Sample),
    Publish(ViewportId, Id, f32),
    Discard(Sample),
}

#[derive(Default)]
struct Offsets {
    last: IdMap<Sample>,
    pending: IdMap<Sample>,
}

impl Offsets {
    fn commit(&mut self, viewport: ViewportId, queue: &mut VecDeque<Notice>) {
        // Reset before delivery even when a change of axis changes the list ID.
        for (id, old) in &self.last {
            if self
                .pending
                .get(id)
                .is_none_or(|new| !old.same_receiver(new))
            {
                // Keep even a resting callback alive until the lock is
                // released. Its captured values may have custom destructors.
                queue.push_back(Notice::Reset(old.clone()));
            }
        }
        for (id, new) in &mut self.pending {
            let old = self.last.get(id);
            let previous = old.map_or(0., |sample| sample.pixels);
            let moved = previous.round_ties_even() != new.pixels.round_ties_even()
                || (new.pixels == 0. && previous != 0.);
            if !moved {
                // Replay the actual value last delivered, even after subpixel motion.
                new.pixels = previous;
            }
            let changed = old.is_some_and(|sample| !sample.same_receiver(new));
            if moved || changed {
                queue.push_back(Notice::Publish(viewport, *id, new.pixels));
                // detach_all must only reset values already delivered. A
                // replacement has not received the previous owner's sample.
                new.pixels = if changed { 0. } else { previous };
            }
        }
        self.last.clear();
        std::mem::swap(&mut self.last, &mut self.pending);
    }
}

#[derive(Default)]
struct Registry {
    installed: bool,
    children: bool,
    views: ViewportIdMap<Offsets>,
    queue: VecDeque<Notice>,
    dispatching: bool,
    repaint: bool,
}

impl Drop for Registry {
    fn drop(&mut self) {
        // The end-pass hook owns this registry until context destruction.
        // No live context exists here and pending layouts were never sent.
        if !std::thread::panicking() {
            let resets = self.queue.iter().filter_map(|notice| match notice {
                Notice::Reset(old) => Some(old),
                _ => None,
            });
            let live = self.views.values().flat_map(|view| view.last.values());
            for sample in resets.chain(live) {
                if sample.pixels != 0.
                    && let Some(receiver) = &sample.receiver
                {
                    (receiver.0)(None, 0.);
                }
            }
        }
    }
}

#[derive(Default)]
struct Owner(Arc<Mutex<Registry>>);

// Cloning egui Memory into a second host must not copy live subscriptions.
impl Clone for Owner {
    fn clone(&self) -> Self {
        Self::default()
    }
}

fn registry(ctx: &Context) -> Arc<Mutex<Registry>> {
    ctx.data_mut(|data| data.get_temp_mut_or_default::<Owner>(Id::NULL).0.clone())
}

fn finish(ctx: &Context, registry: &Mutex<Registry>) {
    let viewport = ctx.viewport_id();
    let discard = ctx.will_discard();
    {
        let mut state = registry.lock();
        let Registry { views, queue, .. } = &mut *state;
        let Some(view) = views.get_mut(&viewport) else {
            return;
        };
        if discard {
            queue.extend(
                view.pending
                    .drain()
                    .map(|(_, sample)| Notice::Discard(sample)),
            );
        } else {
            // A nested layout of this viewport supersedes unsent values.
            queue.retain(|n| !matches!(n, Notice::Publish(id, ..) if *id == viewport));
            view.commit(viewport, queue);
        }
        if view.last.is_empty() {
            views.remove(&viewport);
        }
    }
    dispatch(ctx, registry);
}

fn release_closed(ctx: &Context, registry: &Mutex<Registry>) {
    // A closed child receives no further passes. Check before the root can
    // create immediate children absent from this frame's viewport list.
    if ctx.viewport_id() == ViewportId::ROOT && ctx.current_pass_index() == 0 {
        let live = ctx.input(|i| i.raw.viewports.keys().copied().collect::<Vec<_>>());
        detach(ctx, registry, |id| {
            id != ViewportId::ROOT && !live.contains(&id)
        });
    }
}

fn detach(ctx: &Context, registry: &Mutex<Registry>, closed: impl Fn(ViewportId) -> bool) {
    {
        let mut state = registry.lock();
        let Registry { views, queue, .. } = &mut *state;
        // Previously detached owners still need their resets. Only cancel
        // undelivered samples on the views being removed.
        queue.retain(|n| !matches!(n, Notice::Publish(view, ..) if closed(*view)));
        views.retain(|id, view| {
            if !closed(*id) {
                return true;
            }
            queue.extend(view.last.drain().map(|(_, sample)| Notice::Reset(sample)));
            queue.extend(
                view.pending
                    .drain()
                    .map(|(_, sample)| Notice::Discard(sample)),
            );
            false
        });
    }
    dispatch(ctx, registry);
}

// Never call user code or release the last receiver reference under either
// lock. An observer may detach itself while holding its own application lock.
fn dispatch(ctx: &Context, registry: &Mutex<Registry>) {
    {
        let mut state = registry.lock();
        if state.dispatching || state.queue.is_empty() {
            return;
        }
        state.dispatching = true;
    }
    struct Guard<'a>(Option<&'a Mutex<Registry>>);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            if let Some(registry) = self.0 {
                let mut state = registry.lock();
                state.dispatching = false;
                state.queue.retain(|n| !matches!(n, Notice::Publish(..)));
            }
        }
    }
    let mut guard = Guard(Some(registry));
    loop {
        let (receiver, pixels) = {
            let mut state = registry.lock();
            match state.queue.pop_front() {
                Some(Notice::Reset(old)) => (old.receiver, (old.pixels != 0.).then_some(0.)),
                Some(Notice::Discard(old)) => (old.receiver, None),
                Some(Notice::Publish(viewport, id, pixels)) => {
                    let Some(current) = state
                        .views
                        .get_mut(&viewport)
                        .and_then(|v| v.last.get_mut(&id))
                    else {
                        continue;
                    };
                    current.pixels = pixels;
                    (current.receiver.clone(), Some(pixels))
                }
                None => {
                    state.dispatching = false;
                    guard.0 = None;
                    let repaint = std::mem::take(&mut state.repaint);
                    drop(state);
                    if repaint {
                        ctx.request_repaint();
                    }
                    return;
                }
            }
        };
        if let (Some(receiver), Some(pixels)) = (receiver, pixels) {
            (receiver.0)(Some(ctx), pixels);
        }
    }
}
