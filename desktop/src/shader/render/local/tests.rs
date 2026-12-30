// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Color32, ColorImage, Context, RawInput, ViewportId};
use miuix::{RenderAdapter, RenderCapabilities, RenderTarget, RuntimeShaderCache};
use std::num::NonZeroUsize;

const SOLID: &str = "fn shade(uv: vec2f) -> vec4f { return vec4f(uv, 0., 1.); }";
const IMAGE: &str = "
    @group(0) @binding(0) var<uniform> tint: vec4f;
    @group(0) @binding(1) var src: texture_2d<f32>;
    fn shade(uv: vec2f) -> vec4f { return textureLoad(src, vec2i(0), 0) * tint; }
";

#[test]
fn runtime_shader_cached_keeps_values_out_of_the_local_cache() {
    let ctx = Context::default();
    let device = RenderDevice::new(RenderCapabilities {
        adapter: RenderAdapter::Other,
        target: RenderTarget::Window,
        max_texture_side: 4096,
        filtered_backdrop: true,
    });
    device.install(&ctx);
    let pane = Programs::from(RuntimeShaderCache::new(NonZeroUsize::MIN));
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            // Reporting device capabilities alone cannot install a native target.
            assert!(matches!(
                RuntimeShader::cached(ui, IMAGE),
                Err(ShaderError::Unavailable)
            ));
            let load = |ui: &Ui| obtain(ui, &device, IMAGE.into()).unwrap();
            let outer = load(ui);
            pane.scope(ui, |ui| {
                let mut first = load(ui);
                let program = first.0.program.clone();
                assert!(!Arc::ptr_eq(&outer.0.program, &program));
                first.set_color("tint", Color32::WHITE).unwrap();
                first
                    .set_image("src", ColorImage::filled([1, 1], Color32::RED))
                    .unwrap();
                assert!(first.as_brush().is_ok());
                {
                    let _guard = pane.try_lock().unwrap();
                    assert!(!Arc::ptr_eq(&program, &load(ui).0.program));
                }
                assert!(matches!(
                    obtain(ui, &device, "bad".into()),
                    Err(ShaderError::Source(_))
                ));
                let second = load(ui);
                assert!(Arc::ptr_eq(&program, &second.0.program));
                assert!(second.0.bytes.iter().all(|&v| v == 0));
                assert!(matches!(second.as_brush(), Err(ShaderError::Input(_))));
                obtain(ui, &device, SOLID.into()).unwrap();
                assert!(!Arc::ptr_eq(&program, &load(ui).0.program));
            });
            assert!(Arc::ptr_eq(&outer.0.program, &load(ui).0.program));
            RenderCapabilities::clear(ui.ctx());
            assert!(matches!(
                obtain(ui, &device, IMAGE.into()),
                Err(ShaderError::Unavailable)
            ));
            device.install(ui.ctx());
            assert!(Arc::ptr_eq(&outer.0.program, &load(ui).0.program));
        });
    });
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn runtime_shader_cached_tracks_viewports_contexts_and_device_replacement() -> crate::gpu::Result<()>
{
    let gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
    let ctx = gpu.context();
    let other = gpu.context();
    let pane = Programs::default();
    let child = ViewportId::from_hash_of("preview");
    let draw = |ctx: &Context, viewport_id| {
        let mut input = RawInput {
            viewport_id,
            ..Default::default()
        };
        input.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
        let mut programs = None;
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let shader = RuntimeShader::cached(ui, SOLID).unwrap();
                let scoped = pane
                    .scope(ui, |ui| RuntimeShader::cached(ui, SOLID).unwrap())
                    .inner;
                assert!(!Arc::ptr_eq(&shader.0.program, &scoped.0.program));
                for brush in [&shader, &scoped] {
                    brush
                        .as_brush()
                        .unwrap()
                        .paint(ui.painter(), ui.max_rect())
                        .unwrap();
                }
                programs = Some((shader.0.program, scoped.0.program));
            });
        });
        programs.unwrap()
    };
    let (main, local) = draw(&ctx, ViewportId::ROOT);
    let (dialog, _) = draw(&ctx, child);
    let (separate, shared) = draw(&other, ViewportId::ROOT);
    assert!(Arc::ptr_eq(&main, &dialog));
    assert!(!Arc::ptr_eq(&main, &separate));
    assert!(Arc::ptr_eq(&local, &shared));

    let target = Target::current(&ctx).unwrap();
    let old = target.generation.upgrade().unwrap();
    let next = RenderDevice::new(old.capabilities().unwrap());
    let replacement = Target::new(&target.device, &target.queue, target.format, &next);
    old.invalidate();
    assert!(Target::current(&other).is_none());
    next.install(&ctx);
    replacement.install(&ctx);
    let (fresh, scoped) = draw(&ctx, ViewportId::ROOT);
    assert!(!Arc::ptr_eq(&main, &fresh));
    assert!(!Arc::ptr_eq(&local, &scoped));
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn runtime_shader_cached_retries_and_releases_programs_without_a_visible_paint()
-> crate::gpu::Result<()> {
    let ctx = Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            assert!(matches!(
                RuntimeShader::cached(ui, IMAGE),
                Err(ShaderError::Unavailable)
            ));
        });
    });
    let gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
    gpu.install(&ctx);
    let target = Target::current(&ctx).unwrap();
    let pane = Programs::from(RuntimeShaderCache::new(NonZeroUsize::MIN));
    let pixels = Arc::new(ColorImage::filled([1, 1], Color32::RED));
    let mut default_program = std::sync::Weak::new();
    let mut scoped_program = std::sync::Weak::new();
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let mut shader = RuntimeShader::cached(ui, IMAGE).unwrap();
            default_program = Arc::downgrade(&shader.0.program);
            shader.set_image("src", pixels.clone()).unwrap();
            let brush = shader.as_brush().unwrap();
            assert!(target.cache.lock().unwrap().is_none());
            let clipped = ui.painter().with_clip_rect(egui::Rect::NOTHING);
            brush.paint(&clipped, ui.max_rect()).unwrap();

            pane.scope(ui, |ui| {
                let good = RuntimeShader::cached(ui, SOLID).unwrap();
                scoped_program = Arc::downgrade(&good.0.program);
                let bad = Arc::<str>::from("invalid WGSL");
                for _ in 0..2 {
                    assert!(matches!(
                        RuntimeShader::cached(ui, bad.clone()),
                        Err(ShaderError::Source(_))
                    ));
                    assert_eq!(Arc::strong_count(&bad), 1);
                }
                let again = RuntimeShader::cached(ui, SOLID).unwrap();
                assert!(Arc::ptr_eq(&good.0.program, &again.0.program));
            });
        });
    });
    assert!(target.cache.lock().unwrap().is_none());
    assert_eq!(Arc::strong_count(&pixels), 1);
    assert!(default_program.upgrade().is_some());
    drop(ctx);
    assert!(default_program.upgrade().is_none());
    assert!(scoped_program.upgrade().is_some());
    drop(pane);
    assert!(scoped_program.upgrade().is_none());
    Ok(())
}
