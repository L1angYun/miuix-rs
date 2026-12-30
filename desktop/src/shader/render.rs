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

mod local;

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
struct Images<V> {
    entries: Vec<(Weak<ColorImage>, usize, V)>,
    full_misses: usize,
}

impl<V: Clone> Images<V> {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            full_misses: 0,
        }
    }

    fn for_draw(
        &mut self,
        transient: &mut Self,
        image: &Arc<ColorImage>,
        budget: usize,
        resident_upload: &mut bool,
        upload: impl FnOnce() -> Result<V, ShaderError>,
    ) -> Result<V, ShaderError> {
        let bytes = image.as_raw().len();
        if bytes > budget {
            return transient.get_or_upload(image, upload);
        }
        if let Some(view) = self.lookup(image).or_else(|| transient.lookup(image)) {
            return Ok(view);
        }
        let view = upload()?;
        if self.admit(bytes, budget) {
            self.insert(image, &view);
            *resident_upload = true;
        } else {
            transient.insert(image, &view);
        }
        Ok(view)
    }

    // Don't let one extra source evict every view on a cyclic scan. Allow
    // two draw-local misses (including a scan that immediately reverses)
    // after filling the cache or reusing its oldest entry. With no tail
    // hits, allow a full replacement before trying this again.
    fn admit(&mut self, bytes: usize, budget: usize) -> bool {
        const GRACE: usize = 2;
        if self.entries.len() == IMAGE_LIMIT {
            self.remove_expired();
        }
        // Separate draw callbacks can retain separate copies until submission.
        // Don't defer a source larger than one equal share of the byte budget.
        if self.entries.len() < IMAGE_LIMIT || bytes > budget / IMAGE_LIMIT {
            self.full_misses = 0;
            return true;
        }
        let admit = self.full_misses >= GRACE;
        self.full_misses = (self.full_misses + 1) % (IMAGE_LIMIT + GRACE);
        admit
    }

    fn remove_expired(&mut self) {
        self.entries
            .retain(|(source, _, _)| source.strong_count() != 0);
    }

    // Replacing a snapshot can expire its source after the last pass sweep.
    // Drop those views before building large roots (including captures), not
    // after allocating a replacement. The side bound covers nested inputs.
    fn prepare_large_draw(&mut self, max_side: u32, budget: usize) {
        let share_pixels = budget / IMAGE_LIMIT / 4;
        if self.entries.len() < IMAGE_LIMIT && u64::from(max_side).pow(2) > share_pixels as u64 {
            self.remove_expired();
        }
    }

    fn lookup(&mut self, image: &Arc<ColorImage>) -> Option<V> {
        let i = self
            .entries
            .iter()
            .position(|(source, _, _)| std::ptr::eq(source.as_ptr(), Arc::as_ptr(image)))?;
        if i == IMAGE_LIMIT - 1 {
            self.full_misses = 0;
        }
        if i != 0 {
            self.entries[..=i].rotate_right(1);
        }
        Some(self.entries[0].2.clone())
    }

    fn insert(&mut self, image: &Arc<ColorImage>, view: &V) {
        self.entries.truncate(IMAGE_LIMIT - 1);
        self.entries.insert(
            0,
            (Arc::downgrade(image), image.as_raw().len(), view.clone()),
        );
    }

    fn get_or_upload(
        &mut self,
        image: &Arc<ColorImage>,
        upload: impl FnOnce() -> Result<V, ShaderError>,
    ) -> Result<V, ShaderError> {
        if let Some(view) = self.lookup(image) {
            return Ok(view);
        }
        let view = upload()?;
        if self.entries.len() == IMAGE_LIMIT {
            self.remove_expired();
        }
        self.insert(image, &view);
        Ok(view)
    }

    // Defer aggregate byte eviction until all bindings in a draw are resolved.
    fn trim(&mut self, mut budget: usize) {
        self.entries.retain(|(source, bytes, _)| {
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
struct ImageSweep(Vec<Weak<Target>>);

impl ImageSweep {
    fn watch(&mut self, target: &Arc<Target>) {
        if !self
            .0
            .iter()
            .any(|t| std::ptr::eq(t.as_ptr(), Arc::as_ptr(target)))
        {
            self.0.push(Arc::downgrade(target));
        }
    }
}

impl Drop for ImageSweep {
    fn drop(&mut self) {
        // A window can release its last image just after its final pass.
        // The renderer can outlive it in a context that never drew a brush.
        // Use the same nonblocking sweep, preserving other windows' live views.
        egui::cache::CacheTrait::update(self);
    }
}

impl egui::cache::CacheTrait for ImageSweep {
    fn update(&mut self) {
        // A context can switch targets while the old one is still live
        // in another window. Keep sweeping all outstanding uploads.
        self.0.retain(|weak| {
            let Some(target) = weak.upgrade() else {
                return false;
            };
            // Never block on another window's draw while egui holds Memory.
            let Ok(mut guard) = target.cache.try_lock() else {
                return true;
            };
            let Some(cache) = guard.as_mut() else {
                return false;
            };
            cache.images.remove_expired();
            !cache.images.entries.is_empty()
        });
    }

    fn len(&self) -> usize {
        self.0.len()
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
        let Some(generation) = self.generation.upgrade() else {
            return;
        };
        if generation.is_installed(ctx) {
            ctx.data_mut(|data| {
                if generation.capabilities().is_some() {
                    data.insert_temp(Self::key(), Arc::downgrade(self));
                }
            });
        }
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
                images: Images::new(),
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
        cache.images.prepare_large_draw(required, IMAGE_BYTES);
        let mut frame = Frame {
            host: self,
            generation: &generation,
            cache,
            transient: Images::new(),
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
        let watch = !frame.cache.images.entries.is_empty();
        drop(guard);
        if watch {
            painter
                .ctx()
                .memory_mut(|m| m.caches.cache::<ImageSweep>().watch(self));
        }
        let draw = draw?;
        if !generation.is_installed(painter.ctx()) {
            return Err(ShaderError::Unavailable);
        }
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

    fn descriptor(&self, size: [u32; 2]) -> Result<TextureDescriptor<'static>, ShaderError> {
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
        Ok(TextureDescriptor {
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
        })
    }

    pub(super) fn texture(
        &self,
        size: [u32; 2],
        image: Option<&ColorImage>,
    ) -> Result<TextureView, ShaderError> {
        let mut desc = self.descriptor(size)?;
        checked(&self.device, || {
            let texture = if let Some(image) = image {
                #[cfg(all(test, feature = "demo"))]
                crate::gpu::pressure::upload(image.as_raw().len());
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

    pub(super) fn tile_target(
        &self,
        size: [u32; 2],
    ) -> Result<(Texture, TextureView), ShaderError> {
        let mut desc = self.descriptor(size)?;
        desc.usage |= TextureUsages::COPY_DST;
        // Serialize device error scopes, never the application tile producer.
        let mut guard = self.cache.lock().unwrap();
        // A tiled capture allocates its destination before Target::paint.
        if let Some(cache) = guard.as_mut() {
            cache
                .images
                .prepare_large_draw(size[0].max(size[1]), IMAGE_BYTES);
        }
        checked(&self.device, || {
            let texture = self.device.create_texture(&desc);
            let view = texture.create_view(&Default::default());
            (texture, view)
        })
    }

    pub(super) fn write_tile(
        &self,
        texture: &Texture,
        [x, y]: [u32; 2],
        image: &ColorImage,
    ) -> Result<(), ShaderError> {
        self.generation
            .upgrade()
            .and_then(|g| g.capabilities())
            .ok_or(ShaderError::Unavailable)?;
        let [width, height] = image.size.map(|n| n as u32);
        let _guard = self.cache.lock().unwrap();
        checked(&self.device, || {
            self.queue.write_texture(
                TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: Origin3d { x, y, z: 0 },
                    aspect: TextureAspect::All,
                },
                image.as_raw(),
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * width),
                    rows_per_image: None,
                },
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        })
    }
}

struct Frame<'a> {
    host: &'a Arc<Target>,
    generation: &'a Arc<RenderDevice>,
    cache: &'a mut Cache,
    transient: Images<TextureView>,
    resident_upload: bool,
    children: Vec<Child>,
}

struct Child {
    // Used only for deduplication during build. Paint must not retain CPU
    // images via an entire child snapshot after upload.
    brush: Weak<super::Snapshot>,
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
            Input::Backdrop(capture) => capture.view(self.host),
            Input::Brush(brush, size) => {
                // A shared child at the same resolution only needs one pass.
                if let Some(child) = self.children.iter().find(|c| {
                    c.size == *size && std::ptr::eq(c.brush.as_ptr(), Arc::as_ptr(&brush.0))
                }) {
                    return Ok(child.view.clone());
                }
                let draw = self.build(brush, RGBA, [0., 0., 1., 1.], 1.)?;
                let view = self.host.texture(*size, None)?;
                self.children.push(Child {
                    brush: Arc::downgrade(&brush.0),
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
        if self.ready.load(Ordering::Acquire)
            && self
                .target
                .upgrade()
                .and_then(|t| t.generation.upgrade())
                .and_then(|g| g.capabilities())
                .is_some()
        {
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
    fn image_budget_releases_expired_views_before_allocating_new_snapshots() {
        // Two equal views fill the byte budget with just two live sources.
        let budget = IMAGE_LIMIT * 8;
        let fixed = image(IMAGE_LIMIT);
        let mut changing = image(IMAGE_LIMIT);
        let mut cache = Images::new();
        let pinned = cache.get_or_upload(&fixed, || Ok(Arc::new(0))).unwrap();
        let first = cache.get_or_upload(&changing, || Ok(Arc::new(1))).unwrap();
        let mut old_view = Arc::downgrade(&first);
        drop(first);
        for revision in 2..=8 {
            // The old snapshot was still alive during the previous sweep.
            cache.remove_expired();
            assert_eq!(cache.entries.len(), 2);
            Arc::make_mut(&mut changing).pixels[0] = egui::Color32::from_gray(revision);
            assert_eq!(old_view.strong_count(), 1);
            cache.prepare_large_draw(changing.width() as u32, budget);
            let mut changed = false;
            let view = cache
                .for_draw(&mut Images::new(), &changing, budget, &mut changed, || {
                    assert_eq!(old_view.strong_count(), 0);
                    Ok(Arc::new(revision))
                })
                .unwrap();
            assert!(changed);
            assert_eq!(*view, revision);
            cache.trim(budget);
            assert_eq!(cache.entries.iter().map(|e| e.1).sum::<usize>(), budget);
            assert!(Arc::ptr_eq(&pinned, &cache.lookup(&fixed).unwrap()));
            old_view = Arc::downgrade(&view);
        }
    }

    #[test]
    fn image_budget_capture_preflight_keeps_live_views_and_skips_small_roots() {
        let mut cache = Images::new();
        let expired = image(1);
        let live = image(1);
        cache.get_or_upload(&live, || Ok(1)).unwrap();
        cache.get_or_upload(&expired, || Ok(2)).unwrap();
        drop(expired);
        cache.prepare_large_draw(128, IMAGE_BYTES);
        assert_eq!(cache.entries.len(), 2);
        cache.prepare_large_draw(4096, IMAGE_BYTES);
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.lookup(&live), Some(1));
    }

    // A fresh transient table per root draw, as in Target::paint. Measure
    // source bytes, not device memory. The token identifies this revision.
    fn drawn_bytes(
        cache: &mut Images<usize>,
        source: &Arc<ColorImage>,
        token: usize,
        budget: usize,
    ) -> usize {
        let mut transient = Images::new();
        let mut changed = false;
        let mut bytes = 0;
        let view = cache.for_draw(&mut transient, source, budget, &mut changed, || {
            bytes += source.as_raw().len();
            Ok(token)
        });
        assert_eq!(view, Ok(token));
        assert_eq!(
            cache.for_draw(&mut transient, source, budget, &mut changed, || {
                panic!("same binding uploaded twice")
            }),
            Ok(token)
        );
        if changed {
            cache.trim(budget);
        }
        assert!(cache.entries.len() <= IMAGE_LIMIT);
        assert!(cache.entries.iter().map(|entry| entry.1).sum::<usize>() <= budget);
        bytes
    }

    #[test]
    fn image_admission_does_not_triplicate_a_budget_sized_view() {
        let budget = 4 * IMAGE_LIMIT;
        let mut cache = Images::new();
        let icons: Vec<_> = (0..IMAGE_LIMIT).map(|_| image(1)).collect();
        let poster = image(IMAGE_LIMIT);
        for _ in 0..3 {
            for (i, icon) in icons.iter().enumerate() {
                assert_eq!(drawn_bytes(&mut cache, icon, i, budget), 4);
            }
            assert_eq!(cache.entries.len(), IMAGE_LIMIT);
            for expected in [budget, 0, 0] {
                assert_eq!(
                    drawn_bytes(&mut cache, &poster, IMAGE_LIMIT, budget),
                    expected
                );
            }
            assert_eq!(cache.entries.len(), 1);
        }
    }

    #[test]
    fn image_admission_keeps_the_larger_source_in_a_mixed_scan() {
        let budget = 8 * IMAGE_LIMIT;
        let mut cache = Images::new();
        let icons: Vec<_> = (0..IMAGE_LIMIT).map(|_| image(1)).collect();
        // The poster fits alongside exactly 31 icons.
        let poster = image(IMAGE_LIMIT + 1);
        for round in 0..8 {
            let mut bytes = 0;
            for (i, icon) in icons.iter().enumerate() {
                bytes += drawn_bytes(&mut cache, icon, i, budget);
            }
            bytes += drawn_bytes(&mut cache, &poster, IMAGE_LIMIT, budget);
            assert_eq!(bytes, if round == 0 { budget + 4 } else { 4 });
        }
    }

    #[test]
    fn image_admission_checks_revisions_under_byte_pressure_below_the_count_limit() {
        let budget = 8 * IMAGE_LIMIT;
        let mut cache = Images::new();
        let left = image(IMAGE_LIMIT);
        let mut right = image(IMAGE_LIMIT);
        let icon = image(1);
        for revision in 1..=8 {
            Arc::make_mut(&mut right).pixels[0] = egui::Color32::from_gray(revision as u8);
            drawn_bytes(&mut cache, &left, 0, budget);
            assert_eq!(
                drawn_bytes(&mut cache, &right, revision, budget),
                budget / 2
            );
            assert_eq!(drawn_bytes(&mut cache, &right, revision, budget), 0);
            assert_eq!(cache.entries.len(), 2);
            drawn_bytes(&mut cache, &icon, 100, budget);
        }
    }

    fn count_uploads(
        cache: &mut Images<usize>,
        sources: &[Arc<ColorImage>],
        order: impl Iterator<Item = usize>,
    ) -> usize {
        let mut uploads = 0;
        for i in order {
            let mut transient = Images::new();
            let mut changed = false;
            let source = &sources[i];
            let view = cache.for_draw(&mut transient, source, IMAGE_BYTES, &mut changed, || {
                uploads += 1;
                Ok(i)
            });
            assert_eq!(view, Ok(i));
            assert_eq!(
                cache.for_draw(&mut transient, source, IMAGE_BYTES, &mut changed, || {
                    panic!("duplicate binding uploaded twice")
                }),
                Ok(i)
            );
            if changed {
                cache.trim(IMAGE_BYTES);
            }
            assert!(cache.entries.len() <= IMAGE_LIMIT);
        }
        uploads
    }

    #[test]
    fn image_admission_protects_cyclic_scans_in_both_directions() {
        let sources: Vec<_> = (0..=IMAGE_LIMIT).map(|_| image(1)).collect();
        for reverse in [false, true] {
            let mut cache = Images::new();
            for round in 0..12 {
                let mut uploads = 0;
                for range in [0..17, 17..sources.len()] {
                    let order = range.map(|i| {
                        if reverse && round % 2 == 1 {
                            IMAGE_LIMIT - i
                        } else {
                            i
                        }
                    });
                    uploads += count_uploads(&mut cache, &sources, order);
                    cache.remove_expired();
                }
                assert_eq!(uploads, if round == 0 { sources.len() } else { 1 });
                assert_eq!(cache.entries.len(), IMAGE_LIMIT);
                assert_eq!(Arc::weak_count(&sources[IMAGE_LIMIT]), 0);
            }
        }
    }

    #[test]
    fn image_admission_warms_a_disjoint_set_even_if_old_sources_stay_live() {
        let sources: Vec<_> = (0..2 * IMAGE_LIMIT).map(|_| image(1)).collect();
        let mut cache = Images::new();
        assert_eq!(
            count_uploads(&mut cache, &sources, 0..IMAGE_LIMIT),
            IMAGE_LIMIT
        );
        for expected in [IMAGE_LIMIT, 2, 0] {
            assert_eq!(
                count_uploads(&mut cache, &sources, IMAGE_LIMIT..sources.len()),
                expected
            );
        }
    }

    #[test]
    fn image_admission_never_hides_changes_or_charges_failed_uploads() {
        let mut sources: Vec<_> = (0..IMAGE_LIMIT).map(|_| image(1)).collect();
        let mut cache = Images::new();
        assert_eq!(
            count_uploads(&mut cache, &sources, 0..IMAGE_LIMIT),
            IMAGE_LIMIT
        );
        let mut changed = false;
        for revision in 1..=2 {
            let mut transient = Images::new();
            let source = image(1);
            let mut draw = |result| {
                cache.for_draw(&mut transient, &source, IMAGE_BYTES, &mut changed, || {
                    result
                })
            };
            assert_eq!(
                draw(Err(ShaderError::Unavailable)),
                Err(ShaderError::Unavailable)
            );
            assert_eq!(draw(Ok(100 + revision)), Ok(100 + revision));
            assert!(!changed);
            assert_eq!(cache.entries.len(), IMAGE_LIMIT);
        }
        // A new allocation at the same logical position must be uploaded.
        Arc::make_mut(&mut sources[0]).pixels[0] = egui::Color32::BLUE;
        assert_eq!(
            cache.for_draw(
                &mut Images::new(),
                &sources[0],
                IMAGE_BYTES,
                &mut changed,
                || Ok(200)
            ),
            Ok(200)
        );
        assert!(changed);
        assert_eq!(cache.entries.len(), IMAGE_LIMIT);
    }

    #[test]
    fn image_budget_reuses_bindings_and_keeps_targets_independent() {
        let mut a = Images::new();
        let mut b = Images::new();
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
        assert_eq!(a.entries.len(), 1);
        assert_eq!(a.get_or_upload(&small, || unreachable!()).unwrap(), 1);
        assert_eq!(Arc::strong_count(&small), 1);
        drop(small);
        a.trim(8);
        b.trim(8);
        assert!(a.entries.is_empty() && b.entries.is_empty());
    }

    #[test]
    fn oversized_image_reuses_one_upload_per_draw_without_evicting_live_images() {
        let mut cache = Images::new();
        let budget = IMAGE_LIMIT * 4;
        let icons: Vec<_> = (0..IMAGE_LIMIT).map(|_| image(1)).collect();
        for (i, icon) in icons.iter().enumerate() {
            cache.get_or_upload(icon, || Ok(i)).unwrap();
        }
        let poster = image(IMAGE_LIMIT + 1);
        for id in [IMAGE_LIMIT, IMAGE_LIMIT + 1] {
            let mut transient = Images::new();
            let mut changed = false;
            let mut bind = |image: &Arc<ColorImage>, result| {
                cache.for_draw(&mut transient, image, budget, &mut changed, || result)
            };
            assert_eq!(bind(&poster, Ok(id)), Ok(id));
            assert_eq!(bind(&poster, Err(ShaderError::Unavailable)), Ok(id));
            assert_eq!(bind(&icons[0], Err(ShaderError::Unavailable)), Ok(0));
            assert_eq!(cache.entries.len(), IMAGE_LIMIT);
            assert!(!changed);
        }
    }

    #[test]
    fn only_new_resident_uploads_require_a_budget_scan() {
        let mut cache = Images::new();
        let mut transient = Images::new();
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
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.entries[0].2, 2);
        drop(b);
        cache.remove_expired();
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn image_limits_refresh_hits_and_failed_uploads_do_not_evict() {
        let mut cache = Images::new();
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
        assert_eq!(cache.entries.len(), IMAGE_LIMIT);
        assert!(cache.entries.iter().all(|(_, _, id)| *id != 1));
        cache.trim(8);
        assert_eq!(cache.entries.len(), 2);
        assert_eq!(cache.entries[0].2, IMAGE_LIMIT);
        assert_eq!(cache.entries[1].2, 0);
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn runtime_shader_backdrop_target_switch_releases_children_and_rejects_late_install()
    -> crate::gpu::Result<()> {
        let gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
        let ctx = gpu.context();
        let a = Target::current(&ctx).unwrap();
        let owner = a.generation.upgrade().unwrap();
        let other = RenderDevice::new(owner.capabilities().unwrap());
        let b = Target::new(&a.device, &a.queue, a.format, &other);
        let shader = crate::RuntimeShader::new(
            "
            @group(0) @binding(0) var src: texture_2d<f32>;
            fn shade(uv: vec2f) -> vec4f { return textureLoad(src, vec2i(0), 0); }
        ",
        )?;
        let draw = |pixels: &Arc<ColorImage>| {
            ctx.run(Default::default(), |ctx| {
                let mut stage = shader.clone();
                stage.set_image("src", pixels.clone()).unwrap();
                let child = stage.as_brush().unwrap();
                stage.set_input_shader("src", &child, [4, 4]).unwrap();
                let painter = ctx.layer_painter(egui::LayerId::background());
                stage
                    .as_brush()
                    .unwrap()
                    .paint(&painter, ctx.screen_rect())
                    .unwrap();
            })
        };
        let first = image(1);
        let output = draw(&first);
        assert_eq!(Arc::strong_count(&first), 1);
        assert_eq!(
            a.cache
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .images
                .entries
                .len(),
            1
        );
        other.install(&ctx);
        b.install(&ctx);
        a.install(&ctx);
        assert!(Arc::ptr_eq(&Target::current(&ctx).unwrap(), &b));
        drop(first);
        let second = image(2);
        let _ = draw(&second);
        assert!(
            a.cache
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .images
                .entries
                .is_empty()
        );
        assert_eq!(
            b.cache
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .images
                .entries
                .len(),
            1
        );
        owner.invalidate();
        gpu.install(&ctx);
        assert!(other.is_installed(&ctx));
        assert!(Arc::ptr_eq(&Target::current(&ctx).unwrap(), &b));
        drop(output);
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn runtime_shader_closing_the_only_watched_context_releases_expired_uploads()
    -> crate::gpu::Result<()> {
        let gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
        let first = gpu.context();
        let peer = gpu.context();
        let target = Target::current(&first).unwrap();
        let shader = crate::RuntimeShader::new(
            "
            @group(0) @binding(0) var src: texture_2d<f32>;
            fn shade(uv: vec2f) -> vec4f { return textureLoad(src, vec2i(0), 0); }
        ",
        )?;
        let draw = |ctx: &Context, pixels: &Arc<ColorImage>| {
            let _ = ctx.run(Default::default(), |ctx| {
                let mut stage = shader.clone();
                stage.set_image("src", pixels.clone()).unwrap();
                let painter = ctx.layer_painter(egui::LayerId::background());
                stage
                    .as_brush()
                    .unwrap()
                    .paint(&painter, ctx.screen_rect())
                    .unwrap();
            });
            let mut guard = target.cache.lock().unwrap();
            guard.as_mut().unwrap().images.lookup(pixels).unwrap()
        };
        let expired = image(2);
        let shared = image(1);
        drop(draw(&first, &expired));
        let original = draw(&first, &shared);
        let count = || {
            target
                .cache
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .images
                .entries
                .len()
        };
        assert_eq!(count(), 2);
        drop(expired);
        drop(first);
        // This context shares the target but has never registered a sweep.
        let _ = peer.run(Default::default(), |_| {});
        assert_eq!(count(), 1);
        assert_eq!(draw(&peer, &shared), original);
        Ok(())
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
            let images = &guard.as_ref().unwrap().images.entries;
            assert_eq!(images.len(), 1);
            images[0].2.clone()
        };
        // Two contexts backed by this same renderer share one upload.
        assert_eq!(draw(&ctx), draw(&gpu.context()));
        drop(shader);
        let _ = ctx.run(Default::default(), |_| {});
        let guard = target.cache.lock().unwrap();
        assert!(guard.as_ref().unwrap().images.entries.is_empty());
        Ok(())
    }
}
