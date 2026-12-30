// SPDX-License-Identifier: GPL-3.0-only

use crate::RenderDevice;
use std::{
    convert::Infallible,
    num::NonZeroUsize,
    sync::{Arc, Weak},
};

/// A small, bounded cache of host-compiled shaders or render pipelines.
///
/// Share a cache among consumers of one renderer. Include every variable
/// compilation input in `K`, such as source revision, entry point and output
/// format. Keep per-frame uniforms and texture bindings outside the cache.
/// Keys are compared by equality, most recent first.
///
/// The cache holds a weak reference to one [RenderDevice] generation. The
/// next access after loss or device replacement drops the old entries before
/// compiling. Call [Self::clear] to release cached handles immediately.
/// External clones remain with their owners.
///
/// ```
/// use miuix::{RenderDevice, RuntimeShaderCache};
/// use std::{num::NonZeroUsize, sync::Arc};
///
/// fn compile_once(device: &Arc<RenderDevice>, compile: impl FnOnce(&str) -> u32) {
///     let mut shaders = RuntimeShaderCache::new(NonZeroUsize::new(8).unwrap());
///     let key = ("glass", "shader source");
///     let first = shaders.get_or_compile(device, key, |&(_, source)| compile(source)).copied();
///     let again = shaders.get_or_compile(device, key, |_| panic!("cached")).copied();
///     assert_eq!(first, again);
/// }
/// ```
#[derive(Debug)]
pub struct RuntimeShaderCache<K, S> {
    entries: Vec<(K, S)>,
    device: Weak<RenderDevice>,
    capacity: NonZeroUsize,
}

impl<K, S> RuntimeShaderCache<K, S> {
    /// Limit the number of retained entries. Storage grows only on demand.
    pub const fn new(capacity: NonZeroUsize) -> Self {
        Self {
            entries: Vec::new(),
            device: Weak::new(),
            capacity,
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.device = Weak::new();
    }
}

impl<K: Eq, S> RuntimeShaderCache<K, S> {
    /// Compile on a miss, evicting the least recently used entry if full.
    /// Returns None when the host has retired this device.
    pub fn get_or_compile(
        &mut self,
        device: &Arc<RenderDevice>,
        key: K,
        compile: impl FnOnce(&K) -> S,
    ) -> Option<&S> {
        self.get_or_try_compile(device, key, |k| Ok::<_, Infallible>(compile(k)))
            .unwrap_or_else(|never| match never {})
    }

