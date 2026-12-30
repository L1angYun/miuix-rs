// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of Glass.kt, GlassMaterial.kt, DeviceTilt.kt and TiltLight.kt (Apache-2.0).

//! Glass decoration for existing rectangles. Use [GlassEffect::backdrop_texture]
//! for a prepared texture or [GlassEffect::software_backdrop] to shade a
//! recorded layer. egui renders the silhouette, highlights and shadow without an
//! extra layout or input target.

mod brush;
mod content;
mod geometry;
mod light;
mod material;
mod refraction;
mod request;
#[cfg(test)]
mod tests;
mod tilt_filter;
pub use content::GlassContentLayers;
pub use geometry::{GlassShadow, GlassShape, glass_shadow};
pub(crate) use light::lighting;
pub use light::{EdgeLightSource, EdgePeak, EdgeStroke, GlassRim};
pub use material::{GlassColorBlendMode, GlassMaterial, GlassMaterialLayer};
pub use refraction::GlassSilhouette;
pub use request::{GlassMaterialRequest, StyledGlassMaterialRequest};
pub(crate) use request::{dither, dither_pixel};
pub use tilt_filter::DeviceTiltFilter;

use crate::{
    Palette,
    backdrop::LayerBackdrop,
    glass_style::{GlassDefaults, GlassStyle},
    material::backdrop,
};
use egui::{Color32, Painter, Rect, Shape, Stroke, TextureHandle, TextureId, Ui, layers::ShapeIdx};

/// Orientation from a host sensor. Angles are radians. Hosts without a
/// rotation sensor use [Self::ZERO].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DeviceTilt {
    pub pitch: f32,
    pub roll: f32,
    pub gravity_x: f32,
    pub gravity_y: f32,
}

impl DeviceTilt {
    pub const ZERO: Self = Self::new(0., 0.);

    /// Supply Euler angles without a gravity reading. Positive pitch tips
    /// the top away from the viewer, positive roll brings the right closer.
    pub const fn new(pitch: f32, roll: f32) -> Self {
        Self {
            pitch,
            roll,
            gravity_x: 0.,
            gravity_y: 0.,
        }
    }
}

impl EdgeLightSource {
    /// Move the light by one tenth of the stroked bounds per radian. Use
    /// [GlassEffect::stroke_with] to read a live sample at draw time.
    #[must_use]
    pub fn with_tilt(self, tilt: DeviceTilt) -> Self {
        self.with_tilt_sensitivity(tilt, 0.1)
    }

    /// Shift only the UV position, keeping the light's color and intensity.
    #[must_use]
    pub fn with_tilt_sensitivity(self, tilt: DeviceTilt, sensitivity: f32) -> Self {
        if !sensitivity.is_finite()
            || sensitivity <= 0.
            || !tilt.pitch.is_finite()
            || !tilt.roll.is_finite()
        {
            return self;
        }
        Self {
            x: self.x + sensitivity * tilt.roll,
            y: self.y - sensitivity * tilt.pitch,
            ..self
        }
    }
}

impl From<GlassStyle> for GlassRim {
    fn from(style: GlassStyle) -> Self {
        let light = style.light;
        Self {
            width: style.edge.width,
            power: style.edge.pow,
            direction: [light.direction_x, light.direction_y, light.direction_z],
            intensity: light.intensity,
            opposite_intensity: light.opposite_intensity,
            angle_range: light.angle_range,
        }
    }
}

/// How a lit [EdgeStroke] composites over the surface and its content.
/// The separate glass rim always contributes additive light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeBlendMode {
    /// Add light without attenuating the destination, as in the glass presets.
    #[default]
    Plus,
    /// Attenuate the destination by the brightest premultiplied light channel.
    SrcOver,
}

