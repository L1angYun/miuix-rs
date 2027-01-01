// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 GlassSurface.kt, GlassCard.kt,
// GlassIconButton.kt, GlassFloatingActionButton.kt and EdgeStrokeShader.kt.

//! Reusable Miuix glass surfaces. Supply a screen-space texture containing
//! the host's blurred material, or omit it to use the theme fallback.
//!
//! ```
//! use miuix::{Symbol, material::{GlassCard, GlassFloatingActionButton, GlassIconButton, GlassSurface}};
//! fn controls(ui: &mut egui::Ui, backdrop: egui::TextureId) {
//!     GlassSurface::new().backdrop_texture(backdrop).padding(16).show(ui, |ui| {
//!         GlassCard::new().padding(12).show(ui, |ui| ui.label("Downloads"));
//!     });
//!     ui.add(GlassIconButton::new(Symbol::Settings, "Settings").backdrop_texture(backdrop));
//!     ui.add(GlassFloatingActionButton::new("+", "Add").backdrop_texture(backdrop));
//! }
//! ```

pub(crate) mod clip;
#[doc(hidden)]
pub use clip::SurfacePaintCallback;
mod overlay;
#[cfg(test)]
mod regression;
mod shader_cache;

pub use shader_cache::{LocalRuntimeShaderCache, RuntimeShaderCache};

use crate::{
    Colors, EdgeStroke, GlassColorLayer, GlassShadow, GlassShape, Palette, PressFeedbackType,
};
use egui::{
    Align2, Color32, CursorIcon, FontId, Frame, InnerResponse, Margin, Mesh, Painter, Pos2, Rect,
    Response, Sense, Shape, Stroke, TextureId, Ui, UiBuilder, Vec2, Widget, WidgetInfo, WidgetType,
};

/// Composable WGSL for custom material renderers. The fragment declares
/// no entry points or bindings. Include it once, after any WGSL directives.
/// The host chooses the bind groups, vertex format and rendering backend.
///
/// Coordinates are in layer pixels relative to the component's top left.
/// Use [crate::GlassSilhouette::shader_uniforms] for the six `vec4f` rows
/// of `profile`. These are the supported WGSL functions:
///
/// * `miuix_glass_sdf(local, profile)` returns signed distance, negative
///   inside. `miuix_glass_gradient(local, profile)` returns the outward
///   unit vector or zero where the normal is undefined.
/// * `miuix_silhouette_sdf(local, size, radii, smoothing)` uses the original
///   rounded box to supercircle blend. Supply positive size, clockwise radii
///   from top left in pixels, and a blend factor in 0–1.
/// * `miuix_edge_curve(depth, power)` and `miuix_edge_slope(depth, power)`
///   take normalized depth and positive power.
/// * `miuix_glass_shadow(local, profile, shadow_params, color)` returns
///   premultiplied RGBA for source-over blending behind the panel. Pass
///   the two rows of [crate::GlassShadow::shader_uniforms] after `profile`.
///   Translate the drawing bounds by `shadow_params.xy` and expand them
///   by `shadow_params.z`. Keep `local` relative to the original panel.
/// * `miuix_glass_rim(local, profile, edge, light, intensities, surface)`
///   returns premultiplied RGBA for additive blending. Supply `edge` as
///   (width in layer pixels, power, opacity), `light` as (direction.xyz,
///   angular range in radians), primary and opposite intensities, and
///   straight sRGB surface color. Use zero opacity for unshaded glass.
///
/// All calculations use `f32`. Reserve the `miuix_` prefix for this
/// fragment. Other helper names and the source text may change.
///
/// ```
/// use miuix::{GlassShape, MATERIAL_WGSL, egui::vec2};
/// let field = GlassShape::CAPSULE.silhouette(vec2(120., 48.), false, 1.5).unwrap();
/// let rows = field.shader_uniforms();
/// assert_eq!(std::mem::size_of_val(&rows), 96);
/// // Upload rows to the host's uniform buffer. This target starts at (0, 0).
/// let shader = [MATERIAL_WGSL, r#"
/// @group(0) @binding(0) var<uniform> profile: array<vec4f, 6>;
/// @fragment
/// fn mask(@builtin(position) p: vec4f) -> @location(0) vec4f {
///     return vec4f(saturate(0.5 - miuix_glass_sdf(p.xy, profile)));
/// }
/// "#].concat();
/// ```
pub const MATERIAL_WGSL: &str = include_str!("material/material.wgsl");

#[derive(Clone, Copy, Debug, Default)]
struct Interaction {
    clickable: Option<bool>,
    feedback: crate::PressFeedback,
    indication: bool,
    held: bool,
}

type FallbackShape = fn(Rect, bool) -> Vec<Pos2>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Popup,
    Card,
    Icon,
    Floating,
}

impl Kind {
    fn fill(self, p: Palette) -> Color32 {
        match self {
            Self::Popup => p.surface_container,
            Self::Card if p.dark => p.on_surface_container.to_opaque().gamma_multiply_u8(0x14),
            Self::Card => p.surface_container.to_opaque().gamma_multiply_u8(0x8c),
            Self::Icon => p.surface_container_high,
            Self::Floating => p.primary,
        }
    }

    fn ink(self, p: Palette) -> Color32 {
        match self {
            Self::Floating => p.on_primary,
            Self::Icon => p.on_background,
            Self::Popup | Self::Card => p.on_surface_container,
        }
    }
}

