// SPDX-License-Identifier: GPL-3.0-only

//! Renderer facts supplied by the host, scoped to one egui context.

use egui::{Context, Id};
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
};

/// The selected adapter's reported device class. A virtual device does not
/// tell us whether the underlying hardware is accelerated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderAdapter {
    Cpu,
    IntegratedGpu,
    DiscreteGpu,
    VirtualGpu,
    Other,
}

/// The final destination. Hidden native windows are still window surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderTarget {
    Window,
    Offscreen,
}

/// A snapshot of the host's renderer capabilities. Host capture is separate
/// from the library's software [super::BackdropSample::render_region] and
/// from reading pixels back to the CPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderCapabilities {
    pub adapter: RenderAdapter,
    pub target: RenderTarget,
    /// Maximum physical width or height of one 2D texture.
    pub max_texture_side: u32,
    /// The host can render the scene into a filterable backdrop texture.
    /// Software adapters can support this too.
    pub filtered_backdrop: bool,
}

/// Identity of one live renderer generation. Own this alongside the actual
/// device. Create a fresh identity when recreating the device, even on the
/// same adapter. Surface resizing alone does not require a new identity.
///
/// ```
/// use miuix::{egui::Context, RenderAdapter, RenderCapabilities, RenderDevice, RenderTarget};
///
/// let ctx = Context::default();
/// let device = RenderDevice::new(RenderCapabilities {
///     adapter: RenderAdapter::Cpu,
///     target: RenderTarget::Offscreen,
///     max_texture_side: 4096,
///     filtered_backdrop: true,
/// });
/// device.install(&ctx);
/// assert!(RenderCapabilities::current(&ctx).unwrap().can_capture([720, 1563]));
/// device.invalidate();
/// assert!(RenderCapabilities::current(&ctx).is_none());
/// ```
#[derive(Debug)]
pub struct RenderDevice {
    capabilities: RenderCapabilities,
    live: AtomicBool,
}

impl RenderDevice {
    pub fn new(capabilities: RenderCapabilities) -> Arc<Self> {
        Arc::new(Self {
            capabilities,
            live: AtomicBool::new(true),
        })
    }

    /// Report this device before building the UI. Windows sharing the same
    /// context must agree on the reported capabilities. The context retains
    /// only a weak reference and replaces any previous report. Late
    /// registrations from a retired device are ignored.
    pub fn install(self: &Arc<Self>, ctx: &Context) {
        ctx.data_mut(|data| {
            if self.capabilities().is_some() {
                data.insert_temp(RenderCapabilities::key(), Arc::downgrade(self));
            }
        });
    }

    /// True only while this exact live device owns the context's current report.
    /// Separate devices may advertise identical capabilities.
    pub fn is_installed(self: &Arc<Self>, ctx: &Context) -> bool {
        ctx.data(|data| data.get_temp::<Weak<Self>>(RenderCapabilities::key()))
            .is_some_and(|current| current.ptr_eq(&Arc::downgrade(self)))
            && self.capabilities().is_some()
    }

    pub fn capabilities(&self) -> Option<RenderCapabilities> {
        self.live
            .load(Ordering::Acquire)
            .then_some(self.capabilities)
    }

    /// Permanently retire this generation on device loss. May be called
    /// from the backend's loss callback, without touching egui or the GPU.
    pub fn invalidate(&self) {
        self.live.store(false, Ordering::Release);
    }
}

impl RenderCapabilities {
    fn key() -> Id {
        Id::new("miuix.render-capabilities")
    }

    /// Forget the report in just this context.
    pub fn clear(ctx: &Context) {
        ctx.data_mut(|data| data.remove::<Weak<RenderDevice>>(Self::key()));
    }

    /// None means no live renderer has been reported for this context.
    pub fn current(ctx: &Context) -> Option<Self> {
        ctx.data(|data| data.get_temp::<Weak<RenderDevice>>(Self::key()))?
            .upgrade()?
            .capabilities()
    }

    pub fn texture_fits(self, [width, height]: [u32; 2]) -> bool {
        width > 0 && height > 0 && width.max(height) <= self.max_texture_side
    }

    /// Checks format support and dimensions, not available memory.
    pub fn can_capture(self, physical_size: [u32; 2]) -> bool {
        self.filtered_backdrop && self.texture_fits(physical_size)
    }
}

/// Whether this context advertises host-side filtered backdrop capture.
/// Returns false for an unregistered host. This does not inspect the OS.
pub fn is_render_effect_supported(ctx: &Context) -> bool {
    RenderCapabilities::current(ctx).is_some_and(|caps| caps.can_capture([1, 1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CPU: RenderCapabilities = RenderCapabilities {
        adapter: RenderAdapter::Cpu,
        target: RenderTarget::Offscreen,
        max_texture_side: 4096,
        filtered_backdrop: true,
    };

    #[test]
    fn adapter_and_filter_support_are_independent_and_context_local() {
        let a = Context::default();
        let b = Context::default();
        assert_eq!(RenderCapabilities::current(&a), None);
        assert!(!is_render_effect_supported(&a));
        let cpu = RenderDevice::new(CPU);
        cpu.install(&a);
        assert!(is_render_effect_supported(&a));
        assert_eq!(RenderCapabilities::current(&b), None);
        assert!(CPU.can_capture([4096, 1]));
        for size in [[0, 1], [1, 0], [4097, 1], [1, 4097]] {
            assert!(!CPU.can_capture(size));
        }
        let replacement = RenderCapabilities {
            adapter: RenderAdapter::DiscreteGpu,
            target: RenderTarget::Window,
            filtered_backdrop: false,
            ..CPU
        };
        let gpu = RenderDevice::new(replacement);
        gpu.install(&a);
        assert_eq!(RenderCapabilities::current(&a), Some(replacement));
        assert!(replacement.texture_fits([32, 32]));
        assert!(!is_render_effect_supported(&a));
        RenderCapabilities::clear(&a);
        assert_eq!(RenderCapabilities::current(&a), None);
        assert_eq!(gpu.capabilities(), Some(replacement));
    }

    #[test]
    fn late_device_loss_does_not_retire_a_replacement_with_identical_capabilities() {
        let a = Context::default();
        let b = Context::default();
        let first = RenderDevice::new(CPU);
        first.install(&a);
        first.install(&b);
        let next = RenderDevice::new(CPU);
        next.install(&a);
        first.invalidate();
        first.install(&a);
        assert_eq!(RenderCapabilities::current(&b), None);
        assert_eq!(RenderCapabilities::current(&a), Some(CPU));
        drop(next);
        assert_eq!(RenderCapabilities::current(&a), None);
    }
}
