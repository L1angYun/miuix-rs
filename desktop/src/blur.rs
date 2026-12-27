// SPDX-License-Identifier: GPL-3.0-only

//! Reuse a frame-sized scene and two half-resolution blur targets. Only the
//! region sampled by the glass meshes (plus kernel padding) runs the filter.

use egui::{ClippedPrimitive, Rect, TextureId, epaint::Primitive};
use egui_wgpu::{Renderer, ScreenDescriptor};
use wgpu::{TextureFormat, TextureView, util::DeviceExt};

const BACKDROP: TextureId = TextureId::User(u64::MAX - 1);
// GlassMaterials.kt radius and BlurEffect.kt BLUR_RADIUS_TO_SIGMA.
const SIGMA: f32 = 20.0 * 0.45;

pub(super) fn is_backdrop(job: &ClippedPrimitive) -> bool {
    matches!(&job.primitive, Primitive::Mesh(m) if m.texture_id == BACKDROP)
}

pub(super) struct Blur {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    targets: Option<Targets>,
}

pub(super) struct Targets {
    pub scene: TextureView,
    size: [u32; 2],
    density: f32,
    dark: bool,
    passes: [(wgpu::BindGroup, TextureView); 2],
    id: TextureId,
}

impl Blur {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("blur.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Glass backdrop"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: None,
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: None,
                targets: &[Some(TextureFormat::Rgba8Unorm.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: None,
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            sampler,
            targets: None,
        }
    }

    pub fn release(&mut self, renderer: &mut Renderer) {
        if let Some(targets) = self.targets.take() {
            renderer.free_texture(&targets.id);
        }
    }

    pub fn targets(
        &mut self,
        device: &wgpu::Device,
        renderer: &mut Renderer,
        screen: &ScreenDescriptor,
        format: TextureFormat,
        dark: bool,
    ) -> &Targets {
        let size = screen.size_in_pixels;
        let density = screen.pixels_per_point;
        if self
            .targets
            .as_ref()
            .is_some_and(|t| t.size != size || t.density != density || t.dark != dark)
        {
            self.release(renderer);
        }
        self.targets.get_or_insert_with(|| {
            let texture = |label, [width, height]: [u32; 2], format: TextureFormat| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[format.remove_srgb_suffix()],
                })
            };
            let scene = texture("Pre-glass scene", size, format);
            // egui expects gamma-encoded bytes, even on an sRGB swapchain.
            let source = scene.create_view(&wgpu::TextureViewDescriptor {
                format: Some(format.remove_srgb_suffix()),
                ..Default::default()
            });
            let reduced = size.map(|n| n.div_ceil(2));
            let intermediate = texture("Horizontal blur", reduced, TextureFormat::Rgba8Unorm)
                .create_view(&Default::default());
            let glass = texture("Glass material", reduced, TextureFormat::Rgba8Unorm)
                .create_view(&Default::default());
            let bind = |view: &TextureView, axis: usize| {
                let step = 1.0 / reduced[axis] as f32;
                let sigma = SIGMA * density / (size[axis] as f32 * step);
                let mut params = [0., 0., sigma, f32::from(dark)];
                params[axis] = step;
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Glass kernel"),
                    contents: params.map(f32::to_ne_bytes).as_flattened(),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Glass pass"),
                    layout: &self.pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: buffer.as_entire_binding(),
                        },
                    ],
                })
            };
            let horizontal = bind(&source, 0);
            let vertical = bind(&intermediate, 1);
            let id = renderer.register_native_texture(device, &glass, wgpu::FilterMode::Linear);
            Targets {
                scene: scene.create_view(&Default::default()),
                size,
                density,
                dark,
                id,
                passes: [(horizontal, intermediate), (vertical, glass)],
            }
        })
    }

    pub fn apply(&self, encoder: &mut wgpu::CommandEncoder, jobs: &mut [ClippedPrimitive]) {
        let t = self.targets.as_ref().expect("prepared glass targets");
        let mut bounds = Rect::NOTHING;
        for job in jobs.iter_mut().filter(|j| is_backdrop(j)) {
            if let Primitive::Mesh(mesh) = &mut job.primitive {
                mesh.texture_id = t.id;
                bounds = bounds.union(mesh.calc_bounds().intersect(job.clip_rect));
            }
        }
        let [w, h] = t.size.map(|n| n.div_ceil(2));
        let scale =
            egui::vec2(w as f32 / t.size[0] as f32, h as f32 / t.size[1] as f32) * t.density;
        for (i, (bind, target)) in t.passes.iter().enumerate() {
            // Include the second pass's vertical taps and bilinear footprint.
            let padding = if i == 0 {
                (3.0 * SIGMA * scale.y).ceil() as u32
            } else {
                0
            };
            let min = bounds.min.to_vec2() * scale;
            let max = bounds.max.to_vec2() * scale;
            let x = (min.x.floor() as u32).saturating_sub(1);
            let y = (min.y.floor() as u32).saturating_sub(1 + padding);
            let right = (max.x.ceil() as u32).saturating_add(1).min(w);
            let bottom = (max.y.ceil() as u32).saturating_add(1 + padding).min(h);
            if x >= right || y >= bottom {
                continue;
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Glass blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: Default::default(),
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.set_scissor_rect(x, y, right - x, bottom - y);
            pass.draw(0..3, 0..1);
        }
    }
}