/// Popup surface with a 24-point corner radius and Miuix's regular shadow.
/// Both the content closure and the lower-level [`Self::paint`] share the
/// same silhouette, material and edge treatment.
#[derive(Clone, Copy, Debug)]
#[must_use = "Call show or paint on the surface"]
pub struct GlassSurface {
    texture: Option<TextureId>,
    fill: Option<Color32>,
    ink: Option<Color32>,
    shape: GlassShape,
    rtl: Option<bool>,
    fallback_shape: Option<FallbackShape>,
    layers: [Option<GlassColorLayer>; 3],
    alpha: f32,
    // The transform popup crossfades the blur as well as its color layers.
    blur_alpha: f32,
    rim: bool,
    shadow: bool,
    stroke_style: Option<EdgeStroke>,
    shadow_style: Option<GlassShadow>,
    padding: Margin,
}

impl Default for GlassSurface {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassSurface {
    pub const fn new() -> Self {
        Self {
            texture: None,
            fill: None,
            ink: None,
            shape: GlassShape::new(24.),
            rtl: None,
            fallback_shape: None,
            layers: [None; 3],
            alpha: 1.,
            blur_alpha: 1.,
            rim: true,
            shadow: true,
            stroke_style: None,
            shadow_style: None,
            padding: Margin::ZERO,
        }
    }

    /// UVs are relative to the screen, including on the antialiased contour.
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.texture = Some(texture);
        self
    }

    /// Flat fill used when the host supplies no backdrop.
    pub fn fill(mut self, color: Color32) -> Self {
        self.fill = Some(color);
        self
    }

    pub fn content_color(mut self, color: Color32) -> Self {
        self.ink = Some(color);
        self
    }

    pub fn corner_radius(self, points: f32) -> Self {
        self.shape(GlassShape::new(points.max(0.)))
    }

    /// Four logical or absolute corners shared by the body, shadow and clip.
    pub fn shape(mut self, shape: GlassShape) -> Self {
        self.shape = shape;
        self
    }

