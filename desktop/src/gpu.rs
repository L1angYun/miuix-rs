// SPDX-License-Identifier: GPL-3.0-only

//! Shared egui render pass for native Tauri windows and headless PNGs.

#[cfg(any(feature = "demo", test))]
use std::sync::mpsc;
#[cfg(feature = "demo")]
use std::{fs::File, io::BufWriter, path::Path};

use egui_wgpu::{Renderer, ScreenDescriptor};
use wgpu::{SurfaceError, TextureFormat};

#[cfg(feature = "demo")]
pub(crate) mod about;
#[cfg(feature = "demo")]
pub(crate) mod benchmark;
#[path = "blur.rs"]
mod blur;
mod capabilities;
mod font_atlas;
mod squircle;
pub use squircle::paint_squircle_src_over;
#[cfg(all(test, feature = "demo"))]
pub(crate) mod pressure;
#[cfg(feature = "demo")]
pub(crate) mod surface_timing;
pub use blur::search_fade::{begin_search_fade, end_search_fade};
#[cfg(feature = "demo")]
pub(crate) use blur::{Config, Preview};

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

pub fn dialog_backdrop(painter: &egui::Painter, scrim: egui::Color32) {
    painter.add(marker(
        painter.ctx().screen_rect(),
        blur::Boundary::BeforeScrim(scrim),
    ));
}

