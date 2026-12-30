// SPDX-License-Identifier: GPL-3.0-only

//! egui's temporary data survives the widget. A page change can remove the
//! entire menu without ever calling its closing or animation-finished path.

use egui::{Context, Id, LayerId, ViewportId, emath::TSTransform};
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// Viewports share a single IdTypeMap, even for identically named anchors.
pub(crate) fn viewport_key(ctx: &Context, key: Id) -> Id {
    match ctx.viewport_id() {
        ViewportId::ROOT => key,
        viewport => key.with(viewport),
    }
}

#[derive(Clone, Copy)]
struct Entry {
    viewport: ViewportId,
    key: Id,
    pass: u64,
    scrolls: [Option<Id>; 2],
    input: Option<LayerId>,
    release: fn(&Context, &Entry),
}

#[derive(Default, Clone)]
struct Registry {
    installed: bool,
    watches_viewports: bool,
    entries: Vec<Entry>,
}

fn release<T: Default + 'static>(ctx: &Context, entry: &Entry) {
    // egui retains layer transforms after the owning widget disappears.
    if let Some(layer) = entry.input {
        ctx.set_transform_layer(layer, TSTransform::IDENTITY);
    }
    // A normal exit has already removed its own state and scrolls. Drop
    // recordings (including user paint callbacks) outside the memory lock.
    let _retired = ctx.data_mut(|data| {
        let state = data.remove_temp::<T>(entry.key)?;
        for id in entry.scrolls.into_iter().flatten() {
            data.remove::<egui::scroll_area::State>(id);
        }
        Some(state)
    });
}

pub(crate) fn store_popup_state<T: Clone + Default + Send + Sync + 'static>(
    ctx: &Context,
    key: Id,
    state: T,
    scrolls: [Option<Id>; 2],
) {
    store_popup_with_input(ctx, key, Some(state), scrolls, None);
}

pub(crate) fn store_popup_with_input<T: Clone + Default + Send + Sync + 'static>(
    ctx: &Context,
    key: Id,
    state: Option<T>,
    scrolls: [Option<Id>; 2],
    input: Option<LayerId>,
) {
    let viewport = ctx.viewport_id();
    let entry = Entry {
        viewport,
        key,
        pass: ctx.cumulative_pass_nr_for(viewport),
        scrolls,
        input,
        release: release::<T>,
    };
    let (install, watch_viewports) = ctx.data_mut(|data| {
        // Even an immediate close may have moved its already-registered
        // targets offscreen for one pass. Watch that layer without retaining
        // a dummy state or keeping the popup's recordings alive.
        if let Some(state) = state {
            data.insert_temp(key, state);
        }
        let registry = data.get_temp_mut_or_default::<Registry>(Id::NULL);
        if let Some(previous) = registry.entries.iter_mut().find(|e| e.key == key) {
            *previous = entry;
        } else {
            registry.entries.push(entry);
        }
        let install = !std::mem::replace(&mut registry.installed, true);
        let watch = viewport != ViewportId::ROOT
            && !std::mem::replace(&mut registry.watches_viewports, true);
        (install, watch)
    });
    if watch_viewports {
        // Inspect the root's input before it can create new immediate
        // viewports that aren't yet in this frame's viewport list.
        ctx.on_begin_pass("miuix::popup_viewports", Arc::new(begin_pass));
    }
    if install {
        ctx.on_end_pass("miuix::popup_recordings", Arc::new(end_pass));
    }
}

/// Native requests carry only a pass number and need no state or cleanup
/// after consumption. Leave pending requests for other viewports intact.
pub(crate) fn take_window_pass(ctx: &Context, key: Id) -> Option<u64> {
    ctx.data_mut(|data| {
        let entries = &mut data.get_temp_mut_or_default::<Registry>(Id::NULL).entries;
        let index = entries.iter().position(|entry| entry.key == key)?;
        Some(entries.swap_remove(index).pass)
    })
}

fn begin_pass(ctx: &Context) {
    if ctx.viewport_id() == ViewportId::ROOT && ctx.current_pass_index() == 0 {
        sweep(ctx, |entry| {
            entry.viewport != ViewportId::ROOT
                && !ctx.input(|i| i.raw.viewports.contains_key(&entry.viewport))
        });
    }
}

fn end_pass(ctx: &Context) {
    if !ctx.will_discard() {
        // Accept any pass from this frame, including an earlier sizing pass.
        sweep(ctx, |entry| {
            entry.viewport == ctx.viewport_id()
                && ctx
                    .cumulative_pass_nr_for(entry.viewport)
                    .wrapping_sub(entry.pass)
                    > ctx.current_pass_index() as u64
        });
    }
}

fn sweep(ctx: &Context, expired: impl Fn(&Entry) -> bool) {
    let Some(mut entries) = ctx.data_mut(|data| {
        let entries = &mut data.get_temp_mut_or_default::<Registry>(Id::NULL).entries;
        // The host may have consumed the last native request. Preserve its
        // storage for the next window frame, including across a root sweep.
        (!entries.is_empty()).then(|| std::mem::take(entries))
    }) else {
        return;
    };
    entries.retain(|entry| {
        if expired(entry) {
            (entry.release)(ctx, entry);
            false
        } else {
            true
        }
    });
    if !entries.is_empty() {
        ctx.data_mut(|data| data.get_temp_mut_or_default::<Registry>(Id::NULL).entries = entries);
    }
}
