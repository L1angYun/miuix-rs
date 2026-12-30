// SPDX-License-Identifier: GPL-3.0-only
use super::{Gpu, Result, paint_squircle_src_over};
use egui::{Color32, Id, LayerId, Pos2, Rect, Ui, UiBuilder, pos2, vec2};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Fill {
    pipeline: wgpu::RenderPipeline,
    escape: bool,
    calls: Arc<AtomicUsize>,
}

impl egui_wgpu::CallbackTrait for Fill {
    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _: &egui_wgpu::CallbackResources,
    ) {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if self.escape {
            assert_eq!(
                info.viewport,
                Rect::from_min_size(pos2(16., 8.), vec2(64., 64.))
            );
            assert_eq!(info.clip_rect.min.x, 18.);
            let [w, h] = info.screen_size_px;
            pass.set_viewport(0., 0., w as f32, h as f32, 0., 1.);
            pass.set_scissor_rect(0, 0, w, h);
        }
        pass.set_pipeline(&self.pipeline);
        pass.draw(0..3, 0..1);
    }
}

#[test]
#[ignore = "requires a wgpu adapter with filtered backdrop support"]
fn squircle_src_over_masks_only_the_selected_callback() -> Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    assert!(gpu.capabilities()?.can_capture([96, 80]));
    let ctx = gpu.context();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(96., 80.));
    let panel = Rect::from_min_size(pos2(16., 8.), vec2(64., 64.));
    let shader = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Squircle callback probe"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
            @vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
                let xy = array<vec2f,3>(vec2f(-1.,-1.),vec2f(3.,-1.),vec2f(-1.,3.));
                return vec4f(xy[i],0.,1.);
            }
            @fragment fn fs() -> @location(0) vec4f { return vec4f(0.5,0.,0.,0.5); }
        "#
                .into(),
            ),
        });
    let pipeline = |over: bool| {
        gpu.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: over.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                multisample: Default::default(),
                depth_stencil: None,
                multiview: None,
                cache: None,
            })
    };

    let over = pipeline(true);
    let replace = pipeline(false);
    let calls = Arc::new(AtomicUsize::new(0));
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            let mut ui = Ui::new(
                ctx.clone(),
                Id::new("preview"),
                UiBuilder::new()
                    .layer_id(LayerId::background())
                    .max_rect(screen),
            );
            ui.painter().rect_filled(screen, 0., Color32::BLUE);
            ui.set_clip_rect(screen.with_min_x(18.));
            let paint = |rect, pipeline, escape| {
                egui_wgpu::Callback::new_paint_callback(
                    rect,
                    Fill {
                        pipeline,
                        escape,
                        calls: calls.clone(),
                    },
                )
            };
            assert!(paint_squircle_src_over(
                &ui,
                miuix::SquircleSurface::new(24.),
                paint(panel, over.clone(), true)
            ));
            // The later mesh and ordinary Replace callback bypass isolation.
            ui.painter().rect_filled(
                Rect::from_center_size(panel.center(), vec2(8., 8.)),
                0.,
                Color32::GREEN,
            );
            ui.painter().add(paint(
                Rect::from_min_size(pos2(82., 32.), vec2(12., 16.)),
                replace.clone(),
                false,
            ));
        },
    );
    let bytes = gpu.readback([96, 80], &ctx, output)?;
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    let check = |x: usize, y: usize, rgba: [u8; 4]| {
        let i = 4 * (y * 96 + x);
        let actual = &bytes[i..i + 4];
        assert!(
            actual.iter().zip(rgba).all(|(a, b)| a.abs_diff(b) <= 1),
            "at {x},{y}: {actual:?} vs {rgba:?}"
        );
    };
    check(18, 10, Color32::BLUE.to_array());
    check(17, 40, Color32::BLUE.to_array());
    check(32, 40, [128, 0, 127, 255]);
    check(48, 40, Color32::GREEN.to_array());
    check(88, 40, [128, 0, 0, 128]);

    // Compare same-layer surface clipping with a navigation group,
    // first using the default scissor, then deliberately replacing it.
    let local = Rect::from_min_size(Pos2::ZERO, vec2(128., 128.));
    let layer = LayerId::new(egui::Order::Middle, Id::new("scaled parent"));
    let transform = egui::emath::TSTransform::new(vec2(16., 8.), 0.5);
    let mut rows = Vec::new();
    for group in [false, true] {
        for escape in [false, true] {
            calls.store(0, Ordering::Relaxed);
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    ctx.layer_painter(LayerId::background())
                        .rect_filled(screen, 0., Color32::BLUE);
                    ctx.set_transform_layer(layer, transform);
                    let mut ui = Ui::new(
                        ctx.clone(),
                        layer.id,
                        UiBuilder::new().layer_id(layer).max_rect(local),
                    );
                    ui.set_clip_rect(local.with_min_x(4.));
                    ui.set_opacity(0.5);
                    let parent = miuix::SquircleSurface::new(48.).extension(1.);
                    let child = |ui: &mut Ui| {
                        ui.set_min_size(local.size());
                        let cb = egui_wgpu::Callback::new_paint_callback(
                            local,
                            Fill {
                                pipeline: over.clone(),
                                escape,
                                calls: calls.clone(),
                            },
                        );
                        assert!(paint_squircle_src_over(
                            ui,
                            miuix::SquircleSurface::new(4.).extension(1.),
                            cb
                        ));
                    };
                    if group {
                        let slot = ui.painter().add(egui::Shape::Noop);
                        child(&mut ui);
                        super::nav_filter(ui.painter(), slot, &parent.contour(&ui, local), 0.5);
                    } else {
                        assert_eq!(parent.show(&mut ui, child).response.rect, local);
                    }
                },
            );
            let pixels = gpu.readback([96, 80], &ctx, frame)?;
            let read = |x: usize, y: usize| -> [u8; 4] {
                let i = (y * 96 + x) * 4;
                pixels[i..i + 4].try_into().unwrap()
            };
            let samples = [read(17, 40), read(20, 12), read(32, 40), read(74, 40)];
            rows.push((group, escape, calls.load(Ordering::Relaxed), samples));
        }
    }
    assert_eq!(rows[0].3, rows[1].3);
    assert_eq!(rows[2].3, rows[3].3);
    for (group, _, calls, [left, corner, center, right]) in rows {
        assert_eq!(calls, 1);
        assert_eq!(left, Color32::BLUE.to_array());
        assert!(center[0].abs_diff(if group { 32 } else { 64 }) <= 1);
        assert_eq!(corner, Color32::BLUE.to_array(), "group={group}");
        assert_eq!(right, center, "group={group}");
    }
    Ok(())
}
