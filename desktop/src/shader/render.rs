// SPDX-License-Identifier: GPL-3.0-only

use super::{
    Input, ShaderBrush, ShaderError,
    pipeline::{checked, compile},
};
use egui::{ColorImage, Context, Id, Painter, Rect};
use egui_wgpu::{Callback, CallbackResources, CallbackTrait, ScreenDescriptor};
use miuix::{RenderDevice, RuntimeShaderCache};
use std::{
    num::NonZeroUsize,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use wgpu::{
    util::{BufferInitDescriptor, DeviceExt, TextureDataOrder},
    *,
};

const RGBA: TextureFormat = TextureFormat::Rgba8Unorm;

// The context only gets a weak link. No GPU allocations until the first paint.
// The host selects one format for both its main and shared dialog surfaces.
pub(crate) struct Target {
    device: Device,
    queue: Queue,
    format: TextureFormat,
    generation: Weak<RenderDevice>,
    cache: Mutex<Option<Box<Cache>>>,
}

struct Cache {
    pipelines: RuntimeShaderCache<(Arc<str>, TextureFormat), RenderPipeline>,
    images: Images<TextureView>,
    sampler: Sampler,
}

// Each target keeps at most two full sets of bindings and one 4096²
// RGBA8 image's worth of pixels between draws.
const IMAGE_LIMIT: usize = 32;
const IMAGE_BYTES: usize = 64 * 1024 * 1024;
struct Images<V>(Vec<(Weak<ColorImage>, usize, V)>);

impl<V: Clone> Images<V> {
    // A single image larger than the whole budget will never survive trim.
    // Reuse it across child bindings without displacing a resident entry.
    fn for_draw(
        &mut self,
        transient: &mut Self,
        image: &Arc<ColorImage>,
        budget: usize,
        resident_upload: &mut bool,
        upload: impl FnOnce() -> Result<V, ShaderError>,
    ) -> Result<V, ShaderError> {
        if image.as_raw().len() > budget {
            return transient.get_or_upload(image, upload);
        }
        self.get_or_upload(image, || {
            let view = upload()?;
            *resident_upload = true;
            Ok(view)
        })
    }

    fn remove_expired(&mut self) {
        self.0.retain(|(source, _, _)| source.strong_count() != 0);
    }

    fn get_or_upload(
        &mut self,
        image: &Arc<ColorImage>,
        upload: impl FnOnce() -> Result<V, ShaderError>,
    ) -> Result<V, ShaderError> {
        if let Some(i) = self
            .0
            .iter()
            .position(|(source, _, _)| std::ptr::eq(source.as_ptr(), Arc::as_ptr(image)))
        {
            if i != 0 {
                self.0[..=i].rotate_right(1);
            }
            return Ok(self.0[0].2.clone());
        }
        let view = upload()?;
        if self.0.len() == IMAGE_LIMIT {
            self.remove_expired();
            self.0.truncate(IMAGE_LIMIT - 1);
        }
        self.0.insert(
            0,
            (Arc::downgrade(image), image.as_raw().len(), view.clone()),
        );
        Ok(view)
    }

    // Defer aggregate byte eviction until all bindings in a draw are resolved.
    fn trim(&mut self, mut budget: usize) {
        self.0.retain(|(source, bytes, _)| {
            if source.strong_count() == 0 || *bytes > budget {
                return false;
            }
            budget -= *bytes;
            true
        });
    }
}

// egui removes this watcher as soon as there are no cached uploads. It
// also runs when the user navigates to a page without any shader brushes.
#[derive(Default)]
struct ImageSweep(Weak<Target>);

impl egui::cache::CacheTrait for ImageSweep {
    fn update(&mut self) {
        let Some(target) = self.0.upgrade() else {
            return;
        };
        // Never block on another window's draw while egui holds Memory.
        let Ok(mut cache) = target.cache.try_lock() else {
            return;
        };
        if let Some(cache) = cache.as_mut() {
            cache.images.remove_expired();
            if !cache.images.0.is_empty() {
                return;
            }
        }
        self.0 = Weak::new();
    }

    fn len(&self) -> usize {
        usize::from(self.0.strong_count() != 0)
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl Target {
    pub(crate) fn new(
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        owner: &Arc<RenderDevice>,
    ) -> Arc<Self> {
        Arc::new(Self {
            device: device.clone(),
            queue: queue.clone(),
            format,
            generation: Arc::downgrade(owner),
            cache: Mutex::new(None),
        })
    }

    fn key() -> Id {
        Id::new("miuix.runtime-shader-target")
    }

    pub(crate) fn install(self: &Arc<Self>, ctx: &Context) {
        ctx.data_mut(|data| data.insert_temp(Self::key(), Arc::downgrade(self)));
    }

    pub(crate) fn release(&self) {
        *self.cache.lock().unwrap() = None;
    }

    pub(super) fn current(ctx: &Context) -> Option<Arc<Self>> {
        let target = ctx
            .data(|data| data.get_temp::<Weak<Self>>(Self::key()))?
            .upgrade()?;
        target
            .generation
            .upgrade()?
            .is_installed(ctx)
            .then_some(target)
    }

    pub(super) fn paint(
        self: &Arc<Self>,
        painter: &Painter,
        rect: Rect,
        brush: &ShaderBrush,
        uv: [f32; 4],
    ) -> Result<(), ShaderError> {
        let generation = self.generation.upgrade().ok_or(ShaderError::Unavailable)?;
        // Reject an oversized child before compiling or uploading any of its inputs.
        let limit = generation
            .capabilities()
            .ok_or(ShaderError::Unavailable)?
            .max_texture_side;
        let required = brush.0.max_input_side;
        if required > limit {
            return Err(ShaderError::Input(format!(
                "texture side {required} exceeds device limit {limit}"
            )));
        }
        let mut guard = self.cache.lock().unwrap();
        if guard.is_none() {
            *guard = Some(Box::new(Cache {
                pipelines: RuntimeShaderCache::new(NonZeroUsize::new(16).unwrap()),
                images: Images(Vec::new()),
                sampler: checked(&self.device, || {
                    self.device.create_sampler(&SamplerDescriptor {
                        mag_filter: FilterMode::Linear,
                        min_filter: FilterMode::Linear,
                        ..Default::default()
                    })
                })?,
            }));
        }
        let cache = guard.as_deref_mut().unwrap();
        let mut frame = Frame {
            host: self,
            generation: &generation,
            cache,
            transient: Images(Vec::new()),
            resident_upload: false,
            children: Vec::new(),
        };
        let draw = frame.build(brush, self.format, uv, painter.opacity());
        let children = frame.children;
        // Only new resident uploads can increase the byte total. Include
        // partial uploads if another binding or compilation failed later.
        if frame.resident_upload {
            frame.cache.images.trim(IMAGE_BYTES);
        }
        let watch = !frame.cache.images.0.is_empty();
        drop(guard);
        if watch {
            painter
                .ctx()
                .memory_mut(|m| m.caches.cache::<ImageSweep>().0 = Arc::downgrade(self));
        }
        let draw = draw?;
        generation.capabilities().ok_or(ShaderError::Unavailable)?;
        painter.add(Callback::new_paint_callback(
            rect,
            Paint {
                target: Arc::downgrade(self),
                ready: AtomicBool::new(false),
                draw,
                children,
            },
        ));
        Ok(())
    }

    fn texture(
        &self,
        size: [u32; 2],
        image: Option<&ColorImage>,
    ) -> Result<TextureView, ShaderError> {
        if !self
            .generation
            .upgrade()
            .and_then(|g| g.capabilities())
            .ok_or(ShaderError::Unavailable)?
            .texture_fits(size)
        {
            return Err(ShaderError::Input(format!(
                "texture exceeds device limit: {size:?}"
            )));
        }
        let [width, height] = size;
        let mut desc = TextureDescriptor {
            label: Some("Miuix brush input"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: RGBA,
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };
        checked(&self.device, || {
            let texture = if let Some(image) = image {
                self.device.create_texture_with_data(
                    &self.queue,
                    &desc,
                    TextureDataOrder::LayerMajor,
                    image.as_raw(),
                )
            } else {
                desc.usage |= TextureUsages::RENDER_ATTACHMENT;
                self.device.create_texture(&desc)
            };
            texture.create_view(&Default::default())
        })
    }
}

struct Frame<'a> {
    host: &'a Target,
    generation: &'a Arc<RenderDevice>,
    cache: &'a mut Cache,
    transient: Images<TextureView>,
    resident_upload: bool,
    children: Vec<Child>,
}

struct Child {
    brush: ShaderBrush,
    size: [u32; 2],
    view: TextureView,
    draw: Draw,
}

impl Frame<'_> {
    fn input(&mut self, input: &Input) -> Result<TextureView, ShaderError> {
        match input {
            Input::Image(image) => self.cache.images.for_draw(
                &mut self.transient,
                image,
                IMAGE_BYTES,
                &mut self.resident_upload,
                || self.host.texture(image.size.map(|n| n as u32), Some(image)),
            ),
            Input::Brush(brush, size) => {
                // A shared child at the same resolution only needs one pass.
                if let Some(child) = self
                    .children
                    .iter()
                    .find(|c| c.size == *size && Arc::ptr_eq(&c.brush.0, &brush.0))
                {
                    return Ok(child.view.clone());
                }
                let draw = self.build(brush, RGBA, [0., 0., 1., 1.], 1.)?;
                let view = self.host.texture(*size, None)?;
                self.children.push(Child {
                    brush: brush.clone(),
                    size: *size,
                    view: view.clone(),
                    draw,
                });
                Ok(view)
            }
        }
    }

    fn build(
        &mut self,
        brush: &ShaderBrush,
        format: TextureFormat,
        uv: [f32; 4],
        alpha: f32,
    ) -> Result<Draw, ShaderError> {
        let snapshot = &brush.0;
        let program = &snapshot.program;
        let views = snapshot
            .inputs
            .iter()
            .map(|input| self.input(input.as_ref().expect("complete snapshot")))
            .collect::<Result<Vec<_>, _>>()?;
        let device = &self.host.device;
        let pipeline = self
            .cache
            .pipelines
            .get_or_try_compile(self.generation, (program.source.clone(), format), |_| {
                compile(device, program, format)
            })?
            .ok_or(ShaderError::Unavailable)?
            .clone();
        // Never queue two writes to the same uniform buffer before submission.
        let uniform = |contents: &[u8]| {
            device.create_buffer_init(&BufferInitDescriptor {
                label: None,
                contents,
                usage: BufferUsages::UNIFORM,
            })
        };
        let bytes =
            [uv, [alpha, f32::from(format.is_srgb()), 0., 0.]].map(|row| row.map(f32::to_le_bytes));
        let group = checked(device, || {
            let draw = uniform(bytes.as_flattened().as_flattened());
            let params: Vec<_> = program
                .uniforms
                .iter()
                .map(|(binding, range)| (*binding, uniform(&snapshot.bytes[range.clone()])))
                .collect();
            let mut entries = vec![BindGroupEntry {
                binding: 31,
                resource: draw.as_entire_binding(),
            }];
            for (binding, buffer) in &params {
                entries.push(BindGroupEntry {
                    binding: *binding,
                    resource: buffer.as_entire_binding(),
                });
            }
            if let Some(binding) = program.sampler {
                entries.push(BindGroupEntry {
                    binding,
                    resource: BindingResource::Sampler(&self.cache.sampler),
                });
            }
            for ((_, binding), view) in program.textures.iter().zip(&views) {
                entries.push(BindGroupEntry {
                    binding: *binding,
                    resource: BindingResource::TextureView(view),
                });
            }
            device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            })
        })?;
        Ok(Draw { pipeline, group })
    }
}