    /// A failed compilation is retried on the next lookup. It does not
    /// evict entries belonging to the live device. A retired device returns
    /// Ok(None), even when the requested key was previously cached.
    pub fn get_or_try_compile<E>(
        &mut self,
        device: &Arc<RenderDevice>,
        key: K,
        compile: impl FnOnce(&K) -> Result<S, E>,
    ) -> Result<Option<&S>, E> {
        // The weak reference keeps this allocation's address unique even
        // after the host drops the last strong owner. Backend-local
        // handles can be equal on independent devices.
        let current = std::ptr::eq(self.device.as_ptr(), Arc::as_ptr(device));
        if device.capabilities().is_none() {
            // A late request must leave a live replacement alone. If both
            // generations have expired there is nothing left to reuse.
            if current
                || self
                    .device
                    .upgrade()
                    .is_none_or(|owner| owner.capabilities().is_none())
            {
                self.clear();
            }
            return Ok(None);
        }
        if !current {
            self.entries.clear();
            self.device = Arc::downgrade(device);
        }
        let hit = self.entries.iter().rposition(|(k, _)| *k == key);
        // Device loss may have been reported while comparing host keys.
        if device.capabilities().is_none() {
            self.clear();
            return Ok(None);
        }
        if let Some(i) = hit {
            if i + 1 < self.entries.len() {
                self.entries[i..].rotate_left(1);
            }
        } else {
            let result = compile(&key);
            if device.capabilities().is_none() {
                self.clear();
                return Ok(None);
            }
            let shader = result?;
            if self.entries.len() == self.capacity.get() {
                self.entries.remove(0);
            }
            self.entries.push((key, shader));
        }
        Ok(self.entries.last().map(|(_, shader)| shader))
    }
}

mod local;
pub use local::LocalRuntimeShaderCache;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RenderAdapter, RenderCapabilities, RenderTarget};
    use std::rc::Rc;

    fn device() -> Arc<RenderDevice> {
        RenderDevice::new(RenderCapabilities {
            adapter: RenderAdapter::Other,
            target: RenderTarget::Window,
            max_texture_side: 4096,
            filtered_backdrop: true,
        })
    }

    type Shaders = LocalRuntimeShaderCache<&'static str, u32>;

    fn shader(ui: &egui::Ui, device: &Arc<RenderDevice>, value: u32) -> Option<u32> {
        let local = Shaders::of(ui);
        let mut cache = local.try_lock()?;
        cache
            .get_or_compile(device, "glass", |_| {
                // Host compilers can consult egui without re-entering its data lock.
                assert!(Shaders::of(ui).try_lock().is_none());
                value
            })
            .copied()
    }

    #[test]
    fn local_cache_follows_the_nearest_provider_across_frames() {
        let ctx = egui::Context::default();
        let gpu = device();
        let first = Shaders::from(RuntimeShaderCache::new(NonZeroUsize::MIN));
        let second = Shaders::default();
        for (pane, miss, expected) in [(&first, 2, 2), (&second, 3, 3), (&first, 99, 2)] {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(shader(ui, &gpu, if miss == 2 { 1 } else { 99 }), Some(1));
                    pane.scope(ui, |ui| {
                        assert_eq!(shader(ui, &gpu, miss), Some(expected));
                        ui.vertical(|ui| assert_eq!(shader(ui, &gpu, 99), Some(expected)));
                        Shaders::default().scope(ui, |ui| {
                            assert_eq!(shader(ui, &gpu, 4), Some(4));
                        });
                        LocalRuntimeShaderCache::<u32, u32>::default().scope(ui, |ui| {
                            assert_eq!(shader(ui, &gpu, 99), Some(expected));
                        });
                        assert_eq!(shader(ui, &gpu, 99), Some(expected));
                    });
                    assert_eq!(shader(ui, &gpu, 99), Some(1));
                });
            });
        }
        let _ = egui::Context::default().run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert_eq!(shader(ui, &gpu, 5), Some(5));
                first.scope(ui, |ui| assert_eq!(shader(ui, &gpu, 99), Some(2)));
            });
        });
    }

    #[test]
    fn local_and_default_shaders_rebuild_after_device_loss() {
        let old = device();
        let replacement = device();
        let pane = Shaders::default();
        let _ = egui::Context::default().run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if old.capabilities().is_some() {
                    assert_eq!(shader(ui, &old, 1), Some(1));
                    pane.scope(ui, |ui| assert_eq!(shader(ui, &old, 2), Some(2)));
                    old.invalidate();
                }
                assert_eq!(shader(ui, &old, 99), None);
                assert_eq!(shader(ui, &replacement, 3), Some(3));
                pane.scope(ui, |ui| {
                    assert_eq!(shader(ui, &replacement, 4), Some(4));
                    assert_eq!(shader(ui, &old, 99), None);
                    assert_eq!(shader(ui, &replacement, 99), Some(4));
                });
            });
        });
    }

    #[test]
    fn viewport_and_discarded_layout_share_only_matching_specializations() {
        use egui::{CentralPanel, Color32, Context, RawInput, ViewportId};

        let ctx = Context::default();
        ctx.options_mut(|o| o.max_passes = NonZeroUsize::new(2).unwrap());
        let gpu = device();
        let child = ViewportId::from_hash_of("preview");
        let mut compiled = 0;
        for viewport_id in [ViewportId::ROOT, child, ViewportId::ROOT] {
            let mut input = RawInput {
                viewport_id,
                ..Default::default()
            };
            input.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
            let output = ctx.run(input, |ctx| {
                assert_eq!(ctx.viewport_id(), viewport_id);
                CentralPanel::default().show(ctx, |ui| {
                    let cache = LocalRuntimeShaderCache::<&'static str, Color32>::of(ui);
                    let mut cache = cache.try_lock().unwrap();
                    // Simulate a common module and one with a baked color per source.
                    let variant = if viewport_id == child {
                        ("blue", Color32::BLUE)
                    } else {
                        ("red", Color32::RED)
                    };
                    for (source, color) in [("common", Color32::WHITE), variant] {
                        let shader = cache.get_or_compile(&gpu, source, |_| {
                            compiled += 1;
                            color
                        });
                        assert_eq!(shader, Some(&color));
                    }
                });
                if ctx.current_pass_index() == 0 {
                    ctx.request_discard("measure glass popup");
                }
            });
            assert_eq!(output.platform_output.num_completed_passes, 2);
        }
        assert_eq!(compiled, 3);
    }

    #[test]
    fn closing_one_context_releases_only_its_default_modules() {
        let a = egui::Context::default();
        let b = egui::Context::default();
        let gpu = device();
        let red = Arc::new(1);
        let blue = Arc::new(2);
        let draw = |ctx: &egui::Context, expected: &Arc<i32>| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let local = LocalRuntimeShaderCache::<(), Arc<i32>>::of(ui);
                    let mut cache = local.try_lock().unwrap();
                    let shader = cache
                        .get_or_compile(&gpu, (), |_| expected.clone())
                        .unwrap();
                    assert!(Arc::ptr_eq(shader, expected));
                });
            });
        };
        draw(&a, &red);
        // Hosts can copy window state before creating a second window. Even
        // on one device, only explicit providers should share these modules.
        let snapshot = a.memory(Clone::clone);
        b.memory_mut(|memory| *memory = snapshot.clone());
        draw(&b, &blue);
        assert_eq!(Arc::strong_count(&gpu), 1);
        assert_eq!(Arc::strong_count(&red), 2);
        drop(a);
        assert_eq!(Arc::strong_count(&red), 1);
        drop(snapshot);
        assert_eq!(Arc::strong_count(&blue), 2);
        draw(&b, &blue);
        drop(b);
        assert_eq!(Arc::strong_count(&blue), 1);
    }

    #[test]
    #[cfg(panic = "unwind")]
    fn a_compiler_panic_releases_old_modules_on_the_next_shared_lock() {
        let gpu = device();
        let cache = LocalRuntimeShaderCache::<u8, Arc<u32>>::default();
        let peer = cache.clone();
        let held = Arc::new(1);
        let failed = std::panic::catch_unwind(|| {
            let mut guard = cache.try_lock().unwrap();
            guard.get_or_compile(&gpu, 1, |_| held.clone()).unwrap();
            let _ = guard.get_or_compile(&gpu, 2, |_| panic!("compiler panic"));
        });
        assert!(failed.is_err());
        let mut recovered = peer.try_lock().unwrap();
        assert_eq!(Arc::strong_count(&held), 1);
        recovered.get_or_compile(&gpu, 1, |_| Arc::new(2)).unwrap();
        drop(recovered);
        let mut cache = cache.try_lock().unwrap();
        assert_eq!(
            **cache.get_or_compile(&gpu, 1, |_| unreachable!()).unwrap(),
            2
        );
    }

    #[test]
    fn hits_refresh_recency_and_failed_compilation_does_not_evict() {
        let mut cache = RuntimeShaderCache::new(NonZeroUsize::new(2).unwrap());
        let gpu = device();
        let a = Rc::new(1);
        let b = Rc::new(2);
        cache
            .get_or_compile(&gpu, ("glass", 1), |_| a.clone())
            .unwrap();
        cache
            .get_or_compile(&gpu, ("glass", 2), |_| b.clone())
            .unwrap();
        cache
            .get_or_compile(&gpu, ("glass", 1), |_| panic!("cached shader"))
            .unwrap();
        let result = cache.get_or_try_compile(&gpu, ("glass", 3), |_| Err("invalid source"));
        assert_eq!(result.unwrap_err(), "invalid source");
        assert_eq!(Rc::strong_count(&b), 2);
        cache
            .get_or_compile(&gpu, ("glass", 3), |_| Rc::new(3))
            .unwrap();
        assert_eq!(Rc::strong_count(&a), 2);
        assert_eq!(Rc::strong_count(&b), 1);
        assert_eq!(cache.entries.len(), 2);
    }

    #[test]
    fn equal_device_facts_do_not_share_pipelines_or_keep_the_old_device_alive() {
        let mut cache = RuntimeShaderCache::new(NonZeroUsize::new(2).unwrap());
        let first = device();
        let second = device();
        let old = Rc::new(99);
        for key in ["rim", "glass"] {
            cache.get_or_compile(&first, key, |_| old.clone()).unwrap();
        }
        assert_eq!(Arc::strong_count(&first), 1);
        drop(first);
        let failed = cache.get_or_try_compile(&second, "rim", |_| {
            assert_eq!(Rc::strong_count(&old), 1);
            Err(())
        });
        assert!(failed.is_err());
        cache
            .get_or_compile(&second, "rim", |_| Rc::new(42))
            .unwrap();
        cache.clear();
        let rebuilt = cache
            .get_or_compile(&second, "rim", |_| Rc::new(43))
            .unwrap();
        assert_eq!(**rebuilt, 43);
    }

    #[test]
    fn a_retired_request_drops_entries_whose_original_owner_has_disappeared() {
        let mut cache = RuntimeShaderCache::new(NonZeroUsize::MIN);
        let first = device();
        let pipeline = Rc::new(1);
        cache
            .get_or_compile(&first, "glass", |_| pipeline.clone())
            .unwrap();
        drop(first);
        let next = device();
        next.invalidate();
        assert!(cache.get_or_compile(&next, "glass", |_| panic!()).is_none());
        assert_eq!(Rc::strong_count(&pipeline), 1);
    }

    #[test]
    fn rebuilding_one_window_preserves_the_shared_device() {
        let gpu = device();
        let main = egui::Context::default();
        let other = egui::Context::default();
        gpu.install(&main);
        gpu.install(&other);
        let mut cache = RuntimeShaderCache::new(NonZeroUsize::MIN);
        assert_eq!(cache.get_or_compile(&gpu, "glass", |_| 1), Some(&1));

        RenderCapabilities::clear(&main);
        assert_eq!(RenderCapabilities::current(&main), None);
        assert_eq!(RenderCapabilities::current(&other), gpu.capabilities());
        let rebuilt = egui::Context::default();
        let shared = gpu.clone();
        shared.install(&rebuilt);
        assert!(RenderCapabilities::current(&rebuilt).is_some());
        assert_eq!(
            cache.get_or_compile(&shared, "glass", |_| panic!()),
            Some(&1)
        );
    }

    #[test]
    fn loss_during_lookup_prevents_both_hits_and_compilation() {
        // Deliver the backend notification at a deterministic point in the lookup.
        struct Key(u8, Weak<RenderDevice>);
        impl PartialEq for Key {
            fn eq(&self, other: &Self) -> bool {
                self.1.upgrade().unwrap().invalidate();
                self.0 == other.0
            }
        }
        impl Eq for Key {}

        for id in [1, 2] {
            let gpu = device();
            let key = |id| Key(id, Arc::downgrade(&gpu));
            let mut cache = RuntimeShaderCache::new(NonZeroUsize::MIN);
            assert_eq!(cache.get_or_compile(&gpu, key(1), |_| 42), Some(&42));
            assert_eq!(cache.get_or_compile(&gpu, key(id), |_| panic!()), None);
            assert!(cache.entries.is_empty());
        }
    }

    #[test]
    fn invalidation_prevents_hits_and_discards_an_in_flight_result() {
        let mut cache = RuntimeShaderCache::new(NonZeroUsize::MIN);
        let first = device();
        assert_eq!(cache.get_or_compile(&first, "glass", |_| 1), Some(&1));
        first.invalidate();
        assert_eq!(cache.get_or_compile(&first, "glass", |_| panic!()), None);
        assert!(cache.entries.is_empty());
        let next = device();
        let retired = cache.get_or_compile(&next, "glass", |_| {
            next.invalidate();
            2
        });
        assert_eq!(retired, None);
        assert!(cache.entries.is_empty());
        let replacement = device();
        assert_eq!(cache.get_or_compile(&replacement, "glass", |_| 3), Some(&3));
        assert_eq!(cache.get_or_compile(&first, "glass", |_| panic!()), None);
        assert_eq!(
            cache.get_or_compile(&replacement, "glass", |_| panic!()),
            Some(&3)
        );
    }
}