    /// Override the inherited reading direction, for example on a detached
    /// popup painter that no longer has access to its source UI.
    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.rtl = Some(rtl);
        self
    }

    /// Convex outline for hosts supplying a non-rounded shape. The callback
    /// receives the final bounds and reading direction. With a backdrop the
    /// renderer uses [Self::shape] instead, as it does for an invalid outline.
    pub fn fallback_shape(mut self, outline: fn(Rect, bool) -> Vec<Pos2>) -> Self {
        self.fallback_shape = Some(outline);
        self
    }

    /// Up to three explicit color layers in draw order over the host texture.
    /// [Self::surface_alpha] fades the layers over the intact input blur.
    /// Leave this empty to fade a texture that includes the material already.
    pub fn material(mut self, layers: impl IntoIterator<Item = GlassColorLayer>) -> Self {
        let mut layers = layers.into_iter().fuse();
        self.layers = std::array::from_fn(|_| layers.next());
        self
    }

    fn base_alpha(&self) -> f32 {
        if self.texture.is_some() && self.layers[0].is_some() {
            self.blur_alpha
        } else {
            self.alpha
        }
    }

    pub fn padding(self, points: i8) -> Self {
        self.inside_margin(Margin::same(points))
    }

    /// Independent, nonnegative physical insets for the content.
    pub fn inside_margin(mut self, margin: Margin) -> Self {
        self.padding = Margin {
            left: margin.left.max(0),
            right: margin.right.max(0),
            top: margin.top.max(0),
            bottom: margin.bottom.max(0),
        };
        self
    }

    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.alpha = alpha.clamp(0., 1.);
        }
        self
    }

    pub fn stroke(mut self, enabled: bool) -> Self {
        self.rim = enabled;
        self
    }

    /// Override the small edge lights. None or a nonpositive width disables the edge.
    pub fn edge_stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.stroke_style = stroke.into();
        self.rim = self.stroke_style.is_some();
        self
    }

    pub fn shadow(mut self, enabled: bool) -> Self {
        self.shadow = enabled;
        self
    }

    /// Override the regular shadow's color, reach and offset.
    pub fn shadow_style(mut self, shadow: impl Into<Option<GlassShadow>>) -> Self {
        self.shadow_style = shadow.into();
        self.shadow = self.shadow_style.is_some();
        self
    }

    /// Paint at an existing rectangle without allocating layout space.
    pub fn paint(self, ui: &Ui, rect: Rect) {
        ui.painter()
            .add(self.surface_shape(ui, rect, Kind::Popup, 0.));
    }

    /// Clip child meshes to the surface contour. Custom GPU callbacks retain
    /// their rectangular scissor as their vertices belong to the host.
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.container(ui, Kind::Popup, Interaction::default(), content)
    }

    fn container<R>(
        self,
        ui: &mut Ui,
        kind: Kind,
        interaction: Interaction,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        // Reserve the background before measuring the children. Its texture
        // must precede all child paints in the host's backdrop capture.
        let bg = ui.painter().add(Shape::Noop);
        let clickable = interaction.clickable == Some(true);
        // A passive glass card can still respond to an explicit hold.
        // Feedback alone grants click sense only if left unspecified.
        let sense = if interaction
            .clickable
            .unwrap_or(interaction.feedback.kind != PressFeedbackType::None)
        {
            Sense::click()
        } else {
            Sense::hover()
        };
        let builder = UiBuilder::new()
            .sense(sense)
            .ui_stack_info(crate::text::content_scope());
        let mut result = ui.scope_builder(builder, |ui| {
            Frame::NONE
                .inner_margin(self.padding)
                .show(ui, |ui| {
                    let ink = self.ink.unwrap_or_else(|| kind.ink(Palette::of(ui)));
                    ui.visuals_mut().override_text_color = Some(ink);
                    // GlassPanel's fallback fades the whole layer. With a
                    // backdrop only the material and its decorations fade.
                    if self.texture.is_none() && self.alpha < 1.0 {
                        ui.multiply_opacity(self.alpha);
                    }
                    if sense.senses_click() {
                        ui.style_mut().interaction.selectable_labels = false;
                    }
                    if kind == Kind::Card {
                        if ui.available_width().is_finite() {
                            ui.set_min_width(ui.available_width());
                        }
                        ui.spacing_mut().item_spacing.y = 0.;
                    }
                    content(ui)
                })
                .inner
        });
        if kind == Kind::Card {
            crate::controls::cancel_press(ui, &mut result.response);
        }
        if clickable && result.response.enabled() {
            result.response = result.response.on_hover_cursor(CursorIcon::PointingHand);
        }
        let rect = result.response.rect;
        let (surface, path) = self.resolve_in(ui, rect);
        clip::children(
            ui,
            bg,
            rect,
            &path,
            self.texture.is_none() && self.alpha == 0.0,
        );
        if path.len() >= 3 && ui.is_rect_visible(rect) && self.base_alpha() > 0.0 {
            let p = Palette::of(ui);
            let base = Self {
                rim: false,
                ..surface
            };
            let mut face = base.painted(ui.painter(), p, rect, kind, 0.0, &path);
            if clickable && interaction.indication {
                let tint =
                    crate::actions::Indication::overlay(ui, &result.response, interaction.held, p);
                if tint != Color32::TRANSPARENT {
                    face = Shape::Vec(vec![
                        face,
                        Shape::convex_polygon(path.clone(), tint, Stroke::NONE),
                    ]);
                }
            }
            ui.painter().set(bg, face);
            if let Some(edge) = surface.edge_shape(ui.painter(), &path, rect, p.dark) {
                ui.painter().add(edge);
            }
        }
        interaction
            .feedback
            .apply(ui, &result.response, bg, interaction.held);
        result
    }

    fn resolve_in(mut self, ui: &Ui, rect: Rect) -> (Self, Vec<Pos2>) {
        // As in rememberSquircleShape, preserve custom radii and their
        // direction. A supplied non-rounded outline still takes precedence.
        if !crate::Squircle::of(ui).enabled() {
            self.shape = self.shape.extension(1.);
        }
        self.resolve(rect, reading_rtl(ui))
    }

    // Resolve geometry once for the fill, child clip and the stroke. A
    // rejected custom path must also lose its flat outline treatment.
    fn resolve(mut self, rect: Rect, rtl: bool) -> (Self, Vec<Pos2>) {
        let rtl = self.rtl.unwrap_or(rtl);
        self.rtl = Some(rtl);
        if self.texture.is_none()
            && rect.is_finite()
            && rect.is_positive()
            && let Some(make_path) = self.fallback_shape
            && let Some(path) = clip::convex_path(make_path(rect, rtl), rect)
        {
            return (self, path);
        }
        self.fallback_shape = None;
        (self, self.shape.contour(rect, rtl))
    }

    fn surface_shape(self, ui: &Ui, rect: Rect, kind: Kind, strength: f32) -> Shape {
        if !rect.is_positive()
            || (self.base_alpha() <= 0. && strength <= 0.)
            || !ui.is_rect_visible(rect)
        {
            return Shape::Noop;
        }
        let (surface, path) = self.resolve_in(ui, rect);
        surface.painted(ui.painter(), Palette::of(ui), rect, kind, strength, &path)
    }

    pub(crate) fn popup_face(self, painter: &Painter, colors: Palette, rect: Rect) -> Shape {
        let (surface, path) = self.resolve(rect, false);
        surface.painted(painter, colors, rect, Kind::Popup, 0., &path)
    }

    // An icon without a surface contributes no material beneath the panel.
    // Unlike a flat header with its own shadow, the popup shadow fades too.
    pub(crate) fn fade_from_transparent_anchor(mut self, progress: f32) -> Self {
        if progress < 1. {
            self.blur_alpha = progress;
            self.alpha *= progress;
            // A translucent panel reveals the entire shadow silhouette.
            self.shadow_style.get_or_insert(GlassShadow::REGULAR);
        }
        self
    }

    // GlassTransformPopup fades the menu background over a flat anchor.
    // During that blend the regular shadow is visible through the face,
    // so it needs its filled silhouette instead of the opaque-panel shortcut.
    pub(crate) fn transform_popup_face(
        self,
        painter: &Painter,
        colors: Palette,
        rect: Rect,
        material: f32,
    ) -> Shape {
        if material >= 1. || self.texture.is_none() {
            return self.popup_face(painter, colors, rect);
        }
        let (mut surface, path) = self.resolve(rect, false);
        surface.blur_alpha = material;
        let mut face = surface
            .shadow(false)
            .surface_alpha(surface.alpha * material)
            .painted(painter, colors, rect, Kind::Popup, 0., &path);
        if surface.shadow
            && surface.alpha > 0.
            && let Some(shadow) = surface.overlay(
                painter,
                rect,
                &path,
                overlay::Layer::Shadow(surface.shadow_style.unwrap_or(GlassShadow::REGULAR)),
            )
        {
            if let Shape::Vec(layers) = &mut face {
                layers.insert(0, shadow);
            } else {
                return shadow;
            }
        }
        face
    }

    // The rail already resolved this outline for its edge, shadow and clip.
    // Rebuild the fill with the live palette and screen-relative UVs.
    pub(crate) fn popup_face_with_edge(
        self,
        painter: &Painter,
        colors: Palette,
        rect: Rect,
        path: &[Pos2],
        edge: std::sync::Arc<Mesh>,
    ) -> Shape {
        let mut face = self
            .stroke(false)
            .painted(painter, colors, rect, Kind::Popup, 0., path);
        if let Shape::Vec(layers) = &mut face
            && !edge.vertices.is_empty()
        {
            layers.push(Shape::Mesh(edge));
        }
        face
    }

    fn painted(
        self,
        painter: &Painter,
        p: Palette,
        rect: Rect,
        kind: Kind,
        strength: f32,
        path: &[Pos2],
    ) -> Shape {
        if !rect.is_positive() || path.len() < 3 {
            return Shape::Noop;
        }
        // GlassButtonSurface draws the press indication in a sibling of the
        // fading material layer, even when the sheet header is fully flat.
        let flat = |color: Color32| Shape::convex_polygon(path.to_vec(), color, Stroke::NONE);
        let indication = || {
            let tint = if p.dark {
                Color32::from_white_alpha(36)
            } else {
                Color32::from_black_alpha(26)
            };
            flat(tint.gamma_multiply(strength))
        };
        let base_alpha = self.base_alpha();
        let texture = self
            .texture
            .filter(|_| base_alpha > 0.)
            .and_then(|id| backdrop(painter, path, id, base_alpha));
        if self.alpha <= 0. {
            return match (texture, strength > 0.) {
                (Some(mesh), true) => Shape::Vec(vec![Shape::mesh(mesh), indication()]),
                (Some(mesh), false) => Shape::mesh(mesh),
                (None, true) => indication(),
                (None, false) => Shape::Noop,
            };
        }
        let mut shapes = Vec::with_capacity(4);
        if self.shadow
            && let Some(shadow) = self.shadow_style
            && let Some(layer) = self.overlay(painter, rect, path, overlay::Layer::Shadow(shadow))
        {
            shapes.push(layer);
        }
        let fill = self.fill.unwrap_or_else(|| kind.fill(p));
        if let Some(texture) = texture {
            shapes.push(Shape::mesh(texture));
            for layer in self.layers.into_iter().flatten() {
                let color = match layer {
                    GlassColorLayer::SrcOver(color) => color,
                    GlassColorLayer::PlusLighter(color) => color.additive(),
                };
                shapes.push(flat(color.gamma_multiply(self.alpha)));
            }
            match kind {
                // GlassFloatingActionButton replaces the third thin-glass layer.
                // Its 92% tint replaces the primary alpha, unlike the fallback fill.
                Kind::Floating => shapes.push(flat(
                    p.primary.to_opaque().gamma_multiply(0.92 * self.alpha),
                )),
                Kind::Card => shapes.push(flat(fill.gamma_multiply(self.alpha))),
                _ => {}
            }
        } else {
            shapes.push(flat(fill.gamma_multiply(self.alpha)));
        }
        // The first texture mesh triggers the host capture. Keep the
        // default hollow shadow outside that capture.
        if self.shadow
            && self.shadow_style.is_none()
            && let Some(layer) = self.overlay(painter, rect, path, overlay::Layer::Hollow)
        {
            shapes.push(layer);
        }
        if let Some(edge) = self.edge_shape(painter, path, rect, p.dark) {
            shapes.push(edge);
        }
        if strength > 0. {
            shapes.push(indication());
        }
        Shape::Vec(shapes)
    }

    fn edge_shape(self, painter: &Painter, path: &[Pos2], rect: Rect, dark: bool) -> Option<Shape> {
        if !self.rim || self.alpha <= 0. {
            return None;
        }
        let stroke = self.stroke_style.unwrap_or_else(|| EdgeStroke::small(dark));
        if !stroke.width.is_finite() || stroke.width <= 0. {
            return None;
        }
        if self.fallback_shape.is_some() {
            // GlassSurface draws twice the requested width and clips away
            // the outer half of the stroke on a non-rounded fallback.
            let color = stroke.color.gamma_multiply(self.alpha);
            let line = egui::epaint::PathStroke::new(stroke.width, color).inside();
            return Some(Shape::closed_line(path.to_vec(), line));
        }
        self.overlay(
            painter,
            rect,
            path,
            overlay::Layer::Stroke(stroke, crate::EdgeBlendMode::Plus),
        )
    }

    // No illumination rings or interior fan are needed for this layer.
    fn hollow_shadow(path: &[Pos2], density: f32) -> Mesh {
        let reach = GlassShadow::REGULAR.radius / 3.;
        let offset = GlassShadow::REGULAR.offset.y / 3.;
        let pixel = 1. / density;
        let distances = [
            reach + offset,
            reach * 0.75,
            reach * 0.5,
            reach * 0.25,
            pixel * 0.5,
            0.,
            -pixel * 0.5,
        ];
        let mut mesh = Mesh::default();
        let n = path.len();
        let stride = distances.len();
        mesh.reserve_vertices(n * stride);
        mesh.reserve_triangles(2 * n * (stride - 1));
        for (i, &point) in path.iter().enumerate() {
            let incoming = (point - path[(i + n - 1) % n]).normalized();
            let outgoing = (path[(i + 1) % n] - point).normalized();
            let normal = (incoming + outgoing).normalized().rot90();
            for (j, d) in distances.iter().copied().enumerate() {
                let coverage = (0.5 - d * density).clamp(0., 1.);
                let t = (1. - (d - normal.y * offset) / reach).clamp(0., 1.);
                mesh.colored_vertex(
                    point + normal * d,
                    GlassShadow::REGULAR
                        .color
                        .gamma_multiply(t * t * (1. - coverage)),
                );
                if j > 0 {
                    let a = (i * stride + j) as u32;
                    let b = (((i + 1) % n) * stride + j) as u32;
                    mesh.add_triangle(a - 1, b - 1, b);
                    mesh.add_triangle(a - 1, b, a);
                }
            }
        }
        mesh
    }
}

