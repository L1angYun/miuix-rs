// SPDX-License-Identifier: GPL-3.0-only

//! Keep masks and shaped text alive across discarded measurement passes.
//!
//! egui 0.32 ages Memory::caches at the end of *each pass*. A pass that
//! requested another layout can skip all painting. Aging then evicts even
//! fixed app-bar icons just before the final pass asks for them again.

use egui::{
    Context,
    cache::{CacheStorage, CacheTrait, ComputerMut, FrameCache},
};
use std::{any::Any, hash::Hash, sync::Arc};

#[derive(Default)]
struct Presented {
    inner: CacheStorage,
    installed: bool,
    defer: bool,
}

impl CacheTrait for Presented {
    fn update(&mut self) {
        if !std::mem::take(&mut self.defer) {
            self.inner.update();
        }
    }

    fn len(&self) -> usize {
        // Keep the hook registration in memory even while all inner caches
        // are empty. No texture handle is retained past normal eviction.
        usize::from(self.installed)
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

pub(crate) fn get<V, C, K>(ctx: &Context, key: K) -> V
where
    K: Copy + Hash,
    V: Clone + Send + Sync + 'static,
    C: ComputerMut<K, V> + Default + Send + Sync + 'static,
{
    let (value, install) = ctx.memory_mut(|memory| {
        let state = memory.caches.cache::<Presented>();
        let install = !std::mem::replace(&mut state.installed, true);
        (state.inner.cache::<FrameCache<V, C>>().get(key), install)
    });
    if install {
        // Install outside the memory lock. Capture neither ctx nor a handle.
        ctx.on_end_pass(
            "miuix::preserve_frame_caches",
            Arc::new(|ctx| {
                if ctx.will_discard() {
                    ctx.memory_mut(|memory| {
                        memory.caches.cache::<Presented>().defer = true;
                    });
                }
            }),
        );
    }
    value
}
