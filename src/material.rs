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

use crate::{Palette, Symbol, geometry::squircle_points};
use egui::{
    Align2, Color32, CursorIcon, FontId, Frame, InnerResponse, Mesh, Painter, Pos2, Rect, Response,
    Sense, Shape, Stroke, TextureId, Ui, UiBuilder, Vec2, Widget, WidgetInfo, WidgetType, vec2,
};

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
    radius: f32,
    alpha: f32,
    rim: bool,
    shadow: bool,
    padding: i8,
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
            radius: 24.,
            alpha: 1.,
            rim: true,
            shadow: true,
            padding: 0,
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

    pub fn corner_radius(mut self, points: f32) -> Self {
        self.radius = points.max(0.);
        self
    }

    pub fn padding(mut self, points: i8) -> Self {
        self.padding = points.max(0);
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

    pub fn shadow(mut self, enabled: bool) -> Self {
        self.shadow = enabled;
        self
    }

    /// Paint at an existing rectangle without allocating layout space.
    pub fn paint(self, ui: &Ui, rect: Rect) {
        ui.painter().add(self.shape(ui, rect, Kind::Popup, 0.));
    }

    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.container(ui, Kind::Popup, false, content)
    }

    fn container<R>(
        self,
        ui: &mut Ui,
        kind: Kind,
        clickable: bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        // Reserve the background before measuring the children. Its texture
        // must precede all child paints in the host's backdrop capture.
        let bg = ui.painter().add(Shape::Noop);
        let sense = if clickable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let mut result = ui.scope_builder(UiBuilder::new().sense(sense), |ui| {
            Frame::NONE
                .inner_margin(self.padding)
                .show(ui, |ui| {
                    let ink = self.ink.unwrap_or_else(|| kind.ink(Palette::of(ui)));
                    ui.visuals_mut().override_text_color = Some(ink);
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
        let strength = if clickable && result.response.enabled() {
            result.response = result.response.on_hover_cursor(CursorIcon::PointingHand);
            press(ui, &result.response)
        } else {
            0.
        };
        let face = self.shape(ui, result.response.rect, kind, strength);
        ui.painter().set(bg, face);
        result
    }

    fn shape(self, ui: &Ui, rect: Rect, kind: Kind, strength: f32) -> Shape {
        if !rect.is_positive() || self.alpha <= 0. || !ui.is_rect_visible(rect) {
            return Shape::Noop;
        }
        self.painted(ui.painter(), Palette::of(ui), rect, kind, strength)
    }

    pub(crate) fn popup_face(self, painter: &Painter, colors: Palette, rect: Rect) -> Shape {
        self.painted(painter, colors, rect, Kind::Popup, 0.)
    }

    fn painted(
        self,
        painter: &Painter,
        p: Palette,
        rect: Rect,
        kind: Kind,
        strength: f32,
    ) -> Shape {
        if !rect.is_positive() || self.alpha <= 0. {
            return Shape::Noop;
        }
        let path = squircle_points(rect, self.radius);
        if path.len() < 3 {
            return Shape::Noop;
        }
        let mut shapes = Vec::with_capacity(4);
        let fill = self.fill.unwrap_or_else(|| kind.fill(p));
        let texture = self
            .texture
            .and_then(|id| backdrop(painter, &path, id, self.alpha));
        let flat = |color: Color32| Shape::convex_polygon(path.clone(), color, Stroke::NONE);
        if let Some(texture) = texture {
            shapes.push(Shape::mesh(texture));
            match kind {
                Kind::Floating => shapes.push(flat(p.primary.gamma_multiply(0.92 * self.alpha))),
                Kind::Card => shapes.push(flat(fill.gamma_multiply(self.alpha))),
                _ => {}
            }
        } else {
            shapes.push(flat(fill.gamma_multiply(self.alpha)));
        }
        if self.rim || self.shadow {
            shapes.push(Shape::mesh(self.edges(
                &path,
                painter.pixels_per_point(),
                p.dark,
            )));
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

fn backdrop(painter: &Painter, contour: &[Pos2], texture: TextureId, opacity: f32) -> Option<Mesh> {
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

/// A translucent group on a glass panel. By default the panel underneath
/// supplies the glass, so nested cards do not recapture or blur it.
#[derive(Clone, Copy, Debug)]
#[must_use = "Call show on the card"]
pub struct GlassCard {
    surface: GlassSurface,
    clickable: bool,
}

impl Default for GlassCard {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassCard {
    pub fn new() -> Self {
        Self {
            surface: GlassSurface::new()
                .corner_radius(20.)
                .stroke(false)
                .shadow(false),
            clickable: false,
        }
    }

    /// Optional base texture for a standalone card outside a glass surface.
    pub fn backdrop_texture(mut self, id: TextureId) -> Self {
        self.surface = self.surface.backdrop_texture(id);
        self
    }

    pub fn padding(mut self, points: i8) -> Self {
        self.surface = self.surface.padding(points);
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
        self.clickable = enabled;
        self
    }

    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.surface
            .container(ui, Kind::Card, self.clickable, content)
    }
}

/// Accept either a native Miuix vector symbol or an application font glyph.
#[derive(Clone, Copy, Debug)]
pub enum GlassIcon<'a> {
    Symbol(Symbol),
    Glyph(&'a str),
}

impl From<Symbol> for GlassIcon<'_> {
    fn from(symbol: Symbol) -> Self {
        Self::Symbol(symbol)
    }
}

impl<'a> From<&'a str> for GlassIcon<'a> {
    fn from(glyph: &'a str) -> Self {
        Self::Glyph(glyph)
    }
}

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
        let progress = press(ui, &response);
        let scale = if FLOATING { 1. - 0.1 * progress } else { 1. };
        let face = Rect::from_center_size(rect.center(), rect.size() * scale);
        ui.painter()
            .add(self.surface.shape(ui, face, kind, progress));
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
            let radius = self.surface.radius.min(face.width() * 0.5);
            let points = squircle_points(face.expand(2.), radius + 2.);
            ui.painter()
                .add(Shape::closed_line(points, Stroke::new(1.5_f32, p.primary)));
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

#[derive(Clone, Copy, Default)]
struct Press {
    value: f32,
    velocity: f32,
    frame: Option<u64>,
}

impl Press {
    fn advance(&mut self, held: bool, dt: f32) {
        // GlassFloatingActionButton's critically damped Folme response.
        let omega = std::f32::consts::TAU / if held { 0.15 } else { 0.3 };
        let target = f32::from(held);
        let x = self.value - target;
        let c = self.velocity + omega * x;
        let decay = (-omega * dt).exp();
        self.value = target + (x + c * dt) * decay;
        self.velocity = (self.velocity - c * omega * dt) * decay;
        if (self.value - target).abs() < 0.001 && self.velocity.abs() < 0.01 {
            self.value = target;
            self.velocity = 0.;
        }
    }
}

fn press(ui: &Ui, response: &Response) -> f32 {
    let held = response.enabled() && (response.is_pointer_button_down_on() || response.clicked());
    let frame = ui.ctx().cumulative_frame_nr();
    let dt = ui.input(|i| i.stable_dt);
    let animate = ui.style().animation_time > 0.;
    let state = ui.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<Press>(response.id.with("glass_press"));
        if !animate {
            state.value = f32::from(held);
            state.velocity = 0.;
        } else if state.frame != Some(frame) {
            state.advance(held, dt);
        }
        state.frame = Some(frame);
        *state
    });
    if state.value != f32::from(held) || state.velocity != 0. || response.clicked() {
        ui.ctx().request_repaint();
    }
    state.value.clamp(0., 1.)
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
                        GlassIconButton::new(Symbol::Settings, "Settings").backdrop_texture(ids[2]),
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

    #[test]
    fn interrupted_press_is_continuous_and_settles() {
        let mut s = Press::default();
        s.advance(true, 0.04);
        let x = s.value;
        assert!(x > 0. && x < 1.);
        s.advance(false, 0.001);
        assert!(s.value > x);
        s.advance(false, 1.);
        assert_eq!((s.value, s.velocity), (0., 0.));
    }
}
