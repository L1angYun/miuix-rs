// SPDX-License-Identifier: GPL-3.0-only

//! Shared egui render pass for native Tauri windows and headless PNGs.

use std::{fs::File, io::BufWriter, path::Path, sync::mpsc};

use egui_wgpu::{Renderer, ScreenDescriptor};
use wgpu::{SurfaceError, TextureFormat};

pub(crate) mod about;
pub(crate) mod benchmark;
#[path = "blur.rs"]
mod blur;

pub const OVERLAY_GLASS: egui::TextureId = blur::OVERLAY;
pub const SEARCH_GLASS: egui::TextureId = blur::SEARCH;
pub const NAV_BLUR: egui::TextureId = blur::NAV;
pub const NAV_FLOATING: egui::TextureId = blur::FLOATING_NAV;
pub const NAV_DOCKED: egui::TextureId = blur::DOCKED_NAV;
pub const NAV_GLASS: egui::TextureId = blur::GLASS_NAV;

fn marker(rect: egui::Rect, boundary: blur::Boundary) -> egui::Shape {
    egui::Shape::Callback(egui::epaint::PaintCallback {
        rect,
        callback: std::sync::Arc::new(boundary),
    })
}

/// Both pills sample the same search results before the progressive header.
pub fn search_capture(ui: &egui::Ui, texture: egui::TextureId) -> egui::PaintCallback {
    debug_assert_eq!(texture, SEARCH_GLASS);
    egui::PaintCallback {
        rect: ui.max_rect().intersect(ui.clip_rect()),
        callback: std::sync::Arc::new(blur::Boundary::Search),
    }
}

pub fn dialog_capture(ui: &egui::Ui) {
    ui.painter()
        .add(marker(ui.ctx().screen_rect(), blur::Boundary::BeforeScrim));
}

/// Composite the shapes since `slot` at native resolution. The page and
/// its contents can have independent masks. End an inner group first.
/// The ordered outline uses absolute, logical coordinates in the painter.
pub fn nav_filter(
    painter: &egui::Painter,
    slot: egui::layers::ShapeIdx,
    outline: &[egui::Pos2],
    opacity: f32,
) {
    let clip = painter.clip_rect().intersect(painter.ctx().screen_rect());
    let mesh = navigation_mesh(outline, opacity, painter.pixels_per_point());
    if !clip.is_positive()
        || !painter.is_visible()
        || mesh.is_empty()
        || !mesh.calc_bounds().intersects(clip)
    {
        clear_group(painter, slot);
        return;
    }
    // Both callbacks use the same clip. A callback at the end prevents egui
    // from batching the masks of two groups that end at the same position.
    let layer = painter
        .ctx()
        .layer_painter(painter.layer_id())
        .with_clip_rect(clip);
    layer.set(slot, marker(clip, blur::Boundary::NavStart));
    layer.add(marker(
        clip,
        blur::Boundary::NavEnd(std::sync::Arc::new(mesh)),
    ));
}

fn clear_group(painter: &egui::Painter, slot: egui::layers::ShapeIdx) {
    painter.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(painter.layer_id());
        for i in slot.0..list.next_idx().0 {
            list.reset_shape(egui::layers::ShapeIdx(i));
        }
    });
}

/// Find a point visible from every edge. The common symmetric outline only
/// needs the bounds center. For asymmetric stars, clip the bounding rectangle
/// against each edge's interior half-plane and take a point in that kernel.
fn fan_center(points: &[egui::Pos2], bounds: egui::Rect) -> Option<egui::Pos2> {
    let edges = points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1));
    let center = bounds.center();
    if edges
        .clone()
        .all(|(a, b)| (center - a).dot((b - a).rot90()) <= 0.)
    {
        return Some(center);
    }
    let mut kernel = vec![
        bounds.left_top(),
        bounds.right_top(),
        bounds.right_bottom(),
        bounds.left_bottom(),
    ];
    let mut next = Vec::new();
    for (a, b) in edges {
        let n = (b - a).rot90();
        let mut prev = *kernel.last()?;
        let mut d = (prev - a).dot(n);
        for &p in &kernel {
            let distance = (p - a).dot(n);
            if (d <= 0.) != (distance <= 0.) {
                next.push(prev + (p - prev) * (d / (d - distance)));
            }
            if distance <= 0. {
                next.push(p);
            }
            prev = p;
            d = distance;
        }
        std::mem::swap(&mut kernel, &mut next);
        next.clear();
    }
    (!kernel.is_empty()).then(|| {
        let sum = kernel
            .iter()
            .fold(egui::Vec2::ZERO, |sum, p| sum + p.to_vec2());
        (sum / kernel.len() as f32).to_pos2()
    })
}

