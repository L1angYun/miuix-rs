// SPDX-License-Identifier: GPL-3.0-only

//! Inline glass shares one half-resolution backdrop. Ordinary navigation and
//! inset texture previews reduce their own padded draw-list prefixes before blur.
//! Wide overlay kernels use the same reduced path. Isolated transitions and
//! small direct filters still share full-resolution scratch.

use egui::{ClippedPrimitive, Rect, TextureId, epaint::Primitive};
use egui_wgpu::{Renderer, ScreenDescriptor};
use wgpu::{TextureFormat, TextureView, util::DeviceExt};

#[path = "blur/bands.rs"]
mod bands;
#[path = "blur/foreground.rs"]
mod foreground;
#[path = "blur/levels.rs"]
mod levels;
#[path = "blur/progressive.rs"]
mod progressive;
#[path = "blur/search_fade.rs"]
pub(super) mod search_fade;
#[path = "blur/work.rs"]
pub(super) mod work;
use bands::GlassBands;
use foreground::Foreground;
use progressive::Progressive;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub radius: f32,
    pub direction: usize,
    pub start: f32,
    pub end: f32,
    pub curve: f32,
    pub noise: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            radius: 20.,
            direction: 1,
            start: 0.,
            end: 1.,
            curve: 1.,
            noise: 0.,
            brightness: 0.,
            contrast: 1.,
            saturation: 1.,
        }
    }
}

#[cfg(any(feature = "demo", test))]
impl Config {
    pub fn get(ctx: &egui::Context) -> Self {
        ctx.data(|d| {
            d.get_temp::<Self>(egui::Id::new("blur-configuration"))
                .unwrap_or_default()
        })
    }
}

/// A draw-list marker scopes settings to this preview, even while two pages
/// are visible during a route transition. Foreground text follows the marker.
#[derive(Clone, Copy)]
pub(crate) struct Preview {
    pub config: Config,
    pub blend: usize,
    pub dark: bool,
    pub texture: TextureId,
}

#[cfg(any(feature = "demo", test))]
impl Preview {
    pub(crate) fn begin(self, painter: &egui::Painter, rect: Rect) {
        painter.add(egui::Shape::Callback(egui::PaintCallback {
            rect,
            callback: std::sync::Arc::new(self),
        }));
    }
}

const BACKDROP: TextureId = TextureId::User(u64::MAX - 1);
const TEXTURE: TextureId = TextureId::User(u64::MAX - 2);
const PROGRESSIVE: TextureId = TextureId::User(u64::MAX - 3);
const FOREGROUND: TextureId = TextureId::User(u64::MAX - 4);
// A menu or modal must also see glass and content painted since the first capture.
pub(super) const OVERLAY: TextureId = TextureId::User(u64::MAX - 5);
pub(super) const BAR: TextureId = TextureId::User(u64::MAX - 6);
pub(super) const NAV: TextureId = TextureId::User(u64::MAX - 7);
// Skiko clips each floating glass bar's reduced input independently.
pub(super) const GLASS_NAV: TextureId = TextureId::User(u64::MAX - 9);
// Unlike the raw NAV consumed by app bars, these two destinations request
// an already composited texture. The UI draws only its rim and its children.
pub(super) const FLOATING_NAV: TextureId = TextureId::User(u64::MAX - 10);
pub(super) const DOCKED_NAV: TextureId = TextureId::User(u64::MAX - 11);
pub(super) const SEARCH: TextureId = TextureId::User(u64::MAX - 12);

pub(super) struct FrameEffects {
    config: Config,
    overlay: GlassMaterial,
    search: GlassMaterial,
    floating: egui::Color32,
    docked: egui::Color32,
}

impl FrameEffects {
    pub(super) fn new(
        config: Config,
        overlay: GlassMaterial,
        colors: Option<miuix::Colors>,
        dark: bool,
    ) -> Self {
        let fallback = if dark {
            miuix::Palette::DARK
        } else {
            miuix::Palette::LIGHT
        };
        Self {
            config,
            overlay,
            search: GlassMaterial::Thin(dark).themed(colors),
            floating: colors.map_or(fallback.surface_container, |c| c.surface_container),
            docked: colors.map_or(fallback.page_surface, |c| c.surface),
        }
    }

    fn navigation_tint(&self, id: TextureId) -> Option<[f32; 4]> {
        let (color, opacity) = match id {
            FLOATING_NAV => (self.floating, 0.6),
            DOCKED_NAV => (self.docked, 0.8),
            _ => return None,
        };
        // Keep straight RGB until the V pass so 36 * 0.6 doesn't round to
        // 22 before the underlying color has been composited.
        let [r, g, b, _] = color.to_srgba_unmultiplied();
        Some([r as f32 / 255., g as f32 / 255., b as f32 / 255., opacity])
    }
}

/// Draw-list boundaries, consumed before issuing any egui render commands.
#[derive(Clone)]
pub(super) enum Boundary {
    BeforeScrim(egui::Color32),
    Search,
    FadeStart(egui::Color32, f32),
    FadeEnd(egui::Color32, f32),
    Bar { sigma_px: f32 },
    Preview(Preview, Rect),
    Squircle,
    NavStart,
    NavEnd(std::sync::Arc<egui::Mesh>, Rect),
}

fn boundary(job: &ClippedPrimitive) -> Option<Boundary> {
    if let Primitive::Callback(cb) = &job.primitive {
        if cb.callback.is::<miuix::SurfacePaintCallback>() {
            return Some(Boundary::Squircle);
        }
        cb.callback.downcast_ref::<Boundary>().cloned().or_else(|| {
            cb.callback
                .downcast_ref::<Preview>()
                .map(|p| Boundary::Preview(*p, cb.rect))
        })
    } else {
        None
    }
}

fn navigation_mask(
    marker: ClippedPrimitive,
    mesh: std::sync::Arc<egui::Mesh>,
    original: Rect,
    texture_id: TextureId,
    scale: egui::Vec2,
) -> ClippedPrimitive {
    let clip_rect = marker.clip_rect;
    let moved = match &marker.primitive {
        Primitive::Callback(cb) => cb.rect,
        _ => original,
    };
    // boundary() cloned the NavEnd Arc. Release our callback's reference
    // before taking the buffers. A retained draw list still gets its own copy.
    drop(marker);
    let mut mesh = std::sync::Arc::unwrap_or_clone(mesh);
    if original != moved {
        super::move_navigation_mesh(&mut mesh, original, moved);
    }
    mesh.texture_id = texture_id;
    for vertex in &mut mesh.vertices {
        vertex.uv = (vertex.pos.to_vec2() * scale).to_pos2();
    }
    ClippedPrimitive {
        clip_rect,
        primitive: Primitive::Mesh(mesh),
    }
}

// GlassMaterials.kt radius and BlurEffect.kt BLUR_RADIUS_TO_SIGMA.
const RADIUS_TO_SIGMA: f32 = 0.45;
// DrawBackdropModifier.kt reserves a full-resolution pass for deliberate grain.
const NOISE_GRAIN_THRESHOLD: f32 = 0.005;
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
        // GlassPopup.kt and GlassTabRow.kt choose the base layers from the
        // background's linear luminance before replacing the third layer.
        let [r, g, b, _] = egui::Rgba::from(c.background).to_rgba_unmultiplied();
        let dark = 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5;
        match self {
            Self::Thin(_) => Self::TonalThin(dark, c.surface_container_high),
            Self::Popup(_) => Self::TonalPopup(dark, c.surface_container, c.surface_container_high),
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

// The actual contour lies halfway between each pair of vertices emitted
// by epaint's fill_with_uv. Including the AA fringe shifts the recording grid.
fn layout_bounds(mesh: &egui::Mesh, point: impl Fn(&egui::epaint::Vertex) -> egui::Pos2) -> Rect {
    let (pairs, tail) = mesh.vertices.as_chunks::<2>();
    let mut bounds = Rect::NOTHING;
    if tail.is_empty()
        && pairs.len() >= 3
        && pairs
            .iter()
            .all(|[a, b]| a.color.a() > 0 && b.color.a() == 0)
    {
        for [a, b] in pairs {
            bounds.extend_with(point(a).lerp(point(b), 0.5));
        }
    } else {
        for vertex in &mesh.vertices {
            bounds.extend_with(point(vertex));
        }
    }
    bounds
}

/// Keep the sampling grid anchored to the bar or inset through reveal clips.
/// The route host already transforms screen-space UVs along with the page.
fn navigation_region(mesh: &egui::Mesh, size: [u32; 2]) -> Rect {
    let pixels = egui::vec2(size[0] as f32, size[1] as f32);
    let bounds = layout_bounds(mesh, |v| v.uv);
    let min = (bounds.min.to_vec2() * pixels).round();
    let max = (bounds.max.to_vec2() * pixels).round();
    Rect::from_min_max((min / pixels).to_pos2(), (max / pixels).to_pos2())
}

/// BlurEffect.computeProgressiveGradient in physical framebuffer coordinates.
/// Keep the full, transformed band even when the output is clipped or rounded
/// to whole texels.
fn progressive_ramp(mesh: &egui::Mesh, density: f32, config: Config) -> [f32; 4] {
    let bounds = layout_bounds(mesh, |v| v.pos);
    let horizontal = config.direction >= 2;
    let axis = usize::from(!horizontal);
    let reverse = matches!(config.direction, 1 | 3);
    let origin = if reverse { bounds.max } else { bounds.min };
    let sign = if reverse { -1. } else { 1. };
    let length = bounds.size()[axis] * density;
    let full = origin[axis] * density + sign * config.start * length;
    let span = (config.end - config.start) * length;
    let span = if span.abs() < 1e-3 { 1e-3 } else { span };
    [
        f32::from(horizontal),
        full,
        sign / span,
        config.curve.clamp(0.05, 20.),
    ]
}

// A progressive preview owns the entire scene during its isolated capture.
// Translate the source and its sample coordinates together. Discard only
// whole reduction cells beyond the kernel halo so dragging preserves phase.
fn fit_wallpaper(
    source: &mut egui::Mesh,
    rect: Rect,
    density: f32,
    screen: [u32; 2],
    sigma: f32,
    padding: u32,
) -> (Rect, egui::Vec2) {
    use egui::Vec2;
    let mut shift = Vec2::ZERO;
    let [first, _, _, last] = source.vertices.as_slice() else {
        return (rect, shift);
    };
    if !rect.is_positive() || !rect.is_finite() || first.pos != rect.min || last.pos != rect.max {
        return (rect, shift);
    }
    let uv_scale = (last.uv - first.uv) / rect.size();
    let step = (1 << progressive::exponent(sigma)) as f32;
    // ceil(radius) + 1 at the reduced level can add up to one whole cell.
    let guard = padding as f32 + step;
    let mut min = (rect.min.to_vec2() * density).round();
    let mut max = (rect.max.to_vec2() * density).round();
    for i in 0..2 {
        let side = screen[i] as f32;
        min[i] += ((-min[i] - guard) / step).floor().max(0.) * step;
        max[i] -= ((max[i] - side - guard) / step).floor().max(0.) * step;
        if max[i] - min[i] <= side {
            shift[i] = (-min[i]).max(0.) - (max[i] - side).max(0.);
        }
        min[i] = (min[i] + shift[i]).max(0.);
        max[i] = (max[i] + shift[i]).min(side);
    }
    let clip = Rect::from_min_max((min / density).to_pos2(), (max / density).to_pos2());
    if !clip.is_positive() {
        return (rect, Vec2::ZERO);
    }
    // Scissors round a half-pixel right or bottom edge up, but the triangle
    // excludes its last sample center. Cover the same integer rectangle while
    // retaining the original crop and subpixel UV interpolation.
    let corners = [
        clip.left_top(),
        clip.right_top(),
        clip.left_bottom(),
        clip.right_bottom(),
    ];
    for (v, pos) in source.vertices.iter_mut().zip(corners) {
        v.uv += (pos - shift / density - v.pos) * uv_scale;
        v.pos = pos;
    }
    (clip, shift)
}

pub(super) fn is_backdrop(job: &ClippedPrimitive) -> bool {
    match &job.primitive {
        Primitive::Mesh(m) => matches!(
            m.texture_id,
            BACKDROP
                | TEXTURE
                | PROGRESSIVE
                | FOREGROUND
                | OVERLAY
                | BAR
                | NAV
                | GLASS_NAV
                | SEARCH
                | FLOATING_NAV
                | DOCKED_NAV
        ),
        // Probing for filters does not require cloning the NavEnd Arc.
        Primitive::Callback(cb) => {
            cb.callback.is::<Boundary>()
                || cb.callback.is::<Preview>()
                || cb.callback.is::<miuix::SurfacePaintCallback>()
        }
    }
}

// egui batches consecutive images with the same texture and clipping rectangle.
// Unbatch its standard image quads when each one needs its own gradient or edge
// clamp. Nested filters can also end on adjacent quads. Each must consume
// its own layer marker. Custom meshes, including feathered squircles, stay intact.
fn separate_regions(jobs: &mut Vec<ClippedPrimitive>) {
    for index in (0..jobs.len()).rev() {
        let job = &mut jobs[index];
        let Primitive::Mesh(mesh) = &mut job.primitive else {
            continue;
        };
        let count = mesh.vertices.len() / 4;
        if !matches!(
            mesh.texture_id,
            PROGRESSIVE | FOREGROUND | BAR | NAV | GLASS_NAV | SEARCH | FLOATING_NAV | DOCKED_NAV
        ) || count < 2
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
        // Keep both buffers for the first quad. Moving the mesh out lets us
        // insert the remaining quads directly, even if jobs has to grow.
        let clip_rect = job.clip_rect;
        let mut first = std::mem::take(mesh);
        let parts = first.vertices[4..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|vertices| {
                let mut part = egui::Mesh::with_texture(first.texture_id);
                part.vertices.extend_from_slice(vertices);
                part.indices.extend_from_slice(&quad);
                ClippedPrimitive {
                    clip_rect,
                    primitive: Primitive::Mesh(part),
                }
            });
        jobs.splice(index + 1..index + 1, parts);
        first.vertices.truncate(4);
        first.indices.truncate(6);
        jobs[index].primitive = Primitive::Mesh(first);
    }
}

pub(super) struct Capture {
    pub index: usize,
    pub isolated_from: Option<usize>,
    // Navigation masks draw straight into their own target. A final search
    // capture leaves the scene ready for the presentation shader. Neither
    // requires another Gaussian pass or framebuffer copy.
    pub direct: Option<TextureView>,
    layer: Option<LayerPass>,
}

struct LayerPass {
    index: usize,
    padding: u32,
    // The shader clamps both axes to recorded sample centers, in screen UVs.
    recorded: Option<Rect>,
    // Physical mask bounds, captured before the renderer hides the mask jobs.
    ink: Option<Rect>,
}

struct Layer {
    region: Rect,
    size: [u32; 2],
    output: TextureView,
    mask: Option<TextureView>,
    id: TextureId,
    passes: LayerFilters,
    nav: bool,
}

enum LayerFilters {
    Screen(Box<[FilterPass; 2]>),
    // Fixed-radius textureBlur uses the same levels with or without DstIn.
    Foreground(Foreground),
    Progressive(Box<Progressive>),
}

struct Recording<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    pipeline: &'a wgpu::RenderPipeline,
    sampler: &'a wgpu::Sampler,
    source: &'a TextureView,
    mask: Option<&'a TextureView>,
    screen: [u32; 2],
}