fn reading_rtl(ui: &Ui) -> bool {
    ui.stack()
        .iter()
        .find_map(|s| s.tags().get_downcast::<bool>("miuix.reading.rtl").copied())
        .unwrap_or_else(|| ui.layout().prefer_right_to_left())
}

// Tessellation applies the layer transform to positions, never to UVs.
// Express the screen in the same space as the contour before sampling it.
pub(crate) fn backdrop_screen(painter: &Painter) -> Rect {
    let ctx = painter.ctx();
    // UVs address the physical render target. The context's layout bounds
    // round to points and can displace even an integer-pixel trailing edge.
    let screen = ctx.input(|input| input.screen_rect());
    ctx.layer_transform_from_global(painter.layer_id())
        .map_or(screen, |local| local.mul_rect(screen))
}

pub(crate) fn backdrop(
    painter: &Painter,
    contour: &[Pos2],
    texture: TextureId,
    opacity: f32,
) -> Option<Mesh> {
    let screen = backdrop_screen(painter);
    if !screen.is_positive() {
        return None;
    }
    let mut path = egui::epaint::tessellator::Path::default();
    path.add_line_loop(contour);
    let mut mesh = Mesh::with_texture(texture);
    let feather = painter.ctx().tessellation_options(|o| {
        if o.feathering {
            o.feathering_size_in_pixels
        } else {
            0.
        }
    }) / painter.pixels_per_point();
    path.fill_with_uv(
        feather,
        Color32::WHITE.gamma_multiply(opacity),
        texture,
        |pos| ((pos - screen.min) / screen.size()).to_pos2(),
        &mut mesh,
    );
    Some(mesh)
}