fn navigation_mesh(outline: &[egui::Pos2], opacity: f32, density: f32) -> egui::Mesh {
    use egui::{Color32, Mesh, Pos2, epaint::Vertex};
    let color = Color32::WHITE.gamma_multiply(opacity.clamp(0., 1.));
    if !opacity.is_finite() || color.a() == 0 || outline.iter().any(|p| !p.is_finite()) {
        return Mesh::default();
    }
    let mut points = outline.to_vec();
    points.dedup();
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    let n = points.len();
    if n < 3 {
        return Mesh::default();
    }
    let bounds = egui::Rect::from_points(&points);
    let area = (0..n)
        .map(|i| {
            let a = points[i] - bounds.center();
            let b = points[(i + 1) % n] - bounds.center();
            a.dot(b.rot90())
        })
        .sum::<f32>();
    if !area.is_finite() || area == 0. {
        return Mesh::default();
    }
    if area < 0. {
        points.reverse();
    }
    let Some(center) = fan_center(&points, bounds) else {
        return Mesh::default();
    };
    let mut mesh = Mesh::default();
    // Texture coordinates are resolved against the actual render target
    // dimensions in prepare, including non-integral viewport scales.
    let vertex = |pos, color| Vertex {
        pos,
        uv: Pos2::ZERO,
        color,
    };
    mesh.reserve_vertices(2 * n + 1);
    mesh.reserve_triangles(3 * n);
    mesh.vertices.push(vertex(center, color));
    let feather = (0.5 / density).min(bounds.size().min_elem() * 0.25);
    for i in 0..n {
        let p = points[i];
        let next = (i + 1) % n;
        let a = (p - points[(i + n - 1) % n]).normalized().rot90();
        let b = (points[next] - p).normalized().rot90();
        // Miter the one-physical-pixel feather. Limit sharp tips so a
        // vanishing notch cannot produce a long spike across the scene.
        let offset = (a + b) * (feather / (1. + a.dot(b)).max(0.25));
        mesh.vertices.push(vertex(p - offset, color));
        mesh.vertices.push(vertex(p + offset, Color32::TRANSPARENT));
        let j = (2 * i + 1) as u32;
        let k = (2 * next + 1) as u32;
        mesh.add_triangle(0, j, k);
        mesh.add_triangle(j, j + 1, k);
        mesh.add_triangle(k, j + 1, k + 1);
    }
    mesh
}

/// Render just this bar into a transparent layer. The surrounding page must
/// remain sharp through the transparent corners and beyond the moving shadow.
pub fn bar_filter(ui: &egui::Ui, slot: egui::layers::ShapeIdx, bar: egui::Rect, opacity: f32) {
    let radius_px = (1. - opacity) * 18. * ui.pixels_per_point();
    isolated_filter(ui.painter(), slot, bar, opacity, radius_px);
}

/// Composite one transform-popup layer, including its overlapping rows, as a
/// group. Reserve `slot` with `painter.add(egui::Shape::Noop)` immediately
/// before painting the group and call this before any later foreground draws.
/// GlassTransformPopup.kt supplies a physical-pixel radius, independent of DPI.
pub fn popup_filter(
    painter: &egui::Painter,
    slot: egui::layers::ShapeIdx,
    rect: egui::Rect,
    opacity: f32,
    radius_px: f32,
) {
    let opacity = opacity.clamp(0., 1.);
    let radius = if radius_px > 0.5 {
        radius_px.min(50.)
    } else {
        0.
    };
    if opacity == 1. && radius == 0. {
        return;
    }
    // The source shapes already include painter opacity. Do not multiply
    // by it a second time when compositing the filtered image.
    let group = painter
        .ctx()
        .layer_painter(painter.layer_id())
        .with_clip_rect(painter.clip_rect());
    isolated_filter(&group, slot, rect, opacity, radius);
}

// Skiko BlurEffect.Companion.convertRadiusToSigma. Miuix backdrop
// filters have a different radius convention.
fn isolated_sigma(radius_px: f32) -> f32 {
    if radius_px > 0. {
        0.57735 * radius_px + 0.5
    } else {
        0.
    }
}

fn isolated_filter(
    painter: &egui::Painter,
    slot: egui::layers::ShapeIdx,
    bounds: egui::Rect,
    opacity: f32,
    radius_px: f32,
) {
    if opacity <= 0. {
        // A transparent image can be culled before the renderer encounters
        // the end marker. Remove this group directly at the hidden endpoint.
        clear_group(painter, slot);
        return;
    }
    let screen = painter.ctx().screen_rect();
    // Reserve the shadow and three physical standard deviations on each side.
    let sigma_px = isolated_sigma(radius_px);
    let rect = bounds
        .expand(24. + 3. * sigma_px / painter.pixels_per_point())
        .intersect(screen);
    if !rect.is_positive()
        || !screen.is_positive()
        || !painter.is_visible()
        || !painter.clip_rect().intersects(rect)
    {
        return;
    }
    let uv = egui::emath::RectTransform::from_to(
        screen,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
    )
    .transform_rect(rect);
    painter.set(slot, marker(rect, blur::Boundary::Bar { sigma_px }));
    painter.image(
        blur::BAR,
        rect,
        uv,
        egui::Color32::WHITE.gamma_multiply(opacity),
    );
}

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Apply only to this render. Returning to a different page restores theme glass.
pub fn glass_preview(ctx: &egui::Context, index: usize) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("glass-material"), index));
}