impl EdgeBlendMode {
    pub(crate) fn apply_to_stroke(self, mesh: &mut egui::Mesh) {
        if self == Self::SrcOver {
            // EdgeStrokeShader emits premultiplied RGB with alpha = max(R,G,B).
            for vertex in &mut mesh.vertices {
                let [r, g, b, _] = vertex.color.to_array();
                vertex.color = Color32::from_rgba_premultiplied(r, g, b, r.max(g).max(b));
            }
        }
    }
}

/// Color operations available with egui's premultiplied alpha blending.
/// For all nine shader operations, see [GlassMaterialLayer].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassColorLayer {
    SrcOver(Color32),
    PlusLighter(Color32),
}

type RenderMaterial<'a> = dyn FnOnce(&Ui, StyledGlassMaterialRequest) -> Option<TextureId> + 'a;

struct MaterialRenderer<'a> {
    material: Option<GlassMaterial>,
    render: RenderSource<'a>,
}

enum RenderSource<'a> {
    Custom(Box<RenderMaterial<'a>>),
    Styled(Box<RenderMaterial<'a>>),
    Software(&'a LayerBackdrop, &'a mut Option<TextureHandle>),
}

// A panel measures its content before resolving the material. An action
// bar draws its buttons afterwards, once the fallback is known.
#[derive(Clone, Copy)]
pub(crate) enum GlassTarget {
    Body,
    Content,
    Panel(Option<GlassShadow>),
    // A bar draws its surface before its own clipped foreground. Its reading
    // direction can differ from the parent UI's packing direction.
    Bar(Option<GlassShadow>, bool),
    ActionBar(Option<GlassShadow>, bool),
}

// Keep the two possible lighting passes separate. Bars reserve their
// material before input handling and paint these after their clipped icons.
#[derive(Default)]
pub(crate) struct GlassFront {
    stroke: Option<std::sync::Arc<egui::Mesh>>,
    rim: Option<std::sync::Arc<egui::Mesh>>,
    pub(crate) action_fallback_alpha: Option<f32>,
}

impl GlassFront {
    pub(crate) fn paint(self, painter: &Painter) {
        if let Some(stroke) = self.stroke {
            painter.add(Shape::Mesh(stroke));
        }
        if let Some(rim) = self.rim {
            painter.add(Shape::Mesh(rim));
        }
    }
}

/// A glass modifier without layout, hit targets or an implicit shadow.
/// Use [glass_shadow] before it to cast an independent shadow.
///
/// ```
/// # fn decorate(ui: &egui::Ui, rect: egui::Rect, texture: egui::TextureId) {
/// use miuix::{GlassEffect, GlassShape, GlassShadow, EdgeStroke, glass_shadow};
/// let shape = GlassShape::CAPSULE;
/// glass_shadow(ui, rect, shape, GlassShadow::FLOAT, 1.0);
/// GlassEffect::new().backdrop_texture(texture).shape(shape)
///     .stroke(EdgeStroke::middle(ui.visuals().dark_mode)).paint(ui, rect);
/// # }
/// ```
#[must_use = "Call paint or paint_with on the effect"]
pub struct GlassEffect<'a> {
    texture: Option<TextureId>,
    shaded_texture: Option<TextureId>,
    shape: GlassShape,
    style: GlassStyle,
    fallback: Option<Color32>,
    tint: Option<Color32>,
    layers: [Option<GlassColorLayer>; 3],
    renderer: Option<MaterialRenderer<'a>>,
    content_blend: Option<Box<content::BlendContent<'a>>>,
    underlay: Option<GlassMaterial>,
    noise_coefficient: f32,
    stroke: Option<EdgeStroke>,
    stroke_blend: EdgeBlendMode,
    deferred: Option<Box<dyn FnOnce() -> Option<EdgeStroke> + 'a>>,
    rim: Option<GlassRim>,
    alpha: f32,
    shading: bool,
    enabled: bool,
}