const SHEET_BLUR: &str = "miuix.glass_sheet.blurred";

fn light_background(color: Color32) -> bool {
    let [r, g, b, _] = egui::Rgba::from(color).to_rgba_unmultiplied();
    0.2126 * r + 0.7152 * g + 0.0722 * b >= 0.5
}

/// A translucent group on a glass panel. By default the panel underneath
/// supplies the glass, so nested cards do not recapture or blur it.
#[derive(Clone, Copy, Debug)]
#[must_use = "Call show on the card"]
pub struct GlassCard {
    surface: GlassSurface,
    interaction: Interaction,
    long_press: Option<bool>,
}

impl Default for GlassCard {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassCard {
    /// Scope the sheet's blur availability to its own descendants. A nested
    /// sheet resolves its own state independently of the sheet behind it.
    pub fn sheet_content<R>(ui: &mut Ui, blurred: bool, content: impl FnOnce(&mut Ui) -> R) -> R {
        let info = egui::UiStackInfo::default().with_tag_value(SHEET_BLUR, blurred);
        ui.scope_builder(UiBuilder::new().ui_stack_info(info), content)
            .inner
    }

    /// GlassCardDefaults.color, including the opaque sheet fallback.
    pub fn default_color(ui: &Ui) -> Color32 {
        let scheme = Colors::of(ui);
        let light = light_background(scheme.background);
        let blurred = ui
            .stack()
            .iter()
            .find_map(|s| s.tags().get_downcast::<bool>(SHEET_BLUR).copied());
        if blurred == Some(false) && (light || scheme.is_dynamic()) {
            return scheme.surface_container;
        }
        let (base, alpha) = match (scheme.is_dynamic(), light) {
            (true, false) => (
                crate::nav::mix_oklab(
                    scheme.on_surface_container,
                    scheme.secondary_container,
                    0.30,
                ),
                31,
            ),
            (true, true) => (
                crate::nav::mix_oklab(scheme.background, scheme.secondary_container, 0.32),
                158,
            ),
            (false, false) => (scheme.on_surface_container, 20),
            (false, true) => (scheme.surface_container, 140),
        };
        base.to_opaque().gamma_multiply_u8(alpha)
    }