type WindowSurface = (wgpu::Surface<'static>, wgpu::SurfaceConfiguration);

pub struct Gpu {
    window: Option<WindowSurface>,
    dialog: Option<WindowSurface>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    blur: Option<blur::Blur>,
    about: about::Cache,
}

impl Gpu {
    pub async fn new(window: Option<tauri::Window>) -> Result<Self> {
        let instance = wgpu::Instance::default();
        let surface = window.map(|w| instance.create_surface(w)).transpose()?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: surface.as_ref(),
                ..Default::default()
            })
            .await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::downlevel_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await?;

        let mut format = TextureFormat::Rgba8Unorm;
        let window = if let Some(surface) = surface {
            let mut config = surface
                .get_default_config(&adapter, 1, 1)
                .ok_or("No compatible window surface format")?;
            let formats = surface.get_capabilities(&adapter).formats;
            format = formats
                .iter()
                .copied()
                .find(|f| matches!(f, TextureFormat::Bgra8Unorm | TextureFormat::Rgba8Unorm))
                .or_else(|| formats.into_iter().find(|f| !f.is_srgb()))
                .unwrap_or(config.format);
            config.format = format;
            config.present_mode = wgpu::PresentMode::AutoVsync;
            // Configure lazily on acquisition with the real nonzero size.
            config.width = 0;
            Some((surface, config))
        } else {
            None
        };
        let renderer = Renderer::new(&device, format, None, 1, false);
        Ok(Self {
            window,
            dialog: None,
            instance,
            adapter,
            device,
            queue,
            renderer,
            blur: None,
            about: about::Cache::default(),
        })
    }

    /// A second native surface for the same egui context and texture atlas.
    /// Validate before replacing an existing dialog or configuring a swapchain.
    pub fn attach_dialog(&mut self, window: tauri::Window) -> Result<()> {
        let (_, main) = self.window.as_ref().ok_or("Headless GPU has no window")?;
        let surface = self.instance.create_surface(window)?;
        let caps = surface.get_capabilities(&self.adapter);
        if caps.present_modes.is_empty() || !caps.formats.contains(&main.format) {
            return Err(format!(
                "Dialog surface cannot present the shared {:?} format",
                main.format
            )
            .into());
        }
        // Both windows use automatic alpha and vsync. Only their sizes differ,
        // and the first acquisition supplies the dialog's real physical size.
        let config = wgpu::SurfaceConfiguration {
            width: 0,
            height: 0,
            ..main.clone()
        };
        self.dialog = Some((surface, config));
        Ok(())
    }

    /// Release the surface's Tauri handle before destroying the dialog.
    pub fn detach_dialog(&mut self) {
        self.dialog = None;
    }

    /// On a transient timeout retain the pending egui output for the next attempt.
    pub fn acquire(&mut self, size: [u32; 2]) -> Result<Option<wgpu::SurfaceTexture>> {
        Self::acquire_surface(
            &self.device,
            self.window.as_mut(),
            size,
            "Headless GPU has no window",
        )
    }

    pub fn acquire_dialog(&mut self, size: [u32; 2]) -> Result<Option<wgpu::SurfaceTexture>> {
        Self::acquire_surface(
            &self.device,
            self.dialog.as_mut(),
            size,
            "No dialog surface attached",
        )
    }

    fn acquire_surface(
        device: &wgpu::Device,
        target: Option<&mut WindowSurface>,
        size: [u32; 2],
        missing: &'static str,
    ) -> Result<Option<wgpu::SurfaceTexture>> {
        if size.contains(&0) {
            return Ok(None);
        }
        let (surface, config) = target.ok_or(missing)?;
        if [config.width, config.height] != size {
            [config.width, config.height] = size;
            surface.configure(device, config);
        }
        for _ in 0..2 {
            match surface.get_current_texture() {
                Ok(frame) => return Ok(Some(frame)),
                Err(SurfaceError::Timeout) => return Ok(None),
                Err(SurfaceError::Lost | SurfaceError::Outdated) => {
                    surface.configure(device, config)
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(None)
    }

    pub fn present(
        &mut self,
        frame: wgpu::SurfaceTexture,
        size: [u32; 2],
        ctx: &egui::Context,
        output: egui::FullOutput,
    ) {
        self.paint(&frame.texture, size, ctx, output);
        frame.present();
    }

    fn paint(
        &mut self,
        texture: &wgpu::Texture,
        size: [u32; 2],
        ctx: &egui::Context,
        output: egui::FullOutput,
    ) {
        self.paint_with(texture, size, ctx, output, &mut ());
    }

    fn paint_with(
        &mut self,
        texture: &wgpu::Texture,
        size: [u32; 2],
        ctx: &egui::Context,
        output: egui::FullOutput,
        recorder: &mut impl blur::work::Recorder,
    ) {
        let screen = ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: output.pixels_per_point,
        };
        let mut jobs = ctx.tessellate(output.shapes, screen.pixels_per_point);
        for (id, image) in &output.textures_delta.set {
            self.renderer
                .update_texture(&self.device, &self.queue, *id, image);
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.about.prepare(
            &self.device,
            &self.queue,
            &mut encoder,
            &mut self.renderer,
            &mut jobs,
        );
        let preview = ctx.data_mut(|d| d.remove_temp::<usize>(egui::Id::new("glass-material")));
        let filters = if jobs.iter().any(blur::is_backdrop) {
            let dark = ctx.style().visuals.dark_mode;
            let preset = preview.unwrap_or(0);
            let scheme = if preset == 0 {
                miuix::Colors::installed_in(ctx)
            } else {
                None
            };
            let material = blur::GlassMaterial::selected(preset, dark).themed(scheme);
            let overlay = if preset == 0 {
                blur::GlassMaterial::Popup(dark).themed(scheme)
            } else {
                material
            };
            let blur = self
                .blur
                .get_or_insert_with(|| blur::Blur::new(&self.device));
            let scene = blur
                .targets(
                    &self.device,
                    &mut self.renderer,
                    &screen,
                    texture.format(),
                    material,
                )
                .scene
                .clone();
            let config = if preview.is_some() {
                // TopAppBar blurs from the upper edge toward clear content.
                crate::effects::Config {
                    direction: 0,
                    ..Default::default()
                }
            } else {
                crate::effects::Config::get(ctx)
            };
            let captures = blur.prepare(
                &self.device,
                &self.queue,
                &mut self.renderer,
                &mut jobs,
                blur::FrameEffects::new(config, overlay, scheme, dark),
            );
            Some((scene, captures))
        } else {
            if let Some(blur) = &mut self.blur {
                blur.release(&mut self.renderer);
            }
            None
        };
        let mut commands =
            self.renderer
                .update_buffers(&self.device, &self.queue, &mut encoder, &jobs, &screen);
        // Every capture is a prefix of this same vertex/index upload. A later
        // filter sees earlier results and intervening draws, never later text.
        let draw = |encoder: &mut wgpu::CommandEncoder,
                    renderer: &Renderer,
                    view: &wgpu::TextureView,
                    jobs: &[egui::ClippedPrimitive],
                    load: wgpu::LoadOp<wgpu::Color>| {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Miuix"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            renderer.render(&mut pass, jobs, &screen);
        };
        if let Some((scene, captures)) = filters {
            let blur = self.blur.as_ref().expect("prepared blur");
            // Only mesh prefixes in this same frame can be extended. A callback
            // can change the framebuffer or draw outside its declared bounds.
            let mesh_only = !blur.full_region
                && jobs
                    .iter()
                    .all(|j| matches!(&j.primitive, egui::epaint::Primitive::Mesh(_)));
            let count = captures.len();
            let mut rendered = None;
            let mut clips = Vec::new();
            for (i, capture) in captures.into_iter().enumerate() {
                if let Some(start) = capture.isolated_from {
                    rendered = None;
                    // egui-wgpu indexes its shared buffers from the first mesh.
                    // Empty scissors preserve these indices without replaying
                    // the page into the bar's transparent render target.
                    clips.extend(
                        jobs[..start]
                            .iter_mut()
                            .map(|job| std::mem::replace(&mut job.clip_rect, egui::Rect::ZERO)),
                    );
                    draw(
                        &mut encoder,
                        &self.renderer,
                        capture.direct.as_ref().unwrap_or(&scene),
                        &jobs[..capture.index],
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    );
                    for (job, clip) in jobs.iter_mut().zip(clips.drain(..)) {
                        job.clip_rect = clip;
                    }
                    // Later captures and the final render see only the filtered quad.
                    for job in &mut jobs[start..capture.index] {
                        job.clip_rect = egui::Rect::ZERO;
                    }
                } else {
                    // A scrim can refer to an earlier page. Restart in that case.
                    let previous = rendered.filter(|&end| end <= capture.index);
                    recorder.scene(capture.index, previous);
                    if previous != Some(capture.index) {
                        let load = if let Some(end) = previous {
                            clips.extend(jobs[..end].iter_mut().map(|job| {
                                std::mem::replace(&mut job.clip_rect, egui::Rect::ZERO)
                            }));
                            wgpu::LoadOp::Load
                        } else {
                            if mesh_only
                                && i + 1 == count
                                && let Some(area) = blur.scene_clip(&capture)
                            {
                                // The final capture cannot invalidate a later full-scene read.
                                clips.extend(jobs[..capture.index].iter_mut().map(|job| {
                                    let clip = job.clip_rect.intersect(area);
                                    let clip = if clip.is_positive() {
                                        clip
                                    } else {
                                        egui::Rect::ZERO
                                    };
                                    std::mem::replace(&mut job.clip_rect, clip)
                                }));
                            }
                            wgpu::LoadOp::Clear(wgpu::Color::WHITE)
                        };
                        draw(
                            &mut encoder,
                            &self.renderer,
                            &scene,
                            &jobs[..capture.index],
                            load,
                        );
                        for (job, clip) in jobs.iter_mut().zip(clips.drain(..)) {
                            job.clip_rect = clip;
                        }
                    }
                    rendered = mesh_only.then_some(capture.index);
                }
                if capture.direct.is_none() {
                    blur.apply(&mut encoder, &mut jobs, capture, recorder);
                }
            }
        }
        let view = texture.create_view(&Default::default());
        draw(
            &mut encoder,
            &self.renderer,
            &view,
            &jobs,
            wgpu::LoadOp::Clear(wgpu::Color::WHITE),
        );
        commands.push(encoder.finish());
        self.queue.submit(commands);
        for id in output.textures_delta.free {
            self.renderer.free_texture(&id);
        }
    }

    /// Render a frame with a GPU created by new(None), then save unpadded RGBA8.
    pub fn snapshot(
        &mut self,
        path: &Path,
        size: [u32; 2],
        ctx: &egui::Context,
        output: egui::FullOutput,
    ) -> Result<()> {
        let rgba = self.readback(size, ctx, output)?;
        let mut png = png::Encoder::new(BufWriter::new(File::create(path)?), size[0], size[1]);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        let mut writer = png.write_header()?;
        writer.write_image_data(&rgba)?;
        writer.finish()?;
        Ok(())
    }

    fn readback(
        &mut self,
        size: [u32; 2],
        ctx: &egui::Context,
        output: egui::FullOutput,
    ) -> Result<Vec<u8>> {
        if self.window.is_some() {
            return Err("PNG export requires a headless GPU".into());
        }
        let [width, height] = size;
        let limits = self.device.limits();
        if size.contains(&0) || width.max(height) > limits.max_texture_dimension_2d {
            return Err("Invalid PNG dimensions for this device".into());
        }
        let row = 4 * width;
        let pitch = wgpu::util::align_to(row, wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let bytes = u64::from(pitch) * u64::from(height);
        if bytes > limits.max_buffer_size {
            return Err("PNG readback exceeds this device's buffer size".into());
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("PNG target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.paint(&texture, size, ctx, output);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("PNG readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(pitch),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device.poll(wgpu::PollType::Wait)?;
        rx.recv()??;
        let mut rgba = Vec::with_capacity(row as usize * height as usize);
        for line in slice.get_mapped_range().chunks_exact(pitch as usize) {
            rgba.extend_from_slice(&line[..row as usize]);
        }
        buffer.unmap();
        Ok(rgba)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Mesh, Pos2, Rect, TextureId, pos2, vec2};

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn sequential_nav_captures_equal_full_prefix_redraws() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(257., 193.));
        let uv = egui::emath::RectTransform::from_to(
            screen,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        );
        let mut draw = |full, isolated, count| {
            gpu.blur
                .get_or_insert_with(|| blur::Blur::new(&gpu.device))
                .full_region = full;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let p = ctx.layer_painter(egui::LayerId::background());
                    p.rect_filled(screen, 0., Color32::BLUE);
                    for y in [17., 55., 92.].into_iter().take(count) {
                        let area = Rect::from_min_size(pos2(19., y), vec2(193., 66.));
                        let slot = p.add(egui::Shape::Noop);
                        p.rect_filled(area, 0., Color32::from_rgba_unmultiplied(230, 10, 100, 127));
                        if isolated && y == 55. {
                            popup_filter(&p, slot, area, 0.5, 12.);
                        }
                        p.image(NAV_BLUR, area, uv.transform_rect(area), Color32::WHITE);
                    }
                },
            );
            gpu.readback([257, 193], &ctx, output)
        };
        for (isolated, count) in [(false, 1), (false, 3), (true, 3)] {
            assert!(draw(false, isolated, count)? == draw(true, isolated, count)?);
        }
        Ok(())
    }

    #[test]
    fn navigation_fan_handles_asymmetric_notches_and_both_windings() {
        let mut outline = [
            pos2(0., 0.),
            pos2(12., 0.),
            pos2(20., 26.),
            pos2(28., 0.),
            pos2(40., 0.),
            pos2(40., 40.),
            pos2(0., 40.),
            pos2(0., 0.),
        ];
        for _ in 0..2 {
            let mesh = navigation_mesh(&outline, 1., 1.);
            assert!(mesh.is_valid());
            // The bounds center is outside this notch.
            assert!(mesh.vertices[0].pos.y > 26.);
            assert_eq!(mesh.vertices.len(), 15);
            assert_eq!(mesh.indices.len(), 63);
            outline.reverse();
        }
        assert!(navigation_mesh(&outline, 0., 1.).is_empty());
        assert!(navigation_mesh(&outline[..2], 1., 1.).is_empty());
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn navigation_groups_keep_native_pixels_and_clip_concave_edges_at_each_dpi() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        for density in [1., 1.25, 2.] {
            let ctx = egui::Context::default();
            let at = |x, y| pos2(x, y) / density;
            let screen = Rect::from_min_max(Pos2::ZERO, at(257., 161.));
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let output = ctx.run(input, |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                p.rect_filled(screen, 0., Color32::BLACK);
                let outer = p.add(egui::Shape::Noop);
                p.rect_filled(screen, 0., Color32::RED);
                let mut stripes = Mesh::default();
                for x in 48..96 {
                    let x = x as f32;
                    let rect = Rect::from_min_max(at(x, 68.), at(x + 1., 100.));
                    stripes.add_colored_rect(
                        rect,
                        if x as i32 % 2 == 0 {
                            Color32::WHITE
                        } else {
                            Color32::BLACK
                        },
                    );
                }
                p.add(stripes);
                let inner = p.add(egui::Shape::Noop);
                p.rect_filled(screen, 0., Color32::GREEN);
                p.rect_filled(screen, 0., Color32::BLUE);
                nav_filter(
                    &p,
                    inner,
                    &[at(160., 96.), at(230., 96.), at(230., 128.), at(160., 128.)],
                    0.5,
                );
                nav_filter(
                    &p,
                    outer,
                    &[
                        at(16.5, 16.),
                        at(80., 16.),
                        at(112., 56.),
                        at(144., 16.),
                        at(208., 16.),
                        at(208., 144.),
                        at(16.5, 144.),
                    ],
                    1.,
                );
                // Independent sibling with reversed winding. The last group
                // is fully hidden and must not leak its unmasked source.
                let sibling = p.add(egui::Shape::Noop);
                p.rect_filled(screen, 0., Color32::GREEN);
                nav_filter(
                    &p,
                    sibling,
                    &[at(220., 20.), at(220., 72.), at(246., 72.), at(246., 20.)],
                    1.,
                );
                let hidden = p.add(egui::Shape::Noop);
                p.rect_filled(screen, 0., Color32::WHITE);
                nav_filter(&p, hidden, &[at(0., 0.), at(200., 0.), at(200., 150.)], 0.);
                p.rect_filled(
                    Rect::from_min_max(at(35., 110.), at(45., 130.)),
                    0.,
                    Color32::GREEN,
                );
            });
            assert_eq!(output.pixels_per_point, density);
            let bytes = gpu.readback([257, 161], &ctx, output)?;
            let pixel = |x: usize, y: usize| {
                let i = (y * 257 + x) * 4;
                &bytes[i..i + 4]
            };
            for x in 48..96 {
                let color = if x % 2 == 0 {
                    Color32::WHITE
                } else {
                    Color32::BLACK
                };
                assert_eq!(pixel(x, 80), color.to_array(), "stripe {x} at {density}x");
            }
            assert_eq!(pixel(15, 80), Color32::BLACK.to_array());
            assert!(
                (125..=130).contains(&pixel(16, 80)[0]),
                "edge at {density}x: {:?}",
                pixel(16, 80)
            );
            assert_eq!(pixel(17, 80), Color32::RED.to_array());
            assert_eq!(pixel(112, 44), Color32::BLACK.to_array());
            assert_eq!(pixel(112, 65), Color32::RED.to_array());
            let blended = pixel(180, 110);
            assert!(blended[0].abs_diff(127) <= 1 && blended[2].abs_diff(128) <= 1);
            assert_eq!(blended[1], 0);
            assert_eq!(pixel(215, 110), Color32::BLACK.to_array());
            assert_eq!(pixel(233, 45), Color32::GREEN.to_array());
            assert_eq!(pixel(40, 120), Color32::GREEN.to_array());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn navigation_groups_capture_their_own_backdrops_before_compositing() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(256., 96.));
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                p.rect_filled(screen, 0., Color32::RED);
                for (x, color) in [(0., Color32::BLACK), (128., Color32::WHITE)] {
                    let slot = p.add(egui::Shape::Noop);
                    p.rect_filled(screen, 0., color);
                    p.image(
                        TextureId::User(u64::MAX - 1),
                        screen,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                    nav_filter(
                        &p,
                        slot,
                        &[
                            pos2(x, 0.),
                            pos2(x + 128., 0.),
                            pos2(x + 128., 96.),
                            pos2(x, 96.),
                        ],
                        1.,
                    );
                }
            },
        );
        let bytes = gpu.readback([256, 96], &ctx, output)?;
        for (x, expected) in [(64, 102), (192, 253)] {
            let i = (48 * 256 + x) * 4;
            let pixel = &bytes[i..i + 4];
            assert!(pixel[0].abs_diff(expected) <= 1, "group {x}: {pixel:?}");
            assert_eq!(&pixel[..3], &[pixel[0]; 3]);
            assert_eq!(pixel[3], 255);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn dialog_glass_captures_the_page_before_its_own_scrim() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        ctx.style_mut(|style| style.animation_time = 0.);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(320., 240.));
        let mut open = true;
        let mut render = |dim, mut nested| -> Result<Vec<u8>> {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    ctx.layer_painter(egui::LayerId::background()).rect_filled(
                        screen,
                        0.,
                        Color32::from_rgb(80, 147, 212),
                    );
                    miuix::GlassDialog::new("")
                        .id(egui::Id::new("parent"))
                        .large_screen(true)
                        .max_width(160.)
                        .surface_alpha(1.)
                        .stroke(false)
                        .enable_window_dim(dim)
                        .dim_color(Color32::from_black_alpha(180))
                        .backdrop_texture(OVERLAY_GLASS)
                        .before_scrim(dialog_capture)
                        .show(ctx, &mut open, |ui| {
                            ui.allocate_space(vec2(100., 56.));
                        });
                    miuix::GlassDialog::new("")
                        .id(egui::Id::new("nested"))
                        .large_screen(true)
                        .max_width(140.)
                        .surface_alpha(1.)
                        .stroke(false)
                        .backdrop_texture(OVERLAY_GLASS)
                        .before_scrim(dialog_capture)
                        .show(ctx, &mut nested, |ui| {
                            ui.allocate_space(vec2(80., 40.));
                        });
                },
            );
            gpu.readback([320, 240], &ctx, output)
        };
        // The first pass sizes the modal.
        render(false, false)?;
        let clear = render(false, false)?;
        let dim = render(true, false)?;
        render(true, true)?;
        let nested = render(true, true)?;
        let center = (120 * 320 + 160) * 4;
        assert!(dim[0] < clear[0] / 2, "the page must be dimmed");
        assert_ne!(clear[center], clear[0], "the panel must sample glass");
        assert_eq!(&clear[center..center + 4], &dim[center..center + 4]);
        assert_eq!(&clear[center..center + 4], &nested[center..center + 4]);
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn fading_bar_isolated_from_page_and_nav_ignores_demo_adjustments() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(200., 160.));
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                ctx.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new("blur-configuration"),
                        crate::effects::Config {
                            radius: 0.,
                            brightness: 1.,
                            ..Default::default()
                        },
                    )
                });
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let p = ui.painter();
                        p.rect_filled(
                            Rect::from_min_size(Pos2::ZERO, vec2(100., 160.)),
                            0.,
                            Color32::BLACK,
                        );
                        let slot = p.add(egui::Shape::Noop);
                        let bar = Rect::from_min_max(pos2(120., 20.), pos2(180., 80.));
                        p.rect_filled(bar, 0., Color32::RED);
                        bar_filter(ui, slot, bar, 0.5);
                        let nav = Rect::from_min_max(pos2(100., 125.), pos2(170., 145.));
                        let uv = egui::emath::RectTransform::from_to(
                            screen,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        )
                        .transform_rect(nav);
                        p.image(NAV_BLUR, nav, uv, Color32::WHITE);
                    });
            },
        );
        let bytes = gpu.readback([200, 160], &ctx, output)?;
        let pixel = |x: usize, y: usize| {
            let i = (y * 200 + x) * 4;
            &bytes[i..i + 4]
        };
        // The high-contrast background edge is inside the bar's blur halo.
        assert_eq!(pixel(99, 50), Color32::BLACK.to_array());
        assert_eq!(pixel(100, 50), Color32::WHITE.to_array());
        let red = pixel(150, 50);
        assert_eq!(red[0], 255);
        assert!((126..=129).contains(&red[1]));
        assert!(pixel(117, 50)[1] < 250, "expected a blurred red edge");
        // At the left edge of the navigation blur, the black pixels beyond
        // its bounds still contribute. The demo's white tint must not apply.
        let gray = pixel(100, 135);
        assert!((125..=140).contains(&gray[0]));
        assert_eq!(&gray[..3], &[gray[0]; 3]);
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn nested_bar_and_end_action_apply_their_own_coverage_once() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(256., 160.));
        for radius in [0., 9.] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let p = ctx.layer_painter(egui::LayerId::background());
                    p.rect_filled(screen, 0., Color32::WHITE);
                    let bar = p.add(egui::Shape::Noop);
                    let left = Rect::from_min_max(pos2(16., 32.), pos2(112., 128.));
                    let right = left.translate(vec2(128., 0.));
                    p.rect_filled(left, 0., Color32::RED);
                    let button = p.add(egui::Shape::Noop);
                    p.rect_filled(right, 0., Color32::BLUE);
                    // The two adjacent final quads can be batched together by egui.
                    popup_filter(&p, button, right, 0.5, radius);
                    popup_filter(&p, bar, left.union(right), 0.5, radius);
                },
            );
            let pixels = gpu.readback([256, 160], &ctx, output)?;
            for (x, expected) in [(64, [255, 128, 128]), (192, [191, 191, 255])] {
                let i = (80 * 256 + x) * 4;
                let rgb = &pixels[i..i + 3];
                assert!(
                    rgb.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2),
                    "x={x}, radius={radius}, {rgb:?}, expected {expected:?}"
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn popup_filter_keeps_physical_blur_and_applies_opacity_to_the_group() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let mut render = |density: f32| -> Result<Vec<u8>> {
            let ctx = egui::Context::default();
            let rect =
                |x0, y0, x1, y1| Rect::from_min_max(pos2(x0, y0) / density, pos2(x1, y1) / density);
            let screen = rect(0., 0., 320., 256.);
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let output = ctx.run(input, |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                p.rect_filled(rect(0., 0., 80., 256.), 0., Color32::BLACK);
                let panel = rect(120., 48., 280., 208.);
                let slot = p.add(egui::Shape::Noop);
                p.rect_filled(panel, 0., Color32::GREEN);
                p.rect_filled(panel, 0., Color32::RED);
                popup_filter(&p, slot, panel, 0.5, 50.);
                // A later layer must stay sharp, and a hidden layer disappears.
                p.rect_filled(rect(150., 80., 160., 90.), 0., Color32::BLUE);
                let hidden = p.add(egui::Shape::Noop);
                p.rect_filled(panel, 0., Color32::BLACK);
                popup_filter(&p, hidden, panel, 0., 50.);
            });
            assert_eq!(output.pixels_per_point, density);
            gpu.readback([320, 256], &ctx, output)
        };
        let low = render(1.)?;
        let high = render(2.)?;
        for bytes in [&low, &high] {
            let pixel = |x: usize, y: usize| {
                let i = (y * 320 + x) * 4;
                &bytes[i..i + 4]
            };
            // Skiko converts a 50 px radius to 29.3675 px sigma. At 19.5 px
            // outside the edge, the Gaussian covers ~25% of a half-opaque panel.
            assert!((220..=226).contains(&pixel(100, 128)[1]));
            assert!(pixel(79, 128)[1] < 5 && pixel(80, 128)[1] > 240);
            assert_eq!(pixel(155, 85), Color32::BLUE.to_array());
            let center = pixel(200, 128);
            assert_eq!(center[0], 255);
            assert!((126..=129).contains(&center[1]));
            assert_eq!(center[1], center[2]);
        }
        for x in 80..280 {
            let i = (128 * 320 + x) * 4 + 1;
            assert!(low[i].abs_diff(high[i]) <= 2, "DPI drift at pixel {x}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn blur_layers_keep_color_order_gradient_and_foreground_edges() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        // Moving the same mesh on the next frame must update its source UVs
        // and the local gradient without changing the strength of other layers.
        for offset in [0_usize, 24] {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(301., 201.));
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let painter = ctx.layer_painter(egui::LayerId::background());
                    let area = |left, top, right, bottom| {
                        Rect::from_min_max(pos2(left, top), pos2(right, bottom))
                    };
                    let effect = |mode: u64, rect| {
                        if mode == 3 {
                            // The demo intentionally reverses the default glass
                            // band. Each rectangle has its own local ramp.
                            crate::effects::Preview {
                                config: crate::effects::Config::default(),
                                blend: 0,
                                dark: false,
                                texture: TextureId::User(u64::MAX - mode),
                            }
                            .begin(&painter, rect);
                        }
                        let uv = egui::emath::RectTransform::from_to(screen, area(0., 0., 1., 1.))
                            .transform_rect(rect);
                        painter.image(TextureId::User(u64::MAX - mode), rect, uv, Color32::WHITE);
                    };
                    painter.rect_filled(area(0., 0., 50., 201.), 0., Color32::BLACK);
                    effect(2, area(10., 20., 90., 140.));

                    // Deliberately draw this edge after the texture blur marker.
                    let y = 20. + offset as f32;
                    painter.rect_filled(area(100., 0., 150., 201.), 0., Color32::BLACK);
                    effect(3, area(110., y, 190., y + 120.));
                    // Same material, separate rectangle: the ramp restarts.
                    effect(3, area(110., y + 124., 190., y + 156.));

                    painter.rect_filled(area(180., 0., 200., 201.), 0., Color32::RED);
                    painter.rect_filled(area(200., 0., 250., 201.), 0., Color32::BLACK);
                    effect(4, area(200., 20., 290., 140.));
                    painter.rect_filled(area(243., 90., 257., 104.), 0., Color32::GREEN);
                    effect(1, area(10., 160., 90., 190.));
                },
            );
            let bytes = gpu.readback([301, 201], &ctx, output)?;
            let pixel = |x: usize, y: usize| {
                let i = (y * 301 + x) * 4;
                &bytes[i..i + 4]
            };
            assert_eq!(pixel(12, 80), Color32::BLACK.to_array());
            assert_eq!(pixel(88, 80), Color32::WHITE.to_array());
            let raw = pixel(45, 80)[0];
            assert!((55..=100).contains(&raw));
            assert_eq!(pixel(45, 80)[1], raw);
            assert_eq!(pixel(45, 80)[2], raw);
            let sharp = pixel(145, 21 + offset)[0];
            let middle = pixel(145, 80 + offset)[0];
            let bottom = pixel(145, 137 + offset)[0];
            assert!(sharp < 3 && sharp < middle && middle < bottom);
            assert!(bottom.abs_diff(raw) < 6);
            assert!(pixel(145, 145 + offset)[0] < 3);
            assert!(pixel(145, 174 + offset)[0] > 40);
            assert_eq!(pixel(199, 80), Color32::RED.to_array());
            assert_eq!(pixel(200, 80), Color32::BLACK.to_array());
            assert!(pixel(245, 80)[0].abs_diff(raw) < 3);
            assert_eq!(pixel(250, 97), Color32::GREEN.to_array());
            assert_eq!(pixel(12, 175)[0], 102);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn glass_presets_apply_per_frame_and_overlays_recapture_the_page() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(96., 64.));
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        // Each mode's result on black, from the ordered GlassMaterials.kt blends.
        for (preset, expected) in [
            (1, 102u8),
            (2, 24),
            (3, 153),
            (4, 37),
            (5, 179),
            (6, 0),
            (0, 102),
        ] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ctx| {
                    if preset != 0 {
                        glass_preview(ctx, preset);
                    }
                    let p = ctx.layer_painter(egui::LayerId::background());
                    p.rect_filled(rect, 0., Color32::WHITE);
                    p.image(TextureId::User(u64::MAX - 1), rect, uv, Color32::WHITE);
                    // Black painted over the first capture must appear in the second.
                    p.rect_filled(rect, 0., Color32::BLACK);
                    p.image(OVERLAY_GLASS, rect, uv, Color32::WHITE);
                },
            );
            let bytes = gpu.readback([96, 64], &ctx, output)?;
            let center = (32 * 96 + 48) * 4;
            let pixel = &bytes[center..center + 4];
            let expected = if preset == 0 { 153 } else { expected };
            assert!(
                pixel[0].abs_diff(expected) <= 1,
                "preset {preset}: {pixel:?}"
            );
            assert_eq!(pixel[0], pixel[1]);
            assert_eq!(pixel[1], pixel[2]);
            assert_eq!(pixel[3], 255);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn glass_filters_only_its_backdrop() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        for (dark, width, glass) in [(false, 200, true), (true, 201, true), (true, 201, false)] {
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(width as f32, 80.));
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                p.rect_filled(
                    Rect::from_min_max(Pos2::ZERO, pos2(100., 80.)),
                    0.,
                    Color32::BLACK,
                );
                if glass {
                    let mut mesh = Mesh::with_texture(TextureId::User(u64::MAX - 1));
                    let rect = screen.shrink(10.);
                    mesh.add_rect_with_uv(
                        rect,
                        egui::emath::RectTransform::from_to(
                            screen,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        )
                        .transform_rect(rect),
                        Color32::WHITE,
                    );
                    p.add(mesh);
                }
                p.rect_filled(
                    Rect::from_min_max(pos2(95., 45.), pos2(105., 55.)),
                    0.,
                    Color32::GREEN,
                );
            });
            let bytes = gpu.readback([width, 80], &ctx, output)?;
            let pixel = |x: usize, y: usize| {
                let i = (y * width as usize + x) * 4;
                &bytes[i..i + 4]
            };
            assert_eq!(pixel(99, 5), Color32::BLACK.to_array());
            assert_eq!(pixel(100, 5), Color32::WHITE.to_array());
            assert_eq!(pixel(100, 50), Color32::GREEN.to_array());
            if glass {
                assert_eq!(pixel(40, 30)[0], if dark { 24 } else { 102 });
                assert!(pixel(40, 30)[0] < pixel(95, 30)[0]);
                assert!(pixel(95, 30)[0] < pixel(105, 30)[0]);
                assert!(pixel(105, 30)[0] < pixel(160, 30)[0]);
            } else {
                assert_eq!(pixel(99, 30), Color32::BLACK.to_array());
                assert_eq!(pixel(100, 30), Color32::WHITE.to_array());
            }
        }
        Ok(())
    }
}