#[cfg(test)]
fn dialog_capture(ui: &egui::Ui) {
    // Raw page capture for callers of GlassDialog::before_scrim.
    dialog_backdrop(ui.painter(), egui::Color32::TRANSPARENT);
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
    // Scissor and vertices are in layer coordinates. The renderer clamps the
    // final clip to the target after egui applies the layer transform.
    let clip = painter.clip_rect();
    let mesh = navigation_mesh(outline, opacity, painter.pixels_per_point());
    let bounds = mesh.calc_bounds();
    if !clip.is_positive() || !painter.is_visible() || mesh.is_empty() || !bounds.intersects(clip) {
        clear_group(painter, slot);
        return;
    }
    // Both callbacks use the same clip. A callback at the end prevents egui
    // from batching the masks of two groups that end at the same position.
    let mut layer = painter.ctx().layer_painter(painter.layer_id());
    layer.set_clip_rect(clip);
    layer.set(slot, marker(bounds, blur::Boundary::NavStart));
    layer.add(marker(
        bounds,
        blur::Boundary::NavEnd(std::sync::Arc::new(mesh), bounds),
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

// The fan stores a center followed by inner/outer feather pairs. Move the
// edge midpoints with the layer, keeping the one-device-pixel AA width.
fn move_navigation_mesh(mesh: &mut egui::Mesh, from: egui::Rect, to: egui::Rect) {
    let Some((center, ring)) = mesh.vertices.split_first_mut() else {
        return;
    };
    let transform = egui::emath::RectTransform::from_to(from, to);
    center.pos = transform * center.pos;
    for pair in ring.as_chunks_mut::<2>().0 {
        let half = (pair[1].pos - pair[0].pos) * 0.5;
        let edge = transform * (pair[0].pos + half);
        pair[0].pos = edge - half;
        pair[1].pos = edge + half;
    }
}

/// Render just this bar into a transparent layer. The surrounding page must
/// remain sharp through the transparent corners and beyond the moving shadow.
pub fn bar_filter(ui: &egui::Ui, slot: egui::layers::ShapeIdx, bar: egui::Rect, opacity: f32) {
    let radius_px = (1. - opacity) * 18. * ui.pixels_per_point();
    isolated_filter(ui.painter(), slot, bar, opacity, isolated_sigma(radius_px));
}

/// GlassNavigationBarLayout applies BlurEffect in the action's layer,
/// then scales the layer. Our isolated pass receives already scaled shapes.
pub fn trailing_action_filter(
    ui: &egui::Ui,
    slot: egui::layers::ShapeIdx,
    rect: egui::Rect,
    progress: f32,
) {
    let radius = (1. - progress) * 18. * ui.pixels_per_point();
    let sigma = if radius > 0.5 {
        isolated_sigma(radius) * progress
    } else {
        0.
    };
    isolated_filter(ui.painter(), slot, rect, progress, sigma);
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
    // The source blur goes up to 50 px before the transform. During
    // dismissal the enlarged anchor can cover several times that width.
    let radius = if radius_px.is_finite() && radius_px > 0.5 {
        radius_px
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
    isolated_filter(&group, slot, rect, opacity, isolated_sigma(radius));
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
    sigma_px: f32,
) {
    if opacity <= 0. {
        // A transparent image can be culled before the renderer encounters
        // the end marker. Remove this group directly at the hidden endpoint.
        clear_group(painter, slot);
        return;
    }
    let screen = painter.ctx().screen_rect();
    // Reserve the shadow and three physical standard deviations on each side.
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
#[cfg(any(feature = "demo", test))]
pub fn glass_preview(ctx: &egui::Context, index: usize) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("glass-material"), index));
}

type WindowSurface = (wgpu::Surface<'static>, wgpu::SurfaceConfiguration);

// FullOutput::append replaces shapes but accumulates texture deltas. A mask
// created and retired between submissions may no longer have a consumer.
// Keep the final draw's textures even when their handles have just dropped.
pub(crate) fn prune_retired_uploads(
    delta: &mut egui::TexturesDelta,
    jobs: &[egui::ClippedPrimitive],
) {
    use egui::{TextureId, epaint::Primitive};

    font_atlas::prune(delta);
    if delta.set.is_empty() || delta.free.is_empty() {
        return;
    }
    // New managed IDs normally follow the old icons being freed on scroll.
    // Avoid building a set or scanning meshes in that common case.
    let managed_id = |id: &TextureId| match id {
        TextureId::Managed(n) if *n != 0 => Some(*n),
        _ => None,
    };
    let Some(last) = delta.free.iter().filter_map(managed_id).max() else {
        return;
    };
    if !delta
        .set
        .iter()
        .any(|(id, _)| managed_id(id).is_some_and(|n| n <= last))
    {
        return;
    }
    let mut retired: std::collections::HashSet<_> =
        delta.free.iter().filter_map(managed_id).collect();
    for job in jobs {
        if let Primitive::Mesh(mesh) = &job.primitive
            && let TextureId::Managed(n) = mesh.texture_id
        {
            retired.remove(&n);
            if retired.is_empty() {
                return;
            }
        }
    }
    delta
        .set
        .retain(|(id, _)| managed_id(id).is_none_or(|n| !retired.contains(&n)));
}

// Headless exports are sequential. Retain only the last successfully
// unmapped pair, even when one replay traverses many viewport sizes.
#[cfg(any(feature = "demo", test))]
struct PngTargets {
    texture: wgpu::Texture,
    buffer: wgpu::Buffer,
}

pub struct Gpu {
    #[cfg(feature = "demo")]
    pub(crate) surface_timing: Option<Box<surface_timing::Stream>>,
    window: Option<WindowSurface>,
    dialog: Option<WindowSurface>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    pub(crate) generation: std::sync::Arc<miuix::RenderDevice>,
    shaders: std::sync::Arc<crate::shader::Target>,
    blur: Option<blur::Blur>,
    #[cfg(feature = "demo")]
    about: about::Cache,
    #[cfg(any(feature = "demo", test))]
    png_targets: Option<Box<PngTargets>>,
    // Drained before presentation. Keep only CPU storage across frames.
    captures: Vec<blur::Capture>,
    clips: SceneClips,
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // A replay or another renderer can still hold a registration token
        // after the backend has gone away, even without a loss callback.
        self.generation.invalidate();
    }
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
        let generation = miuix::RenderDevice::new(capabilities::probe(
            &adapter,
            &device,
            format,
            window.is_some(),
        ));
        // The backend callback can arrive after a new renderer has been
        // registered with the same context. Retire only its own generation.
        let owner = std::sync::Arc::downgrade(&generation);
        device.set_device_lost_callback(move |_, _| {
            if let Some(generation) = owner.upgrade() {
                generation.invalidate();
            }
        });
        let renderer = Renderer::new(&device, format, None, 1, false);
        Ok(Self {
            shaders: crate::shader::Target::new(&device, &queue, format, &generation),
            generation,
            #[cfg(feature = "demo")]
            surface_timing: None,
            window,
            dialog: None,
            instance,
            adapter,
            device,
            queue,
            renderer,
            blur: None,
            #[cfg(feature = "demo")]
            about: about::Cache::default(),
            #[cfg(any(feature = "demo", test))]
            png_targets: None,
            captures: Vec::new(),
            clips: SceneClips::default(),
        })
    }

    fn capabilities(&mut self) -> Result<miuix::RenderCapabilities> {
        if let Some(caps) = self.generation.capabilities() {
            return Ok(caps);
        }
        // Drop the device-bound caches on the host thread. The backend's
        // loss callback only marks the generation as retired.
        #[cfg(any(feature = "demo", test))]
        {
            self.png_targets = None;
        }
        self.captures.clear();
        self.shaders.release();
        if let Some(mut blur) = self.blur.take() {
            blur.release(&mut self.renderer);
        }
        #[cfg(feature = "demo")]
        self.about.release(&mut self.renderer);
        Err("Graphics device lost".into())
    }

    pub(crate) fn install(&self, ctx: &egui::Context) {
        self.generation.install(ctx);
        self.shaders.install(ctx);
    }

    /// Create an egui context registered with this renderer's device generation.
    #[cfg(any(test, feature = "demo"))]
    pub fn context(&self) -> egui::Context {
        let ctx = egui::Context::default();
        self.install(&ctx);
        // The demo installs these in Gallery::new. A runtime-only host has
        // no gallery and still needs isolated popup layers on both surfaces.
        #[cfg(not(feature = "demo"))]
        {
            miuix::set_popup_filter(&ctx, nav_filter);
            miuix::set_glass_popup_filter(&ctx, popup_filter);
        }
        ctx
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

    // These attachments contain only intermediate pixels. Pending egui
    // output still has markers, resolved to fresh native IDs at submission.
    pub(crate) fn release_blur_targets(&mut self) {
        if let Some(blur) = &mut self.blur {
            blur.release(&mut self.renderer);
        }
    }

    /// On a transient timeout retain the pending egui output for the next attempt.
    pub fn acquire(&mut self, size: [u32; 2]) -> Result<Option<wgpu::SurfaceTexture>> {
        self.acquire_native(size, false)
    }

    pub fn acquire_dialog(&mut self, size: [u32; 2]) -> Result<Option<wgpu::SurfaceTexture>> {
        self.acquire_native(size, true)
    }

    fn acquire_native(
        &mut self,
        size: [u32; 2],
        dialog: bool,
    ) -> Result<Option<wgpu::SurfaceTexture>> {
        // A zero-sized window remains suspended. Reject oversized surfaces
        // before mutating their configuration or allocating any textures.
        let caps = self.capabilities()?;
        if !size.contains(&0) && !caps.texture_fits(size) {
            return Err("Window dimensions exceed this device's texture limit".into());
        }
        let (surface, missing) = if dialog {
            (self.dialog.as_mut(), "No dialog surface attached")
        } else {
            (self.window.as_mut(), "Headless GPU has no window")
        };
        #[cfg(feature = "demo")]
        let started = self
            .surface_timing
            .as_ref()
            .map(|_| std::time::Instant::now());
        let frame = Self::acquire_surface(&self.device, surface, size, missing)?;
        self.capabilities()?;
        #[cfg(feature = "demo")]
        if let (Some(stream), Some(start)) = (&mut self.surface_timing, started) {
            stream.acquired(
                size,
                dialog,
                [start, std::time::Instant::now()],
                frame.is_some(),
            );
        }
        Ok(frame)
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
    ) -> Result<()> {
        #[cfg(feature = "demo")]
        let timing = self.surface_timing.is_some();
        #[cfg(feature = "demo")]
        let paint = timing.then(std::time::Instant::now);
        self.paint(&frame.texture, size, ctx, output);
        // Loss can occur between acquisition and submission (including
        // shader compilation). Do not present a skipped draw or count it.
        self.capabilities()?;
        #[cfg(feature = "demo")]
        let submit = timing.then(std::time::Instant::now);
        frame.present();
        self.capabilities()?;
        #[cfg(feature = "demo")]
        if let (Some(stream), Some(start), Some(submitted)) =
            (&mut self.surface_timing, paint, submit)
        {
            stream.presented([start, submitted, std::time::Instant::now()]);
        }
        Ok(())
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
        self.submit(
            texture,
            size,
            ctx,
            output,
            recorder,
            #[cfg(any(feature = "demo", test))]
            None,
        );
    }

    fn submit(
        &mut self,
        texture: &wgpu::Texture,
        size: [u32; 2],
        ctx: &egui::Context,
        output: egui::FullOutput,
        recorder: &mut impl blur::work::Recorder,
        #[cfg(any(feature = "demo", test))] readback: Option<wgpu::TexelCopyBufferInfo<'_>>,
    ) {
        use blur::work::SubmitStep;

        let Some(capabilities) = self.generation.capabilities() else {
            return;
        };
        let screen = ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: output.pixels_per_point,
        };
        recorder.mark(SubmitStep::Tessellate);
        let mut jobs = ctx.tessellate(output.shapes, screen.pixels_per_point);
        recorder.mark(SubmitStep::Encode);
        let mut textures = output.textures_delta;
        prune_retired_uploads(&mut textures, &jobs);
        for (id, mut image) in textures.set {
            font_atlas::reuse(&self.renderer, id, &mut image);
            self.renderer
                .update_texture(&self.device, &self.queue, id, &image);
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        #[cfg(feature = "demo")]
        self.about.prepare(
            &self.device,
            &self.queue,
            &mut encoder,
            &mut self.renderer,
            &mut jobs,
        );
        #[cfg(any(feature = "demo", test))]
        let preview = ctx.data_mut(|d| d.remove_temp::<usize>(egui::Id::new("glass-material")));
        let filters = if capabilities::prepare_backdrop(capabilities, size, &mut jobs) {
            let dark = ctx.style().visuals.dark_mode;
            #[cfg(any(feature = "demo", test))]
            let preset = preview.unwrap_or(0);
            #[cfg(not(any(feature = "demo", test)))]
            let preset = 0;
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
            #[cfg(any(feature = "demo", test))]
            let config = if preview.is_some() {
                // TopAppBar blurs from the upper edge toward clear content.
                blur::Config {
                    direction: 0,
                    ..Default::default()
                }
            } else {
                blur::Config::get(ctx)
            };
            #[cfg(not(any(feature = "demo", test)))]
            let config = blur::Config::default();
            blur.prepare(
                &self.device,
                &self.queue,
                &mut self.renderer,
                &mut jobs,
                blur::FrameEffects::new(config, overlay, scheme, dark),
                &mut self.captures,
            );
            Some(scene)
        } else {
            self.release_blur_targets();
            None
        };
        let commands =
            self.renderer
                .update_buffers(&self.device, &self.queue, &mut encoder, &jobs, &screen);
        recorder.upload(&jobs);
        // Every capture is a prefix of this same vertex/index upload. A later
        // filter sees earlier results and intervening draws, never later text.
        let draw = |encoder: &mut wgpu::CommandEncoder,
                    renderer: &Renderer,
                    view: &wgpu::TextureView,
                    jobs: &[egui::ClippedPrimitive],
                    load: wgpu::LoadOp<wgpu::Color>,
                    fade: Option<&blur::search_fade::Resolve>| {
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
            if let Some(fade) = fade {
                fade.paint(&mut pass);
            }
            renderer.render(&mut pass, jobs, &screen);
        };
        let mut resolve = None;
        if let Some(scene) = filters {
            let blur = self.blur.as_mut().expect("prepared blur");
            resolve = blur.resolve_search(
                &self.generation,
                &self.device,
                &self.queue,
                &mut self.captures,
            );
            // Only mesh prefixes in this same frame can be extended. A callback
            // can change the framebuffer or draw outside its declared bounds.
            let mesh_only = !blur.full_region
                && jobs
                    .iter()
                    .all(|j| matches!(&j.primitive, egui::epaint::Primitive::Mesh(_)));
            let count = self.captures.len();
            let mut rendered = None;
            let clips = &mut self.clips;
            for (i, capture) in self.captures.drain(..).enumerate() {
                if let Some(start) = capture.isolated_from {
                    rendered = None;
                    // egui-wgpu indexes its shared buffers from the first mesh.
                    // Empty scissors preserve these indices without replaying
                    // the page into the bar's transparent render target.
                    clips.hide_prefix(&mut jobs, start);
                    draw(
                        &mut encoder,
                        &self.renderer,
                        capture.direct.as_ref().unwrap_or(&scene),
                        &jobs[..capture.index],
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        None,
                    );
                    // Later captures and the final render see only the filtered quad.
                    for job in &mut jobs[start..capture.index] {
                        job.clip_rect = egui::Rect::ZERO;
                    }
                } else {
                    // A scrim can refer to an earlier page. Restart in that case.
                    let previous = rendered.filter(|&end| end <= capture.index);
                    recorder.scene(capture.index, previous);
                    // Only the last read can leave the rest of the scene stale.
                    // The area includes the reduction's padded input, not just the bar.
                    let area = if mesh_only && i + 1 == count {
                        blur.scene_clip(&capture)
                    } else {
                        None
                    };
                    if clips.prepare_scene(
                        &mut jobs,
                        capture.index,
                        previous,
                        area,
                        screen.pixels_per_point,
                    ) {
                        let load = if previous.is_some() {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color::WHITE)
                        };
                        draw(
                            &mut encoder,
                            &self.renderer,
                            &scene,
                            &jobs[..capture.index],
                            load,
                            None,
                        );
                    }
                    rendered = mesh_only.then_some(capture.index);
                }
                if capture.direct.is_none() {
                    blur.apply(&mut encoder, capture, recorder);
                }
            }
            clips.hide_prefix(&mut jobs, 0);
            if let Some(fade) = &resolve {
                recorder.draw(blur::work::Filter::Screen, size);
                for job in &mut jobs[..fade.end] {
                    job.clip_rect = egui::Rect::ZERO;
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
            resolve.as_ref(),
        );
        #[cfg(any(feature = "demo", test))]
        if let Some(destination) = readback {
            // The color attachment has been stored. Encode the copy after
            // that pass on the same queue timeline as the draw.
            encoder.copy_texture_to_buffer(texture.as_image_copy(), destination, texture.size());
        }
        // egui returns an empty Vec on mesh-only frames. Preserve any
        // callback commands in order without growing that Vec for our pass.
        let commands = commands.into_iter().chain([encoder.finish()]);
        recorder.mark(SubmitStep::QueueSubmit);
        self.queue.submit(commands);
        recorder.mark(SubmitStep::Submitted);
        for id in textures.free {
            self.renderer.free_texture(&id);
        }
    }

    /// Render a frame with a GPU created by new(None), then save unpadded RGBA8.
    #[cfg(feature = "demo")]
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

    #[cfg(any(feature = "demo", test))]
    pub(crate) fn readback(
        &mut self,
        size: [u32; 2],
        ctx: &egui::Context,
        output: egui::FullOutput,
    ) -> Result<Vec<u8>> {
        if self.window.is_some() {
            return Err("PNG export requires a headless GPU".into());
        }
        let [width, height] = size;
        if !self.capabilities()?.texture_fits(size) {
            return Err("Invalid PNG dimensions for this device".into());
        }
        let limits = self.device.limits();
        let row = 4 * width;
        let pitch = wgpu::util::align_to(row, wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let bytes = u64::from(pitch) * u64::from(height);
        if bytes > limits.max_buffer_size {
            return Err("PNG readback exceeds this device's buffer size".into());
        }
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        // Equal byte counts can hide different dimensions. Drop a mismatched
        // pair before allocating its replacement. The final pass always clears
        // the entire attachment and copies every visible row.
        let targets = self
            .png_targets
            .take()
            .filter(|t| t.texture.size() == extent)
            .unwrap_or_else(|| {
                Box::new(PngTargets {
                    texture: self.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("PNG target"),
                        size: extent,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                    }),
                    buffer: self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("PNG readback"),
                        size: bytes,
                        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                        mapped_at_creation: false,
                    }),
                })
            });
        let buffer = &targets.buffer;
        let destination = wgpu::TexelCopyBufferInfo {
            buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: None,
            },
        };
        self.submit(
            &targets.texture,
            size,
            ctx,
            output,
            &mut (),
            Some(destination),
        );
        self.capabilities()?;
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
        self.capabilities()?;
        self.png_targets = Some(targets);
        Ok(rgba)
    }
}