#[derive(Clone, Copy)]
enum Extra<'a> {
    Weights(&'a wgpu::Buffer),
    Sharp(&'a TextureView),
}

struct FilterPass {
    bind: wgpu::BindGroup,
    buffer: wgpu::Buffer,
    uploaded: Option<Params>,
    #[cfg(test)]
    uploads: usize,
}

impl FilterPass {
    fn new(
        device: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        sampler: &wgpu::Sampler,
        source: &TextureView,
        mask: Option<&TextureView>,
        extra: Option<Extra<'_>>,
    ) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Blur region parameters"),
            size: size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = bind_pass(device, pipeline, sampler, source, &buffer, mask, extra);
        Self {
            bind,
            buffer,
            uploaded: None,
            #[cfg(test)]
            uploads: 0,
        }
    }

    fn update(&mut self, queue: &wgpu::Queue, params: Params) {
        // A moving scene does not change the kernel. Track each pass separately
        // and invalidate with its buffer, including after layer slot reuse.
        if self.uploaded != Some(params) {
            queue.write_buffer(&self.buffer, 0, params.map(f32::to_ne_bytes).as_flattened());
            self.uploaded = Some(params);
            #[cfg(test)]
            {
                self.uploads += 1;
            }
        }
    }
}

pub(super) struct Blur {
    pipeline: wgpu::RenderPipeline,
    search_pipelines: miuix::RuntimeShaderCache<TextureFormat, wgpu::RenderPipeline>,
    search_fade: Option<search_fade::Fade>,
    shader: wgpu::ShaderModule,
    foreground_pipeline: Option<wgpu::RenderPipeline>,
    progressive_pipeline: Option<wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
    targets: Option<Targets>,
    // The benchmark can alternate between the original rectangular work
    // region and the clipped one using the same textures and command stream.
    pub(super) full_region: bool,
}

// The three marker stacks hold only frame-local values. Reuse their
// allocations with the scene, including when a nested layer disappears.
type NavigationParent = (
    usize,
    Option<usize>,
    Option<(usize, egui::Color32)>,
    Option<(usize, Rect)>,
);

#[derive(Default)]
struct FrameMarkers {
    bar_layers: Vec<(usize, f32)>,
    previews: Vec<(usize, Preview, Rect)>,
    navigation: Vec<NavigationParent>,
}

impl FrameMarkers {
    fn begin(&mut self) -> &mut Self {
        self.bar_layers.clear();
        self.previews.clear();
        self.navigation.clear();
        self
    }
}

pub(super) struct Targets {
    markers: FrameMarkers,
    pub scene: TextureView,
    search_pass: Option<FilterPass>,
    source: TextureView,
    scratch: Option<TextureView>,
    layers: Vec<Layer>,
    groups: Vec<(TextureView, TextureId)>,
    format: TextureFormat,
    size: [u32; 2],
    density: f32,
    material: GlassMaterial,
    shared: Option<SharedGlass>,
}

struct SharedGlass {
    bands: GlassBands,
    passes: [(wgpu::BindGroup, TextureView); 2],
    uniforms: [wgpu::Buffer; 2],
    density: f32,
    material: GlassMaterial,
    id: TextureId,
}

impl SharedGlass {
    fn padding(&self) -> u32 {
        (3.0 * self.material.sigma() * (self.density * 0.5)).ceil() as u32
    }

    // Physical extents and the render target format define the resources.
    // A new theme or a DPI change within that extent only changes uniforms.
    fn params(size: [u32; 2], density: f32, material: GlassMaterial, axis: usize) -> Params {
        let step = if axis == 0 {
            2.0 / size[0] as f32
        } else {
            1.0 / size[1].div_ceil(2) as f32
        };
        let sigma = material.sigma() * density * 0.5;
        let (dark, preset) = material.uniforms();
        let mut params = Params::default();
        params[2..8].copy_from_slice(&[sigma, f32::from(dark), 0., 0., 1., 1.]);
        params[8] = preset;
        // H reads complete 2x2 blocks on the original screen. V reads
        // their centers in the ceil-sized scratch, including at odd sizes.
        for (i, side) in size.into_iter().enumerate() {
            let extent = if axis == 0 {
                (side as f32 * 0.5).max(1.)
            } else {
                side.div_ceil(2).max(1) as f32
            };
            let covered = (side / 2).max(1) as f32;
            params[20 + i] = 0.5 / extent;
            params[22 + i] = (covered - 0.5) / extent;
        }
        params[24..].copy_from_slice(&material.tint(false));
        params[axis] = step;
        params
    }

    fn new(
        device: &wgpu::Device,
        renderer: &mut Renderer,
        pipeline: &wgpu::RenderPipeline,
        sampler: &wgpu::Sampler,
        targets: &Targets,
    ) -> Self {
        let size = targets.size;
        let density = targets.density;
        let material = targets.material;
        // Keep the trailing cells for replay. The shader repeats the last
        // complete convolution there, excluding any unpaired source pixel.
        let reduced = size.map(|n| n.div_ceil(2));
        let intermediate = blur_image(device, "Horizontal blur", reduced);
        let glass = blur_image(device, "Glass material", reduced);
        let uniforms = [0, 1].map(|axis| {
            let params = Self::params(size, density, material, axis);
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Glass kernel"),
                contents: params.map(f32::to_ne_bytes).as_flattened(),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
        });
        let horizontal = bind_pass(
            device,
            pipeline,
            sampler,
            &targets.source,
            &uniforms[0],
            None,
            None,
        );
        let vertical = bind_pass(
            device,
            pipeline,
            sampler,
            &intermediate,
            &uniforms[1],
            None,
            None,
        );
        let id = renderer.register_native_texture(device, &glass, wgpu::FilterMode::Linear);
        Self {
            bands: GlassBands::default(),
            passes: [(horizontal, intermediate), (vertical, glass)],
            uniforms,
            density,
            material,
            id,
        }
    }

    fn update(
        &mut self,
        queue: &wgpu::Queue,
        size: [u32; 2],
        density: f32,
        material: GlassMaterial,
    ) {
        if self.density == density && self.material == material {
            return;
        }
        for (axis, buffer) in self.uniforms.iter().enumerate() {
            let params = Self::params(size, density, material, axis);
            queue.write_buffer(buffer, 0, params.map(f32::to_ne_bytes).as_flattened());
        }
        self.density = density;
        self.material = material;
    }
}

impl Blur {
    fn pipeline(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        fragment: &str,
    ) -> wgpu::RenderPipeline {
        Self::pipeline_for(device, shader, fragment, TextureFormat::Rgba8Unorm)
    }