impl Default for GlassEffect<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> GlassEffect<'a> {
    pub fn new() -> Self {
        Self {
            texture: None,
            shaded_texture: None,
            shape: GlassShape::default(),
            style: GlassDefaults::STYLE,
            fallback: None,
            tint: None,
            layers: [None; 3],
            renderer: None,
            content_blend: None,
            underlay: None,
            noise_coefficient: GlassMaterialRequest::DEFAULT_NOISE_COEFFICIENT,
            stroke: None,
            stroke_blend: EdgeBlendMode::Plus,
            deferred: None,
            rim: None,
            alpha: 1.0,
            shading: true,
            enabled: true,
        }
    }

    /// Supply the host's screen-space backdrop, including any blur and dither.
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.texture = Some(texture);
        self
    }

    /// An optional host-refracted texture, preferred when shading is enabled.
    pub fn shaded_backdrop_texture(mut self, texture: TextureId) -> Self {
        self.shaded_texture = Some(texture);
        self
    }

    pub fn shape(mut self, shape: GlassShape) -> Self {
        self.shape = shape;
        self
    }

    /// Optics for the software backdrop, style-aware renderers and rim.
    /// Defaults to [GlassDefaults::STYLE], as in the glass modifier.
    pub fn style(mut self, style: GlassStyle) -> Self {
        self.style = style;
        self
    }

    /// Flat fallback used without a texture. Defaults to the theme's surface container.
    pub fn fill(mut self, color: Color32) -> Self {
        self.fallback = Some(color);
        self
    }

    /// Override the shader's inner tint. Its alpha sets the tint strength.
    /// Prepared textures and legacy renderers receive a separate tint layer.
    pub fn tint(mut self, color: impl Into<Option<Color32>>) -> Self {
        self.tint = color.into();
        self
    }

    /// Supply up to three fixed-function color layers on a prepared texture.
    /// With shading disabled, [Self::alpha] scales these layers and leaves
    /// their underlying blur intact, as in [Self::material_with].
    /// Replaces a previous [Self::material_with] renderer.
    pub fn material(mut self, layers: impl IntoIterator<Item = GlassColorLayer>) -> Self {
        let mut layers = layers.into_iter().fuse();
        self.layers = std::array::from_fn(|_| layers.next());
        self.renderer = None;
        self
    }

    /// Render a custom material once, after measuring a visible panel. The
    /// supplied renderer takes precedence over prepared backdrop textures
    /// and replaces [Self::material]. Keep its returned texture alive through
    /// the frame. Return `None` to use the prepared texture or flat fallback
    /// when a source or renderer is unavailable.
    ///
    /// This callback receives the original request with default optics. Use
    /// [Self::styled_material_with] to receive custom style and tint values.
    /// A host can use [GlassMaterial::shader_uniforms] in its GPU pass,
    /// [GlassMaterialRequest::render_image] on a CPU capture, or sample a
    /// recorded layer as below. Use a distinct texture for each visible panel.
    ///
    /// ```
    /// # fn draw(ui: &egui::Ui, rect: egui::Rect, source: &miuix::backdrop::LayerBackdrop,
    /// #         texture: &mut Option<egui::TextureHandle>) {
    /// use miuix::{GlassEffect, GlassMaterial, GlassMaterialLayer, GlassColorBlendMode};
    /// let layer = GlassMaterialLayer::from_argb(0x99ffffff, GlassColorBlendMode::SoftLight);
    /// GlassEffect::new()
    ///     .material_with(GlassMaterial::new(12.0, layer), |ui, request| {
    ///         let image = request.sample(ui, source)?;
    ///         let handle = ui.ctx().load_texture("glass", image, egui::TextureOptions::LINEAR);
    ///         Some(texture.insert(handle).id())
    ///     })
    ///     .paint(ui, rect);
    /// # }
    /// ```
    pub fn material_with(
        mut self,
        material: GlassMaterial,
        render: impl FnOnce(&Ui, GlassMaterialRequest) -> Option<TextureId> + 'a,
    ) -> Self {
        self.layers = [None; 3];
        self.renderer = Some(MaterialRenderer {
            material: Some(material),
            render: RenderSource::Custom(Box::new(move |ui, styled| render(ui, styled.request))),
        });
        self
    }

    /// Render a complete screen-space material, including style, tint and
    /// surface alpha. With no material the style supplies the blur radius.
    /// The callback runs for each visible panel. [StyledGlassMaterialRequest::texture]
    /// can reuse the previous software rendering inside that callback.
    /// Return `None` to use the prepared texture or the flat fallback.
    pub fn styled_material_with(
        mut self,
        material: impl Into<Option<GlassMaterial>>,
        render: impl FnOnce(&Ui, StyledGlassMaterialRequest) -> Option<TextureId> + 'a,
    ) -> Self {
        self.layers = [None; 3];
        self.renderer = Some(MaterialRenderer {
            material: material.into(),
            render: RenderSource::Styled(Box::new(render)),
        });
        self
    }

    /// Shade a recorded layer on the CPU without a custom shader. Keep one
    /// texture slot per visible panel across frames. When the recording and
    /// optics match, the previous texture can be drawn without rendering or
    /// uploading it again. Leave the slot untouched or clear it to invalidate.
    /// For sources containing image textures use [Self::styled_material_with]
    /// and [StyledGlassMaterialRequest::sample_with].
    ///
    /// ```
    /// # fn paint(ui: &egui::Ui, rect: egui::Rect, source: &miuix::backdrop::LayerBackdrop,
    /// #          output: &mut Option<egui::TextureHandle>) {
    /// miuix::GlassEffect::new()
    ///     .style(miuix::glass_style::GlassDefaults::style(ui.visuals().dark_mode))
    ///     .software_backdrop(source, None, output)
    ///     .paint(ui, rect);
    /// # }
    /// ```
    pub fn software_backdrop(
        mut self,
        source: &'a LayerBackdrop,
        material: impl Into<Option<GlassMaterial>>,
        output: &'a mut Option<TextureHandle>,
    ) -> Self {
        self.layers = [None; 3];
        self.renderer = Some(MaterialRenderer {
            material: material.into(),
            render: RenderSource::Software(source, output),
        });
        self
    }

    /// Composite this material below the custom material at full strength.
    /// Use [GlassMaterial::with_underlay_blur] to combine blur radii too.
    pub fn underlay_material(mut self, underlay: impl Into<Option<GlassMaterial>>) -> Self {
        self.underlay = underlay.into();
        self
    }

    /// Dither coefficient for rendered material requests. Nonpositive values
    /// disable noise. Fine anti-banding is omitted for downsampled blurs,
    /// while visible grain is applied after upscaling whenever possible.
    /// Prepared textures already include noise.
    pub fn noise_coefficient(mut self, coefficient: f32) -> Self {
        if coefficient.is_finite() {
            self.noise_coefficient = coefficient.max(0.0);
        }
        self
    }

    /// Isolate same-layer children and composite them over the material once.
    /// Return a screen-space texture with the combined result, or `None` to
    /// retain source-over drawing. The renderer can process the two draw
    /// lists directly or use [GlassContentLayers::dst_in] for an alpha mask.
    /// The host retains the returned texture until the frame is rendered.
    pub fn content_blend_with(
        mut self,
        blend: impl FnOnce(GlassContentLayers<'_>) -> Option<TextureId> + 'a,
    ) -> Self {
        self.content_blend = Some(Box::new(blend));
        self
    }

    /// Scale surface colors, shading and the stroke. An unshaded material
    /// leaves the underlying blur and full-strength underlay intact even
    /// at zero. Use [Self::enabled] to turn off the entire effect.
    pub fn alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.alpha = alpha.clamp(0.0, 1.0);
        }
        self
    }

    /// Control the rim independently of the optional edge stroke.
    pub fn rim(mut self, rim: GlassRim) -> Self {
        self.rim = Some(rim);
        self
    }

    pub fn stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.stroke = stroke.into();
        self.deferred = None;
        self
    }

    /// Select the compositing mode for a static or animated stroke.
    /// Defaults to [EdgeBlendMode::Plus].
    pub fn stroke_blend_mode(mut self, mode: EdgeBlendMode) -> Self {
        self.stroke_blend = mode;
        self
    }

    /// Read an animated edge exactly once when the visible front is drawn.
    pub fn stroke_with(mut self, read: impl FnOnce() -> Option<EdgeStroke> + 'a) -> Self {
        self.deferred = Some(Box::new(read));
        self
    }

    /// Disable rim lighting and tint for bars and menus. Explicit color layers
    /// and the optional edge stroke still apply to the plain backdrop.
    pub fn shading(mut self, shading: bool) -> Self {
        self.shading = shading;
        self
    }

    /// Disabling the effect leaves the caller's content unchanged.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn paint(self, ui: &Ui, rect: Rect) {
        if self.enabled && self.draws_body() && ui.is_rect_visible(rect) {
            let slot = ui.painter().add(Shape::Noop);
            self.decorate(ui, rect, slot, GlassTarget::Body);
        }
    }

    fn draws_body(&self) -> bool {
        self.alpha > 0.0
            || (!self.shading
                && (self.renderer.is_some()
                    || (self.texture.is_some() && self.layers[0].is_some())))
    }

    /// Paint content between the glass body and its lit edge. Same-layer
    /// child meshes share the body's silhouette. Native paint callbacks
    /// retain egui's rectangular scissor.
    pub fn paint_with<R>(self, ui: &Ui, rect: Rect, content: impl FnOnce(&Painter) -> R) -> R {
        if !self.enabled {
            return content(ui.painter());
        }
        let slot = ui.painter().add(Shape::Noop);
        let result = content(&ui.painter_at(rect));
        self.decorate(ui, rect, slot, GlassTarget::Content);
        result
    }

    fn texture(&self) -> Option<TextureId> {
        if self.shading {
            self.shaded_texture.or(self.texture)
        } else {
            self.texture
        }
    }

    pub(crate) fn bar_defaults(
        mut self,
        texture: Option<TextureId>,
        fill: Color32,
        alpha: f32,
    ) -> Self {
        self.texture = self.texture.or(texture);
        self.fallback.get_or_insert(fill);
        self.alpha *= alpha;
        // Bar children are drawn independently after the material.
        self.content_blend = None;
        self
    }

    pub(crate) fn fallback_opacity(&self) -> f32 {
        if self.enabled && self.renderer.is_none() && self.texture().is_none() {
            self.alpha
        } else {
            1.0
        }
    }

    fn resolve_texture(
        &mut self,
        ui: &Ui,
        rect: Rect,
        panel_slot: Option<ShapeIdx>,
        right_to_left: bool,
    ) -> Option<(TextureId, f32)> {
        // A prepared texture alone is the finished surface. When it is the
        // input to explicit unshaded color layers, only those layers fade.
        let prepared = self.texture().map(|id| {
            let opacity = if !self.shading && self.layers[0].is_some() {
                1.0
            } else {
                self.alpha
            };
            (id, opacity)
        });
        let Some(renderer) = self.renderer.take() else {
            return prepared;
        };
        let fallback_range = panel_slot
            .filter(|_| prepared.is_none() && self.alpha < 1.0)
            .map(|slot| {
                let end = ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).next_idx());
                slot.0 + 1..end.0
            });
        let material = renderer.material.unwrap_or_else(|| {
            GlassMaterial::new(
                self.style.blur.small / GlassDefaults::SOURCE_DENSITY,
                GlassMaterialLayer::from_argb(0, GlassColorBlendMode::SrcOver),
            )
        });
        let request = GlassMaterialRequest {
            material,
            underlay: self.underlay,
            alpha: self.alpha,
            noise_coefficient: self.noise_coefficient,
            pixels_per_point: ui.pixels_per_point(),
            rect,
            screen_rect: ui.ctx().screen_rect(),
            shape: self.shape,
            right_to_left,
            shading: self.shading,
        }
        .with_style(self.style)
        .tint(self.tint);
        let (rendered, includes_tint) = match renderer.render {
            RenderSource::Custom(render) => (render(ui, request), false),
            RenderSource::Styled(render) => (render(ui, request), true),
            RenderSource::Software(source, output) => (request.texture(ui, source, output), true),
        };
        if let Some(id) = rendered {
            // The shader has applied the material and surface alpha already.
            // Prepared textures retain the separate fixed-function tint.
            if includes_tint {
                self.tint = None;
            }
            return Some((id, 1.0));
        }
        if let Some(range) = fallback_range {
            // The panel measured content at full opacity before the host
            // could decline. Fade just that range on a flat fallback.
            let alpha = self.alpha;
            ui.ctx().graphics_mut(|g| {
                let list = g.entry(ui.layer_id());
                for i in range {
                    list.mutate_shape(ShapeIdx(i), |entry| {
                        if alpha == 0.0 {
                            entry.shape = Shape::Noop;
                            return;
                        }
                        egui::epaint::shape_transform::adjust_colors(
                            &mut entry.shape,
                            move |color| {
                                *color = color.gamma_multiply(alpha);
                            },
                        );
                    });
                }
            });
        }
        prepared
    }

    // Reserving the body before the caller draws keeps children out of the
    // host capture even when a panel learns its final size from its content.
    pub(crate) fn decorate(self, ui: &Ui, rect: Rect, slot: ShapeIdx, target: GlassTarget) {
        self.decorate_body(ui, rect, slot, target)
            .paint(ui.painter());
    }

    pub(crate) fn decorate_body(
        mut self,
        ui: &Ui,
        rect: Rect,
        slot: ShapeIdx,
        target: GlassTarget,
    ) -> GlassFront {
        let mut front = GlassFront::default();
        if !self.enabled {
            return front;
        }
        let clip_children = matches!(target, GlassTarget::Content | GlassTarget::Panel(_));
        if !ui.is_rect_visible(rect) {
            if clip_children {
                crate::material::clip::children(ui, slot, rect, &[], true);
            }
            return front;
        }
        let right_to_left = match target {
            // The bar already resolved its explicit corner preference and
            // reading direction for hit testing and foreground clipping.
            GlassTarget::Bar(_, rtl) | GlassTarget::ActionBar(_, rtl) => rtl,
            _ => {
                if self.shape.extension != 1. && !crate::Squircle::of(ui).enabled() {
                    self.shape = self.shape.extension(1.);
                }
                crate::controls::reading_rtl(ui)
            }
        };
        let brushes = brush::Brushes::get(ui, rect, self.shape, right_to_left);
        let path = brushes.path();
        // DrawBackdropModifier clips the entire layer. Clip only the
        // children reserved since the body slot, before a host renderer
        // can emit additional commands or consume them for blending.
        if clip_children {
            crate::material::clip::children(ui, slot, rect, path, false);
        }
        if path.len() < 3 {
            return front;
        }
        let panel_slot = matches!(target, GlassTarget::Panel(_)).then_some(slot);
        let actions = matches!(target, GlassTarget::ActionBar(..));
        if !self.draws_body() {
            // At zero opacity a shaded panel's children remain visible only
            // over a working backdrop. A host can still decline this frame.
            if actions
                && self.texture().is_none()
                && self
                    .resolve_texture(ui, rect, None, right_to_left)
                    .is_none()
            {
                front.action_fallback_alpha = Some(0.);
            }
            if panel_slot.is_some()
                && self.renderer.is_some()
                && self.texture().is_none()
                && ui.ctx().graphics(|g| {
                    g.get(ui.layer_id()).is_some_and(|list| {
                        list.all_entries()
                            .skip(slot.0 + 1)
                            .any(|entry| !matches!(entry.shape, Shape::Noop))
                    })
                })
            {
                let _ = self.resolve_texture(ui, rect, panel_slot, right_to_left);
            }
            return front;
        }
        let mut body = Vec::with_capacity(if self.alpha > 0.0 { 5 } else { 1 });
        if let GlassTarget::Panel(Some(shadow))
        | GlassTarget::Bar(Some(shadow), _)
        | GlassTarget::ActionBar(Some(shadow), _) = target
            && self.alpha > 0.0
            && let Some(mesh) = brushes.shadow(shadow, self.alpha)
        {
            body.push(Shape::Mesh(mesh));
        }
        let surface_start = body.len();
        let blend = self.content_blend.take().map(|blend| {
            let end = ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).next_idx());
            (blend, end)
        });
        let surface = self.tint.unwrap_or(self.style.inner.tint);
        let texture = self.resolve_texture(ui, rect, panel_slot, right_to_left);
        if actions && self.alpha < 1. && texture.is_none() {
            front.action_fallback_alpha = Some(self.alpha);
        }
        let texture = texture
            .filter(|&(_, opacity)| opacity > 0.0)
            .and_then(|(id, opacity)| backdrop(ui.painter(), path, id, opacity));
        let flat = |color: Color32| {
            Shape::convex_polygon(
                path.to_vec(),
                color.gamma_multiply(self.alpha),
                Stroke::NONE,
            )
        };
        let mut rim = None;
        if let Some(mesh) = texture {
            body.push(Shape::mesh(mesh));
            if self.alpha > 0.0 {
                for layer in self.layers.into_iter().flatten() {
                    body.push(flat(match layer {
                        GlassColorLayer::SrcOver(color) => color,
                        GlassColorLayer::PlusLighter(color) => color.additive(),
                    }));
                }
            }
            if self.shading {
                if let Some(tint) = self.tint {
                    body.push(flat(tint));
                }
                if self.style.background.un_shade < 0.999 {
                    rim = Some((self.rim.unwrap_or_else(|| self.style.into()), surface));
                }
            }
        } else if self.alpha > 0.0 {
            body.push(flat(
                self.fallback
                    .unwrap_or_else(|| Palette::of(ui).surface_container),
            ));
        } else {
            return front;
        }
        if let Some((blend, end)) = blend
            && let Some(combined) =
                content::composite(ui, rect, slot, end, &body[surface_start..], blend)
        {
            body.truncate(surface_start);
            body.push(combined);
        }
        ui.painter().set(slot, Shape::Vec(body));
        if self.alpha == 0.0 {
            return front;
        }
        let mut stroke = self.deferred.map_or(self.stroke, |read| read());
        // GlassPipeline.drawFront combines the stroke and rim only for Plus.
        if self.stroke_blend == EdgeBlendMode::SrcOver
            && let Some(edge) = stroke.take()
        {
            front.stroke = brushes.edge(self.alpha, Some(edge), None, self.stroke_blend);
        }
        if stroke.is_some() || rim.is_some() {
            front.rim = brushes.edge(self.alpha, stroke, rim, EdgeBlendMode::Plus);
        }
        front
    }
}

#[test]
fn fixed_unshaded_color_layers_fade_without_weakening_the_input_blur() {
    use egui::{CentralPanel, Context, Frame, pos2, vec2};
    let id = TextureId::User(42);
    let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(80.0, 48.0));
    let out = Context::default().run(Default::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            GlassEffect::new()
                .backdrop_texture(id)
                .shading(false)
                .material([GlassColorLayer::SrcOver(Color32::RED)])
                .alpha(0.5)
                .paint(ui, rect);
        });
    });
    assert!(out.shapes.iter().any(|entry| matches!(&entry.shape,
        Shape::Vec(parts) if matches!(parts.as_slice(), [Shape::Mesh(base), Shape::Path(tint)]
            if base.texture_id == id
            && base.vertices.iter().any(|v| v.color == Color32::WHITE)
            && tint.fill == Color32::RED.gamma_multiply(0.5))
    )));
}