// Successive captures usually extend the same scene. Leave the consumed
// prefix hidden until a rewind, an overlapping isolated group or presentation.
// The saved clips always correspond to jobs[0..saved.len()].
#[derive(Default)]
struct SceneClips {
    saved: Vec<egui::Rect>,
    #[cfg(all(test, feature = "demo"))]
    rejected_meshes: usize,
}

impl SceneClips {
    fn hide_prefix(&mut self, jobs: &mut [egui::ClippedPrimitive], end: usize) {
        let old = self.saved.len();
        if end < old {
            for (job, clip) in jobs[end..old].iter_mut().zip(self.saved.drain(end..)) {
                job.clip_rect = clip;
            }
        } else {
            self.saved.extend(
                jobs[old..end]
                    .iter_mut()
                    .map(|job| std::mem::replace(&mut job.clip_rect, egui::Rect::ZERO)),
            );
        }
    }

    fn prepare_scene(
        &mut self,
        jobs: &mut [egui::ClippedPrimitive],
        end: usize,
        previous: Option<usize>,
        area: Option<egui::Rect>,
        density: f32,
    ) -> bool {
        if previous == Some(end) {
            return false;
        }
        let start = previous.unwrap_or_default();
        self.hide_prefix(jobs, start);
        // Only the last mesh-only capture can narrow clips before restore.
        let Some(area) = area else {
            return true;
        };
        // A fresh scene must clear even if no mesh reaches the filter.
        let mut draw = previous.is_none();
        self.saved.extend(jobs[start..end].iter_mut().map(|job| {
            let clip = job.clip_rect.intersect(area);
            let clip = if clip.is_positive() && reaches_clip(job, clip.expand(density.recip())) {
                draw = true;
                clip
            } else {
                #[cfg(all(test, feature = "demo"))]
                if clip.is_positive() {
                    self.rejected_meshes += 1;
                }
                egui::Rect::ZERO
            };
            std::mem::replace(&mut job.clip_rect, clip)
        }));
        draw
    }
}

