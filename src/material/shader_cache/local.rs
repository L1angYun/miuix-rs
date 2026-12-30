// SPDX-License-Identifier: GPL-3.0-only
// Scoped sharing adapted from RuntimeShaderCache.kt (Apache-2.0).

use super::RuntimeShaderCache;
use egui::{Id, InnerResponse, Ui, UiBuilder, UiStackInfo};
use std::{
    num::NonZeroUsize,
    sync::{Arc, Mutex, MutexGuard, TryLockError},
};

const TAG: &str = "miuix.runtime_shader_cache";

/// A shared shader cache for an egui subtree. Each context lazily owns one
/// 16-entry default per key and shader type. Use [Self::scope] to replace
/// it for descendants, keeping the replacement in application state.
/// Only consumers calling [Self::of] participate. Include every variable
/// compilation input in the key and use one device per shared cache.
///
/// ```
/// use miuix::{GlassEffect, LocalRuntimeShaderCache, RenderDevice, RuntimeShaderCache,
///             StyledGlassMaterialRequest, egui};
/// use std::{num::NonZeroUsize, sync::Arc};
///
/// type Modules<M> = LocalRuntimeShaderCache<&'static str, Arc<M>>;
/// // Build once when creating a preview pane, not on each frame.
/// fn new_preview<M>() -> Modules<M> {
///     Modules::from(RuntimeShaderCache::new(NonZeroUsize::new(4).unwrap()))
/// }
///
/// fn preview<M: Send + Sync + 'static>(
///     ui: &mut egui::Ui, modules: &Modules<M>, device: &Arc<RenderDevice>,
///     source: &'static str, compile: impl FnOnce(&str) -> M,
///     render: impl FnOnce(&M, StyledGlassMaterialRequest) -> Option<egui::TextureId>,
/// ) {
///     modules.scope(ui, |ui| {
///         let (rect, _) = ui.allocate_exact_size(egui::vec2(120., 48.), egui::Sense::hover());
///         GlassEffect::new().styled_material_with(None, |ui, request| {
///             let local = Modules::<M>::of(ui);
///             let shader = local.try_lock()?
///                 .get_or_compile(device, source, |s| Arc::new(compile(s)))?.clone();
///             // The guard has been released. Bind this frame's textures here.
///             render(&shader, request)
///         }).paint(ui, rect);
///     });
/// }
/// ```
pub struct LocalRuntimeShaderCache<K, S>(Arc<Mutex<RuntimeShaderCache<K, S>>>);

impl<K, S> Clone for LocalRuntimeShaderCache<K, S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<K, S> From<RuntimeShaderCache<K, S>> for LocalRuntimeShaderCache<K, S> {
    fn from(cache: RuntimeShaderCache<K, S>) -> Self {
        Self(Arc::new(Mutex::new(cache)))
    }
}

impl<K, S> Default for LocalRuntimeShaderCache<K, S> {
    fn default() -> Self {
        Self::from(RuntimeShaderCache::new(NonZeroUsize::new(16).unwrap()))
    }
}

impl<K: Send + 'static, S: Send + 'static> LocalRuntimeShaderCache<K, S> {
    /// Resolve the nearest matching provider, or use this context's default.
    pub fn of(ui: &Ui) -> Self {
        ui.stack()
            .iter()
            .find_map(|node| node.tags().get_downcast::<Self>(TAG))
            .cloned()
            .unwrap_or_else(|| Self::context_default(ui))
    }

    /// Share this instance only inside the child UI. Siblings keep their cache.
    /// Use this explicitly to share modules across contexts on the same device.
    /// Copying egui memory leaves the destination's default cache empty.
    pub fn scope<R>(&self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let info = UiStackInfo::default().with_tag_value(TAG, self.clone());
        ui.scope_builder(UiBuilder::new().ui_stack_info(info), content)
    }

    /// Borrow the cache without holding egui's data lock. Recursive or
    /// concurrent access returns `None` instead of blocking the UI thread.
    /// If a compiler panics, the next caller starts with an empty cache.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, RuntimeShaderCache<K, S>>> {
        match self.0.try_lock() {
            Ok(cache) => Some(cache),
            Err(TryLockError::WouldBlock) => None,
            Err(TryLockError::Poisoned(error)) => {
                let mut cache = error.into_inner();
                cache.clear();
                self.0.clear_poison();
                Some(cache)
            }
        }
    }

    fn context_default(ui: &Ui) -> Self {
        ui.data_mut(|data| {
            data.get_temp_mut_or(Id::NULL, ContextSlot::<Self>(None))
                .0
                .get_or_insert_with(Self::default)
                .clone()
        })
    }
}

// egui clones temporary data when a host snapshots Memory. Keep GPU modules
// and the mutex in the original context, even if the snapshot is never used.
struct ContextSlot<T>(Option<T>);

impl<T> Clone for ContextSlot<T> {
    fn clone(&self) -> Self {
        Self(None)
    }
}