    pub fn new() -> Self {
        Self {
            surface: GlassSurface::new()
                .corner_radius(20.)
                .stroke(false)
                .shadow(false),
            interaction: Interaction::default(),
            long_press: None,
        }
    }

    /// Rust extension for a standalone card. Leave unset inside a glass
    /// surface to avoid sampling the same backdrop twice.
    pub fn backdrop_texture(mut self, id: TextureId) -> Self {
        self.surface = self.surface.backdrop_texture(id);
        self
    }

    pub fn padding(mut self, points: i8) -> Self {
        self.surface = self.surface.padding(points);
        self
    }

    pub fn inside_margin(mut self, margin: Margin) -> Self {
        self.surface = self.surface.inside_margin(margin);
        self
    }

    pub fn corner_radius(mut self, points: f32) -> Self {
        self.surface = self.surface.corner_radius(points);
        self
    }

    pub fn color(mut self, fill: Color32) -> Self {
        self.surface = self.surface.fill(fill);
        self
    }

    pub fn content_color(mut self, ink: Color32) -> Self {
        self.surface = self.surface.content_color(ink);
        self
    }

    /// Report short clicks, including keyboard activation. Clickable cards
    /// also report `response.long_touched()` for a primary mouse or touch hold
    /// unless disabled with [Self::long_press].
    pub fn clickable(mut self, enabled: bool) -> Self {
        self.interaction.clickable = Some(enabled);
        self
    }

    /// Report a stationary primary press once at the host's long-press timeout.
    /// Set `long_press(true)` alone for a hold-only card, or add `clickable(true)`
    /// to accept short clicks as well. Releasing a hold does not click the card.
    pub fn long_press(mut self, enabled: bool) -> Self {
        self.long_press = Some(enabled);
        self
    }

    /// Sink or tilt on press. For compatibility, an effect enables short
    /// clicks unless disabled with `clickable(false)` or only a long press was
    /// requested. The hit target keeps its size.
    pub fn press_feedback(self, feedback: PressFeedbackType) -> Self {
        self.press_feedback_with(crate::PressFeedback::new(feedback))
    }

    /// Set a custom scale or tilt and spring. Click behavior follows [Self::press_feedback].
    pub fn press_feedback_with(mut self, feedback: crate::PressFeedback) -> Self {
        self.interaction.feedback = feedback;
        self
    }

    /// Enable the clickable card's hover, focus and press tint. Off by default.
    pub fn show_indication(mut self, show: bool) -> Self {
        self.interaction.indication = show;
        self
    }

    /// Keep the active press feedback visible until the caller releases it.
    pub fn hold_down(mut self, held: bool) -> Self {
        self.interaction.held = held;
        self
    }

    pub fn show<R>(mut self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.surface
            .fill
            .get_or_insert_with(|| Self::default_color(ui));
        let hold_only = self.long_press == Some(true) && self.interaction.clickable != Some(true);
        if hold_only {
            self.interaction.clickable = Some(true);
        }
        let recognize = self.long_press.unwrap_or_else(|| {
            self.interaction
                .clickable
                .unwrap_or(self.interaction.feedback.kind != PressFeedbackType::None)
        });
        let mut result = self
            .surface
            .container(ui, Kind::Card, self.interaction, content);
        if !recognize {
            result
                .response
                .flags
                .remove(egui::response::Flags::LONG_TOUCHED);
        } else if hold_only
            || ui.input(|i| i.pointer.primary_down() || i.pointer.primary_released())
        {
            // egui emits long_touched only on touch screens. Reuse the card
            // recognizer without reserving a drag from the enclosing scroll area.
            crate::surfaces::recognize_hold(ui, &mut result.response, !hold_only);
        }
        result
    }
}

/// The shared native symbol or font glyph used by glass buttons.
pub use crate::actions::ButtonIcon as GlassIcon;
use crate::actions::{FaceContent, button_content_ui, icon_button_sense};

/// A 44-point action-bar button. In a glass sheet header, omitted backdrop
/// and opacity settings follow the header. Pressing it adds the theme's state overlay.
pub type GlassIconButton<'a, C = fn(&mut Ui)> = GlassButton<'a, false, C>;

/// A 56-point primary-tinted action button that shrinks to 90% on press.
pub type GlassFloatingActionButton<'a, C = fn(&mut Ui)> = GlassButton<'a, true, C>;

/// Shared widget behind [`GlassIconButton`] and [`GlassFloatingActionButton`].
#[derive(Clone, Copy, Debug)]
#[must_use = "Add with ui.add(...) or call show"]
pub struct GlassButton<'a, const FLOATING: bool, C = fn(&mut Ui)> {
    surface: GlassSurface,
    inherit_alpha: bool,
    content: FaceContent<'a, C>,
    label: &'a str,
    size: f32,
    icon_size: f32,
    clip_content: bool,
}

impl<'a, const FLOATING: bool> GlassButton<'a, FLOATING> {
    /// The second argument is the accessible name of the action.
    pub fn new(icon: impl Into<GlassIcon<'a>>, label: &'a str) -> Self {
        Self::with_content(label, FaceContent::Icon(icon.into()))
    }

