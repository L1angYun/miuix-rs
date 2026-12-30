// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Local OS2 / OS3 background textures for About and Foreground Blur.
//! A marker supplies the uniforms. Keeping the panel as an egui mesh preserves
//! its UVs, clip, vertex opacity and navigation transforms through tessellation.

use std::sync::Arc;

use egui::{
    ClippedPrimitive, Color32, Id, PaintCallback, Pos2, Rect, Shape, TextureId, Ui,
    epaint::Primitive, pos2,
};
use egui_wgpu::Renderer;
use wgpu::{Device, Queue, RenderPipeline, TextureFormat};

const IMAGE: TextureId = TextureId::User(u64::MAX - 8);
const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

#[cfg(test)]
mod tests;

/// The same points and colors as the CPU title sampler, after animation.
pub(crate) struct Background {
    pub surface: Color32,
    pub time: f32,
    pub center: f32,
    pub height: f32,
    pub saturation: f32,
    pub light: f32,
    pub points: [[f32; 4]; 4],
    pub colors: [[f32; 4]; 4],
}

// Twelve vec4f uniforms in the order declared in about.wgsl.
type Params = [[f32; 4]; 12];

#[derive(Clone, Copy)]
struct Request {
    id: Id,
    size: [u32; 2],
    params: Params,
}

impl Background {
    /// Return false for subpixel or oversized panels so the CPU field can
    /// render them without allocating a zero-sized or unbounded texture.
    pub(crate) fn paint(self, ui: &Ui, rect: Rect, opacity: f32, contour: Option<&[Pos2]>) -> bool {
        let density = ui.pixels_per_point();
        let size = (rect.size() * density).round();
        let viewport = (ui.ctx().screen_rect().size() * density).round();
        if !size.is_finite() || size.min_elem() < 1. || size.x > viewport.x || size.y > viewport.y {
            return false;
        }
        let mut params = Params::default();
        params[0] = [size.x, size.y, self.time, 1.];
        params[1] = [0., 1. - self.center - 0.5 * self.height, 1., self.height];
        params[2] = [1.5, 1., self.saturation, self.light];
        params[3..7].copy_from_slice(&self.points);
        params[7..11].copy_from_slice(&self.colors);
        params[11] = self.surface.to_array().map(|c| f32::from(c) / 255.);
        let request = Request {
            id: ui.id().with("about.background"),
            size: [size.x as u32, size.y as u32],
            params,
        };
        let painter = ui.painter_at(rect);
        painter.add(Shape::Callback(PaintCallback {
            rect,
            callback: Arc::new(request),
        }));
        let tint = Color32::WHITE.gamma_multiply(opacity);
        if let Some(contour) = contour {
            let mut path = egui::epaint::tessellator::Path::default();
            path.add_line_loop(contour);
            let mut mesh = egui::Mesh::with_texture(IMAGE);
            path.fill_with_uv(
                1. / density,
                tint,
                IMAGE,
                |p| Pos2::ZERO + (p - rect.min) / rect.size(),
                &mut mesh,
            );
            painter.add(mesh);
        } else {
            painter.image(
                IMAGE,
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                tint,
            );
        }
        true
    }
}

#[derive(Default)]
pub(super) struct Cache {
    pipeline: Option<RenderPipeline>,
    panels: Vec<Panel>,
}

struct Panel {
    request: Request,
    texture: TextureId,
    view: wgpu::TextureView,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    used: bool,
}

fn pipeline(device: &Device) -> RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("about.wgsl"));
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("About field"),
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
            targets: &[Some(FORMAT.into())],
            compilation_options: Default::default(),
        }),
        depth_stencil: None,
        primitive: Default::default(),
        multisample: Default::default(),
        multiview: None,
        cache: None,
    })
}

impl Panel {
    fn new(
        device: &Device,
        renderer: &mut Renderer,
        pipeline: &RenderPipeline,
        request: Request,
    ) -> Self {
        let [width, height] = request.size;
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("About field"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let texture = renderer.register_native_texture(device, &view, wgpu::FilterMode::Linear);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("About parameters"),
            size: size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("About parameters"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        Self {
            request,
            texture,
            view,
            uniform,
            bind,
            used: false,
        }
    }

    fn draw(&self, queue: &Queue, encoder: &mut wgpu::CommandEncoder, pipeline: &RenderPipeline) {
        let bytes = self.request.params.map(|row| row.map(f32::to_le_bytes));
        queue.write_buffer(&self.uniform, 0, bytes.as_flattened().as_flattened());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("About field"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

impl Cache {
    pub(super) fn release(&mut self, renderer: &mut Renderer) {
        for panel in self.panels.drain(..) {
            renderer.free_texture(&panel.texture);
        }
        self.pipeline = None;
    }

    /// Resolve images before blur collects prefixes. Every capture in this
    /// frame samples the same texture, including nested navigation groups.
    pub(super) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut wgpu::CommandEncoder,
        renderer: &mut Renderer,
        jobs: &mut Vec<ClippedPrimitive>,
    ) {
        let mut pending = None;
        jobs.retain_mut(|job| {
            match &mut job.primitive {
                Primitive::Callback(cb) => {
                    if let Some(request) = cb.callback.downcast_ref::<Request>() {
                        pending = Some(*request);
                        return false;
                    }
                }
                Primitive::Mesh(mesh) if mesh.texture_id == IMAGE => {
                    let Some(request) = pending.take() else {
                        return false;
                    };
                    if !job.clip_rect.intersect(mesh.calc_bounds()).is_positive()
                        || mesh.vertices.iter().all(|v| v.color.a() == 0)
                    {
                        return false;
                    }
                    let pipeline = self.pipeline.get_or_insert_with(|| pipeline(device));
                    // Do not write one uniform twice before the command buffer is
                    // submitted, even for two occurrences with the same UI id.
                    let existing = self.panels.iter_mut().find(|p| {
                        !p.used && p.request.id == request.id && p.request.size == request.size
                    });
                    let panel = if let Some(panel) = existing {
                        if panel.request.params != request.params {
                            panel.request = request;
                            panel.draw(queue, encoder, pipeline);
                        }
                        panel
                    } else {
                        let panel = Panel::new(device, renderer, pipeline, request);
                        panel.draw(queue, encoder, pipeline);
                        self.panels.push(panel);
                        self.panels.last_mut().unwrap()
                    };
                    panel.used = true;
                    mesh.texture_id = panel.texture;
                }
                _ => {}
            }
            pending = None;
            true
        });
        self.panels.retain_mut(|panel| {
            let used = std::mem::take(&mut panel.used);
            if !used {
                renderer.free_texture(&panel.texture);
            }
            used
        });
    }
}
