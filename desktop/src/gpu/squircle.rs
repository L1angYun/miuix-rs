// SPDX-License-Identifier: GPL-3.0-only

use super::{blur::Boundary, navigation_mesh};
use egui::{ClippedPrimitive, PaintCallback, Ui, epaint::Primitive};
use std::sync::Arc;

/// Isolate one premultiplied source-over callback on the current NativeWindow
/// layer. The callback viewport supplies the surface bounds. Only the contour
/// is used, so the caller can paint a background separately. Painter opacity
/// is applied once to the resulting group.
///
/// The callback draws into transparent pixels on a full-size target. Do not
/// opt in a Replace, erase or destination-dependent pipeline. Those operations
/// cannot see or replace the existing page. Ordinary callbacks are unchanged.
///
/// Returns true if queued. An unavailable capture or an empty clip skips the
/// callback, including when the final target cannot hold the isolated layer.
///
/// ```
/// use miuix_tauri::{compositor, egui, miuix::SquircleSurface};
/// fn preview(ui: &egui::Ui, paint: egui::PaintCallback) -> bool {
///     compositor::paint_squircle_src_over(ui, SquircleSurface::new(24.), paint)
/// }
/// ```
#[must_use]
pub fn paint_squircle_src_over(
    ui: &Ui,
    surface: miuix::SquircleSurface,
    callback: PaintCallback,
) -> bool {
    let rect = callback.rect;
    if !rect.is_finite()
        || !rect.is_positive()
        || !ui.is_rect_visible(rect)
        || ui.opacity() <= 0.
        || !callback.callback.is::<egui_wgpu::Callback>()
        || !miuix::is_render_effect_supported(ui.ctx())
    {
        return false;
    }
    let mask = miuix::SurfacePaintCallback {
        callback,
        outline: surface.contour(ui, rect),
        opacity: ui.opacity(),
    };
    // Keep the draw and its mask inseparable until the target and final
    // layer transform are known. Dropping this marker drops both.
    ui.painter().add(PaintCallback {
        rect,
        callback: Arc::new(mask),
    });
    true
}

pub(super) fn group(
    job: &ClippedPrimitive,
    density: f32,
    size: [u32; 2],
) -> Option<[ClippedPrimitive; 3]> {
    let Primitive::Callback(moved) = &job.primitive else {
        return None;
    };
    let mask = moved
        .callback
        .downcast_ref::<miuix::SurfacePaintCallback>()?;
    if !mask.callback.callback.is::<egui_wgpu::Callback>() {
        return None;
    }
    let rect = moved.rect;
    let clip_rect = job.clip_rect.intersect(rect);
    if !rect.is_finite() || !rect.is_positive() || !clip_rect.is_positive() {
        return None;
    }
    let clip = egui::PaintCallbackInfo {
        viewport: rect,
        clip_rect,
        pixels_per_point: density,
        screen_size_px: size,
    }
    .clip_rect_in_pixels();
    if clip.width_px == 0 || clip.height_px == 0 {
        return None;
    }
    let mesh = navigation_mesh(&mask.outline_at(rect), mask.opacity, density);
    if mesh.is_empty() {
        return None;
    }
    let job = |callback: Arc<dyn std::any::Any + Send + Sync>| ClippedPrimitive {
        clip_rect,
        primitive: Primitive::Callback(PaintCallback { rect, callback }),
    };
    Some([
        job(Arc::new(Boundary::NavStart)),
        job(mask.callback.callback.clone()),
        job(Arc::new(Boundary::NavEnd(Arc::new(mesh), rect))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::capabilities::prepare_backdrop;
    use egui::{Id, LayerId, Order, Rect, UiBuilder, emath::TSTransform, pos2, vec2};
    use miuix::{RenderAdapter, RenderCapabilities, RenderDevice, RenderTarget, SquircleSurface};

    struct Probe;
    impl egui_wgpu::CallbackTrait for Probe {
        fn paint(
            &self,
            _: egui::PaintCallbackInfo,
            _: &mut wgpu::RenderPass<'static>,
            _: &egui_wgpu::CallbackResources,
        ) {
            unreachable!()
        }
    }

    #[test]
    fn only_the_explicit_draw_follows_the_mask_and_fails_closed() {
        let ctx = egui::Context::default();
        let caps = RenderCapabilities {
            adapter: RenderAdapter::Cpu,
            target: RenderTarget::Offscreen,
            max_texture_side: 256,
            filtered_backdrop: true,
        };
        let device = RenderDevice::new(caps);
        let rect = Rect::from_min_size(pos2(12., 8.), vec2(64., 48.));
        let clip = rect.with_min_x(22.);
        let layer = LayerId::new(Order::Middle, Id::new("masked"));
        let transform = TSTransform::new(vec2(6., 10.), 1.5);
        let cb = egui_wgpu::Callback::new_paint_callback(rect, Probe);
        let surface = SquircleSurface::corners(20., 0., 8., 0.);
        let run = ctx.run(Default::default(), |ctx| {
            let mut ui = Ui::new(
                ctx.clone(),
                layer.id,
                UiBuilder::new().layer_id(layer).max_rect(rect),
            );
            ui.set_clip_rect(clip);
            ui.set_opacity(0.5);
            device.install(ctx);
            assert!(paint_squircle_src_over(&ui, surface, cb.clone()));
            ui.painter().add(cb.clone());
            ctx.set_transform_layer(layer, transform);
        });
        let mut jobs = ctx.tessellate(run.shapes, run.pixels_per_point);
        assert!(prepare_backdrop(caps, [192, 128], &mut jobs));
        assert_eq!(jobs.len(), 2);
        let Primitive::Callback(wrapper) = &jobs[0].primitive else {
            panic!()
        };
        assert!(wrapper.callback.is::<miuix::SurfacePaintCallback>());
        let [start, child, end] = group(&jobs[0], 1., [192, 128]).unwrap();
        let moved = transform * rect;
        for job in [&start, &child, &end] {
            assert_eq!(job.clip_rect, transform * clip);
            assert!(matches!(&job.primitive, Primitive::Callback(c) if c.rect == moved));
        }
        assert!(
            matches!(&child.primitive, Primitive::Callback(c) if Arc::ptr_eq(&c.callback, &cb.callback))
        );
        let Primitive::Callback(end) = end.primitive else {
            panic!()
        };
        let Some(Boundary::NavEnd(mesh, _)) = end.callback.downcast_ref() else {
            panic!()
        };
        assert!(mesh.calc_bounds().expand(1.).contains_rect(moved));
        assert!(mesh.vertices[0].color.a().abs_diff(128) <= 1);
        assert!(!prepare_backdrop(caps, [257, 128], &mut jobs));
        assert_eq!(jobs.len(), 1);
        assert!(
            matches!(&jobs[0].primitive, Primitive::Callback(c) if Arc::ptr_eq(&c.callback, &cb.callback))
        );
    }
}
