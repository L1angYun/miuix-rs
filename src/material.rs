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
#[cfg(test)]
mod regression;

use crate::{
    Colors, EdgeStroke, GlassColorLayer, GlassShadow, GlassShape, Palette, PressFeedbackType,
    geometry::squircle_points,
};
use egui::{
    Align2, Color32, CursorIcon, FontId, Frame, InnerResponse, Margin, Mesh, Painter, Pos2, Rect,
    Response, Sense, Shape, Stroke, TextureId, Ui, UiBuilder, Vec2, Widget, WidgetInfo, WidgetType,
    vec2,
};

#[derive(Clone, Copy, Debug, Default)]
struct Interaction {
    clickable: bool,
    feedback: PressFeedbackType,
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
    /// Leave this empty for a texture that includes the material already.
    pub fn material(mut self, layers: impl IntoIterator<Item = GlassColorLayer>) -> Self {
        let mut layers = layers.into_iter().fuse();
        self.layers = std::array::from_fn(|_| layers.next());
        self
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
        let sense = if interaction.clickable || interaction.feedback != PressFeedbackType::None {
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
        if interaction.clickable && result.response.enabled() {
            result.response = result.response.on_hover_cursor(CursorIcon::PointingHand);
        }
        let rect = result.response.rect;
        let (surface, path) = self.resolve(rect, reading_rtl(ui));
        clip::children(
            ui,
            bg,
            rect,
            &path,
            self.texture.is_none() && self.alpha == 0.0,
        );
        if path.len() >= 3 && ui.is_rect_visible(rect) && self.alpha > 0.0 {
            let p = Palette::of(ui);
            let base = Self {
                rim: false,
                ..surface
            };
            let mut face = base.painted(ui.painter(), p, rect, kind, 0.0, &path);
            if interaction.clickable && interaction.indication {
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
            if let Some(edge) = surface.edge_shape(&path, rect, ui.pixels_per_point(), p.dark) {
                ui.painter().add(edge);
            }
        }
        interaction
            .feedback
            .apply(ui, &result.response, bg, interaction.held);
        result
    }

    // Resolve geometry once for the fill, child clip and the stroke. A
    // rejected custom path must also lose its flat outline treatment.
    fn resolve(mut self, rect: Rect, rtl: bool) -> (Self, Vec<Pos2>) {
        let rtl = self.rtl.unwrap_or(rtl);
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
        if !rect.is_positive() || self.alpha <= 0. || !ui.is_rect_visible(rect) {
            return Shape::Noop;
        }
        let (surface, path) = self.resolve(rect, reading_rtl(ui));
        surface.painted(ui.painter(), Palette::of(ui), rect, kind, strength, &path)
    }

    pub(crate) fn popup_face(self, painter: &Painter, colors: Palette, rect: Rect) -> Shape {
        let (surface, path) = self.resolve(rect, false);
        surface.painted(painter, colors, rect, Kind::Popup, 0., &path)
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
        if !rect.is_positive() || self.alpha <= 0. || path.len() < 3 {
            return Shape::Noop;
        }
        let mut shapes = Vec::with_capacity(4);
        let density = painter.pixels_per_point();
        if self.shadow
            && let Some(shadow) = self.shadow_style
        {
            let mesh = shadow.mesh(path, density, self.alpha);
            if !mesh.vertices.is_empty() {
                shapes.push(Shape::mesh(mesh));
            }
        }
        let fill = self.fill.unwrap_or_else(|| kind.fill(p));
        let texture = self
            .texture
            .and_then(|id| backdrop(painter, path, id, self.alpha));
        let flat = |color: Color32| Shape::convex_polygon(path.to_vec(), color, Stroke::NONE);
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
                Kind::Floating => shapes.push(flat(p.primary.gamma_multiply(0.92 * self.alpha))),
                Kind::Card => shapes.push(flat(fill.gamma_multiply(self.alpha))),
                _ => {}
            }
        } else {
            shapes.push(flat(fill.gamma_multiply(self.alpha)));
        }
        // Preserve the single hollow shadow/edge mesh for existing bars and
        // buttons. Explicit decorations can be replaced independently.
        let regular = Self {
            shadow: self.shadow && self.shadow_style.is_none(),
            rim: self.rim && self.stroke_style.is_none() && self.fallback_shape.is_none(),
            ..self
        };
        if regular.rim || regular.shadow {
            shapes.push(Shape::mesh(regular.edges(path, density, p.dark)));
        }
        if !regular.rim
            && let Some(edge) = self.edge_shape(path, rect, density, p.dark)
        {
            shapes.push(edge);
        }
        if strength > 0. {
            let tint = if p.dark {
                Color32::from_white_alpha(36)
            } else {
                Color32::from_black_alpha(26)
            };
            shapes.push(flat(tint.gamma_multiply(strength)));
        }
        Shape::Vec(shapes)
    }