    /// Center live content in the button. The label names the outer button
    /// for accessibility. Use decorative widgets or the supplied painter.
    /// The closure runs once per visible layout pass at the resting size.
    ///
    /// ```
    /// # fn example(ui: &mut egui::Ui) {
    /// use miuix::{GlassFloatingActionButton, GlassShape, InfiniteProgressIndicator};
    /// let upload = GlassFloatingActionButton::custom("Uploading", |ui| {
    ///     let ink = ui.visuals().text_color();
    ///     ui.add(InfiniteProgressIndicator::new().color(ink));
    /// }).shape(GlassShape::corners(20., 0., 20., 20.));
    /// ui.add(upload);
    /// # }
    /// ```
    pub fn custom<C: FnOnce(&mut Ui)>(label: &'a str, content: C) -> GlassButton<'a, FLOATING, C> {
        GlassButton::with_content(label, FaceContent::Custom(content))
    }
}

impl<'a, const FLOATING: bool, C: FnOnce(&mut Ui)> GlassButton<'a, FLOATING, C> {
    fn with_content(label: &'a str, content: FaceContent<'a, C>) -> Self {
        Self {
            surface: GlassSurface::new().shape(GlassShape::CAPSULE),
            inherit_alpha: true,
            content,
            label,
            size: if FLOATING { 56. } else { 44. },
            icon_size: 24.,
            clip_content: false,
        }
    }

    pub fn backdrop_texture(mut self, id: TextureId) -> Self {
        self.surface = self.surface.backdrop_texture(id);
        self
    }

    pub fn size(mut self, size: f32) -> Self {
        if size.is_finite() {
            self.size = size.max(0.);
        }
        self
    }

    /// Size of a built-in symbol or glyph. Custom widgets choose their own size.
    pub fn icon_size(mut self, size: f32) -> Self {
        if size.is_finite() {
            self.icon_size = size.max(0.);
        }
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.surface = self.surface.corner_radius(radius);
        self
    }

    /// Logical or absolute corners for the material, shadow, press indication
    /// and focus ring. The last call to this or [Self::corner_radius] wins.
    pub fn shape(mut self, shape: GlassShape) -> Self {
        self.surface = self.surface.shape(shape);
        self
    }

    /// Also clip the foreground to the material contour. By default the
    /// content sits above the rounded layers within the button's square bounds.
    pub fn clip_content(mut self, clip: bool) -> Self {
        self.clip_content = clip;
        self
    }

    pub fn fill(mut self, color: Color32) -> Self {
        self.surface = self.surface.fill(color);
        self
    }

    pub fn content_color(mut self, color: Color32) -> Self {
        self.surface = self.surface.content_color(color);
        self
    }

    /// Override the sheet header's material progress. The icon and press
    /// indication remain visible even when the material is transparent.
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.inherit_alpha = false;
        }
        self.surface = self.surface.surface_alpha(alpha);
        self
    }

    pub fn stroke(mut self, enabled: bool) -> Self {
        self.surface = self.surface.stroke(enabled);
        self
    }

    /// Replace the button's small edge lights. Pass `None` to omit the stroke.
    pub fn edge_stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.surface = self.surface.edge_stroke(stroke);
        self
    }

    pub fn shadow(mut self, enabled: bool) -> Self {
        self.surface = self.surface.shadow(enabled);
        self
    }

    /// Override the regular shadow, for example with [`GlassShadow::FLOAT`]
    /// for a trailing navigation action. Pass `None` to omit the shadow.
    pub fn shadow_style(mut self, shadow: impl Into<Option<GlassShadow>>) -> Self {
        self.surface = self.surface.shadow_style(shadow);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        ui.add(self)
    }
}

