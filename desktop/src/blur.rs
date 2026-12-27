// SPDX-License-Identifier: GPL-3.0-only

//! Inline glass shares one half-resolution backdrop. Overlays and ordinary blurs capture the
//! draw list up to its own marker, sharing full-resolution horizontal scratch
//! space and retaining only a cropped output for the final egui pass.

use crate::effects::Config;
use egui::{ClippedPrimitive, Rect, TextureId, epaint::Primitive};
use egui_wgpu::{Renderer, ScreenDescriptor};
use wgpu::{TextureFormat, TextureView, util::DeviceExt};

const BACKDROP: TextureId = TextureId::User(u64::MAX - 1);
const TEXTURE: TextureId = TextureId::User(u64::MAX - 2);
const PROGRESSIVE: TextureId = TextureId::User(u64::MAX - 3);
const FOREGROUND: TextureId = TextureId::User(u64::MAX - 4);
// A menu or modal must also see glass and content painted since the first capture.
pub(super) const OVERLAY: TextureId = TextureId::User(u64::MAX - 5);
pub(super) const BAR: TextureId = TextureId::User(u64::MAX - 6);
pub(super) const NAV: TextureId = TextureId::User(u64::MAX - 7);

/// Draw-list boundaries, consumed before issuing any egui render commands.
#[derive(Clone)]
pub(super) enum Boundary {
    BeforeScrim,
    Bar { radius: f32 },
    NavStart,
    NavEnd(std::sync::Arc<egui::Mesh>),
}

fn boundary(job: &ClippedPrimitive) -> Option<Boundary> {
    if let Primitive::Callback(cb) = &job.primitive {
        cb.callback.downcast_ref::<Boundary>().cloned()
    } else {
        None
    }
}
// GlassMaterials.kt radius and BlurEffect.kt BLUR_RADIUS_TO_SIGMA.
const RADIUS_TO_SIGMA: f32 = 0.45;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GlassMaterial {
    Thin(bool),
    Popup(bool),
    Action(bool),
}

impl GlassMaterial {
    pub fn selected(index: usize, dark: bool) -> Self {
        match index {
            1 | 2 => Self::Thin(index == 2),
            3 | 4 => Self::Popup(index == 4),
            5 | 6 => Self::Action(index == 6),
            _ => Self::Thin(dark),
        }
    }

    fn sigma(self) -> f32 {
        let radius = match self {
            Self::Thin(_) => 20.0,
            Self::Action(false) => 40.0,
            Self::Popup(_) | Self::Action(true) => 60.0,
        };
        radius * RADIUS_TO_SIGMA
    }

    fn uniforms(self) -> (bool, f32) {
        match self {
            Self::Thin(dark) => (dark, 0.0),
            Self::Popup(dark) => (dark, 1.0),
            Self::Action(dark) => (dark, 2.0),
        }
    }
}
// Four vec4f uniforms, in the order declared by BlurParams in blur.wgsl.
type Params = [f32; 16];

pub(super) fn is_backdrop(job: &ClippedPrimitive) -> bool {
    matches!(&job.primitive, Primitive::Mesh(m) if matches!(m.texture_id, BACKDROP | TEXTURE | PROGRESSIVE | FOREGROUND | OVERLAY | BAR | NAV))
        || boundary(job).is_some()
}

// egui batches consecutive images with the same texture and clipping rectangle.
// Unbatch its standard image quads when each one needs its own gradient or edge
// clamp. Custom meshes (including feathered squircles) remain intact.
fn separate_regions(jobs: &mut Vec<ClippedPrimitive>) {
    for index in (0..jobs.len()).rev() {
        let job = &jobs[index];
        let Primitive::Mesh(mesh) = &job.primitive else {
            continue;
        };
        let count = mesh.vertices.len() / 4;
        if !matches!(mesh.texture_id, PROGRESSIVE | FOREGROUND)
            || count < 2
            || count * 4 != mesh.vertices.len()
            || count * 6 != mesh.indices.len()
        {
            continue;
        }
        let quad = [0, 1, 2, 2, 1, 3];
        if !mesh
            .indices
            .as_chunks::<6>()
            .0
            .iter()
            .enumerate()
            .all(|(i, indices)| *indices == quad.map(|x| x + (i * 4) as u32))
        {
            continue;
        }
        let parts: Vec<_> = mesh
            .vertices
            .as_chunks::<4>()
            .0
            .iter()
            .map(|vertices| {
                let mut part = egui::Mesh::with_texture(mesh.texture_id);
                part.vertices.extend_from_slice(vertices);
                part.indices.extend_from_slice(&quad);
                ClippedPrimitive {
                    clip_rect: job.clip_rect,
                    primitive: Primitive::Mesh(part),
                }
            })
            .collect();
        jobs.splice(index..=index, parts);
    }
}