    fn edge_shape(self, path: &[Pos2], rect: Rect, density: f32, dark: bool) -> Option<Shape> {
        if !self.rim {
            return None;
        }
        if self.fallback_shape.is_some() {
            // GlassSurface draws twice the requested width and clips away
            // the outer half of the stroke on a non-rounded fallback.
            let stroke = self.stroke_style.unwrap_or_else(|| EdgeStroke::small(dark));
            let color = stroke.color.gamma_multiply(self.alpha);
            return (stroke.width.is_finite() && stroke.width > 0.0).then(|| {
                let line = egui::epaint::PathStroke::new(stroke.width, color).inside();
                Shape::closed_line(path.to_vec(), line)
            });
        }
        let mesh = if let Some(stroke) = self.stroke_style {
            crate::glass_effect::lighting(path, rect, density, self.alpha, Some(stroke), None)
        } else {
            Self {
                shadow: false,
                ..self
            }
            .edges(path, density, dark)
        };
        (!mesh.vertices.is_empty()).then(|| Shape::mesh(mesh))
    }

    // GlassShadows.Regular and the two Small edge lights, sampled along
    // the squircle normals. A hollow shadow keeps the sampled background
    // untouched, including when the host captures the first texture mesh.
    fn edges(self, path: &[Pos2], density: f32, dark: bool) -> Mesh {
        let reach = 64. / 3.;
        let offset = 2. / 3.;
        let bevel = 1.2 + 0.5 / density;
        let width = 0.8 + 0.5 / density;
        let pixel = 1. / density;
        let distances = [
            reach + offset,
            reach * 0.75,
            reach * 0.5,
            reach * 0.25,
            pixel * 0.5,
            0.,
            -bevel * 0.25,
            -bevel * 0.5,
            -bevel * 0.75,
            -bevel,
        ];
        let mut mesh = Mesh::default();
        let n = path.len();
        let stride = distances.len();
        mesh.reserve_vertices(n * stride);
        mesh.reserve_triangles(2 * n * (stride - 1));
        let primary = vec2(-0.3, -0.2).normalized();
        let (z, secondary) = if dark {
            (0.36_f32, 0.25)
        } else {
            (0.5_f32, 0.35)
        };
        let light_len = (0.25 * 0.25 + z * z).sqrt();
        for (i, &point) in path.iter().enumerate() {
            let incoming = (point - path[(i + n - 1) % n]).normalized();
            let outgoing = (path[(i + 1) % n] - point).normalized();
            let normal = (incoming + outgoing).normalized().rot90();
            for (j, d) in distances.iter().copied().enumerate() {
                let coverage = (0.5 - d * density).clamp(0., 1.);
                let shade = if self.shadow {
                    let t = (1. - (d - normal.y * offset) / reach).clamp(0., 1.);
                    0.05 * t * t * (1. - coverage)
                } else {
                    0.
                };
                let glow = if self.rim && coverage > 0. {
                    let u = (1. + d / bevel).clamp(0., 1.);
                    let xy = u / (1. + u * u).sqrt();
                    let nz = (1. - xy * xy).sqrt();
                    let ny = normal.y * xy;
                    let top = (-ny * normal.dot(primary) * xy).max(0.);
                    let bottom = (ny * (ny * 0.25 + nz * z) / light_len).max(0.);
                    let band = ((d + width) * density).clamp(0., 1.);
                    let band = band * band * (3. - 2. * band);
                    coverage * (0.05 * band * band + 0.6 * top * top + secondary * bottom * bottom)
                } else {
                    0.
                };
                let white = (glow * self.alpha * 255.).round() as u8;
                let alpha = (shade * self.alpha * 255.).round() as u8;
                mesh.colored_vertex(
                    point + normal * d,
                    Color32::from_rgba_premultiplied(white, white, white, alpha),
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

pub(crate) fn backdrop(
    painter: &Painter,
    contour: &[Pos2],
    texture: TextureId,
    opacity: f32,
) -> Option<Mesh> {
    let screen = painter.ctx().screen_rect();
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

    /// Check `result.response.clicked()` or `result.response.long_touched()`.
    pub fn clickable(mut self, enabled: bool) -> Self {
        self.interaction.clickable = enabled;
        self
    }

    /// Sink or tilt on press. Like [crate::Card], a nontrivial effect enables
    /// clicks on the response. The hit target retains its measured size.
    pub fn press_feedback(mut self, feedback: PressFeedbackType) -> Self {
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
        self.surface
            .container(ui, Kind::Card, self.interaction, content)
    }
}

/// The shared native symbol or font glyph used by glass buttons.
pub use crate::actions::ButtonIcon as GlassIcon;

/// A 44-point action-bar button. Pressing it adds the theme's state overlay.
pub type GlassIconButton<'a> = GlassButton<'a, false>;

/// A 56-point primary-tinted action button that shrinks to 90% on press.
pub type GlassFloatingActionButton<'a> = GlassButton<'a, true>;

/// Shared widget behind [`GlassIconButton`] and [`GlassFloatingActionButton`].
#[derive(Clone, Copy, Debug)]
#[must_use = "Add with ui.add(...) or call show"]
pub struct GlassButton<'a, const FLOATING: bool> {
    surface: GlassSurface,
    icon: GlassIcon<'a>,
    label: &'a str,
    size: f32,
    icon_size: f32,
    focus_radius: f32,
}

impl<'a, const FLOATING: bool> GlassButton<'a, FLOATING> {
    /// The second argument is the accessible name of the action.
    pub fn new(icon: impl Into<GlassIcon<'a>>, label: &'a str) -> Self {
        Self {
            surface: GlassSurface::new().corner_radius(f32::INFINITY),
            icon: icon.into(),
            label,
            size: if FLOATING { 56. } else { 44. },
            icon_size: 24.,
            focus_radius: f32::INFINITY,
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

    pub fn icon_size(mut self, size: f32) -> Self {
        if size.is_finite() {
            self.icon_size = size.max(0.);
        }
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.surface = self.surface.corner_radius(radius);
        self.focus_radius = radius.max(0.);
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

    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.surface = self.surface.surface_alpha(alpha);
        self
    }

    pub fn stroke(mut self, enabled: bool) -> Self {
        self.surface = self.surface.stroke(enabled);
        self
    }

    pub fn shadow(mut self, enabled: bool) -> Self {
        self.surface = self.surface.shadow(enabled);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        ui.add(self)
    }
}

impl<const FLOATING: bool> Widget for GlassButton<'_, FLOATING> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let side = self.size.min(ui.available_width()).max(0.);
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });
        if side < 2. || !ui.is_rect_visible(rect) {
            return response;
        }
        let p = Palette::of(ui);
        let kind = if FLOATING { Kind::Floating } else { Kind::Icon };
        let mut ink = self.surface.ink.unwrap_or_else(|| kind.ink(p));
        if !response.enabled() {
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
        ui.painter()
            .add(self.surface.surface_shape(ui, face, kind, progress));
        let icon_size = self.icon_size.min(side) * scale;
        let icon = Rect::from_center_size(face.center(), Vec2::splat(icon_size));
        let painter = ui.painter_at(face);
        if icon_size > 0. {
            match self.icon {
                GlassIcon::Symbol(symbol) => symbol.paint(&painter, icon, ink),
                GlassIcon::Glyph(text) => {
                    painter.text(
                        icon.center(),
                        Align2::CENTER_CENTER,
                        text,
                        FontId::proportional(icon_size),
                        ink,
                    );
                }
            }
        }
        if response.has_focus() && response.enabled() {
            let radius = self.focus_radius.min(face.width() * 0.5);
            let points = squircle_points(face.expand(2.), radius + 2.);
            ui.painter()
                .add(Shape::closed_line(points, Stroke::new(1.5_f32, p.primary)));
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput};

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
