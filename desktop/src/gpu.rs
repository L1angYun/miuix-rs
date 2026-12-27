// SPDX-License-Identifier: GPL-3.0-only

//! Shared egui render pass for the native Tauri window and headless PNGs.

use std::{fs::File, io::BufWriter, path::Path, sync::mpsc};

use egui_wgpu::{Renderer, ScreenDescriptor};
use wgpu::{SurfaceError, TextureFormat};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Gpu {
    window: Option<(wgpu::Surface<'static>, wgpu::SurfaceConfiguration)>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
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
            device,
            queue,
            renderer,
        })
    }

    /// Acquire before running egui so a skipped frame never loses texture deltas.
    pub fn acquire(&mut self, size: [u32; 2]) -> Result<Option<wgpu::SurfaceTexture>> {
        if size.contains(&0) {
            return Ok(None);
        }
        let (surface, config) = self.window.as_mut().ok_or("Headless GPU has no window")?;
        if [config.width, config.height] != size {
            [config.width, config.height] = size;
            surface.configure(&self.device, config);
        }
        for _ in 0..2 {
            match surface.get_current_texture() {
                Ok(frame) => return Ok(Some(frame)),
                Err(SurfaceError::Timeout) => return Ok(None),
                Err(SurfaceError::Lost | SurfaceError::Outdated) => {
                    surface.configure(&self.device, config)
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
        let screen = ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: output.pixels_per_point,
        };
        let jobs = ctx.tessellate(output.shapes, screen.pixels_per_point);
        for (id, image) in &output.textures_delta.set {
            self.renderer
                .update_texture(&self.device, &self.queue, *id, image);
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut commands =
            self.renderer
                .update_buffers(&self.device, &self.queue, &mut encoder, &jobs, &screen);
        {
            let view = texture.create_view(&Default::default());
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Miuix"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            self.renderer.render(&mut pass, &jobs, &screen);
        }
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
        let mut png = png::Encoder::new(BufWriter::new(File::create(path)?), width, height);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        let mut writer = png.write_header()?;
        writer.write_image_data(&rgba)?;
        writer.finish()?;
        Ok(())
    }
}