impl<const FLOATING: bool, C: FnOnce(&mut Ui)> Widget for GlassButton<'_, FLOATING, C> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let side = self.size.min(ui.available_width()).max(0.);
        if side < 2. {
            let response = ui.allocate_response(Vec2::splat(side), Sense::hover());
            ui.skip_ahead_auto_ids(1);
            return response;
        }
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), icon_button_sense(ui));
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });
        if !ui.is_rect_visible(rect) {
            ui.skip_ahead_auto_ids(1);
            return response;
        }
        let p = Palette::of(ui);
        let kind = if FLOATING { Kind::Floating } else { Kind::Icon };
        let mut ink = self.surface.ink.unwrap_or_else(|| kind.ink(p));
        if !FLOATING
            && (self.inherit_alpha || self.surface.texture.is_none())
            && let Some(header) = crate::sheets::header_material(ui)
        {
            if self.inherit_alpha {
                self.surface = self.surface.surface_alpha(header.alpha);
            }
            self.surface.texture = self.surface.texture.or(header.backdrop);
        }
        if !crate::nav::paint_enabled(ui) {
            self.surface.alpha *= 0.45;
            ink = p.disabled_text;
        }
        let feedback = if FLOATING {
            crate::GlassPress::floating_action_button()
        } else {
            crate::GlassPress::new()
        };
        let progress = feedback.progress(ui, &response);
        let scale = if FLOATING {
            feedback.scale(ui, &response)
        } else {
            1.
        };
        let face = Rect::from_center_size(rect.center(), rect.size() * scale);
        if scale != 1. && self.surface.shape != GlassShape::CAPSULE {
            // The floating button scales after layout. Keep the relative
            // corner sizes and the overlay cache key in sync with the face.
            let shape = self.surface.shape;
            let [tl, tr, br, bl] = shape.radii(rect.size(), reading_rtl(ui)).map(|r| r * scale);
            self.surface.shape = GlassShape::corners(tl, tr, br, bl)
                .absolute()
                .extension(shape.extension);
        }
        let focused = response.enabled() && response.has_focus();
        let (surface, path) =
            if self.surface.alpha > 0. || progress > 0. || self.clip_content || focused {
                self.surface.resolve_in(ui, face)
            } else {
                (self.surface, Vec::new())
            };
        let bg = ui
            .painter()
            .add(surface.painted(ui.painter(), p, face, kind, progress, &path));
        match self.content {
            FaceContent::Custom(content) => {
                // Lay out fixed-size children once, then transform only
                // their paints. The button keeps its unscaled hit target.
                content(&mut button_content_ui(ui, rect, ink));
                if scale != 1. {
                    crate::press_feedback::sink(
                        ui,
                        egui::layers::ShapeIdx(bg.0 + 1),
                        rect.center(),
                        scale,
                    );
                }
            }
            FaceContent::Icon(icon) => {
                // Keep the next widget's ID when a symbol becomes live content.
                ui.skip_ahead_auto_ids(1);
                let size = self.icon_size.min(side) * scale;
                if size > 0. {
                    let bounds = Rect::from_center_size(face.center(), Vec2::splat(size));
                    let painter = ui.painter_at(face);
                    match icon {
                        GlassIcon::Symbol(symbol) => {
                            let bounds = if FLOATING {
                                bounds
                            } else {
                                // GlassButtonSurface centers the measured icon in
                                // its own box before placing that box on screen.
                                // Round each inset before adding the parent's origin.
                                let density = ui.pixels_per_point();
                                let frame = (size * density).round().max(1.);
                                let inset = (((side * density).round() - frame) * 0.5).round();
                                Rect::from_min_size(
                                    face.min + Vec2::splat(inset / density),
                                    Vec2::splat(frame / density),
                                )
                            };
                            symbol.paint_button(ui, &painter, bounds, ink);
                        }
                        GlassIcon::Glyph(text) => {
                            painter.text(
                                bounds.center(),
                                Align2::CENTER_CENTER,
                                text,
                                FontId::proportional(size),
                                ink,
                            );
                        }
                    }
                }
            }
        }
        if self.clip_content {
            clip::surface(ui, bg, face, &path);
        }
        if focused {
            let radii = surface
                .shape
                .radii(face.size(), surface.rtl.unwrap_or(false));
            let points = crate::geometry::squircle_points_with_corners(
                face.expand(2.),
                radii.map(|r| r + 2.),
                surface.shape.extension,
            );
            ui.painter()
                .add(Shape::closed_line(points, Stroke::new(1.5_f32, p.primary)));
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput, vec2};

    #[test]
    fn component_fallbacks_follow_the_palette() {
        for p in [Palette::LIGHT, Palette::DARK] {
            assert_eq!(Kind::Popup.fill(p), p.surface_container);
            assert_eq!(Kind::Icon.fill(p), p.surface_container_high);
            assert_eq!(Kind::Floating.fill(p), p.primary);
            assert_eq!(Kind::Floating.ink(p), p.on_primary);
            assert_eq!(Kind::Card.fill(p).a(), if p.dark { 0x14 } else { 0x8c });
        }
    }

    #[test]
    fn four_components_use_the_same_screen_space() {
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(480., 640.));
        let ids = [31, 32, 33, 34].map(TextureId::User);
        let frame = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let panel = GlassSurface::new()
                        .backdrop_texture(ids[0])
                        .padding(12)
                        .show(ui, |ui| {
                            ui.label("Panel");
                            7
                        });
                    assert_eq!(panel.inner, 7);
                    GlassCard::new()
                        .backdrop_texture(ids[1])
                        .padding(8)
                        .show(ui, |ui| ui.label("Card"));
                    let icon = ui.add(
                        GlassIconButton::new(crate::Symbol::Settings, "Settings")
                            .backdrop_texture(ids[2]),
                    );
                    let fab = GlassFloatingActionButton::new("+", "Add")
                        .backdrop_texture(ids[3])
                        .show(ui);
                    assert_eq!(icon.rect.size(), Vec2::splat(44.));
                    assert_eq!(fab.rect.size(), Vec2::splat(56.));
                });
            },
        );
        let jobs = ctx.tessellate(frame.shapes, frame.pixels_per_point);
        for id in ids {
            let mesh = jobs
                .iter()
                .find_map(|job| match &job.primitive {
                    egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == id => Some(mesh),
                    _ => None,
                })
                .expect("screen texture");
            assert!(mesh.is_valid());
            assert!(mesh.vertices.iter().any(|v| v.color.a() == 0));
            for v in &mesh.vertices {
                let at = screen.min + v.uv.to_vec2() * screen.size();
                assert!(at.distance(v.pos) < 0.001);
            }
        }
    }

    #[test]
    fn action_activates_on_release_without_shrinking_the_hit_target() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let frame = |events| {
            let mut output = None;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let r = ui.add(GlassFloatingActionButton::new("+", "Add"));
                        output = Some((r.rect, r.clicked()));
                    });
                },
            );
            output.unwrap()
        };
        let (rect, _) = frame(vec![]);
        let pos = rect.center();
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(
            frame(vec![Event::PointerMoved(pos), button(true)]),
            (rect, false)
        );
        assert_eq!(frame(vec![button(false)]), (rect, true));
    }
}
