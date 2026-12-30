// SPDX-License-Identifier: GPL-3.0-only

use miuix::{RenderAdapter, RenderCapabilities, RenderTarget};
use wgpu::{
    DeviceType, Features, TextureFormat, TextureFormatFeatureFlags as Flags, TextureFormatFeatures,
    TextureUsages,
};

fn adapter_class(kind: DeviceType) -> RenderAdapter {
    match kind {
        DeviceType::Cpu => RenderAdapter::Cpu,
        DeviceType::IntegratedGpu => RenderAdapter::IntegratedGpu,
        DeviceType::DiscreteGpu => RenderAdapter::DiscreteGpu,
        DeviceType::VirtualGpu => RenderAdapter::VirtualGpu,
        DeviceType::Other => RenderAdapter::Other,
    }
}

fn attachment(features: TextureFormatFeatures) -> bool {
    features
        .allowed_usages
        .contains(TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING)
        && features
            .flags
            .contains(Flags::FILTERABLE | Flags::BLENDABLE)
}

// Same attachments as blur::target_texture: the scene and its gamma-encoded
// sampling view, plus the RGBA8 intermediate passes. Never infer this from
// the surface's COPY_SRC flag. The renderer draws its own scene texture.
pub(super) fn probe(
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
    format: TextureFormat,
    window: bool,
) -> RenderCapabilities {
    let enabled = device.features();
    let supports = |fmt: TextureFormat| {
        attachment(adapter.get_texture_format_features(fmt))
            && (enabled.contains(Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
                || attachment(fmt.guaranteed_format_features(enabled)))
    };
    let rgba = TextureFormat::Rgba8Unorm;
    let view = format.remove_srgb_suffix();
    RenderCapabilities {
        adapter: adapter_class(adapter.get_info().device_type),
        target: if window {
            RenderTarget::Window
        } else {
            RenderTarget::Offscreen
        },
        max_texture_side: device.limits().max_texture_dimension_2d,
        filtered_backdrop: supports(rgba)
            && (view == rgba || supports(view))
            && (format == view || supports(format)),
    }
}

// The synthetic filter images have no egui texture registration until
// Blur::prepare runs. On an unsupported target keep the original shapes
// of each isolated group and remove only our own markers and filter quads.
pub(super) fn prepare_backdrop(
    caps: RenderCapabilities,
    size: [u32; 2],
    jobs: &mut Vec<egui::ClippedPrimitive>,
) -> bool {
    if caps.can_capture(size) {
        use super::blur::Boundary;

        // A clipped filter quad can leave its marker behind. Avoid creating
        // a full-size scene if no surviving job can sample a capture.
        let mut markers = false;
        for job in jobs.iter().filter(|job| super::blur::is_backdrop(job)) {
            let egui::epaint::Primitive::Callback(cb) = &job.primitive else {
                return true;
            };
            // Navigation groups and search fades also work without a filter quad.
            if cb.callback.is::<miuix::SurfacePaintCallback>()
                || matches!(
                    cb.callback.downcast_ref::<Boundary>(),
                    Some(Boundary::NavEnd(..) | Boundary::FadeEnd(..))
                )
            {
                return true;
            }
            markers = true;
        }
        if !markers {
            return false;
        }
    }
    jobs.retain(|job| !super::blur::is_backdrop(job));
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_and_unknown_are_not_mislabeled_as_software() {
        assert_eq!(adapter_class(DeviceType::Cpu), RenderAdapter::Cpu);
        assert_eq!(adapter_class(DeviceType::Other), RenderAdapter::Other);
        assert_eq!(
            adapter_class(DeviceType::VirtualGpu),
            RenderAdapter::VirtualGpu
        );
    }

    #[test]
    fn scene_needs_a_filterable_blendable_texture_not_a_readback_buffer() {
        let mut fmt = TextureFormat::Rgba8Unorm.guaranteed_format_features(Features::empty());
        fmt.allowed_usages = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
        assert!(attachment(fmt));
        for usage in [
            TextureUsages::TEXTURE_BINDING,
            TextureUsages::RENDER_ATTACHMENT,
        ] {
            let mut missing = fmt;
            missing.allowed_usages.remove(usage);
            assert!(!attachment(missing));
        }
        for flag in [Flags::FILTERABLE, Flags::BLENDABLE] {
            let mut missing = fmt;
            missing.flags.remove(flag);
            assert!(!attachment(missing));
        }
    }

    #[test]
    fn orphan_markers_skip_the_scene_but_callback_composites_keep_it() {
        use super::super::blur::Boundary;
        use egui::{ClippedPrimitive, Color32, Mesh, PaintCallback, Rect, epaint::Primitive};
        use std::sync::Arc;

        let caps = RenderCapabilities {
            adapter: RenderAdapter::IntegratedGpu,
            target: RenderTarget::Offscreen,
            max_texture_side: 4096,
            filtered_backdrop: true,
        };
        let marker = |boundary: Boundary| ClippedPrimitive {
            clip_rect: Rect::EVERYTHING,
            primitive: Primitive::Callback(PaintCallback {
                rect: Rect::EVERYTHING,
                callback: Arc::new(boundary),
            }),
        };
        let size = [4096, 2160];
        let ctx = egui::Context::default();
        let frame = ctx.run(Default::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            crate::gpu::dialog_backdrop(&painter, Color32::BLACK);
            painter.rect_filled(ctx.screen_rect(), 0., Color32::BLACK);
        });
        let mut jobs = ctx.tessellate(frame.shapes, frame.pixels_per_point);
        assert!(jobs.iter().any(super::super::blur::is_backdrop));
        assert!(!prepare_backdrop(caps, size, &mut jobs));
        assert_eq!(jobs.len(), 1);
        assert!(matches!(&jobs[0].primitive, Primitive::Mesh(_)));
        for (start, end) in [
            (
                Boundary::NavStart,
                Boundary::NavEnd(Arc::new(Mesh::default()), Rect::EVERYTHING),
            ),
            (
                Boundary::FadeStart(Color32::WHITE, 0.5),
                Boundary::FadeEnd(Color32::BLACK, 0.5),
            ),
        ] {
            let mut group = vec![marker(start), jobs[0].clone(), marker(end)];
            assert!(prepare_backdrop(caps, size, &mut group));
            assert_eq!(group.len(), 3);
        }
    }

    #[test]
    fn unsupported_targets_keep_the_unfiltered_content_and_unrelated_callbacks() {
        use egui::{ClippedPrimitive, Mesh, PaintCallback, Rect, TextureId, epaint::Primitive};
        use std::sync::Arc;

        let job = |primitive| ClippedPrimitive {
            clip_rect: Rect::EVERYTHING,
            primitive,
        };
        let marker = |callback: Arc<dyn std::any::Any + Send + Sync>| {
            job(Primitive::Callback(PaintCallback {
                rect: Rect::EVERYTHING,
                callback,
            }))
        };
        let mesh = |id| job(Primitive::Mesh(Mesh::with_texture(id)));
        let mut jobs = vec![
            marker(Arc::new(super::super::blur::Boundary::Bar { sigma_px: 2. })),
            mesh(TextureId::Managed(0)),
            mesh(super::super::blur::BAR),
            marker(Arc::new("other")),
            mesh(TextureId::User(7)),
            mesh(super::super::NAV_BLUR),
        ];
        let mut caps = RenderCapabilities {
            adapter: RenderAdapter::VirtualGpu,
            target: RenderTarget::Window,
            max_texture_side: 128,
            filtered_backdrop: true,
        };
        assert!(prepare_backdrop(caps, [128, 64], &mut jobs));
        assert_eq!(jobs.len(), 6);
        caps.filtered_backdrop = false;
        assert!(!prepare_backdrop(caps, [128, 64], &mut jobs));
        assert_eq!(jobs.len(), 3);
        assert!(
            matches!(&jobs[0].primitive, Primitive::Mesh(m) if m.texture_id == TextureId::Managed(0))
        );
        assert!(matches!(&jobs[1].primitive, Primitive::Callback(cb) if cb.callback.is::<&str>()));
        assert!(
            matches!(&jobs[2].primitive, Primitive::Mesh(m) if m.texture_id == TextureId::User(7))
        );
    }
}