    fn pipeline_for(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        fragment: &str,
        format: TextureFormat,
    ) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(fragment),
            layout: None,
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(if fragment == "search_fade" {
                    "search_vertex"
                } else {
                    "fullscreen"
                }),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fragment),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: None,
            multiview: None,
            cache: None,
        })
    }

    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("blur.wgsl"));
        let pipeline = Self::pipeline(device, &shader, "gaussian");
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            shader,
            // One entry for each supported search resolve target format.
            search_pipelines: miuix::RuntimeShaderCache::new(
                std::num::NonZeroUsize::new(2).unwrap(),
            ),
            search_fade: None,
            foreground_pipeline: None,
            progressive_pipeline: None,
            sampler,
            targets: None,
            full_region: false,
        }
    }

    pub fn release(&mut self, renderer: &mut Renderer) {
        if let Some(targets) = self.targets.take() {
            if let Some(shared) = targets.shared {
                renderer.free_texture(&shared.id);
            }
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
        if self
            .targets
            .as_ref()
            .is_some_and(|t| t.size != size || t.format != format)
        {
            self.release(renderer);
        }
        let targets = self.targets.get_or_insert_with(|| {
            let scene = target_texture(device, "Pre-glass scene", size, format);
            // egui expects gamma-encoded bytes, even on an sRGB swapchain.
            let source = scene.create_view(&wgpu::TextureViewDescriptor {
                format: Some(format.remove_srgb_suffix()),
                ..Default::default()
            });
            Targets {
                markers: FrameMarkers::default(),
                scene: scene.create_view(&Default::default()),
                search_pass: None,
                source,
                scratch: None,
                layers: Vec::new(),
                groups: Vec::new(),
                format,
                size,
                density,
                material,
                shared: None,
            }
        });
        targets.density = density;
        targets.material = material;
        targets
    }

    /// Convert screen-space UVs to each layer's local coordinates before the
    /// renderer uploads its vertex buffer. Clipping must not restart a gradient.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut Renderer,
        jobs: &mut Vec<ClippedPrimitive>,
        effects: FrameEffects,
        captures: &mut Vec<Capture>,
    ) {
        let config = effects.config;
        let overlay = effects.overlay;
        separate_regions(jobs);
        let t = self.targets.as_mut().expect("prepared blur targets");
        captures.clear();
        let mut needs_scratch = false;
        let mut first_glass = None;
        let mut count = 0;
        let mut page_end = None;
        let mut before_scrim = None;
        let mut results = None;
        let mut search_start = None;
        self.search_fade = None;
        // A trailing action and its enclosing navigation bar can both
        // disappear in one frame. Pair the inner marker before its parent.
        let FrameMarkers {
            bar_layers,
            previews,
            navigation,
        } = t.markers.begin();
        let mut groups = 0;
        let mut cursor = 0;
        while cursor < jobs.len() {
            let index = cursor;
            if let Some(marker) = boundary(&jobs[index]) {
                let removed = jobs.remove(index);
                match marker {
                    // Both levels in GlassDialogDemo.kt share pageBackdrop.
                    // Keep the first boundary for nested dialogs, but leave
                    // unrelated popup captures at their own draw positions.
                    Boundary::BeforeScrim(scrim) => {
                        before_scrim = Some((*page_end.get_or_insert(index), scrim));
                    }
                    Boundary::Search => {
                        if let Primitive::Callback(callback) = removed.primitive {
                            let rect = callback.rect.intersect(removed.clip_rect);
                            results = rect.is_positive().then_some((index, rect));
                        }
                    }
                    Boundary::FadeStart(page, alpha) => {
                        search_start = navigation.is_empty().then_some((index, page, alpha));
                    }
                    Boundary::FadeEnd(surface, progress) => {
                        if let Some((start, page, alpha)) = search_start.take()
                            && navigation.is_empty()
                        {
                            self.search_fade = search_fade::Fade::new(
                                &jobs[start..index],
                                start,
                                page,
                                surface,
                                alpha,
                                progress,
                            );
                        }
                    }
                    Boundary::Bar { sigma_px } => bar_layers.push((index, sigma_px)),
                    Boundary::Preview(effect, rect) => previews.push((index, effect, rect)),
                    Boundary::Squircle => {
                        // Expand after egui moves the layer, before update_buffers.
                        // Revisit this index to consume the ordinary group markers.
                        if let Some(group) = super::squircle::group(&removed, t.density, t.size) {
                            jobs.splice(index..index, group);
                        }
                    }
                    Boundary::NavStart => {
                        navigation.push((
                            index,
                            page_end.take(),
                            before_scrim.take(),
                            results.take(),
                        ));
                    }
                    Boundary::NavEnd(mesh, original) => {
                        let Some((start, parent_end, parent_scrim, parent_results)) =
                            navigation.pop()
                        else {
                            continue;
                        };
                        page_end = parent_end;
                        before_scrim = parent_scrim;
                        results = parent_results;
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
                        let scale =
                            egui::vec2(t.density / t.size[0] as f32, t.density / t.size[1] as f32);
                        jobs.insert(index, navigation_mask(removed, mesh, original, *id, scale));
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
            let (prefix, rest) = jobs.split_at_mut(index);
            let (job, tail) = rest.split_first_mut().expect("current draw");
            let Primitive::Mesh(mesh) = &mut job.primitive else {
                continue;
            };
            // A moving page has its own inline backdrop. The global shared
            // capture may belong to a different page or an earlier group.
            let inline = mesh.texture_id == BACKDROP && !navigation.is_empty();
            let search = mesh.texture_id == SEARCH;
            let glass_nav = mesh.texture_id == GLASS_NAV || search;
            let material = if search {
                effects.search
            } else if inline || glass_nav {
                t.material
            } else {
                overlay
            };
            let (overlay_dark, overlay_preset) = material.uniforms();
            let mode = match mesh.texture_id {
                GLASS_NAV | SEARCH => 5.0 + f32::from(overlay_dark),
                BACKDROP if inline => 5.0 + f32::from(overlay_dark),
                BACKDROP => {
                    if first_glass.is_none() {
                        captures.push(Capture {
                            index,
                            isolated_from: None,
                            direct: None,
                            layer: None,
                        });
                        first_glass = Some(index);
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
                FLOATING_NAV | DOCKED_NAV => 7.0,
                TEXTURE | BAR | NAV => 2.0,
                PROGRESSIVE => 3.0,
                FOREGROUND => 4.0,
                OVERLAY => 5.0 + f32::from(overlay_dark),
                _ => continue,
            };
            let popup = mesh.texture_id == OVERLAY;
            let dialog = if popup { before_scrim.take() } else { None };
            let source_end = if search {
                results.map_or(index, |(end, _)| end)
            } else {
                dialog.map_or(index, |(end, _)| end)
            };
            let isolated = if mesh.texture_id == BAR {
                bar_layers.pop()
            } else {
                None
            };
            // Only a matching marker may override a progressive band. Search,
            // refresh and load-more headers always fade from the top.
            let progressive = mesh.texture_id == PROGRESSIVE;
            let demo = previews
                .iter()
                .rposition(|(_, effect, _)| effect.texture == mesh.texture_id)
                .map(|i| previews.remove(i));
            let mask_start = demo
                .filter(|_| mesh.texture_id == FOREGROUND)
                .map(|(start, _, _)| start);
            let tint = effects.navigation_tint(mesh.texture_id);
            let nav = glass_nav || tint.is_some() || (mesh.texture_id == NAV && demo.is_none());
            let config = if let Some((_, effect, _)) = demo {
                effect.config
            } else if progressive {
                Config {
                    direction: 0,
                    radius: miuix::GlassTopAppBar::PROGRESSIVE_BLUR_RADIUS,
                    ..Default::default()
                }
            } else if nav {
                Config {
                    radius: 25.,
                    ..Default::default()
                }
            } else if isolated.is_some() || popup || inline {
                // Overlay materials supply their own blur and color operations.
                Config::default()
            } else {
                config
            };
            let mut sigma = if let Some((_, sigma_px)) = isolated {
                sigma_px
            } else if popup || inline || glass_nav {
                material.sigma() * t.density
            } else {
                config.radius.clamp(0., 100.) * RADIUS_TO_SIGMA * t.density
            };
            // BlurEffect.kt omits the fixed Gaussian when variance <= 0.25.
            // A progressive ramp has its own independent radius threshold.
            if demo.is_some() && !progressive && sigma <= 0.5 {
                sigma = 0.;
            }
            let ramp = progressive.then(|| progressive_ramp(mesh, t.density, config));
            let reach = if progressive {
                (2. * sigma - 1.).max(0.)
            } else {
                3. * sigma
            };
            let padding = reach.ceil() as u32 + 1;
            let inset = if mesh.texture_id == TEXTURE
                && let Some((_, _, recording)) = demo
            {
                foreground::inset_region(mesh, recording, t.size, t.density, sigma)
            } else {
                None
            };
            // Only the progressive demo encloses a wallpaper mesh between
            // its Preview marker and the output.
            let mut shift = egui::Vec2::ZERO;
            let wallpaper = if progressive
                && let Some((start, _, rect)) = demo
                && let [source] = &mut prefix[start..]
                && let Primitive::Mesh(source) = &mut source.primitive
                && matches!(source.texture_id, TextureId::Managed(_))
            {
                let (clip, offset) = fit_wallpaper(source, rect, t.density, t.size, sigma, padding);
                shift = offset;
                Some((start, clip))
            } else {
                None
            };
            // Direct wide Gaussians space their taps apart. At 2x a 60 dp
            // popup samples every third source pixel, preserving stripes.
            // Use the same prefiltered grid as glass bars whenever an initial
            // half-size recording fits the requested blur.
            let reduced_glass = (popup || inline) && foreground::level(sigma, 0.) >= 2.;
            let mut region = Rect::NOTHING;
            if nav || reduced_glass {
                region = navigation_region(mesh, t.size);
            } else if let Some(inset) = inset {
                region = inset;
            } else if isolated.is_some() || mask_start.is_some() || progressive {
                // A fractional crop would resample sharp text edges and the
                // clear end of a progressive band twice.
                let pixels = egui::vec2(t.size[0] as f32, t.size[1] as f32);
                for vertex in &mut mesh.vertices {
                    let pos = vertex.pos.to_vec2() * t.density + shift;
                    vertex.uv = (pos / pixels).to_pos2();
                    region.extend_with(pos.to_pos2());
                }
                if let Some((_, rect)) = wallpaper {
                    // The outer Card's AA fringe belongs to the final mask.
                    // Including it before reduction shifts every 2x box by a
                    // pixel relative to the rectangular layerBackdrop.
                    let card = Rect::from_min_max(
                        (rect.min.to_vec2() * t.density)
                            .round()
                            .max(egui::Vec2::ZERO)
                            .to_pos2(),
                        (rect.max.to_vec2() * t.density)
                            .round()
                            .min(pixels)
                            .to_pos2(),
                    );
                    if card.is_positive() {
                        region = card;
                    }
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
            let tiered = progressive && progressive::exponent(sigma) != 0;
            let fixed = nav || reduced_glass || mask_start.is_some() || inset.is_some();
            needs_scratch |= !fixed && !tiered;
            // The header can gain a progressive band and temporary title layers
            // ahead of a stable bar. Reorder only the as-yet unclaimed suffix.
            if nav
                && t.layers.get(count).is_some_and(|l| !l.nav)
                && let Some(i) = t.layers[count..].iter().position(|l| l.nav)
            {
                t.layers.swap(count, count + i);
            }
            let reserve = !nav
                && t.layers.get(count).is_some_and(|l| l.nav)
                && tail.iter().any(|j| {
                    matches!(&j.primitive, Primitive::Mesh(m) if matches!(m.texture_id, NAV | GLASS_NAV | SEARCH | FLOATING_NAV | DOCKED_NAV))
                });
            let incompatible = t
                .layers
                .get(count)
                .is_some_and(|l| l.mask.is_some() != mask_start.is_some());
            if incompatible && !reserve {
                renderer.free_texture(&t.layers.remove(count).id);
            }
            let mut filters = || {
                if fixed {
                    LayerFilters::Foreground(Foreground::new(device))
                } else if tiered {
                    LayerFilters::Progressive(Box::default())
                } else {
                    let scratch = t.scratch.get_or_insert_with(|| {
                        blur_image(device, "Blur horizontal scratch", t.size)
                    });
                    LayerFilters::Screen(Box::new([&t.source, &*scratch].map(|source| {
                        FilterPass::new(device, &self.pipeline, &self.sampler, source, None, None)
                    })))
                }
            };
            if reserve || incompatible || count == t.layers.len() {
                let output = blur_image(device, "Blur region", extent);
                // The shared egui renderer writes a transparent, screen-aligned
                // glyph mask only for ForegroundBlurDemo's DstIn pass.
                let mask = mask_start.map(|_| {
                    target_texture(device, "Foreground coverage", t.size, t.format)
                        .create_view(&Default::default())
                });
                let id =
                    renderer.register_native_texture(device, &output, wgpu::FilterMode::Linear);
                t.layers.insert(
                    count,
                    Layer {
                        region,
                        size: extent,
                        output,
                        mask,
                        id,
                        passes: filters(),
                        nav,
                    },
                );
            } else if matches!(t.layers[count].passes, LayerFilters::Progressive(_)) != tiered
                || matches!(t.layers[count].passes, LayerFilters::Foreground(_)) != fixed
            {
                // A slot may switch between an ordinary bar, a transition
                // and a progressive band while retaining its output texture.
                t.layers[count].passes = filters();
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
            layer.nav = nav;
            if let (Some(start), Some(mask)) = (mask_start, &layer.mask) {
                captures.push(Capture {
                    index,
                    isolated_from: Some(start),
                    direct: Some(mask.clone()),
                    layer: None,
                });
            }
            let ink = mask_start
                .filter(|_| !self.full_region)
                .and_then(|start| coverage_bounds(prefix, start, t.density));
            let mut recorded = None;
            let mut params = Params::default();
            params[2..8].copy_from_slice(&[
                sigma,
                mode,
                region.left(),
                region.top(),
                region.right(),
                region.bottom(),
            ]);
            if let Some(mut ramp) = ramp {
                let axis = usize::from(ramp[0] == 0.);
                ramp[1] += shift[axis];
                params[8..12].copy_from_slice(&ramp);
            } else if popup || inline || glass_nav {
                params[8] = overlay_preset;
            }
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
                    // 2: known opaque input, 1: ordinary DstIn, 0: no mask.
                    if ink.is_some() {
                        2.
                    } else {
                        f32::from(layer.mask.is_some())
                    },
                    1.,
                ]);
                // Blur only the example's own backdrop, not nearby controls.
                let size = egui::vec2(t.size[0] as f32, t.size[1] as f32);
                let rect = wallpaper.map_or(rect, |(_, clip)| clip);
                let mut min = rect.min.to_vec2() * t.density;
                let mut max = rect.max.to_vec2() * t.density;
                if progressive || inset.is_some() {
                    // Clamp to the recorded backdrop's first and last texel
                    // centers even at fractional point-to-pixel scales.
                    min = min.round();
                    max = max.round().max(min + egui::Vec2::splat(1.));
                }
                let lo = (min + egui::Vec2::splat(0.5)) / size;
                let hi = (max - egui::Vec2::splat(0.5)) / size;
                params[20..24].copy_from_slice(&[lo.x, lo.y, hi.x, hi.y]);
                if !self.full_region && (mask_start.is_none() || ink.is_some()) {
                    recorded = Some(Rect::from_min_max(lo.to_pos2(), hi.to_pos2()));
                }
            } else if let Some(tint) = tint {
                params[15] = miuix::GlassDefaults::NOISE_COEFFICIENT;
                params[24..].copy_from_slice(&tint);
            } else if popup || inline || glass_nav {
                if glass_nav {
                    params[15] = miuix::GlassDefaults::NOISE_COEFFICIENT;
                }
                params[24..].copy_from_slice(&material.tint(dialog.is_some()));
                if let Some((_, scrim)) = dialog
                    && scrim.a() > 0
                {
                    // Premultiplied SrcAtop input. Search uses these four
                    // lanes for recording bounds and never has a scrim.
                    params[9] = 1.;
                    params[20..24].copy_from_slice(&scrim.to_array().map(|v| f32::from(v) / 255.));
                }
                if search && let Some((_, rect)) = results {
                    // The list excludes the keyboard and rail. Keep reads
                    // within its texel centers, even during a page transform.
                    params[19] = 1.;
                    for i in 0..2 {
                        let side = t.size[i] as f32;
                        let min = (rect.min[i] * t.density).round().clamp(0., side - 1.);
                        let max = (rect.max[i] * t.density).round().clamp(min + 1., side);
                        params[20 + i] = (min + 0.5) / side;
                        params[22 + i] = (max - 0.5) / side;
                    }
                }
            }
            match &mut layer.passes {
                LayerFilters::Screen(passes) => {
                    // Match the effect's recording level even when this small
                    // preview shares a full-sized scratch texture.
                    if demo.is_some()
                        && !progressive
                        && params[15] <= NOISE_GRAIN_THRESHOLD
                        && foreground::level(sigma, extent[0].max(extent[1]) as f32) > 1.
                    {
                        params[15] = 0.;
                    }
                    for (axis, pass) in passes.iter_mut().enumerate() {
                        params[axis] = 1.0 / t.size[axis] as f32;
                        pass.update(queue, params);
                        params[axis] = 0.;
                    }
                }
                LayerFilters::Foreground(filter) => {
                    let pipeline = self
                        .foreground_pipeline
                        .get_or_insert_with(|| Self::pipeline(device, &self.shader, "foreground"));
                    filter.prepare(
                        Recording {
                            device,
                            queue,
                            pipeline,
                            sampler: &self.sampler,
                            source: &t.source,
                            mask: layer.mask.as_ref(),
                            screen: t.size,
                        },
                        params,
                        ink,
                        self.full_region,
                    );
                }
                LayerFilters::Progressive(filter) => {
                    let pipeline = self.progressive_pipeline.get_or_insert_with(|| {
                        Self::pipeline(device, &self.shader, "progressive_level")
                    });
                    filter.prepare(
                        Recording {
                            device,
                            queue,
                            pipeline,
                            sampler: &self.sampler,
                            source: &t.source,
                            mask: None,
                            screen: t.size,
                        },
                        params,
                        t.density,
                    );
                }
            }
            for vertex in &mut mesh.vertices {
                vertex.uv = ((vertex.uv - region.min) / region.size()).to_pos2();
            }
            mesh.texture_id = layer.id;
            // Keep the output's scissor but let the kernel read across a
            // partially scrolled viewport.
            let isolated_from = if let Some((start, rect)) = wallpaper {
                prefix[start].clip_rect = rect;
                Some(start)
            } else {
                isolated.map(|(start, _)| start)
            };
            captures.push(Capture {
                index: source_end,
                isolated_from,
                direct: None,
                layer: Some(LayerPass {
                    index: count,
                    padding,
                    recorded,
                    ink,
                }),
            });
            count += 1;
        }
        for layer in t.layers.drain(count..) {
            renderer.free_texture(&layer.id);
        }
        for (_, id) in t.groups.drain(groups..) {
            renderer.free_texture(&id);
        }
        if !needs_scratch {
            t.scratch = None;
        }
        if let Some(first) = first_glass {
            if let Some(shared) = &mut t.shared {
                shared.update(queue, t.size, t.density, t.material);
            } else {
                t.shared = Some(SharedGlass::new(
                    device,
                    renderer,
                    &self.pipeline,
                    &self.sampler,
                    t,
                ));
            }
            // All UVs and layer IDs are final. Compute the bands once, before
            // the source replay as well as before the two Gaussian draws.
            let shared = t.shared.as_mut().expect("prepared glass");
            shared.bands.prepare(
                &mut jobs[first..],
                shared.id,
                t.size.map(|n| n.div_ceil(2)),
                t.density * 0.5,
                self.full_region,
            );
        } else if let Some(shared) = t.shared.take() {
            renderer.free_texture(&shared.id);
        }
    }

    pub fn scene_clip(&self, capture: &Capture) -> Option<Rect> {
        let targets = self.targets.as_ref()?;
        // A direct search fade consumes the entire scene even when the
        // preceding glass capture was confined to one corner.
        if capture.direct.is_some() {
            return None;
        }
        let Some(pass) = &capture.layer else {
            let shared = targets.shared.as_ref()?;
            return shared.bands.active()?.scene_clip(
                targets.size,
                targets.density,
                shared.padding(),
            );
        };
        let layer = &targets.layers[pass.index];
        let LayerFilters::Foreground(filter) = &layer.passes else {
            return None;
        };
        filter.scene_clip(targets.size, targets.density)
    }

    pub fn apply(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        capture: Capture,
        recorder: &mut impl work::Recorder,
    ) {
        let t = self.targets.as_ref().expect("prepared glass targets");
        if let Some(filter) = capture.layer {
            let layer = &t.layers[filter.index];
            match &layer.passes {
                LayerFilters::Screen(passes) => {
                    let scratch = t.scratch.as_ref().expect("prepared blur scratch");
                    Self::draw_pass(
                        &self.pipeline,
                        encoder,
                        &passes[0].bind,
                        (scratch, t.size),
                        [filter.horizontal_scissor(layer.region, t.size)],
                        work::Filter::Screen,
                        recorder,
                    );
                    Self::draw_pass(
                        &self.pipeline,
                        encoder,
                        &passes[1].bind,
                        (&layer.output, layer.size),
                        [[0, 0, layer.size[0], layer.size[1]]],
                        work::Filter::Screen,
                        recorder,
                    );
                }
                LayerFilters::Foreground(levels) => levels.draw(
                    self.foreground_pipeline
                        .as_ref()
                        .expect("foreground pipeline"),
                    encoder,
                    layer,
                    filter.ink,
                    t.size,
                    recorder,
                ),
                LayerFilters::Progressive(levels) => levels.draw(
                    self.progressive_pipeline
                        .as_ref()
                        .expect("progressive pipeline"),
                    encoder,
                    layer,
                    self.full_region,
                    recorder,
                ),
            }
            return;
        }
        let shared = t.shared.as_ref().expect("prepared glass");
        let Some(bands) = shared.bands.active() else {
            return;
        };
        let reduced = t.size.map(|side| side.div_ceil(2));
        for (i, (bind, target)) in shared.passes.iter().enumerate() {
            let padding = if i == 0 { shared.padding() } else { 0 };
            Self::draw_pass(
                &self.pipeline,
                encoder,
                bind,
                (target, reduced),
                bands.scissors(padding),
                work::Filter::Shared,
                recorder,
            );
        }
    }

    fn draw_pass(
        pipeline: &wgpu::RenderPipeline,
        encoder: &mut wgpu::CommandEncoder,
        bind: &wgpu::BindGroup,
        (target, size): (&TextureView, [u32; 2]),
        scissors: impl IntoIterator<Item = [u32; 4]>,
        filter: work::Filter,
        recorder: &mut impl work::Recorder,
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
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind, &[]);
        // Keep all bands in a single pass. A new render pass would clear the
        // previous bands, and a viewport change would rebase the screen UVs.
        for ([x, y, w, h], changed) in scissor_changes(size, scissors) {
            if changed {
                pass.set_scissor_rect(x, y, w, h);
            }
            pass.draw(0..3, 0..1);
            recorder.draw(filter, [w, h]);
        }
    }
}

// Each new wgpu pass starts with the full attachment scissor. Preserve every
// draw, including a return to full coverage after a narrower band.
fn scissor_changes(
    [w, h]: [u32; 2],
    scissors: impl IntoIterator<Item = [u32; 4]>,
) -> impl Iterator<Item = ([u32; 4], bool)> {
    let mut current = [0, 0, w, h];
    scissors.into_iter().map(move |rect| {
        let changed = current != rect;
        current = rect;
        (rect, changed)
    })
}

// A foreground capture replays the ordinary meshes onto opaque white. A
// callback can overwrite alpha or paint outside its rectangle. In that case
// retain the original shader path and the full padded scratch.
fn coverage_bounds(prefix: &[ClippedPrimitive], start: usize, density: f32) -> Option<Rect> {
    if prefix[..start]
        .iter()
        .any(|job| matches!(job.primitive, Primitive::Callback(_)))
    {
        return None;
    }
    let mut ink = Rect::NOTHING;
    for job in &prefix[start..] {
        let Primitive::Mesh(mesh) = &job.primitive else {
            return None;
        };
        // Keep whole triangle bounds, then intersect with the scissor
        // used when drawing this mesh into the transparent coverage target.
        let mut bounds = Rect::NOTHING;
        for v in &mesh.vertices {
            let p = v.pos * density;
            if !p.is_finite() {
                return None;
            }
            bounds.extend_with(p);
        }
        if job.clip_rect.is_finite() {
            let pixel = |v: egui::Pos2| (v.to_vec2() * density).round().to_pos2();
            bounds = bounds.intersect(Rect::from_min_max(
                pixel(job.clip_rect.min),
                pixel(job.clip_rect.max),
            ));
        }
        if bounds.is_positive() {
            ink = ink.union(bounds);
        }
    }
    // Rasterization and linear filtering each get one physical pixel.
    ink.is_positive().then(|| ink.expand(2.))
}

impl LayerPass {
    fn horizontal_scissor(&self, region: Rect, [w, h]: [u32; 2]) -> [u32; 4] {
        let screen = egui::vec2(w as f32, h as f32);
        let pixels = |r: Rect| {
            Rect::from_min_max(
                (r.min.to_vec2() * screen).to_pos2(),
                (r.max.to_vec2() * screen).to_pos2(),
            )
        };
        let output = pixels(region);
        // Keep the exact integer crop for unsupported and off-screen inputs.
        let padded = |r: Rect, y_pad: u32| {
            let x = (r.left().floor() as u32).saturating_sub(1).min(w - 1);
            let y = (r.top().floor() as u32).saturating_sub(y_pad).min(h - 1);
            let right = (r.right().ceil() as u32).saturating_add(1).clamp(x + 1, w);
            let bottom = (r.bottom().ceil() as u32)
                .saturating_add(y_pad)
                .clamp(y + 1, h);
            Rect::from_min_max(
                egui::pos2(x as f32, y as f32),
                egui::pos2(right as f32, bottom as f32),
            )
        };
        let mut scratch = padded(output, self.padding);
        if let Some(recorded) = self.recorded {
            let limits = pixels(recorded);
            let needed = self.ink.map_or(output, |ink| ink.intersect(output));
            if limits.is_finite() && !limits.is_negative() && needed.is_positive() {
                // Vertical samples read only within these bounds. Clamp both
                // ends independently: even a wholly disjoint interval reads
                // the nearest edge. Include both bilinear neighbors.
                let taps = needed.expand2(egui::vec2(0., (self.padding - 1) as f32));
                let reads = Rect::from_min_max(limits.clamp(taps.min), limits.clamp(taps.max));
                let reduced = scratch.intersect(padded(reads, 1));
                if reduced.is_positive() {
                    scratch = reduced;
                }
            }
        }
        [
            scratch.left() as u32,
            scratch.top() as u32,
            scratch.width() as u32,
            scratch.height() as u32,
        ]
    }
}

#[cfg(test)]
#[path = "blur/footprint_tests.rs"]
mod footprint_tests;

fn bind_pass(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    sampler: &wgpu::Sampler,
    view: &TextureView,
    buffer: &wgpu::Buffer,
    mask: Option<&TextureView>,
    extra: Option<Extra<'_>>,
) -> wgpu::BindGroup {
    let entries = [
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
        match extra {
            Some(Extra::Sharp(view)) => wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(view),
            },
            Some(Extra::Weights(weights)) => wgpu::BindGroupEntry {
                binding: 4,
                resource: weights.as_entire_binding(),
            },
            None => wgpu::BindGroupEntry {
                // Omitted from the four-entry bind group below.
                binding: 4,
                resource: buffer.as_entire_binding(),
            },
        },
    ];
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Blur pass"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: if extra.is_some() {
            &entries
        } else {
            &entries[..4]
        },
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

    #[test]
    fn scissor_commands_follow_attachment_state_without_skipping_draws() {
        let size = [719_u32, 1563].map(|n| n.div_ceil(2));
        let full = [0, 0, 360, 782];
        let top = [0, 0, 360, 40];
        let bottom = [0, 742, 360, 40];
        let bands = [full, top, top, bottom, full];
        assert!(
            scissor_changes(size, bands)
                .eq(bands.into_iter().zip([false, true, false, true, true]))
        );
        // A fresh pass starts from its own attachment size, never the old band.
        assert!(scissor_changes(size, [top]).eq([(top, true)]));
        assert!(scissor_changes([360, 40], [top]).eq([(top, false)]));
    }

    #[test]
    fn split_regions_keep_first_buffers_and_preserve_neighboring_draws() {
        let clip = Rect::from_min_size(pos2(5., 3.), vec2(320., 120.));
        let quad = |id, x| {
            let mut mesh = egui::Mesh::with_texture(id);
            let rect = Rect::from_min_size(pos2(x, 9.), vec2(12., 24.));
            mesh.add_rect_with_uv(rect, rect.shrink(2.), Color32::from_gray(x as u8));
            mesh
        };
        let a = quad(SEARCH, 15.);
        let b = quad(SEARCH, 37.);
        let c = quad(SEARCH, 51.);
        let mut batch = a.clone();
        batch.append_ref(&b);
        batch.append_ref(&c);
        let buffers = (batch.vertices.as_ptr(), batch.indices.as_ptr());
        let mut custom = batch.clone();
        custom.indices.swap(1, 2);
        let mut shared = batch.clone();
        shared.texture_id = BACKDROP;
        let mut jobs =
            Vec::from(
                [shared.clone(), batch, custom.clone()].map(|mesh| ClippedPrimitive {
                    clip_rect: clip,
                    primitive: Primitive::Mesh(mesh),
                }),
            );
        for _ in 0..2 {
            separate_regions(&mut jobs);
            let expected = [&shared, &a, &b, &c, &custom];
            assert_eq!(jobs.len(), expected.len());
            for (job, expected) in jobs.iter().zip(expected) {
                let Primitive::Mesh(mesh) = &job.primitive else {
                    panic!()
                };
                assert_eq!(job.clip_rect, clip);
                assert_eq!(mesh, expected);
            }
            let Primitive::Mesh(first) = &jobs[1].primitive else {
                panic!()
            };
            assert_eq!((first.vertices.as_ptr(), first.indices.as_ptr()), buffers);
        }
    }

    #[test]
    fn shared_dither_uses_the_host_float_lane_without_extra_bindings() {
        use wgpu::naga::{
            AddressSpace, Expression, Scalar, TypeInner, VectorSize,
            front::wgsl,
            valid::{Capabilities, ValidationFlags, Validator},
        };

        // Validate the module that Blur::new loads, including its three
        // dither sites. The default WebGPU feature set needs no shader-f16.
        let module = wgsl::parse_str(include_str!("blur.wgsl")).unwrap();
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap();
        let vector = |size| TypeInner::Vector {
            size,
            scalar: Scalar::F32,
        };
        let (_, params) = module
            .global_variables
            .iter()
            .find(|(_, g)| g.name.as_deref() == Some("params"))
            .unwrap();
        assert_eq!(params.space, AddressSpace::Uniform);
        let binding = params.binding.as_ref().unwrap();
        assert_eq!((binding.group, binding.binding), (0, 2));
        let TypeInner::Struct { members, span } = &module.types[params.ty].inner else {
            panic!("expected BlurParams");
        };
        assert_eq!(*span as usize, size_of::<Params>());
        let controls = members
            .iter()
            .find(|m| m.name.as_deref() == Some("controls"))
            .unwrap();
        assert_eq!(module.types[controls.ty].inner, vector(VectorSize::Quad));
        // controls.w carries params[15] without color or half conversion.
        assert_eq!(
            controls.offset as usize + 3 * size_of::<f32>(),
            15 * size_of::<f32>()
        );

        let (_, dither) = module
            .functions
            .iter()
            .find(|(_, f)| f.name.as_deref() == Some("hash_dither"))
            .unwrap();
        assert_eq!(dither.arguments.len(), 3);
        let arg = |i: usize| &module.types[dither.arguments[i].ty].inner;
        assert_eq!(*arg(0), vector(VectorSize::Quad));
        assert_eq!(*arg(1), vector(VectorSize::Bi));
        assert_eq!(*arg(2), TypeInner::Scalar(Scalar::F32));
        assert_eq!(dither.result.as_ref().unwrap().ty, dither.arguments[0].ty);
        assert!(
            !dither
                .expressions
                .iter()
                .any(|(_, e)| matches!(e, Expression::GlobalVariable(_)))
        );
    }

    #[test]
    fn nav_end_reuses_unique_buffers_and_preserves_retained_callbacks() {
        let rect = Rect::from_min_max(pos2(3., 7.), pos2(130., 91.));
        let clip_rect = rect.shrink(1.);
        let scale = vec2(1.75 / 321., 1.75 / 245.);
        let target = TextureId::User(17);
        let buffers = |mesh: &egui::Mesh| (mesh.vertices.as_ptr(), mesh.indices.as_ptr());
        for shared in [false, true] {
            let mesh = crate::gpu::navigation_mesh(
                &[
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                ],
                0.75,
                1.75,
            );
            assert!(!mesh.vertices.is_empty() && !mesh.indices.is_empty());
            let original = buffers(&mesh);
            let end = Boundary::NavEnd(std::sync::Arc::new(mesh), rect);
            let egui::Shape::Callback(callback) = crate::gpu::marker(rect, end) else {
                panic!("expected navigation marker");
            };
            let retained = shared.then(|| callback.clone());
            let marker = ClippedPrimitive {
                clip_rect,
                primitive: Primitive::Callback(callback),
            };
            assert!(is_backdrop(&marker));
            let Some(Boundary::NavEnd(mesh, reference)) = boundary(&marker) else {
                panic!("missing navigation mesh");
            };
            let result = navigation_mask(marker, mesh, reference, target, scale);
            assert_eq!(result.clip_rect, clip_rect);
            let Primitive::Mesh(mesh) = result.primitive else {
                panic!("missing mask");
            };
            assert_eq!(mesh.texture_id, target);
            assert!(
                mesh.vertices
                    .iter()
                    .all(|v| v.uv == (v.pos.to_vec2() * scale).to_pos2())
            );
            if let Some(callback) = retained {
                let Some(Boundary::NavEnd(source, _)) =
                    callback.callback.downcast_ref::<Boundary>()
                else {
                    panic!("lost retained navigation mesh");
                };
                assert_eq!(buffers(source), original);
                assert_ne!(mesh.vertices.as_ptr(), original.0);
                assert_ne!(mesh.indices.as_ptr(), original.1);
                assert_eq!(source.texture_id, TextureId::default());
                assert!(source.vertices.iter().all(|v| v.uv == Pos2::ZERO));
            } else {
                assert_eq!(buffers(&mesh), original);
            }
        }
    }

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
    fn search_pills_share_results_before_the_header_and_clamp_to_the_list() -> crate::gpu::Result<()>
    {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let size = [333, 155];
        let results = Rect::from_min_max(pos2(26., 14.), pos2(306., 130.));
        let pills = [
            Rect::from_min_max(pos2(28., 15.), pos2(145., 64.)),
            Rect::from_min_max(pos2(251., 15.), pos2(304., 64.)),
        ];
        let mut render = |list, outside, header| {
            snapshot(&mut gpu, size, |p, screen| {
                p.rect_filled(screen, 0., outside);
                p.rect_filled(results, 0., list);
                p.add(crate::gpu::marker(results, Boundary::Search));
                p.rect_filled(results, 0., header);
                backdrop(p, SEARCH, pills[0]);
                p.rect_filled(pills[1], 0., Color32::BLACK);
                backdrop(p, SEARCH, pills[1]);
            })
        };
        let red = render(Color32::RED, Color32::WHITE, Color32::GREEN)?;
        let same = render(Color32::RED, Color32::BLACK, Color32::YELLOW)?;
        let blue = render(Color32::BLUE, Color32::BLACK, Color32::GREEN)?;
        for pill in pills {
            for point in [
                pill.center(),
                pill.left_top() + vec2(2., 2.),
                pill.right_top() + vec2(-2., 2.),
            ] {
                let i = (point.y as usize * size[0] as usize + point.x as usize) * 4;
                assert_eq!(&red[i..i + 4], &same[i..i + 4], "{point:?}");
                assert!(red[i] > red[i + 2]);
                assert!(blue[i] < blue[i + 2]);
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn header_insertion_does_not_evict_the_navigation_recording() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let mut nav_id = None;
        for header in [false, true, true, false, true, false] {
            let _ = snapshot(&mut gpu, [257, 419], |p, screen| {
                p.rect_filled(screen, 0., Color32::BLUE);
                if header {
                    backdrop(
                        p,
                        PROGRESSIVE,
                        Rect::from_min_size(Pos2::ZERO, vec2(257., 86.)),
                    );
                }
                backdrop(
                    p,
                    NAV,
                    Rect::from_min_size(pos2(30., 342.), vec2(197., 52.)),
                );
            })?;
            let t = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            assert_eq!(t.layers.len(), 1 + usize::from(header));
            let last = t.layers.last().unwrap();
            assert_eq!(*nav_id.get_or_insert(last.id), last.id);
            assert!(last.nav);
        }
        Ok(())
    }

    #[test]
    fn shared_kernel_preserves_odd_texels_and_uses_the_current_material_and_scale() {
        let thin = GlassMaterial::Thin(false);
        let horizontal = SharedGlass::params([101, 203], 1., thin, 0);
        let vertical = SharedGlass::params([101, 203], 1.75, GlassMaterial::Popup(true), 1);
        assert_eq!(&horizontal[0..4], &[2. / 101., 0., 4.5, 0.]);
        assert_eq!(&vertical[0..4], &[0., 1. / 102., 23.625, 1.]);
        assert_eq!(vertical[8], 1.);
        assert_eq!(&horizontal[24..], &[0.; 4]);
        let tint = GlassMaterial::TonalThin(false, Color32::RED);
        let tonal = SharedGlass::params([100, 202], 2., tint, 1);
        assert_eq!(&tonal[24..], &[1., 0., 0., 0.6]);
    }

    #[test]
    fn shared_glass_uses_complete_block_centers_in_each_input_grid() {
        let thin = GlassMaterial::Thin(false);
        let bounds = |size, axis| SharedGlass::params(size, 1.75, thin, axis)[20..24].to_vec();
        assert_eq!(
            bounds([101, 203], 0),
            [1. / 101., 1. / 203., 99. / 101., 201. / 203.]
        );
        assert_eq!(
            bounds([101, 203], 1),
            [0.5 / 51., 0.5 / 102., 49.5 / 51., 100.5 / 102.]
        );
        for axis in 0..2 {
            assert_eq!(bounds([1, 1], axis), [0.5; 4]);
            assert_eq!(
                bounds([100, 202], axis),
                [1. / 100., 1. / 202., 99. / 100., 201. / 202.]
            );
        }
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn shared_targets_follow_glass_usage_and_reuse_texture_ids_across_theme_changes()
    -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let size = [133, 81];
        let mut paint = |texture, preset| -> crate::gpu::Result<_> {
            let rgba = snapshot(&mut gpu, size, |p, r| {
                crate::gpu::glass_preview(p.ctx(), preset);
                p.rect_filled(r, 0., Color32::from_rgb(62, 12, 90));
                backdrop(p, texture, r);
            })?;
            let t = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            Ok((rgba, t.shared.as_ref().map(|shared| shared.id)))
        };
        assert!(paint(OVERLAY, 1)?.1.is_none());
        let (light, id) = paint(BACKDROP, 1)?;
        assert!(id.is_some());
        let (dark, reused) = paint(BACKDROP, 2)?;
        assert_eq!(id, reused);
        assert_ne!(light, dark);
        assert_eq!(paint(BACKDROP, 1)?, (light, id));
        assert!(paint(OVERLAY, 1)?.1.is_none());
        Ok(())
    }

    #[test]
    fn tonal_glass_uses_linear_background_luminance_before_tinting() {
        for (background, dark) in [
            (Color32::from_gray(187), true),
            (Color32::from_gray(188), false),
            (Color32::GREEN, false),
            (Color32::RED, true),
        ] {
            let mut scheme = miuix::Colors::platform_dynamic(!dark);
            scheme.background = background;
            for base in [GlassMaterial::Thin(!dark), GlassMaterial::Popup(!dark)] {
                assert_eq!(base.themed(Some(scheme)).uniforms().0, dark);
                assert_eq!(base.themed(None), base);
                assert_eq!(base.themed(Some(miuix::Colors::fixed(dark))), base);
            }
        }
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn tonal_glass_replaces_the_third_layer_for_each_surface() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        // In a black scene, the first two passes leave 0 in light mode,
        // 0.4*86 for dark thin glass or 0.6*108 for dark dialogs/popups.
        // The third pass takes the theme tint at 60% or 72%, respectively.
        for (appearance, background, dark) in [
            (false, None, false),
            (true, None, true),
            (false, Some(187), true),
            (true, Some(188), false),
        ] {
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
                    let mut scheme = miuix::Colors::platform_dynamic(appearance);
                    if let Some(gray) = background {
                        scheme.background = Color32::from_gray(gray);
                    }
                    scheme.surface_container_high = Color32::from_rgb(180, 80, 20);
                    scheme.surface_container = Color32::from_rgb(20, 80, 180);
                    scheme.apply(p.ctx());
                    p.rect_filled(rect, 0., Color32::BLACK);
                    if dialog {
                        p.add(crate::gpu::marker(
                            rect,
                            Boundary::BeforeScrim(Color32::TRANSPARENT),
                        ));
                        // This scrim must not enter the dialog capture.
                        p.rect_filled(rect, 0., Color32::WHITE);
                    }
                    backdrop(p, texture, rect);
                })?;
                let index = 4 * (48 * 96 + 48);
                let rgb = &pixels[index..index + 3];
                assert!(
                    rgb.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                    "appearance={appearance}, background={background:?}, {texture:?}, dialog={dialog}: {rgb:?}, expected {expected:?}"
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
    fn disappearing_markers_reuse_storage_without_affecting_the_next_frame()
    -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let size = [97, 65];
        let plain = |p: &egui::Painter, rect: Rect| {
            p.rect_filled(rect, 0., Color32::BLACK);
            backdrop(p, TEXTURE, rect);
        };
        let expected = snapshot(&mut gpu, size, plain)?;
        let buffers = |gpu: &Gpu| {
            let m = &gpu.blur.as_ref().unwrap().targets.as_ref().unwrap().markers;
            [
                (m.bar_layers.capacity(), m.bar_layers.as_ptr().cast::<()>()),
                (m.previews.capacity(), m.previews.as_ptr().cast::<()>()),
                (m.navigation.capacity(), m.navigation.as_ptr().cast::<()>()),
            ]
        };
        let mut allocated = None;
        for depth in [5, 1, 3] {
            // The final controls were culled after their markers were recorded.
            let marked = snapshot(&mut gpu, size, |p, rect| {
                plain(p, rect);
                for _ in 0..depth {
                    p.add(crate::gpu::marker(rect, Boundary::NavStart));
                    p.add(crate::gpu::marker(rect, Boundary::Bar { sigma_px: 3. }));
                    Preview {
                        config: Config {
                            radius: 0.,
                            brightness: 1.,
                            ..Default::default()
                        },
                        blend: 0,
                        dark: false,
                        texture: TEXTURE,
                    }
                    .begin(p, rect);
                }
            })?;
            assert!(marked == expected);
            let current = buffers(&gpu);
            assert!(current.iter().all(|(cap, _)| *cap >= depth));
            assert_eq!(*allocated.get_or_insert(current), current);
            let next = snapshot(&mut gpu, size, plain)?;
            assert!(next == expected, "stale marker at depth {depth}");
            assert_eq!(buffers(&gpu), current);
            let m = &gpu.blur.as_ref().unwrap().targets.as_ref().unwrap().markers;
            assert!(m.bar_layers.is_empty() && m.previews.is_empty() && m.navigation.is_empty());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn cached_exports_retire_overlay_ids_and_restore_clean_frames() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        // All three padded buffers have 52,224 bytes. The last extent
        // switches from a 768-byte row pitch to a 512-byte pitch.
        let [a, b, c] = [[129, 68], [130, 68], [127, 102]];
        let paint = |gpu: &mut Gpu, size: [u32; 2], density: f32, texture, dim| {
            let screen =
                Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32) / density);
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let out = ctx.run(input, |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                p.rect_filled(screen.expand(1.), 0., Color32::from_gray(170));
                p.rect_filled(screen.shrink(9.), 0., Color32::from_rgb(89, 147, 221));
                if dim {
                    p.add(crate::gpu::marker(
                        screen,
                        Boundary::BeforeScrim(Color32::from_black_alpha(102)),
                    ));
                    p.rect_filled(screen, 0., Color32::RED);
                }
                backdrop(&p, texture, screen);
                if dim {
                    // A closing preview may lose its consumer to clipping.
                    Preview {
                        config: Config {
                            brightness: 1.,
                            ..Default::default()
                        },
                        blend: 0,
                        dark: false,
                        texture: TEXTURE,
                    }
                    .begin(&p, screen);
                }
            });
            gpu.readback(size, &ctx, out)
        };
        let active = |gpu: &Gpu| {
            let t = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            assert_eq!(t.layers.len(), 1);
            let layer = &t.layers[0];
            assert_eq!(
                t.scratch.is_some(),
                matches!(layer.passes, LayerFilters::Screen(_))
            );
            assert!(gpu.renderer.texture(&layer.id).is_some());
            layer.id
        };
        // Establish independent references without changing adapters or
        // reinitializing the renderer's managed textures.
        let mut cold = |size| {
            gpu.png_targets = None;
            if let Some(blur) = &mut gpu.blur {
                blur.release(&mut gpu.renderer);
            }
            paint(&mut gpu, size, 1.75, OVERLAY, false)
        };
        let expected_b = cold(b)?;
        let expected_c = cold(c)?;
        let reference = cold(a)?;
        let id = active(&gpu);
        let direct = paint(&mut gpu, a, 1.75, TEXTURE, false)?;
        let dimmed = paint(&mut gpu, a, 1.75, OVERLAY, true)?;
        assert!(dimmed != reference);
        assert!(paint(&mut gpu, a, 1.75, OVERLAY, false)? == reference);
        assert!(paint(&mut gpu, a, 1.75, OVERLAY, true)? == dimmed);
        assert!(paint(&mut gpu, a, 1.75, TEXTURE, false)? == direct);
        let _ = paint(&mut gpu, a, 1.25, GLASS_NAV, false)?;
        assert_eq!(active(&gpu), id);
        assert!(
            gpu.blur
                .as_ref()
                .unwrap()
                .targets
                .as_ref()
                .unwrap()
                .scratch
                .is_none()
        );
        assert!(paint(&mut gpu, a, 1.75, OVERLAY, false)? == reference);
        let mut old = active(&gpu);
        for (size, expected) in [(b, &expected_b), (c, &expected_c), (a, &reference)] {
            let frame = paint(&mut gpu, size, 1.75, OVERLAY, false)?;
            assert_eq!(frame.len(), 4 * size[0] as usize * size[1] as usize);
            assert!(gpu.renderer.texture(&old).is_none());
            old = active(&gpu);
            assert!(&frame == expected, "stale image at {size:?}");
        }
        // Suspension can skip all submissions until restore. Keep the egui
        // atlas but retire the previous pass even without a replacement frame.
        gpu.release_blur_targets();
        gpu.release_blur_targets();
        assert!(gpu.blur.as_ref().unwrap().targets.is_none());
        assert!(gpu.renderer.texture(&old).is_none());
        assert!(gpu.renderer.texture(&TextureId::default()).is_some());
        assert!(paint(&mut gpu, a, 1.75, OVERLAY, false)? == reference);
        assert_ne!(active(&gpu), old);
        old = active(&gpu);
        // The PNG target survives a plain frame, but the filter tree and
        // all its registered texture IDs must be gone.
        let blank = snapshot(&mut gpu, a, |_, _| {})?;
        assert!(blank.iter().all(|&v| v == 255));
        assert!(gpu.renderer.texture(&old).is_none());
        assert!(gpu.blur.as_ref().unwrap().targets.is_none());
        assert!(gpu.png_targets.is_some());
        assert!(paint(&mut gpu, a, 1.75, OVERLAY, false)? == reference);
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
    fn thin_glass_preserves_flat_background_rounding_at_every_extent() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        for (size, shade) in [([320, 200], 247), ([319, 201], 247), ([256, 128], 128)] {
            let pixels = snapshot(&mut gpu, size, |p, screen| {
                p.rect_filled(screen, 0., Color32::from_gray(shade));
                backdrop(p, BACKDROP, screen);
            })?;
            // Ordered plus-darker, soft light and hard light on a uniform
            // source. A normalized Gaussian leaves this value unchanged.
            let d = (f64::from(shade) - 5.) / 255.;
            let soft = 0.4 * d + 0.6 * d.sqrt();
            let expected = (255. * (0.6 * soft + 0.4)).round() as u8;
            let [w, h] = size.map(|v| v as usize);
            for (x, y) in [(2, 2), (w / 2, h / 2), (w - 3, h - 3)] {
                let i = 4 * (y * w + x);
                assert_eq!(
                    pixels[i..i + 3],
                    [expected; 3],
                    "source={shade} {w}x{h} ({x}, {y})"
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn folded_glass_taps_match_the_unfolded_axis_at_steps_and_impulses() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        // Shared glass reduces by exactly two. Equal pairs isolate the blur
        // from the reduction. Only the Y pass folds neighboring taps. The
        // other pass stores its convolution in an 8-bit scratch texture.
        for size in [224, 225] {
            let mut render = |vertical| {
                snapshot(&mut gpu, [size, size], |p, screen| {
                    let mut mesh = egui::Mesh::default();
                    for i in 0..size {
                        let c = match i / 2 {
                            0 | 17 | 95..=106 => 255,
                            34..=62 => 178,
                            67..=77 => ((i / 2 * 83) % 256) as u8,
                            _ => 0,
                        };
                        let strip = if vertical {
                            Rect::from_min_size(pos2(i as f32, 0.), vec2(1., screen.height()))
                        } else {
                            Rect::from_min_size(pos2(0., i as f32), vec2(screen.width(), 1.))
                        };
                        mesh.add_colored_rect(strip, Color32::from_gray(c));
                    }
                    p.add(mesh);
                    backdrop(p, BACKDROP, screen);
                })
            };
            let horizontal = render(true)?;
            let vertical = render(false)?;
            let n = size as usize;
            let mut error = 0;
            let (mut lo, mut hi) = (u8::MAX, 0u8);
            for i in 0..n {
                let a = horizontal[4 * ((n / 2) * n + i)];
                let b = vertical[4 * (i * n + n / 2)];
                (lo, hi) = (lo.min(b), hi.max(b));
                assert!(a.abs_diff(b) <= 2, "{size}, index {i}: {a}, {b}");
                error += a.abs_diff(b) as usize;
            }
            assert!(hi - lo > 30);
            assert!(error < n, "sum {error} for {size}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn popup_samples_composited_dialog_without_reusing_its_scrim() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let size = [193, 129];
        let center = |image: &[u8]| -> [u8; 4] {
            let i = (64 * 193 + 96) * 4;
            image[i..i + 4].try_into().unwrap()
        };
        let wash = Color32::from_black_alpha(51);
        for preset in [3, 4] {
            let dialog = |p: &egui::Painter, screen: Rect| {
                crate::gpu::glass_preview(p.ctx(), preset);
                let area = screen.expand(2.);
                p.rect_filled(area, 0., Color32::BLACK);
                p.rect_filled(area, 0., Color32::from_white_alpha(170));
                let scrim = Color32::from_rgba_premultiplied(64, 32, 16, 102);
                p.add(crate::gpu::marker(screen, Boundary::BeforeScrim(scrim)));
                // The dialog samples the gray page, then blends its own
                // translucent material over the intervening red layer.
                p.rect_filled(area, 0., Color32::RED);
                p.image(
                    OVERLAY,
                    screen,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::from_white_alpha(128),
                );
            };
            let opaque = center(&snapshot(&mut gpu, size, |p, screen| {
                crate::gpu::glass_preview(p.ctx(), preset);
                // SrcAtop on opaque gray gives 170 * (1 - 102/255) + premultiplied RGB.
                p.rect_filled(screen.expand(2.), 0., Color32::from_rgb(166, 134, 118));
                backdrop(p, OVERLAY, screen);
            })?);
            let visible = center(&snapshot(&mut gpu, size, dialog)?);
            assert_eq!(visible[3], 255);
            for i in 0..3 {
                let above_red = (u32::from(opaque[i]) * 128
                    + u32::from(Color32::RED.to_array()[i]) * 127
                    + 127)
                    / 255;
                assert!(
                    visible[i].abs_diff(above_red as u8) <= 1,
                    "preset={preset}, {visible:?} vs {opaque:?}"
                );
            }

            // A later popup has no BeforeScrim marker. It must see the
            // actually displayed dialog and the new wash, each exactly once.
            let isolated = |p: &egui::Painter, screen: Rect| {
                crate::gpu::glass_preview(p.ctx(), preset);
                p.rect_filled(
                    screen.expand(2.),
                    0.,
                    Color32::from_rgb(visible[0], visible[1], visible[2]),
                );
                p.rect_filled(screen.expand(2.), 0., wash);
                backdrop(p, OVERLAY, screen);
            };
            let expected = center(&snapshot(&mut gpu, size, isolated)?);
            let stacked = center(&snapshot(&mut gpu, size, |p, screen| {
                dialog(p, screen);
                p.rect_filled(screen.expand(2.), 0., wash);
                backdrop(p, OVERLAY, screen);
            })?);
            assert!(
                stacked
                    .into_iter()
                    .zip(expected)
                    .all(|(a, b)| a.abs_diff(b) <= 1),
                "preset={preset}, {stacked:?} vs {expected:?}"
            );
            let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            assert_eq!(targets.layers.len(), 2);
            let second = targets.layers[1].id;
            assert_ne!(targets.layers[0].id, second);
            assert!(gpu.renderer.texture(&second).is_some());
            assert_eq!(center(&snapshot(&mut gpu, size, isolated)?), expected);
            assert!(gpu.renderer.texture(&second).is_none());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn high_dpi_overlay_prefilters_periodic_ink_before_applying_glass() -> crate::gpu::Result<()> {
        // A 60 dp popup at 2x has sigma 54. With 54 taps over three
        // sigmas the old direct path sampled only every third pixel.
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        for vertical in [true, false] {
            let [w, h] = if vertical { [576, 96] } else { [96, 576] };
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32) / 2.);
            let mut paint = |stripes: bool, dim: bool| {
                let mut input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&input.viewport_id)
                    .unwrap()
                    .native_pixels_per_point = Some(2.);
                let out = ctx.run(input, |ctx| {
                    let p = ctx.layer_painter(egui::LayerId::background());
                    if stripes {
                        let mut ink = egui::Mesh::default();
                        ink.add_colored_rect(screen, Color32::WHITE);
                        for i in (0..576).step_by(3) {
                            let t = i as f32 / 2.;
                            let stripe = if vertical {
                                Rect::from_min_size(pos2(t, 0.), vec2(0.5, screen.height()))
                            } else {
                                Rect::from_min_size(pos2(0., t), vec2(screen.width(), 0.5))
                            };
                            ink.add_colored_rect(stripe, Color32::BLACK);
                        }
                        p.add(ink);
                        if dim {
                            p.add(crate::gpu::marker(
                                screen,
                                Boundary::BeforeScrim(Color32::from_black_alpha(102)),
                            ));
                            p.rect_filled(screen, 0., Color32::RED);
                        }
                    } else {
                        // Mean of [0, 255, 255], optionally dimmed exactly once.
                        p.rect_filled(screen, 0., Color32::from_gray(if dim { 102 } else { 170 }));
                    }
                    backdrop(&p, OVERLAY, screen);
                });
                gpu.readback([w, h], &ctx, out)
            };
            for dim in [false, true] {
                let flat = paint(false, dim)?;
                let stripes = paint(true, dim)?;
                for x in 240..336 {
                    let pixel = if vertical { 48 * 576 + x } else { x * 96 + 48 };
                    for i in 4 * pixel..4 * pixel + 4 {
                        assert!(
                            stripes[i].abs_diff(flat[i]) <= 2,
                            "vertical={vertical}, dim={dim}, at {x}: {} vs {}",
                            stripes[i],
                            flat[i]
                        );
                    }
                }
            }
            let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            assert!(targets.scratch.is_none());
        }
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
            // On an odd side the last stripe is unpaired. Sampling that
            // stripe as a full cell darkens the entire trailing blur halo.
            for (x, y) in [
                (0, 0),
                (128, 128),
                (64, 64),
                (192, 192),
                (w - 1, 128),
                (128, h - 1),
                (w - 1, h - 1),
            ] {
                let value = pixels[4 * (y * w + x) as usize];
                assert!(
                    value.abs_diff(195) <= 2,
                    "{w}x{h}, vertical={vertical}, ({x}, {y}): {value}"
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
    fn wallpaper_covers_the_rounded_scissor_and_preserves_sample_phase() {
        let uv = Rect::from_min_max(pos2(0.125, 0.), pos2(0.875, 1.));
        for density in [1., 1.25, 1.75] {
            for origin in [
                pos2(6.5, 8.5),
                pos2(-7., -5.),
                pos2(-95., -91.),
                pos2(65., 41.),
            ] {
                let rect = Rect::from_min_size(origin / density, vec2(160., 144.) / density);
                let mut source = egui::Mesh::with_texture(TextureId::Managed(1));
                source.add_rect_with_uv(rect, uv, Color32::WHITE);
                let (clip, shift) =
                    fit_wallpaper(&mut source, rect, density, [192, 160], 15.75, 32);
                let lo = (clip.min.to_vec2() * density).round();
                let hi = (clip.max.to_vec2() * density).round();
                assert!(lo.min_elem() >= 0. && hi.x <= 192. && hi.y <= 160.);
                for axis in 0..2 {
                    let omitted = lo[axis] - shift[axis] - origin[axis].round();
                    assert_eq!(omitted % 4., 0.);
                    if origin[axis] < 0. {
                        assert!(lo[axis] - shift[axis] <= origin[axis].max(-36.));
                    }
                }
                let [a, _, _, b] = source.vertices.as_slice() else {
                    unreachable!()
                };
                assert_eq!((a.pos, b.pos), (clip.min, clip.max));
                assert!((b.pos.to_vec2() * density - hi).length() < 0.001);
                let at = hi - egui::Vec2::splat(0.5);
                let got = a.uv + (at - lo) / (hi - lo) * (b.uv - a.uv);
                let expected =
                    uv.min + (at - shift - origin.to_vec2()) / vec2(160., 144.) * uv.size();
                assert!(got.distance(expected) < 1e-5);
            }
        }
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn progressive_recording_retains_offscreen_samples_when_dragged() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        let stripes: Vec<[u8; 3]> = (0..160 * 144)
            .map(|i| {
                if (i % 160 / 3 + i / 160 / 5) % 2 == 0 {
                    [255; 3]
                } else {
                    [0; 3]
                }
            })
            .collect();
        for (direction, radius) in [(0, 5.), (1, 20.), (2, 35.), (3, 35.)] {
            let mut render = |origin, full| {
                gpu.blur
                    .get_or_insert_with(|| Blur::new(&gpu.device))
                    .full_region = full;
                snapshot(&mut gpu, [192, 160], |p, _| {
                    let tex = p.ctx().load_texture(
                        "stripes",
                        egui::ColorImage::from_rgb([160, 144], stripes.as_flattened()),
                        egui::TextureOptions::NEAREST,
                    );
                    let rect = Rect::from_min_size(origin, vec2(160., 144.));
                    Preview {
                        config: Config {
                            direction,
                            radius,
                            ..Default::default()
                        },
                        blend: 0,
                        dark: false,
                        texture: PROGRESSIVE,
                    }
                    .begin(p, rect);
                    p.image(tex.id(), rect, uv, Color32::WHITE);
                    p.image(PROGRESSIVE, rect, uv, Color32::WHITE);
                })
            };
            let whole = render(Pos2::ZERO, true)?;
            let dragged = render(pos2(-7., -5.), false)?;
            for y in 0..139 {
                let src = 4 * ((y + 5) * 192 + 7);
                let dst = 4 * y * 192;
                for i in 0..4 * 153 {
                    assert!(
                        whole[src + i].abs_diff(dragged[dst + i]) <= 1,
                        "direction={direction} radius={radius} x={} y={y}",
                        i / 4
                    );
                }
            }
        }
        Ok(())
    }

    #[cfg(feature = "demo")]
    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn progressive_preview_grid_excludes_the_card_feather() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        let mut preview = crate::effects::Effects::default();
        let size = [519, 543];
        let pixels = vec2(size[0] as f32, size[1] as f32);
        for density in [1., 1.25, 1.75] {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, pixels / density)),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 8)))
                    .show(ctx, |ui| preview.show(ui, "Progressive Blur"));
            });
            gpu.readback(size, &ctx, output)?;
            let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
            let layer = &targets.layers[0];
            let origin = (vec2(12., 8.) * density).round();
            assert_eq!((layer.region.min.to_vec2() * pixels).round(), origin);
            assert_eq!(
                layer.size,
                [
                    size[0] - 2 * origin.x as u32,
                    (280. * density).round() as u32
                ]
            );
        }
        Ok(())
    }

    #[cfg(feature = "demo")]
    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn progressive_card_samples_unclipped_wallpaper_only() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        let mut preview = crate::effects::Effects::default();
        let mut frame = |background, top| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 320.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let rect = ui.max_rect();
                            ui.painter().rect_filled(rect, 0., background);
                            ui.set_clip_rect(Rect::from_min_max(pos2(0., top), rect.max));
                            preview.show(ui, "Progressive Blur");
                        });
                },
            );
            gpu.readback([360, 320], &ctx, output)
        };
        let light = frame(Color32::WHITE, 0.)?;
        let dark = frame(Color32::BLACK, 0.)?;
        let clipped = frame(Color32::BLACK, 70.)?;
        let offset = |x: usize, y: usize| 4 * (y * 360 + x);
        // No square underlay may escape the 16dp card. On the straight
        // edge its opaque interior must not sample the page's corner.
        assert_eq!(&light[..3], &[255; 3]);
        assert_eq!(&dark[..3], &[0; 3]);
        for y in 1..8 {
            let row = offset(18, y)..offset(342, y);
            assert_eq!(light[row.clone()], dark[row]);
        }
        // A scroll clip hides output, never samples just beyond the clip.
        assert_eq!(&clipped[offset(48, 69)..][..3], &[0; 3]);
        for y in 70..78 {
            let row = offset(18, y)..offset(342, y);
            assert_eq!(clipped[row.clone()], dark[row]);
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

    // Independent scalar reference for the full-resolution shader. Sum every
    // texel in f64 (no recurrence or bilinear pair merging), then quantize
    // each pass to the actual Rgba8Unorm target.
    fn progressive_reference(
        source: &[[u8; 3]],
        width: usize,
        config: Config,
        density: f32,
    ) -> Vec<[u8; 3]> {
        let height = source.len() / width;
        let mut image = source.to_vec();
        let mut output = image.clone();
        let max_radius = 0.9 * f64::from(config.radius) * f64::from(density) - 1.;
        for axis in 0..2 {
            let length = [width, height][axis];
            let stride = [1, width][axis];
            for (index, pixel) in output.iter_mut().enumerate() {
                let x = (index % width) as f64 + 0.5;
                let y = (index / width) as f64 + 0.5;
                let t = match config.direction {
                    0 => y / height as f64,
                    1 => 1. - y / height as f64,
                    2 => x / width as f64,
                    _ => 1. - x / width as f64,
                };
                let u = ((t - f64::from(config.start)) / f64::from(config.end - config.start))
                    .clamp(0., 1.)
                    .powf(f64::from(config.curve));
                let radius = max_radius * (1. - u * u * (3. - 2. * u));
                let sigma = (radius + 1.) * 0.5;
                let limit = if max_radius >= 0.5 && radius > 0.004 {
                    radius.ceil() as isize
                } else {
                    0
                };
                let pos = (index / stride % length) as isize;
                let mut sum = [0.; 3];
                let mut total = 0.;
                for i in -limit..=limit {
                    let at = (pos + i).clamp(0, length as isize - 1);
                    let sample = image[index
                        .checked_add_signed((at - pos) * stride as isize)
                        .unwrap()];
                    let fraction = if i == 0 {
                        1.
                    } else {
                        (radius + 1. - i.abs() as f64).min(1.)
                    };
                    let weight = fraction * (-0.5 * (i as f64 / sigma).powi(2)).exp();
                    for channel in 0..3 {
                        let mut value = f64::from(sample[channel]);
                        if axis == 0 && config.brightness > 0. {
                            let b = f64::from(config.brightness);
                            value = ((1. - b) * value * value + b * 255. * 255.).sqrt();
                        }
                        sum[channel] += value * weight;
                    }
                    total += weight;
                }
                *pixel = sum.map(|v| (v / total).round() as u8);
            }
            std::mem::swap(&mut image, &mut output);
        }
        image
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn progressive_pairs_match_discrete_gaussians_through_fractional_and_wide_radii()
    -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        // Three independent signals test both axes and a one-pixel checkerboard.
        // The surrounding red margin must never enter the local capture.
        const W: usize = 91;
        const H: usize = 67;
        let source: Vec<_> = (0..W * H)
            .map(|i| {
                let (x, y) = (i % W, i / W);
                [
                    255 * u8::from(x >= W / 2),
                    255 * u8::from(y >= H / 2),
                    255 * (i % 2) as u8,
                ]
            })
            .collect();
        for (direction, density, radius, start, end, curve, brightness) in [
            (0, 1., 20., 0., 1., 1., 0.),
            (1, 1.75, 50., 0.12, 0.91, 0.5, 0.),
            (2, 2., 9.5, 0.9, 0.2, 0.25, 0.),
            (3, 1.25, 3.6, 0., 1., 3.2, 0.25),
            (1, 1., 1.65, 0., 1., 1., 0.),
            (2, 1., 1.7, 0., 1., 1., 0.),
        ] {
            let config = Config {
                direction,
                radius,
                start,
                end,
                curve,
                brightness,
                ..Default::default()
            };
            let [w, h] = [W as u32 + 16, H as u32 + 10];
            let ctx = egui::Context::default();
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32) / density);
            let rect =
                Rect::from_min_size(pos2(8., 5.) / density, vec2(W as f32, H as f32) / density);
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let image = egui::ColorImage::from_rgb([W, H], source.as_flattened());
            let texture =
                ctx.load_texture("progressive signals", image, egui::TextureOptions::NEAREST);
            let output = ctx.run(input, |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                p.rect_filled(screen, 0., Color32::RED);
                p.image(
                    texture.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
                Preview {
                    config,
                    blend: 0,
                    dark: false,
                    texture: PROGRESSIVE,
                }
                .begin(&p, rect);
                backdrop(&p, PROGRESSIVE, rect);
            });
            let pixels = gpu.readback([w, h], &ctx, output)?;
            // The full-resolution optical comparison remains exact below
            // sigma=4.5. Above it BackdropEffects.kt selects a different
            // physical filter. Measure that optical difference separately
            // and keep the same byte tolerances against a scalar tier model.
            let optical = progressive_reference(&source, W, config, density);
            let expected = if config.radius * RADIUS_TO_SIGMA * density < 4.5 {
                optical
            } else {
                let tiered = progressive::tests::tier_reference(&source, W, config, density);
                let delta = optical
                    .iter()
                    .flatten()
                    .zip(tiered.iter().flatten())
                    .map(|(a, b)| usize::from(a.abs_diff(*b)))
                    .sum::<usize>();
                eprintln!(
                    "{config:?}: tier vs 1x optical MAE {}",
                    delta as f32 / (3 * W * H) as f32
                );
                tiered
            };
            let mut total = 0;
            for (i, rgb) in expected.iter().enumerate() {
                let (x, y) = (i % W, i / W);
                let at = 4 * ((y + 5) * w as usize + x + 8);
                for c in 0..3 {
                    let error = pixels[at + c].abs_diff(rgb[c]);
                    assert!(
                        error <= 2,
                        "{config:?} ({x},{y}): {:?} vs {rgb:?}",
                        &pixels[at..at + 3]
                    );
                    total += usize::from(error);
                }
            }
            let mean = total as f32 / (3 * W * H) as f32;
            assert!(mean < 0.5, "{config:?}: mean channel error {mean}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn progressive_headers_ignore_demo_config_and_clipping_preserves_the_clear_end()
    -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let mut frame = |marked, clipped| {
            snapshot(&mut gpu, [131, 109], |p, screen| {
                p.ctx().data_mut(|data| {
                    data.insert_temp(
                        egui::Id::new("blur-configuration"),
                        Config {
                            radius: 0.,
                            brightness: 1.,
                            ..Default::default()
                        },
                    )
                });
                let mut stripes = egui::Mesh::default();
                for x in (0..131).step_by(2) {
                    stripes.add_colored_rect(
                        Rect::from_min_size(pos2(x as f32, 0.), vec2(1., 109.)),
                        Color32::BLACK,
                    );
                }
                p.add(stripes);
                let band = Rect::from_min_max(pos2(4.25, 8.25), pos2(126.75, 101.75));
                if marked {
                    Preview {
                        config: Config {
                            direction: 0,
                            radius: 20.,
                            ..Default::default()
                        },
                        blend: 0,
                        dark: false,
                        texture: PROGRESSIVE,
                    }
                    .begin(p, screen);
                }
                let clip = if clipped {
                    Rect::from_min_max(pos2(0., 58.), screen.max)
                } else {
                    screen
                };
                backdrop(&p.with_clip_rect(clip), PROGRESSIVE, band);
            })
        };
        let reference = frame(true, false)?;
        let unmarked = frame(false, false)?;
        let clipped = frame(false, true)?;
        assert!(reference == unmarked);
        let split = 4 * 58 * 131;
        assert!(clipped[split..] == unmarked[split..]);
        for x in 32..96 {
            let sharp = if x % 2 == 0 { 0 } else { 255 };
            assert!(unmarked[4 * (12 * 131 + x)].abs_diff(128) < 4);
            assert_eq!(clipped[4 * (12 * 131 + x)], sharp);
            assert_eq!(unmarked[4 * (101 * 131 + x)], sharp);
        }
        Ok(())
    }

    #[cfg(feature = "demo")]
    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn foreground_example_preserves_sharp_glyphs_and_freezes_for_reduced_motion()
    -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        // Exercise both the default font fallback and the host's Black face.
        // Odd physical dimensions and non-integer scaling make fractional
        // cropping visible even if a font happens to have integer advances.
        check_foreground(&mut gpu, [360, 320], 1., false)?;
        check_foreground(&mut gpu, [631, 561], 1.75, true)
    }

    #[cfg(feature = "demo")]
    fn check_foreground(
        gpu: &mut Gpu,
        [width, height]: [u32; 2],
        scale: f32,
        dark: bool,
    ) -> crate::gpu::Result<()> {
        use crate::settings::about::effect::Field;
        enum Layer {
            Composite,
            Background,
            Coverage,
        }
        let ctx = egui::Context::default();
        if dark {
            crate::gallery::Gallery::new(&ctx, dark);
        }
        let colors = miuix::Colors::fixed(dark);
        colors.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut effects = crate::effects::Effects::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width as f32, height as f32) / scale);
        let card = Rect::from_min_size(Pos2::ZERO, vec2(screen.width(), 280.));
        let mut frame = |time, layer| {
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut output = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        effects.show(ui, "Foreground Blur");
                    });
            });
            match layer {
                Layer::Composite => {}
                Layer::Background => {
                    let end = output.shapes.iter().position(|s| {
                        matches!(&s.shape, egui::Shape::Callback(cb) if cb.callback.is::<Preview>())
                    }).unwrap();
                    output.shapes.truncate(end);
                }
                Layer::Coverage => {
                    output.shapes.retain(|s| {
                        matches!(&s.shape, egui::Shape::Text(t)
                        if t.galley.text() == "Foreground Blur\nMiuix Demo")
                    });
                    assert_eq!(output.shapes.len(), 1);
                    output.shapes.insert(
                        0,
                        egui::epaint::ClippedShape {
                            clip_rect: card,
                            shape: egui::Shape::rect_filled(card, 0., Color32::BLACK),
                        },
                    );
                }
            }
            gpu.readback([width, height], &ctx, output)
        };
        let first = frame(0., Layer::Composite)?;
        let last = frame(3., Layer::Composite)?;
        let rows = (card.height() * scale).round() as usize;
        let stride = 4 * width as usize;
        assert!(
            first[..stride * rows] == last[..stride * rows],
            "reduced motion, scale={scale}"
        );
        // Compare against the OS3 background alone and the glyphs rendered
        // independently as a white mask. Every gap (including counters inside
        // glyphs) must retain its original color. The CPU field integrates the
        // Gaussian and applies the same three Logo Blend stages independently.
        let background = frame(3., Layer::Background)?;
        let coverage = frame(3., Layer::Coverage)?;
        let field = Field::new(true, false, dark, true, card.size(), Default::default());
        let full_alpha = colors.on_surface_container.a();
        let mut solid = [0; 2];
        let mut error = [0; 2];
        for y in 0..rows {
            for x in 0..width as usize {
                let i = stride * y + 4 * x;
                let alpha = coverage[i];
                assert!(alpha <= full_alpha, "mask alpha {alpha} at {x},{y}");
                if alpha == 0 {
                    assert_eq!(
                        &first[i..i + 4],
                        &background[i..i + 4],
                        "background {x},{y}, scale={scale}"
                    );
                } else if alpha == full_alpha {
                    let line = usize::from(y >= rows / 2);
                    solid[line] += 1;
                    let at = pos2(x as f32 + 0.5, y as f32 + 0.5) / scale;
                    let ink = field.ink(at, card, scale, colors.surface, 1.);
                    for channel in 0..3 {
                        let base = f32::from(background[i + channel]);
                        let expected =
                            egui::lerp(base..=f32::from(ink[channel]), f32::from(alpha) / 255.);
                        error[line] +=
                            i32::from(first[i + channel].abs_diff(expected.round() as u8));
                    }
                }
            }
        }
        for i in 0..2 {
            assert!(solid[i] > 100);
            // Less than three levels of mean channel error, allowing for
            // quadrature, per-pass quantization and the shader's dither.
            assert!(
                error[i] < 3 * 3 * solid[i],
                "line {i}: {error:?} over {solid:?}"
            );
        }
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