pub(super) struct Capture {
    pub index: usize,
    pub isolated_from: Option<usize>,
    // Native navigation masks draw straight into this full-resolution target.
    // No Gaussian passes, texture downsampling, or framebuffer copy.
    pub direct: Option<TextureView>,
    layer: Option<(usize, u32)>,
}

struct Layer {
    region: Rect,
    size: [u32; 2],
    output: TextureView,
    id: TextureId,
    passes: [(wgpu::BindGroup, wgpu::Buffer); 2],
}

pub(super) struct Blur {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    targets: Option<Targets>,
}

pub(super) struct Targets {
    pub scene: TextureView,
    source: TextureView,
    scratch: Option<TextureView>,
    layers: Vec<Layer>,
    groups: Vec<(TextureView, TextureId)>,
    format: TextureFormat,
    size: [u32; 2],
    density: f32,
    material: GlassMaterial,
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
            for layer in targets.layers {
                renderer.free_texture(&layer.id);
            }
            for (_, id) in targets.groups {
                renderer.free_texture(&id);
            }
        }
    }

    pub fn targets(
        &mut self,
        device: &wgpu::Device,
        renderer: &mut Renderer,
        screen: &ScreenDescriptor,
        format: TextureFormat,
        material: GlassMaterial,
    ) -> &Targets {
        let size = screen.size_in_pixels;
        let density = screen.pixels_per_point;
        if self.targets.as_ref().is_some_and(|t| {
            t.size != size || t.density != density || t.material != material || t.format != format
        }) {
            self.release(renderer);
        }
        self.targets.get_or_insert_with(|| {
            let scene = target_texture(device, "Pre-glass scene", size, format);
            // egui expects gamma-encoded bytes, even on an sRGB swapchain.
            let source = scene.create_view(&wgpu::TextureViewDescriptor {
                format: Some(format.remove_srgb_suffix()),
                ..Default::default()
            });
            let reduced = size.map(|n| n.div_ceil(2));
            let intermediate = target_texture(
                device,
                "Horizontal blur",
                reduced,
                TextureFormat::Rgba8Unorm,
            )
            .create_view(&Default::default());
            let glass =
                target_texture(device, "Glass material", reduced, TextureFormat::Rgba8Unorm)
                    .create_view(&Default::default());
            let bind = |view: &TextureView, axis: usize| {
                let step = 1.0 / reduced[axis] as f32;
                let sigma = material.sigma() * density / (size[axis] as f32 * step);
                let (dark, preset) = material.uniforms();
                let mut params = Params::default();
                params[2..8].copy_from_slice(&[sigma, f32::from(dark), 0., 0., 1., 1.]);
                params[8] = preset;
                params[axis] = step;
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Glass kernel"),
                    contents: params.map(f32::to_ne_bytes).as_flattened(),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                bind_pass(device, &self.pipeline, &self.sampler, view, &buffer)
            };
            let horizontal = bind(&source, 0);
            let vertical = bind(&intermediate, 1);
            let id = renderer.register_native_texture(device, &glass, wgpu::FilterMode::Linear);
            Targets {
                scene: scene.create_view(&Default::default()),
                source,
                scratch: None,
                layers: Vec::new(),
                groups: Vec::new(),
                format,
                size,
                density,
                material,
                id,
                passes: [(horizontal, intermediate), (vertical, glass)],
            }
        })
    }

    /// Convert screen-space UVs to each layer's local coordinates before the
    /// renderer uploads its vertex buffer. Clipping must not restart a gradient.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut Renderer,
        jobs: &mut Vec<ClippedPrimitive>,
        config: Config,
        overlay: GlassMaterial,
    ) -> Vec<Capture> {
        separate_regions(jobs);
        let t = self.targets.as_mut().expect("prepared blur targets");
        let mut captures = Vec::new();
        let mut glass = false;
        let mut count = 0;
        let mut page_end = None;
        let mut before_scrim = None;
        let mut bar = None;
        let mut navigation = Vec::new();
        let mut groups = 0;
        let mut cursor = 0;
        while cursor < jobs.len() {
            let index = cursor;
            if let Some(marker) = boundary(&jobs[index]) {
                let clip_rect = jobs.remove(index).clip_rect;
                match marker {
                    // Both levels in GlassDialogDemo.kt share pageBackdrop.
                    // Keep the first boundary for nested dialogs, but leave
                    // unrelated popup captures at their own draw positions.
                    Boundary::BeforeScrim => before_scrim = Some(*page_end.get_or_insert(index)),
                    Boundary::Bar { radius } => bar = Some((index, radius)),
                    Boundary::NavStart => {
                        navigation.push((index, page_end.take(), before_scrim.take()));
                    }
                    Boundary::NavEnd(mesh) => {
                        let Some((start, parent_end, parent_scrim)) = navigation.pop() else {
                            continue;
                        };
                        page_end = parent_end;
                        before_scrim = parent_scrim;
                        if start == index {
                            continue;
                        }
                        if groups == t.groups.len() {
                            let target =
                                target_texture(device, "Navigation group", t.size, t.format);
                            // Match the swapchain on write; egui always samples gamma bytes.
                            let sampled = target.create_view(&wgpu::TextureViewDescriptor {
                                format: Some(t.format.remove_srgb_suffix()),
                                ..Default::default()
                            });
                            let id = renderer.register_native_texture(
                                device,
                                &sampled,
                                wgpu::FilterMode::Nearest,
                            );
                            t.groups.push((target.create_view(&Default::default()), id));
                        }
                        let (view, id) = &t.groups[groups];
                        let mut mesh = std::sync::Arc::unwrap_or_clone(mesh);
                        mesh.texture_id = *id;
                        let scale =
                            egui::vec2(t.density / t.size[0] as f32, t.density / t.size[1] as f32);
                        for vertex in &mut mesh.vertices {
                            vertex.uv = (vertex.pos.to_vec2() * scale).to_pos2();
                        }
                        jobs.insert(
                            index,
                            ClippedPrimitive {
                                clip_rect,
                                primitive: Primitive::Mesh(mesh),
                            },
                        );
                        captures.push(Capture {
                            index,
                            isolated_from: Some(start),
                            direct: Some(view.clone()),
                            layer: None,
                        });
                        groups += 1;
                        cursor += 1;
                    }
                }
                continue;
            }
            cursor += 1;
            let job = &mut jobs[index];
            let Primitive::Mesh(mesh) = &mut job.primitive else {
                continue;
            };
            // A moving page has its own inline backdrop. The global shared
            // capture may belong to a different page or an earlier group.
            let inline = mesh.texture_id == BACKDROP && !navigation.is_empty();
            let material = if inline { t.material } else { overlay };
            let (overlay_dark, overlay_preset) = material.uniforms();
            let mode = match mesh.texture_id {
                BACKDROP if inline => 5.0 + f32::from(overlay_dark),
                BACKDROP if !glass => {
                    captures.push(Capture {
                        index,
                        isolated_from: None,
                        direct: None,
                        layer: None,
                    });
                    glass = true;
                    continue;
                }
                TEXTURE | BAR | NAV => 2.0,
                PROGRESSIVE => 3.0,
                FOREGROUND => 4.0,
                OVERLAY => 5.0 + f32::from(overlay_dark),
                _ => continue,
            };
            let popup = mesh.texture_id == OVERLAY;
            let source_end = if popup {
                before_scrim.take().unwrap_or(index)
            } else {
                index
            };
            let isolated = if mesh.texture_id == BAR {
                bar.take()
            } else {
                None
            };
            // Navigation always samples an untinted 25-point backdrop.
            // The blur demo's user-adjustable controls must not affect it.
            let config = if mesh.texture_id == NAV {
                Config {
                    radius: 25.,
                    ..Default::default()
                }
            } else if isolated.is_some() {
                Config::default()
            } else {
                config
            };
            let sigma = if let Some((_, radius)) = isolated {
                radius * RADIUS_TO_SIGMA
            } else if popup || inline {
                material.sigma()
            } else {
                config.radius.clamp(0., 100.) * RADIUS_TO_SIGMA
            } * t.density;
            let padding = (3.0 * sigma).ceil() as u32 + 1;
            let mut region = Rect::NOTHING;
            for vertex in &mesh.vertices {
                region.extend_with(vertex.uv);
            }
            if !region.is_positive() || !region.is_finite() {
                job.clip_rect = Rect::NOTHING;
                continue;
            }
            let size = [region.width(), region.height()];
            let extent = std::array::from_fn(|i| {
                ((size[i] * t.size[i] as f32).round() as u32).clamp(1, t.size[i])
            });
            let scratch = t
                .scratch
                .get_or_insert_with(|| blur_image(device, "Blur horizontal scratch", t.size));
            if count == t.layers.len() {
                let output = blur_image(device, "Blur region", extent);
                let id =
                    renderer.register_native_texture(device, &output, wgpu::FilterMode::Linear);
                let passes = [&t.source, &*scratch].map(|source| {
                    let params = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("Blur region parameters"),
                        size: size_of::<Params>() as u64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    let pass = bind_pass(device, &self.pipeline, &self.sampler, source, &params);
                    (pass, params)
                });
                t.layers.push(Layer {
                    region,
                    size: extent,
                    output,
                    id,
                    passes,
                });
            }
            let layer = &mut t.layers[count];
            if layer.size != extent {
                layer.output = blur_image(device, "Blur region", extent);
                layer.size = extent;
                renderer.update_egui_texture_from_wgpu_texture(
                    device,
                    &layer.output,
                    wgpu::FilterMode::Linear,
                    layer.id,
                );
            }
            layer.region = region;
            for (axis, (_, buffer)) in layer.passes.iter().enumerate() {
                let mut params: Params = [
                    0.,
                    0.,
                    sigma,
                    mode,
                    region.left(),
                    region.top(),
                    region.right(),
                    region.bottom(),
                    if popup || inline {
                        overlay_preset
                    } else {
                        config.direction.min(3) as f32
                    },
                    config.start,
                    config.end,
                    config.curve.clamp(0.05, 20.),
                    config.brightness.clamp(-1., 1.),
                    config.contrast.max(0.),
                    config.saturation.max(0.),
                    config.noise.max(0.),
                ];
                params[axis] = 1.0 / t.size[axis] as f32;
                queue.write_buffer(buffer, 0, params.map(f32::to_ne_bytes).as_flattened());
            }
            for vertex in &mut mesh.vertices {
                vertex.uv = ((vertex.uv - region.min) / region.size()).to_pos2();
            }
            mesh.texture_id = layer.id;
            captures.push(Capture {
                index: source_end,
                isolated_from: isolated.map(|(start, _)| start),
                direct: None,
                layer: Some((count, padding)),
            });
            count += 1;
        }
        for layer in t.layers.drain(count..) {
            renderer.free_texture(&layer.id);
        }
        for (_, id) in t.groups.drain(groups..) {
            renderer.free_texture(&id);
        }
        if count == 0 {
            t.scratch = None;
        }
        captures
    }

    pub fn apply(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        jobs: &mut [ClippedPrimitive],
        capture: Capture,
    ) {
        let t = self.targets.as_ref().expect("prepared glass targets");
        if let Some((index, padding)) = capture.layer {
            let layer = &t.layers[index];
            let [w, h] = t.size;
            let r = layer.region;
            let left = ((r.left() * w as f32).floor() as u32)
                .saturating_sub(1)
                .min(w - 1);
            let top = ((r.top() * h as f32).floor() as u32)
                .saturating_sub(padding)
                .min(h - 1);
            let right = ((r.right() * w as f32).ceil() as u32)
                .saturating_add(1)
                .clamp(left + 1, w);
            let bottom = ((r.bottom() * h as f32).ceil() as u32)
                .saturating_add(padding)
                .clamp(top + 1, h);
            let scratch = t.scratch.as_ref().expect("prepared blur scratch");
            self.draw_pass(
                encoder,
                &layer.passes[0].0,
                scratch,
                [left, top, right - left, bottom - top],
            );
            self.draw_pass(
                encoder,
                &layer.passes[1].0,
                &layer.output,
                [0, 0, layer.size[0], layer.size[1]],
            );
            return;
        }
        let mut bounds = Rect::NOTHING;
        for job in &mut jobs[capture.index..] {
            if let Primitive::Mesh(mesh) = &mut job.primitive
                && mesh.texture_id == BACKDROP
            {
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
                (3.0 * t.material.sigma() * scale.y).ceil() as u32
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
            self.draw_pass(encoder, bind, target, [x, y, right - x, bottom - y]);
        }
    }

    fn draw_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        bind: &wgpu::BindGroup,
        target: &TextureView,
        [x, y, w, h]: [u32; 4],
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Gaussian blur"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: Default::default(),
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.set_scissor_rect(x, y, w, h);
        pass.draw(0..3, 0..1);
    }
}

fn bind_pass(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    sampler: &wgpu::Sampler,
    view: &TextureView,
    buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Blur pass"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: buffer.as_entire_binding(),
            },
        ],
    })
}

fn target_texture(
    device: &wgpu::Device,
    label: &str,
    [width, height]: [u32; 2],
    format: TextureFormat,
) -> wgpu::Texture {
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
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[format.remove_srgb_suffix()],
    })
}

fn blur_image(device: &wgpu::Device, label: &str, size: [u32; 2]) -> TextureView {
    target_texture(device, label, size, TextureFormat::Rgba8Unorm).create_view(&Default::default())
}