// A screen-sized scissor can contain a small label far from the glass.
// Keep each mesh's buffer slot, but let egui-wgpu skip its indexed draw.
// Vertices include feathering. The caller adds one physical pixel to allow
// for rasterization and the renderer's rounded scissors.
fn reaches_clip(job: &egui::ClippedPrimitive, padded: egui::Rect) -> bool {
    let egui::epaint::Primitive::Mesh(mesh) = &job.primitive else {
        return true;
    };
    if mesh
        .vertices
        .first()
        .is_some_and(|v| padded.contains(v.pos))
    {
        return true;
    }
    let bounds = mesh.calc_bounds();
    !bounds.is_finite() || bounds.intersects(padded)
}

#[cfg(all(test, feature = "demo"))]
mod material_tests;
#[cfg(test)]
mod shader_tests;
#[cfg(test)]
mod squircle_gpu_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Mesh, Pos2, Rect, TextureId, pos2, vec2};

    #[test]
    fn merged_icon_frames_upload_only_the_final_draw_and_live_preloads() {
        use egui::{ColorImage, TextureOptions, epaint::Primitive};
        let ctx = egui::Context::default();
        let bitmap = |alpha| ColorImage::filled([32, 16], Color32::from_white_alpha(alpha));
        let preload = ctx.load_texture("next icon", bitmap(255), TextureOptions::LINEAR);
        let mut output = egui::FullOutput::default();
        for alpha in 128..192 {
            let icon = bitmap(alpha);
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add(miuix::Icon::from_bitmap(&icon).size(32.));
                });
            });
            output.append(frame);
        }
        let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
        let delta = &mut output.textures_delta;
        let frees = delta.free.clone();
        let last = jobs
            .iter()
            .find_map(|job| match &job.primitive {
                Primitive::Mesh(mesh) if mesh.texture_id != TextureId::default() => {
                    Some(mesh.texture_id)
                }
                _ => None,
            })
            .unwrap();
        let icons = |delta: &egui::TexturesDelta| {
            delta
                .set
                .iter()
                .map(|(id, _)| *id)
                .filter(|id| *id != TextureId::default())
                .collect::<Vec<_>>()
        };
        assert_eq!(icons(delta).len(), 65);
        prune_retired_uploads(delta, &jobs);
        assert_eq!(icons(delta), [preload.id(), last]);
        assert_eq!(delta.free, frees);
    }

    #[test]
    fn retired_mask_uploads_preserve_visible_patches_and_user_textures() {
        use egui::{
            ClippedPrimitive, ColorImage, TextureOptions,
            epaint::{ImageDelta, Primitive},
        };
        let mut delta = egui::TexturesDelta::default();
        let gone = TextureId::Managed(42);
        let last = TextureId::Managed(41);
        let keep = [TextureId::default(), last, TextureId::User(42)];
        for id in [gone, keep[0], last, keep[2]] {
            let pixels = || ColorImage::filled([1, 1], Color32::WHITE);
            delta
                .set
                .push((id, ImageDelta::full(pixels(), TextureOptions::NEAREST)));
            delta.set.push((
                id,
                ImageDelta::partial([0, 0], pixels(), TextureOptions::LINEAR),
            ));
            delta.free.push(id);
        }
        let jobs = [ClippedPrimitive {
            clip_rect: Rect::EVERYTHING,
            primitive: Primitive::Mesh(Mesh::with_texture(last)),
        }];
        prune_retired_uploads(&mut delta, &jobs);
        let writes = delta.set.iter().map(|(id, d)| (*id, d.pos));
        assert!(
            writes.eq(keep
                .into_iter()
                .flat_map(|id| [(id, None), (id, Some([0, 0]))]))
        );
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn small_squircle_borders_keep_antialiasing_within_half_a_pixel() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let size = [181_u32, 87];
        let ctx = egui::Context::default();
        ctx.tessellation_options_mut(|t| {
            t.feathering = true;
            t.feathering_size_in_pixels = 1.;
        });
        for density in [1., 1.25, 1.75, 3.] {
            let screen =
                Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32) / density);
            // A wide Surface border erases the radius of a naive inset path.
            // The thin case uses the same primitive and width as plain tabs.
            for (radius, width, height) in [(2., 4., 12.), (6., 1., 18.)] {
                let mut raw = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(density);
                let requested = Rect::from_min_size(pos2(7.25, 6.5), vec2(40., height));
                let mut rect = requested;
                let frame = ctx.run(raw, |ctx| {
                    let mut ui = egui::Ui::new(
                        ctx.clone(),
                        egui::Id::new("rim"),
                        egui::UiBuilder::new().max_rect(requested),
                    );
                    // A tight scissor would hide any spill across a straight edge.
                    ui.set_clip_rect(screen);
                    if width > 1. {
                        rect = miuix::Surface::new()
                            .color(Color32::WHITE)
                            .squircle_enabled(true)
                            .corner_radius(radius)
                            .border((width, Color32::BLACK))
                            .show(&mut ui, |ui| ui.set_min_size(requested.size()))
                            .response
                            .rect;
                    } else {
                        miuix::squircle_border(ui.painter(), rect, radius, (width, Color32::BLACK));
                    }
                });
                assert_eq!(frame.pixels_per_point, density);
                let pixels = gpu.readback(size, &ctx, frame)?;
                // Measure pixel centres against the fill, independently of
                // the border mesh. Positive depth is inside every edge.
                let path = miuix::geometry::squircle_points(rect, radius);
                let edges: Vec<_> = path
                    .iter()
                    .zip(path.iter().cycle().skip(1))
                    .map(|(&a, &b)| (a, (b - a).normalized().rot90()))
                    .collect();
                let mut dark = 0;
                let mut partial = 0;
                let mut hole = 0;
                for (i, px) in pixels.as_chunks::<4>().0.iter().enumerate() {
                    let x = i % size[0] as usize;
                    let y = i / size[0] as usize;
                    let p = pos2((x as f32 + 0.5) / density, (y as f32 + 0.5) / density);
                    let depth = edges
                        .iter()
                        .map(|&(a, n)| n.dot(a - p))
                        .fold(f32::INFINITY, f32::min)
                        * density;
                    let inside = depth > width * density + 0.52;
                    // Allow 0.02 physical pixels for rasterizer rounding.
                    if depth < -0.52 || inside {
                        assert_eq!(
                            *px, [255; 4],
                            "scale={density} width={width} at ({x},{y}) depth={depth}"
                        );
                    }
                    hole += usize::from(inside);
                    dark += usize::from(px[0] < 192);
                    partial += usize::from((5..250).contains(&px[0]));
                }
                assert!(
                    hole > 0 && dark > 20 && partial > 0,
                    "scale={density} width={width}"
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn readback_copies_the_current_pass_and_strips_row_padding() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        let mut previous = None;
        for (size, color) in [
            ([67, 3], Color32::RED),
            ([67, 3], Color32::WHITE), // clear without a draw on a reused attachment
            ([68, 3], Color32::GREEN), // same padded pitch, different width
            ([68, 4], Color32::BLUE),
            ([64, 3], Color32::BLUE),
            ([67, 3], Color32::GREEN),
        ] {
            let [width, height] = size;
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(width as f32, height as f32));
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    if color != Color32::WHITE {
                        ctx.layer_painter(egui::LayerId::background()).rect_filled(
                            screen.expand(1.),
                            0.,
                            color,
                        );
                    }
                },
            );
            let bytes = gpu.readback(size, &ctx, output)?;
            let targets = gpu.png_targets.as_ref().unwrap();
            if let Some((old_size, texture, buffer)) = previous {
                assert_eq!(targets.texture == texture, size == old_size);
                assert_eq!(targets.buffer == buffer, size == old_size);
            }
            previous = Some((size, targets.texture.clone(), targets.buffer.clone()));
            assert_eq!(bytes.len(), 4 * width as usize * height as usize);
            let (pixels, remainder) = bytes.as_chunks::<4>();
            assert!(remainder.is_empty());
            assert!(pixels.iter().all(|p| *p == color.to_array()));
        }
        Ok(())
    }

    #[cfg(feature = "demo")]
    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn expanded_rail_captures_the_page_surface_before_any_shared_glass() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let size = [1280, 800];
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32));
        let mut sample = |name, dark| -> Result<Vec<u8>> {
            let ctx = egui::Context::default();
            ctx.style_mut(|style| style.animation_time = 0.);
            let mut demo = crate::demo::Demo::new(0, dark, false);
            demo.fixed_theme();
            demo.routes.open(name)?;
            let mut output = egui::FullOutput::default();
            for frame in 0..=5 {
                output.append(ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(f64::from(frame) / 60.),
                        ..Default::default()
                    },
                    |ctx| demo.show(ctx),
                ));
            }
            let pixels = gpu.readback(size, &ctx, output)?;
            // This band is below every destination and clear of the rail rim.
            Ok((510..700)
                .flat_map(|y| {
                    let row = y * size[0] as usize;
                    pixels[(row + 56) * 4..(row + 202) * 4].iter().copied()
                })
                .collect())
        };
        for dark in [true, false] {
            let reference = sample("Navigation test", dark)?;
            let actual = sample("Glass Component", dark)?;
            assert!(
                reference
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|c| c[3] == 255 && (c[0] < 128) == dark)
            );
            assert!(
                reference == actual,
                "dark={dark}, expected {:?}, got {:?}",
                &reference[..4],
                &actual[..4]
            );
        }
        Ok(())
    }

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
        let mut capture_storage = None;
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
            let image = gpu.readback([257, 193], &ctx, output);
            assert!(gpu.captures.is_empty() && gpu.clips.saved.is_empty());
            if !isolated && count == 3 {
                assert!(gpu.captures.capacity() >= count);
                let ptr = gpu.captures.as_ptr();
                if let Some(first) = capture_storage.replace(ptr) {
                    assert_eq!(first, ptr);
                }
            }
            image
        };
        for (isolated, count) in [(false, 1), (false, 3), (true, 3)] {
            assert!(draw(false, isolated, count)? == draw(true, isolated, count)?);
        }
        Ok(())
    }

    #[test]
    fn scene_clips_extend_rewind_and_restore_without_reviving_isolated_content() {
        let mut original =
            [0., 10., 20., 30., 40.].map(|x| Rect::from_min_size(pos2(x, 0.), vec2(10., 10.)));
        let mut jobs = original.map(|clip_rect| egui::ClippedPrimitive {
            clip_rect,
            primitive: egui::epaint::Primitive::Mesh(Mesh::default()),
        });
        let mut clips = SceneClips::default();
        for end in [1, 3, 3, 2, 0, 5, 0] {
            clips.hide_prefix(&mut jobs, end);
            assert_eq!(clips.saved, original[..end]);
            assert!(jobs[..end].iter().all(|job| job.clip_rect == Rect::ZERO));
            assert_eq!(
                jobs.each_ref().map(|job| job.clip_rect)[end..],
                original[end..]
            );
        }
        let storage = clips.saved.as_ptr();
        // An isolated pass rewinds into the hidden prefix, then permanently
        // hides its contents. A later ordinary capture starts from scratch.
        clips.hide_prefix(&mut jobs, 4);
        clips.hide_prefix(&mut jobs, 2);
        assert_eq!(jobs[2].clip_rect, original[2]);
        jobs[2].clip_rect = Rect::ZERO;
        original[2] = Rect::ZERO;
        clips.hide_prefix(&mut jobs, 0);
        assert_eq!(jobs.each_ref().map(|job| job.clip_rect), original);

        clips.hide_prefix(&mut jobs, 1);
        let area = Rect::from_min_max(pos2(35., 0.), pos2(45., 5.));
        assert!(clips.prepare_scene(&mut jobs, 4, Some(1), Some(area), 1.));
        assert!(jobs[..3].iter().all(|job| job.clip_rect == Rect::ZERO));
        assert_eq!(jobs[3].clip_rect, original[3].intersect(area));
        assert_eq!(jobs[4].clip_rect, original[4]);
        clips.hide_prefix(&mut jobs, 0);
        assert_eq!(jobs.each_ref().map(|job| job.clip_rect), original);
        assert!(clips.saved.is_empty());
        assert_eq!(clips.saved.as_ptr(), storage);
    }

    #[test]
    fn final_scene_extension_respects_coverage_and_rounded_scissors() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(200., 400.));
        let area = Rect::from_min_max(pos2(8., 310.), pos2(192., 400.));
        let job = |bounds, clip_rect| {
            let mut mesh = Mesh::default();
            mesh.add_colored_rect(bounds, Color32::RED);
            egui::ClippedPrimitive {
                clip_rect,
                primitive: egui::epaint::Primitive::Mesh(mesh),
            }
        };
        let header = Rect::from_min_size(Pos2::ZERO, vec2(200., 80.));
        let mut clips = SceneClips::default();
        let mut jobs = [
            job(screen, screen),
            job(header, screen),
            job(screen, header),
        ];
        assert!(!clips.prepare_scene(&mut jobs, 3, Some(1), Some(area), 1.75));
        assert!(jobs.iter().all(|j| j.clip_rect == Rect::ZERO));
        clips.hide_prefix(&mut jobs, 0);
        assert!(clips.prepare_scene(&mut jobs, 3, Some(1), None, 1.75));
        assert!(!clips.prepare_scene(&mut jobs, 3, Some(3), None, 1.75));
        clips.hide_prefix(&mut jobs, 0);
        assert!(clips.prepare_scene(&mut jobs[1..], 2, None, Some(area), 1.75));
        assert!(jobs[1..].iter().all(|j| j.clip_rect == Rect::ZERO));
        clips.hide_prefix(&mut jobs[1..], 0);

        // The distant label must also be skipped in a mixed first capture.
        // Keep the near edge and the crossing mesh, then restore all clips.
        let edge = Rect::from_min_max(pos2(8., 306.), pos2(10., 309.75));
        let mut mixed = [job(header, screen), job(edge, screen), job(screen, screen)];
        assert!(clips.prepare_scene(&mut mixed, 3, None, Some(area), 1.75));
        assert_eq!(
            mixed.each_ref().map(|j| j.clip_rect),
            [Rect::ZERO, area, area]
        );
        clips.hide_prefix(&mut mixed, 0);
        assert!(mixed.iter().all(|j| j.clip_rect == screen));
    }

    #[cfg(feature = "demo")]
    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn glass_example_culls_prefix_meshes_without_changing_pixels() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        gpu.generation.install(&ctx);
        let mut demo = crate::demo::Demo::new(0, false, false);
        demo.fixed_theme();
        demo.routes.open("Glass Component")?;
        let size = [720, 1563];
        let mut input = crate::events::Input::default();
        let mut frame = egui::FullOutput::default();
        for i in 0..=30 {
            frame.append(ctx.run(input.take(size, 1.75, f64::from(i) / 60.), |ctx| {
                demo.show(ctx)
            }));
        }
        let mut reference = frame.clone();
        reference.textures_delta.set.clear();
        frame.textures_delta.free.clear();
        let cropped = gpu.readback(size, &ctx, frame)?;
        let rejected = gpu.clips.rejected_meshes;
        eprintln!("Glass Component rejected {rejected} meshes with overlapping scissors");
        glass_preview(&ctx, 0);
        gpu.blur.as_mut().expect("shared capture").full_region = true;
        let full = gpu.readback(size, &ctx, reference)?;
        assert!(cropped == full);
        assert!(rejected > 0);
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn final_scene_extension_matches_full_replay_with_and_without_halo_ink() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        let density = 1.75;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(257., 513.) / density);
        let uv = egui::emath::RectTransform::from_to(
            screen,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        );
        let band = |y, h| Rect::from_min_size(pos2(8., y) / density, vec2(241., h) / density);
        let mut draw = |full, ink| {
            gpu.blur
                .get_or_insert_with(|| blur::Blur::new(&gpu.device))
                .full_region = full;
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let frame = ctx.run(input, |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                p.rect_filled(screen, 0., Color32::BLUE);
                let top = band(9., 48.);
                p.image(NAV_GLASS, top, uv.transform_rect(top), Color32::WHITE);
                p.rect_filled(band(70., 12.), 0., Color32::GREEN);
                if ink {
                    // Only the kernel halo, never the bar's own rectangle.
                    p.rect_filled(band(376., 30.), 0., Color32::RED);
                }
                let bottom = band(409., 82.);
                p.image(NAV_BLUR, bottom, uv.transform_rect(bottom), Color32::WHITE);
            });
            gpu.readback([257, 513], &ctx, frame)
        };
        let header_only = draw(false, false)?;
        assert!(header_only == draw(true, false)?);
        let with_ink = draw(false, true)?;
        assert!(with_ink == draw(true, true)?);
        let red = 4 * (412 * 257 + 128);
        assert!(with_ink[red] > header_only[red]);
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
    fn dialog_scrim_matches_a_predimmed_source_before_glass_tint() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        ctx.style_mut(|style| style.animation_time = 0.);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(320., 240.));
        let mut render = |color, dim, mut open| -> Result<Vec<u8>> {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    ctx.layer_painter(egui::LayerId::background())
                        .rect_filled(screen, 0., color);
                    miuix::GlassDialog::new("")
                        .large_screen(true)
                        .max_width(160.)
                        .stroke(false)
                        .enable_window_dim(dim)
                        .dim_color(Color32::from_black_alpha(102))
                        .backdrop_texture(OVERLAY_GLASS)
                        .capture_backdrop(dialog_backdrop)
                        .show(ctx, &mut open, |ui| {
                            ui.allocate_space(vec2(100., 56.));
                        });
                },
            );
            gpu.readback([320, 240], &ctx, output)
        };
        let base = Color32::from_rgb(160, 120, 80);
        // DialogContentLayout starts dimProgress only on a show transition
        // that enabled dimming. A later flag change cannot launch that job.
        render(base, false, true)?;
        let clear = render(base, false, true)?;
        let late = render(base, true, true)?;
        assert_eq!(clear, late);
        render(base, true, false)?;
        render(base, true, true)?;
        let dimmed = render(base, true, true)?;
        let expected = render(Color32::from_rgb(96, 72, 48), false, true)?;
        let center = (120 * 320 + 160) * 4;
        assert_ne!(dimmed[center], clear[center]);
        for i in center..center + 4 {
            assert!(dimmed[i].abs_diff(expected[i]) <= 1);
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
        // Start with the dim job enabled when sizing the modal. Its
        // progress remains at rest while the scrim is temporarily hidden.
        render(true, false)?;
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
                        blur::Config {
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
    fn the_trailing_action_scales_the_layer_sigma_after_conversion() {
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let slot = ui.painter().add(egui::Shape::Noop);
                let rect = Rect::from_min_size(pos2(60., 50.), vec2(27., 27.));
                ui.painter().rect_filled(rect, 0., Color32::WHITE);
                trailing_action_filter(ui, slot, rect, 0.5);
            });
        });
        let sigma = output.shapes.iter().find_map(|entry| {
            let egui::Shape::Callback(cb) = &entry.shape else {
                return None;
            };
            match cb.callback.downcast_ref::<blur::Boundary>()? {
                blur::Boundary::Bar { sigma_px } => Some(*sigma_px),
                _ => None,
            }
        });
        assert_eq!(sigma, Some(isolated_sigma(9.) * 0.5));
    }

    #[test]
    fn enlarged_popup_icon_passes_its_full_sigma_to_the_renderer() {
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            let panel = Rect::from_min_size(pos2(80., 60.), vec2(240., 180.));
            let slot = p.add(egui::Shape::Noop);
            p.circle_filled(panel.center(), 20., Color32::WHITE);
            popup_filter(&p, slot, panel, 0.25, 50. * 0.75 * 3.);
        });
        let sigma = output.shapes.iter().find_map(|entry| {
            let egui::Shape::Callback(cb) = &entry.shape else {
                return None;
            };
            match cb.callback.downcast_ref::<blur::Boundary>()? {
                blur::Boundary::Bar { sigma_px } => Some(*sigma_px),
                _ => None,
            }
        });
        assert_eq!(sigma, Some(isolated_sigma(112.5)));
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn dropping_renderer_retires_retained_generation() -> Result<()> {
        let gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = gpu.context();
        let held = gpu.generation.clone();
        drop(gpu);
        assert_eq!(held.capabilities(), None);
        assert_eq!(miuix::RenderCapabilities::current(&ctx), None);
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn device_loss_retires_reports_and_rejects_stale_readback() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let old = gpu.context();
        let reused = gpu.context();
        let replacement = miuix::RenderDevice::new(gpu.capabilities()?);
        replacement.install(&reused);

        let frame = old.run(Default::default(), |_| {});
        gpu.readback([8, 8], &old, frame)?;
        assert!(gpu.png_targets.is_some());
        gpu.blur = Some(blur::Blur::new(&gpu.device));
        gpu.device.destroy();
        // Deliver pending device-loss callbacks, including explicit destruction.
        let _ = gpu.device.poll(wgpu::PollType::Wait);
        assert_eq!(miuix::RenderCapabilities::current(&old), None);
        assert_eq!(
            miuix::RenderCapabilities::current(&reused),
            replacement.capabilities()
        );
        assert!(gpu.capabilities().is_err());
        assert!(gpu.png_targets.is_none() && gpu.blur.is_none());
        let error = gpu.readback([8, 8], &old, Default::default()).unwrap_err();
        assert_eq!(error.to_string(), "Graphics device lost");
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn popup_filter_keeps_physical_blur_and_applies_opacity_to_the_group() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        assert_eq!(gpu.capabilities()?.target, miuix::RenderTarget::Offscreen);
        assert!(gpu.capabilities()?.can_capture([320, 256]));
        let mut render = |density: f32| -> Result<Vec<u8>> {
            let ctx = gpu.context();
            assert!(miuix::is_render_effect_supported(&ctx));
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
                            blur::Preview {
                                config: blur::Config::default(),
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
