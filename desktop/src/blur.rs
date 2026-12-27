// SPDX-License-Identifier: GPL-3.0-only

//! Inline glass shares one half-resolution backdrop. Overlays and ordinary blurs capture the
//! draw list up to its own marker, sharing full-resolution horizontal scratch
//! space and retaining only a cropped output for the final egui pass.

use crate::effects::{Config, Preview};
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
    Preview(Preview, Rect),
    NavStart,
    NavEnd(std::sync::Arc<egui::Mesh>),
}

fn boundary(job: &ClippedPrimitive) -> Option<Boundary> {
    if let Primitive::Callback(cb) = &job.primitive {
        cb.callback.downcast_ref::<Boundary>().cloned().or_else(|| {
            cb.callback
                .downcast_ref::<Preview>()
                .map(|p| Boundary::Preview(*p, cb.rect))
        })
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
    TonalThin(bool, egui::Color32),
    TonalPopup(bool, egui::Color32, egui::Color32),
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

    // Applying a public material preset is an explicit override. Only
    // default materials receive the third layer chosen by the current theme.
    pub fn themed(self, colors: Option<miuix::Colors>) -> Self {
        let Some(c) = colors.filter(miuix::Colors::is_dynamic) else {
            return self;
        };
        match self {
            Self::Thin(dark) => Self::TonalThin(dark, c.surface_container_high),
            Self::Popup(dark) => {
                Self::TonalPopup(dark, c.surface_container, c.surface_container_high)
            }
            other => other,
        }
    }

    fn tint(self, dialog: bool) -> [f32; 4] {
        let (color, opacity) = match self {
            Self::TonalThin(_, high) => (high, 0.6),
            Self::TonalPopup(_, regular, high) => (if dialog { high } else { regular }, 0.72),
            _ => return [0.; 4],
        };
        let [r, g, b, _] = color.to_srgba_unmultiplied();
        [r as f32 / 255., g as f32 / 255., b as f32 / 255., opacity]
    }

    fn sigma(self) -> f32 {
        let radius = match self {
            Self::Thin(_) | Self::TonalThin(..) => 20.0,
            Self::Action(false) => 40.0,
            Self::Popup(_) | Self::TonalPopup(..) | Self::Action(true) => 60.0,
        };
        radius * RADIUS_TO_SIGMA
    }

    fn uniforms(self) -> (bool, f32) {
        match self {
            Self::Thin(dark) | Self::TonalThin(dark, _) => (dark, 0.0),
            Self::Popup(dark) | Self::TonalPopup(dark, ..) => (dark, 1.0),
            Self::Action(dark) => (dark, 2.0),
        }
    }
}
// Seven vec4f uniforms, in the order declared by BlurParams in blur.wgsl.
type Params = [f32; 28];

pub(super) fn is_backdrop(job: &ClippedPrimitive) -> bool {
    matches!(&job.primitive, Primitive::Mesh(m) if matches!(m.texture_id, BACKDROP | TEXTURE | PROGRESSIVE | FOREGROUND | OVERLAY | BAR | NAV))
        || boundary(job).is_some()
}

// egui batches consecutive images with the same texture and clipping rectangle.
// Unbatch its standard image quads when each one needs its own gradient or edge
// clamp. Nested filters can also end on adjacent quads. Each must consume
// its own layer marker. Custom meshes, including feathered squircles, stay intact.
fn separate_regions(jobs: &mut Vec<ClippedPrimitive>) {
    for index in (0..jobs.len()).rev() {
        let job = &jobs[index];
        let Primitive::Mesh(mesh) = &job.primitive else {
            continue;
        };
        let count = mesh.vertices.len() / 4;
        if !matches!(mesh.texture_id, PROGRESSIVE | FOREGROUND | BAR)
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
    mask: Option<TextureView>,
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
                // The first pass reads pairs of source pixels. On an odd
                // extent the last pair repeats the clamp-to-edge texel.
                let step = if axis == 0 {
                    2.0 / size[0] as f32
                } else {
                    1.0 / reduced[1] as f32
                };
                let sigma = material.sigma() * density * 0.5;
                let (dark, preset) = material.uniforms();
                let mut params = Params::default();
                params[2..8].copy_from_slice(&[sigma, f32::from(dark), 0., 0., 1., 1.]);
                params[8] = preset;
                params[24..].copy_from_slice(&material.tint(false));
                params[axis] = step;
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Glass kernel"),
                    contents: params.map(f32::to_ne_bytes).as_flattened(),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                bind_pass(device, &self.pipeline, &self.sampler, view, &buffer, None)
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
        // A trailing action and its enclosing navigation bar can both
        // disappear in one frame. Pair the inner marker before its parent.
        let mut bar_layers = Vec::new();
        let mut previews = Vec::new();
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
                    Boundary::Bar { radius } => bar_layers.push((index, radius)),
                    Boundary::Preview(effect, rect) => previews.push((index, effect, rect)),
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
                BACKDROP => {
                    if !glass {
                        captures.push(Capture {
                            index,
                            isolated_from: None,
                            direct: None,
                            layer: None,
                        });
                        glass = true;
                    }
                    // Keep screen coordinates aligned with the padded 2x2 grid
                    // before egui uploads the meshes, including later markers.
                    if t.size.iter().any(|n| n % 2 != 0) {
                        let [x, y] = t.size.map(|n| n as f32 / (2 * n.div_ceil(2)) as f32);
                        for vertex in &mut mesh.vertices {
                            vertex.uv = (vertex.uv.to_vec2() * egui::vec2(x, y)).to_pos2();
                        }
                    }
                    continue;
                }
                TEXTURE | BAR | NAV => 2.0,
                PROGRESSIVE => 3.0,
                FOREGROUND => 4.0,
                OVERLAY => 5.0 + f32::from(overlay_dark),
                _ => continue,
            };
            let popup = mesh.texture_id == OVERLAY;
            let dialog = popup && before_scrim.is_some();
            let source_end = if popup {
                before_scrim.take().unwrap_or(index)
            } else {
                index
            };
            let isolated = if mesh.texture_id == BAR {
                bar_layers.pop()
            } else {
                None
            };
            // Navigation always samples an untinted 25-point backdrop.
            // The blur demo's user-adjustable controls must not affect it.
            let demo = previews
                .iter()
                .rposition(|(_, effect, _)| effect.texture == mesh.texture_id)
                .map(|i| previews.remove(i));
            let mask_start = demo
                .filter(|_| mesh.texture_id == FOREGROUND)
                .map(|(start, _, _)| start);
            let config = if let Some((_, effect, _)) = demo {
                effect.config
            } else if mesh.texture_id == NAV {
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
            if isolated.is_some() {
                // The group is drawn into a full-screen target after all sublayer
                // transforms. Crop on physical pixel boundaries so linear filtering
                // preserves the phase of text and thin lines at zero blur.
                let pixels = egui::vec2(t.size[0] as f32, t.size[1] as f32);
                for vertex in &mut mesh.vertices {
                    let pos = vertex.pos.to_vec2() * t.density;
                    vertex.uv = (pos / pixels).to_pos2();
                    region.extend_with(pos.to_pos2());
                }
                region = Rect::from_min_max(
                    (region.min.to_vec2().floor().max(egui::Vec2::ZERO) / pixels).to_pos2(),
                    (region.max.to_vec2().ceil().min(pixels) / pixels).to_pos2(),
                );
            } else {
                for vertex in &mesh.vertices {
                    region.extend_with(vertex.uv);
                }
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
            if t.layers
                .get(count)
                .is_some_and(|l| l.mask.is_some() != mask_start.is_some())
            {
                for layer in t.layers.drain(count..) {
                    renderer.free_texture(&layer.id);
                }
            }
            if count == t.layers.len() {
                let output = blur_image(device, "Blur region", extent);
                // The shared egui renderer writes a transparent, screen-aligned
                // glyph mask only for ForegroundBlurDemo's DstIn pass.
                let mask = mask_start.map(|_| {
                    target_texture(device, "Foreground coverage", t.size, t.format)
                        .create_view(&Default::default())
                });
                let id =
                    renderer.register_native_texture(device, &output, wgpu::FilterMode::Linear);
                let passes = [&t.source, &*scratch].map(|source| {
                    let params = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("Blur region parameters"),
                        size: size_of::<Params>() as u64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    let pass = bind_pass(
                        device,
                        &self.pipeline,
                        &self.sampler,
                        source,
                        &params,
                        mask.as_ref(),
                    );
                    (pass, params)
                });
                t.layers.push(Layer {
                    region,
                    size: extent,
                    output,
                    mask,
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
            if let (Some(start), Some(mask)) = (mask_start, &layer.mask) {
                captures.push(Capture {
                    index,
                    isolated_from: Some(start),
                    direct: Some(mask.clone()),
                    layer: None,
                });
            }
            let mut params = Params::default();
            params[2..8].copy_from_slice(&[
                sigma,
                mode,
                region.left(),
                region.top(),
                region.right(),
                region.bottom(),
            ]);
            params[8..12].copy_from_slice(&[
                if popup || inline {
                    overlay_preset
                } else {
                    config.direction.min(3) as f32
                },
                config.start,
                config.end,
                config.curve.clamp(0.05, 20.),
            ]);
            params[12..16].copy_from_slice(&[
                config.brightness.clamp(-1., 1.),
                config.contrast.max(0.),
                config.saturation.max(0.),
                config.noise.max(0.),
            ]);
            if let Some((_, effect, rect)) = demo {
                params[16..20].copy_from_slice(&[
                    effect.blend as f32,
                    f32::from(effect.dark),
                    f32::from(layer.mask.is_some()),
                    1.,
                ]);
                // Blur only the example's own backdrop, not nearby controls.
                let size = egui::vec2(t.size[0] as f32, t.size[1] as f32);
                let lo = (rect.min.to_vec2() * t.density + egui::Vec2::splat(0.5)) / size;
                let hi = (rect.max.to_vec2() * t.density - egui::Vec2::splat(0.5)) / size;
                params[20..24].copy_from_slice(&[lo.x, lo.y, hi.x, hi.y]);
            } else if popup || inline {
                params[24..].copy_from_slice(&material.tint(dialog));
            }
            for (axis, (_, buffer)) in layer.passes.iter().enumerate() {
                params[axis] = 1.0 / t.size[axis] as f32;
                queue.write_buffer(buffer, 0, params.map(f32::to_ne_bytes).as_flattened());
                params[axis] = 0.;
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
        let scale = egui::Vec2::splat(t.density * 0.5);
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
    mask: Option<&TextureView>,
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
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(mask.unwrap_or(view)),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::Gpu;
    use egui::{Color32, Pos2, pos2, vec2};

    fn snapshot(
        gpu: &mut Gpu,
        [w, h]: [u32; 2],
        paint: impl Fn(&egui::Painter, Rect),
    ) -> crate::gpu::Result<Vec<u8>> {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ctx| paint(&ctx.layer_painter(egui::LayerId::background()), rect),
        );
        gpu.readback([w, h], &ctx, output)
    }

    fn backdrop(p: &egui::Painter, texture: TextureId, rect: Rect) {
        let uv = egui::emath::RectTransform::from_to(
            p.ctx().screen_rect(),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        )
        .transform_rect(rect);
        p.image(texture, rect, uv, Color32::WHITE);
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn tonal_glass_replaces_the_third_layer_for_each_surface() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        // In a black scene, the first two passes leave 0 in light mode,
        // 0.4*86 for dark thin glass or 0.6*108 for dark dialogs/popups.
        // The third pass takes the theme tint at 60% or 72%, respectively.
        for dark in [false, true] {
            for (texture, dialog, expected) in [
                (
                    BACKDROP,
                    false,
                    if dark { [122, 62, 26] } else { [108, 48, 12] },
                ),
                (
                    OVERLAY,
                    false,
                    if dark { [33, 76, 148] } else { [14, 58, 130] },
                ),
                (
                    OVERLAY,
                    true,
                    if dark { [148, 76, 33] } else { [130, 58, 14] },
                ),
            ] {
                let pixels = snapshot(&mut gpu, [96, 96], |p, rect| {
                    let mut scheme = miuix::Colors::platform_dynamic(dark);
                    scheme.surface_container_high = Color32::from_rgb(180, 80, 20);
                    scheme.surface_container = Color32::from_rgb(20, 80, 180);
                    scheme.apply(p.ctx());
                    p.rect_filled(rect, 0., Color32::BLACK);
                    if dialog {
                        p.add(crate::gpu::marker(rect, Boundary::BeforeScrim));
                        // This scrim must not enter the dialog capture.
                        p.rect_filled(rect, 0., Color32::WHITE);
                    }
                    backdrop(p, texture, rect);
                })?;
                let index = 4 * (48 * 96 + 48);
                let rgb = &pixels[index..index + 3];
                assert!(
                    rgb.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                    "dark={dark}, {texture:?}, dialog={dialog}: {rgb:?}, expected {expected:?}"
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn adjacent_layer_crops_preserve_alternating_texels_at_zero_blur() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        for phase in [0.0, 0.25, 0.5, 0.75] {
            let pixels = snapshot(&mut gpu, [256, 128], |p, screen| {
                p.rect_filled(screen, 0., Color32::WHITE);
                let parent = p.add(egui::Shape::Noop);
                let layer = p.add(egui::Shape::Noop);
                let bounds = Rect::from_min_max(pos2(40. + phase, 16.), pos2(216. + phase, 112.));
                let mut mesh = egui::Mesh::default();
                for x in (48..208).step_by(2) {
                    mesh.add_colored_rect(
                        Rect::from_min_size(pos2(x as f32, 24.), vec2(1., 80.)),
                        Color32::BLACK,
                    );
                }
                p.add(mesh);
                crate::gpu::popup_filter(p, layer, bounds, 0.5, 0.);
                crate::gpu::popup_filter(p, parent, screen, 0.5, 0.);
            })?;
            for x in 64..192 {
                let c = pixels[(64 * 256 + x) * 4];
                let expected = if x % 2 == 0 { 191 } else { 255 };
                assert!(c.abs_diff(expected) <= 2, "phase={phase} x={x} c={c}");
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn nested_previews_keep_their_own_controls() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let pixels = snapshot(&mut gpu, [96, 64], |p, screen| {
            p.rect_filled(screen, 0., Color32::BLACK);
            let left = Rect::from_min_size(Pos2::ZERO, vec2(48., 64.));
            let right = left.translate(vec2(48., 0.));
            for (texture, brightness, bounds) in [(TEXTURE, 1., left), (PROGRESSIVE, 0., right)] {
                Preview {
                    config: Config {
                        radius: 0.,
                        brightness,
                        ..Default::default()
                    },
                    blend: 0,
                    dark: false,
                    texture,
                }
                .begin(p, bounds);
            }
            backdrop(p, PROGRESSIVE, right);
            backdrop(p, TEXTURE, left);
        })?;
        let sample = |x: usize| pixels[(32 * 96 + x) * 4];
        assert!(
            sample(24) > 250 && sample(72) < 5,
            "left={} right={}",
            sample(24),
            sample(72)
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn glass_rejects_one_pixel_stripes_on_even_and_odd_screens() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        for (w, h, vertical) in [
            (256, 256, true),
            (256, 256, false),
            (257, 256, true),
            (256, 257, false),
            (257, 257, true),
        ] {
            let pixels = snapshot(&mut gpu, [w, h], |p, rect| {
                let mut stripes = egui::Mesh::default();
                stripes.add_colored_rect(rect, Color32::WHITE);
                for i in (0..if vertical { w } else { h }).step_by(2) {
                    let at = i as f32;
                    let stripe = if vertical {
                        Rect::from_min_size(pos2(at, 0.), vec2(1., rect.height()))
                    } else {
                        Rect::from_min_size(pos2(0., at), vec2(rect.width(), 1.))
                    };
                    stripes.add_colored_rect(stripe, Color32::BLACK);
                }
                p.add(stripes);
                backdrop(p, BACKDROP, rect);
            })?;
            // Averaging alternating white and black yields 50% gray before the
            // three PuredThinGlassLight layers, or 195/255 after them.
            for i in [0, 128, 64, 192] {
                let value = pixels[4 * i * (w as usize + 1)];
                assert!(
                    value.abs_diff(195) <= 2,
                    "{w}x{h}, vertical={vertical}, {i}: {value}"
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn preview_layers_match_ordered_srgb_and_lab_tokens_in_both_themes() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        // Reference #4080C0 run through ColorBlendToken.kt and BlurSection.kt's
        // logo triples in double precision using Shaders.kt's CIE Lab matrices.
        let expected = [
            [
                [64, 128, 192],
                [79, 143, 207],
                [78, 142, 206],
                [24, 52, 143],
                [73, 121, 201],
                [114, 196, 224],
                [194, 213, 240],
                [22, 45, 86],
                [56, 120, 184],
                [119, 182, 232],
                [28, 28, 28],
                [180, 166, 255],
            ],
            [
                [64, 128, 192],
                [0, 8, 72],
                [0, 0, 23],
                [11, 74, 142],
                [33, 67, 151],
                [39, 69, 139],
                [23, 47, 70],
                [24, 46, 69],
                [56, 120, 184],
                [0, 52, 116],
                [182, 238, 242],
                [180, 166, 255],
            ],
        ];
        let pixels = snapshot(&mut gpu, [120, 20], |p, screen| {
            p.rect_filled(screen, 0., Color32::from_rgb(64, 128, 192));
            for dark in [false, true] {
                for blend in 0..12 {
                    let rect = Rect::from_min_size(
                        pos2(blend as f32 * 10., f32::from(dark) * 10.),
                        vec2(10., 10.),
                    );
                    Preview {
                        config: Config {
                            radius: 0.,
                            ..Default::default()
                        },
                        blend,
                        dark,
                        texture: TEXTURE,
                    }
                    .begin(p, rect);
                    backdrop(p, TEXTURE, rect);
                }
            }
        })?;
        for (row, colors) in expected.iter().enumerate() {
            for (i, rgb) in colors.iter().enumerate() {
                let offset = 4 * ((5 + row * 10) * 120 + i * 10 + 5);
                let actual = &pixels[offset..offset + 3];
                assert!(
                    actual.iter().zip(rgb).all(|(a, b)| a.abs_diff(*b) <= 1),
                    "row={row}, preset={i}, {actual:?} vs {rgb:?}"
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn foreground_uses_coverage_only_and_releases_it_on_route_change() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        for masked in [true, false, true] {
            let pixels = snapshot(&mut gpu, [120, 80], |p, screen| {
                p.rect_filled(screen, 0., Color32::RED);
                let area = screen.shrink(10.);
                p.rect_filled(area, 0., Color32::from_gray(80));
                let texture = if masked { FOREGROUND } else { TEXTURE };
                Preview {
                    config: Config {
                        radius: 40.,
                        brightness: 1.,
                        ..Default::default()
                    },
                    blend: 0,
                    dark: false,
                    texture,
                }
                .begin(p, area);
                if masked {
                    for (x, alpha) in [(10., 255), (50., 128)] {
                        let rect = Rect::from_min_size(pos2(x, 18.), vec2(30., 32.));
                        p.rect_filled(rect, 0., Color32::from_black_alpha(alpha));
                    }
                }
                backdrop(p, texture, area);
            })?;
            for (x, value) in [(12, 255), (57, 168), (104, 80)] {
                let index = 4 * (30 * 120 + x);
                let expected = if masked { value } else { 255 };
                assert!(
                    pixels[index..index + 3]
                        .iter()
                        .all(|c| c.abs_diff(expected) <= 1),
                    "{masked}, x={x}: {:?}",
                    &pixels[index..index + 3]
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn progressive_tint_fades_at_the_clear_end_even_when_reversed() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        for (start, end) in [(0., 1.), (1., 0.)] {
            let pixels = snapshot(&mut gpu, [101, 41], |p, screen| {
                p.rect_filled(screen, 0., Color32::BLACK);
                Preview {
                    config: Config {
                        direction: 2,
                        start,
                        end,
                        ..Default::default()
                    },
                    blend: 6,
                    dark: false,
                    texture: PROGRESSIVE,
                }
                .begin(p, screen);
                backdrop(p, PROGRESSIVE, screen);
            })?;
            // HardLight white over black at alpha 179, modulated by smoothstep.
            for (x, value) in [(0, 179), (25, 151), (50, 90), (75, 28), (100, 0)] {
                let col = if start == 0. { x } else { 100 - x };
                let actual = pixels[4 * (20 * 101 + col)];
                assert!(actual.abs_diff(value) <= 1, "x={x}, {actual} vs {value}");
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn foreground_example_preserves_sharp_glyphs_and_freezes_for_reduced_motion()
    -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut effects = crate::effects::Effects::default();
        let mut frame = |time| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 320.))),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            effects.show(ui, "Foreground Blur");
                        });
                },
            );
            gpu.readback([360, 320], &ctx, output)
        };
        let first = frame(0.)?;
        let last = frame(3.)?;
        assert_eq!(&first[..4 * 360 * 280], &last[..4 * 360 * 280]);
        // Logo Blend makes the light-theme glyphs dark. Both lines must
        // have solid interiors, and the spaces around them stay unfiltered.
        let dark = |rows: std::ops::Range<usize>| {
            first[4 * 360 * rows.start..4 * 360 * rows.end]
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|c| c[0] < 50 && c[1] < 50)
                .count()
        };
        assert!(dark(100..140) > 100 && dark(140..180) > 100);
        assert_eq!(dark(20..90) + dark(190..260), 0);
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn color_controls_precede_blur_and_dither_stays_at_pixel_resolution() -> crate::gpu::Result<()>
    {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let pixels = snapshot(&mut gpu, [160, 120], |p, screen| {
            p.rect_filled(screen, 0., Color32::BLACK);
            p.rect_filled(
                Rect::from_min_size(pos2(80., 0.), vec2(80., 120.)),
                0.,
                Color32::WHITE,
            );
            for (top, noise) in [(0., 0.), (60., 0.1)] {
                let rect = Rect::from_min_size(pos2(0., top), vec2(160., 60.));
                Preview {
                    config: Config {
                        brightness: 0.25,
                        noise,
                        ..Default::default()
                    },
                    blend: 0,
                    dark: false,
                    texture: TEXTURE,
                }
                .begin(p, rect);
                backdrop(p, TEXTURE, rect);
            }
        })?;
        let red = |x: usize, y: usize| pixels[4 * (y * 160 + x)];
        // sqrt(0.25) and 1 average to 0.75. Brightening the already blurred
        // midpoint instead would produce sqrt(0.4375), about 169/255.
        assert!((red(79, 30) as i32 + red(80, 30) as i32 - 383).abs() <= 3);
        assert!((10..40).all(|x| red(x, 30).abs_diff(128) <= 1));
        let values = (10..40).map(|x| red(x, 90)).collect::<Vec<_>>();
        assert!(values.iter().max().unwrap() - values.iter().min().unwrap() > 10);
        Ok(())
    }
}