struct Draw {
    pipeline: RenderPipeline,
    group: BindGroup,
}

impl Draw {
    fn record(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..3, 0..1);
    }
}

struct Paint {
    target: Weak<Target>,
    ready: AtomicBool,
    draw: Draw,
    children: Vec<Child>,
}

impl CallbackTrait for Paint {
    fn prepare(
        &self,
        device: &Device,
        _: &Queue,
        _: &ScreenDescriptor,
        encoder: &mut CommandEncoder,
        _: &mut CallbackResources,
    ) -> Vec<CommandBuffer> {
        let live = self.target.upgrade().is_some_and(|t| {
            &t.device == device
                && t.generation
                    .upgrade()
                    .and_then(|g| g.capabilities())
                    .is_some()
        });
        self.ready.store(live, Ordering::Release);
        if live {
            for child in &self.children {
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("Miuix brush child"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &child.view,
                        resolve_target: None,
                        ops: Operations {
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                child.draw.record(&mut pass);
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        pass: &mut RenderPass<'static>,
        _: &CallbackResources,
    ) {
        // A blur capture can replay this prefix. Keep the original viewport
        // and scissor and reuse the same children and parameter snapshot.
        if self.ready.load(Ordering::Acquire) {
            self.draw.record(pass);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: usize) -> Arc<ColorImage> {
        Arc::new(ColorImage::filled([width, 1], egui::Color32::RED))
    }

    #[test]
    fn image_budget_reuses_bindings_and_keeps_targets_independent() {
        let mut a = Images(Vec::new());
        let mut b = Images(Vec::new());
        let (small, large) = (image(1), image(3));
        a.get_or_upload(&small, || Ok(1)).unwrap();
        a.get_or_upload(&large, || Ok(2)).unwrap();
        assert_eq!(
            a.get_or_upload(&large, || panic!("duplicate upload"))
                .unwrap(),
            2
        );
        assert_eq!(b.get_or_upload(&small, || Ok(3)).unwrap(), 3);
        a.trim(8);
        assert_eq!(a.0.len(), 1);
        assert_eq!(a.get_or_upload(&small, || unreachable!()).unwrap(), 1);
        assert_eq!(Arc::strong_count(&small), 1);
        drop(small);
        a.trim(8);
        b.trim(8);
        assert!(a.0.is_empty() && b.0.is_empty());
    }

    #[test]
    fn oversized_image_reuses_one_upload_per_draw_without_evicting_live_images() {
        let mut cache = Images(Vec::new());
        let budget = IMAGE_LIMIT * 4;
        let icons: Vec<_> = (0..IMAGE_LIMIT).map(|_| image(1)).collect();
        for (i, icon) in icons.iter().enumerate() {
            cache.get_or_upload(icon, || Ok(i)).unwrap();
        }
        let poster = image(IMAGE_LIMIT + 1);
        for id in [IMAGE_LIMIT, IMAGE_LIMIT + 1] {
            let mut transient = Images(Vec::new());
            let mut changed = false;
            let mut bind = |image: &Arc<ColorImage>, result| {
                cache.for_draw(&mut transient, image, budget, &mut changed, || result)
            };
            assert_eq!(bind(&poster, Ok(id)), Ok(id));
            assert_eq!(bind(&poster, Err(ShaderError::Unavailable)), Ok(id));
            assert_eq!(bind(&icons[0], Err(ShaderError::Unavailable)), Ok(0));
            assert_eq!(cache.0.len(), IMAGE_LIMIT);
            assert!(!changed);
        }
    }

    #[test]
    fn only_new_resident_uploads_require_a_budget_scan() {
        let mut cache = Images(Vec::new());
        let mut transient = Images(Vec::new());
        let mut changed = false;
        let a = image(1);
        let b = image(1);
        cache.get_or_upload(&a, || Ok(1)).unwrap();
        let mut bind = |image: &Arc<ColorImage>, changed: &mut bool, result| {
            cache.for_draw(&mut transient, image, 4, changed, || result)
        };
        let failed = Err(ShaderError::Unavailable);
        assert!(bind(&b, &mut changed, failed.clone()).is_err());
        for _ in 0..32 {
            assert_eq!(bind(&a, &mut changed, failed.clone()), Ok(1));
        }
        assert!(!changed);
        assert_eq!(bind(&b, &mut changed, Ok(2)), Ok(2));
        assert_eq!(bind(&b, &mut changed, failed), Ok(2));
        assert!(changed);
        cache.trim(4);
        assert_eq!(cache.0.len(), 1);
        assert_eq!(cache.0[0].2, 2);
        drop(b);
        cache.remove_expired();
        assert!(cache.0.is_empty());
    }

    #[test]
    fn image_limits_refresh_hits_and_failed_uploads_do_not_evict() {
        let mut cache = Images(Vec::new());
        let images: Vec<_> = (0..=IMAGE_LIMIT).map(|_| image(1)).collect();
        for (i, image) in images[..IMAGE_LIMIT].iter().enumerate() {
            cache.get_or_upload(image, || Ok(i)).unwrap();
        }
        let last = &images[IMAGE_LIMIT];
        assert!(
            cache
                .get_or_upload(last, || Err(ShaderError::Unavailable))
                .is_err()
        );
        assert_eq!(
            cache.get_or_upload(&images[0], || unreachable!()).unwrap(),
            0
        );
        cache.get_or_upload(last, || Ok(IMAGE_LIMIT)).unwrap();
        assert_eq!(cache.0.len(), IMAGE_LIMIT);
        assert!(cache.0.iter().all(|(_, _, id)| *id != 1));
        cache.trim(8);
        assert_eq!(cache.0.len(), 2);
        assert_eq!(cache.0[0].2, IMAGE_LIMIT);
        assert_eq!(cache.0[1].2, 0);
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn runtime_shader_releases_dead_images_without_another_brush_draw() -> crate::gpu::Result<()> {
        let gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
        let ctx = gpu.context();
        let target = Target::current(&ctx).unwrap();
        let _ = ctx.run(Default::default(), |_| {});
        assert!(target.cache.lock().unwrap().is_none());
        let mut shader = crate::RuntimeShader::new(
            "
            @group(0) @binding(0) var src: texture_2d<f32>;
            fn shade(uv: vec2f) -> vec4f { return textureLoad(src, vec2i(0), 0); }
        ",
        )?;
        shader.set_image("src", image(1))?;
        let draw = |ctx: &Context| {
            let _ = ctx.run(Default::default(), |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                shader
                    .as_brush()
                    .unwrap()
                    .paint(&painter, ctx.screen_rect())
                    .unwrap();
            });
            let guard = target.cache.lock().unwrap();
            let images = &guard.as_ref().unwrap().images.0;
            assert_eq!(images.len(), 1);
            images[0].2.clone()
        };
        // Two contexts backed by this same renderer share one upload.
        assert_eq!(draw(&ctx), draw(&gpu.context()));
        drop(shader);
        let _ = ctx.run(Default::default(), |_| {});
        let guard = target.cache.lock().unwrap();
        assert!(guard.as_ref().unwrap().images.0.is_empty());
        Ok(())
    }
}
