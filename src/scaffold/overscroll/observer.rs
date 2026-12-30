// SPDX-License-Identifier: GPL-3.0-only
// Adapted from utils/Overscroll.kt in compose-miuix-ui (Apache-2.0).

use super::OverscrollAreaOutput;
use egui::{Context, Id, IdMap, Ui, ViewportId, ViewportIdMap};
use std::sync::Arc;

type Callback = dyn Fn(&Context, f32) + Send + Sync;

/// A stable receiver for [OverscrollAreaOutput::on_offset_changed].
/// Keep one per list in application state. Clones share receiver identity.
#[derive(Clone)]
pub struct OverscrollObserver(Arc<Callback>);

impl OverscrollObserver {
    /// Receives signed, unrounded physical pixels after layout. Use the
    /// supplied context for repaint requests to avoid retaining it in itself.
    pub fn new(callback: impl Fn(&Context, f32) + Send + Sync + 'static) -> Self {
        Self(Arc::new(callback))
    }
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
        let sample = Sample {
            receiver: receiver.into().cloned(),
            pixels: self.overscroll_offset * ui.pixels_per_point(),
        };
        let ctx = ui.ctx();
        let viewport = ctx.viewport_id();
        let (install, watch, _replaced) = registry(ctx, |state| {
            let view = state.views.entry(viewport).or_default();
            let replaced = view.pending.insert(self.scroll.id, sample);
            let install = !std::mem::replace(&mut state.installed, true);
            let watch =
                viewport != ViewportId::ROOT && !std::mem::replace(&mut state.children, true);
            (install, watch, replaced)
        });
        if install {
            ctx.on_end_pass("miuix::overscroll_offsets", Arc::new(finish));
        }
        if watch {
            ctx.on_begin_pass("miuix::overscroll_viewports", Arc::new(release_closed));
        }
    }
}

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

    fn send(&self, ctx: &Context, pixels: f32) {
        if let Some(receiver) = &self.receiver {
            (receiver.0)(ctx, pixels);
        }
    }
}

#[derive(Default)]
struct Offsets {
    last: IdMap<Sample>,
    pending: IdMap<Sample>,
}

impl Offsets {
    fn commit(&mut self, ctx: &Context) {
        // Reset before delivery even when a change of axis changes the list ID.
        for (id, old) in &self.last {
            if old.pixels != 0.
                && self
                    .pending
                    .get(id)
                    .is_none_or(|new| !old.same_receiver(new))
            {
                old.send(ctx, 0.);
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
            if moved || old.is_some_and(|sample| !sample.same_receiver(new)) {
                new.send(ctx, new.pixels);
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
}

// Cloning egui Memory into a second host must not copy live subscriptions.
impl Clone for Registry {
    fn clone(&self) -> Self {
        Self::default()
    }
}

fn registry<R>(ctx: &Context, f: impl FnOnce(&mut Registry) -> R) -> R {
    ctx.data_mut(|data| f(data.get_temp_mut_or_default(Id::NULL)))
}

fn finish(ctx: &Context) {
    let viewport = ctx.viewport_id();
    // Invoke callbacks and drop their captures outside egui's memory lock.
    let Some(mut view) = registry(ctx, |state| state.views.remove(&viewport)) else {
        return;
    };
    if ctx.will_discard() {
        view.pending.clear();
    } else {
        view.commit(ctx);
    }
    if !view.last.is_empty() {
        registry(ctx, |state| state.views.insert(viewport, view));
    }
}

fn release_closed(ctx: &Context) {
    // A closed child receives no further passes. Check before the root can
    // create immediate children absent from this frame's viewport list.
    if ctx.viewport_id() == ViewportId::ROOT && ctx.current_pass_index() == 0 {
        let mut views = registry(ctx, |state| std::mem::take(&mut state.views));
        views.retain(|id, view| {
            if *id == ViewportId::ROOT || ctx.input(|i| i.raw.viewports.contains_key(id)) {
                return true;
            }
            view.pending.clear();
            view.commit(ctx);
            false
        });
        registry(ctx, |state| state.views = views);
    }
}
