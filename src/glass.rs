// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 Miuix GlassNavigationBar, GlassMotion,
// GlassNavigationIndicator, NavigationDragTarget and GlassShader.kt.

//! Floating navigation using Miuix's glass capsule and independent edge springs.
//! The host can supply a full-screen glass texture or a uniform, pre-blurred
//! backdrop. Without either, the bar uses the theme surface container.

use crate::{
    Badge, Palette,
    geometry::{DEFAULT_EXTENSION, fill_squircle, squircle_points_with_extension},
    navigation::{Insets, centered},
};
use egui::{
    Align, Align2, Color32, FontId, Key, Mesh, Painter, Rect, Response, Sense, Shape, Stroke,
    TextureId, TouchPhase, Ui, Vec2, Widget, WidgetInfo, WidgetType, pos2, vec2,
};
use std::{f32::consts::TAU, sync::Arc};

mod caption;
mod insets;
mod layout;
mod motion;

const INSET: f32 = 8.;
const OVERHANG: f32 = 5.;
const EDGE: f32 = INSET - OVERHANG;
const ICON: f32 = 25.;
const HEIGHT: f32 = 54.;
const LEAD: (f32, f32) = (0.7, 0.4);
const TRAIL: (f32, f32) = (0.75, 0.5);
const FOLLOW: (f32, f32) = (1., 0.15);

type IconPainter<'a> = dyn Fn(&Painter, usize, Rect, Color32, bool) + 'a;

pub(crate) fn fill_capsule(painter: &Painter, rect: Rect, color: Color32, squircle: bool) {
    let radius = rect.height() * 0.5;
    if squircle {
        fill_squircle(painter, rect, radius, color);
    } else if painter.is_visible() && painter.clip_rect().intersects(rect) {
        let path = squircle_points_with_extension(rect, radius, 1.);
        if path.len() >= 3 {
            painter.add(Shape::convex_polygon(path, color, Stroke::NONE));
        }
    }
}

/// Badge changes never replace a destination's drag or selection state.
#[derive(Default)]
pub(crate) struct Badges<'a>(Vec<Option<Badge<'a>>>);

impl<'a> Badges<'a> {
    pub(crate) fn set(&mut self, index: usize, count: usize, badge: Badge<'a>) {
        if index < count {
            if index >= self.0.len() {
                self.0.resize(index + 1, None);
            }
            self.0[index] = Some(badge);
        }
    }

    pub(crate) fn get(&self, index: usize) -> Option<Badge<'a>> {
        self.0.get(index).copied().flatten()
    }

    pub(crate) fn overlap(width: f32) -> Vec2 {
        if width > 6. {
            vec2(12., 14.)
        } else {
            Vec2::splat(6.)
        }
    }

    // GlassBarItemContent uses BadgedBox without the docked bar's
    // badgeBounds rulers. Anchor the measured badge to the icon itself,
    // independently of the slot and of any clipping by the parent.
    fn paint(ui: &Ui, badge: Badge<'_>, icon: Rect, scale: f32, opacity: f32, squircle: bool) {
        badge.overlay(ui, icon, scale, opacity, squircle, None);
    }
}

/// Equal-width destinations with an animated indicator. Dragging previews the
/// hovered destination and commits only on release. Empty captions omit text.
#[must_use = "Add this widget to a Ui with ui.add(...)"]
pub struct GlassNavigationBar<'a> {
    selected: &'a mut usize,
    labels: &'a [&'a str],
    descriptions: Vec<Option<&'a str>>,
    icons: &'a [&'a str],
    paint_icon: Option<Box<IconPainter<'a>>>,
    badges: Badges<'a>,
    margin: f32,
    insets: Insets,
    bottom_cutout: f32,
    caption_motion: std::cell::OnceCell<egui::Id>,
    limit: f32,
    min_height: f32,
    backdrop: Option<Color32>,
    backdrop_texture: Option<TextureId>,
    radius: Option<f32>,
    extension: f32,
    squircle: bool,
    surface_alpha: f32,
    stroke_width: f32,
    dynamic: Option<bool>,
    selected_color: Option<Color32>,
    unselected_color: Option<Color32>,
    indicator_color: Option<Color32>,
    indicator_pressed_color: Option<Color32>,
    font_scale: f32,
    touch_slop: Option<f32>,
    controlled: bool,
    on_select: Option<Box<dyn FnMut(usize) + 'a>>,
}

impl<'a> GlassNavigationBar<'a> {
    /// The example app uses 24 points on either side and 21 below.
    pub fn new(selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self {
            selected,
            labels,
            descriptions: Vec::new(),
            icons: &[],
            paint_icon: None,
            badges: Badges::default(),
            margin: 24.,
            insets: Insets::default(),
            bottom_cutout: 0.,
            caption_motion: std::cell::OnceCell::new(),
            limit: f32::INFINITY,
            min_height: HEIGHT,
            backdrop: None,
            backdrop_texture: None,
            radius: None,
            extension: DEFAULT_EXTENSION,
            squircle: true,
            surface_alpha: 1.0,
            stroke_width: 0.8,
            dynamic: None,
            selected_color: None,
            unselected_color: None,
            indicator_color: None,
            indicator_pressed_color: None,
            font_scale: 1.,
            touch_slop: None,
            controlled: false,
            on_select: None,
        }
    }

    pub fn icons(mut self, icons: &'a [&'a str]) -> Self {
        self.icons = icons;
        self
    }

    /// Set the accessible name of a destination without changing its caption.
    /// By default the caption is announced. Supply a name for icon-only tabs.
    pub fn content_description(mut self, index: usize, description: &'a str) -> Self {
        if index < self.labels.len() {
            if index >= self.descriptions.len() {
                self.descriptions.resize(index + 1, None);
            }
            self.descriptions[index] = Some(description);
        }
        self
    }

    /// Overlay a dot or short count on an icon without widening its slot.
    pub fn badge(mut self, index: usize, badge: Badge<'a>) -> Self {
        self.badges.set(index, self.labels.len(), badge);
        self
    }

    /// Paint a 25-point vector icon using the supplied animated color.
    pub fn icon_painter(
        mut self,
        paint: impl Fn(&Painter, usize, Rect, Color32, bool) + 'a,
    ) -> Self {
        self.paint_icon = Some(Box::new(paint));
        self
    }

    pub fn horizontal_margin(mut self, points: f32) -> Self {
        self.margin = points.max(0.);
        self
    }

    /// Disable when the parent already handles system insets and the
    /// floating bottom gap. An explicit horizontal margin still applies.
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.insets.disabled = !enabled;
        self
    }

    pub fn capsule_max_width(mut self, width: f32) -> Self {
        self.limit = width.max(0.);
        self
    }

    /// Minimum height of the glass body, in points. Defaults to 54.
    /// A wrapped caption or an icon may require more room.
    pub fn min_height(mut self, points: f32) -> Self {
        if points.is_finite() {
            self.min_height = points.max(0.);
        }
        self
    }

    /// Measure the bar at the available width, including its bottom gap.
    /// This does not allocate space, paint icons, or process input.
    pub fn height(&self, ui: &Ui) -> f32 {
        use egui::emath::GuiRounding;
        if self.labels.is_empty() {
            0.
        } else {
            // Match the layout grid used by egui's allocate_exact_size.
            let layout = self.measure(ui);
            (layout.height + layout.gap).round_ui()
        }
    }

    /// Optional width limit from GlassNavigationBarDefaults.maxWidth.
    pub fn max_width(count: usize) -> f32 {
        (2. * INSET + 82. * count as f32).min(344.)
    }

    /// Color of the backdrop after a 20-point blur. For a flat background
    /// supply its color directly. No framebuffer readback is performed.
    pub fn backdrop(mut self, color: Color32) -> Self {
        self.backdrop = Some(color);
        self
    }

    /// Sample a full-screen texture containing the blurred, color-treated
    /// backdrop. The host supplies the texture before rendering egui's meshes.
    /// Takes precedence over [`Self::backdrop`].
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.backdrop_texture = Some(texture);
        self
    }

    /// Override the capsule's default radius of half its measured height.
    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius.max(0.0));
        self
    }

    /// Continuous corner span, from circular (1) to the maximum extension (2).
    pub fn corner_extension(mut self, extension: f32) -> Self {
        if extension.is_finite() {
            self.extension = extension.clamp(1.0, 2.0);
        }
        self
    }

    /// Use the host's squircle setting for the body, indicator and badges.
    /// When disabled, all corners are circular regardless of corner extension.
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.squircle = enabled;
        self
    }

    /// Fade the material without changing the selected indicator or labels.
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.surface_alpha = alpha.clamp(0.0, 1.0);
        }
        self
    }

    /// Width of the illuminated rim in points. Zero removes the rim.
    pub fn stroke_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.stroke_width = width.max(0.0);
        }
        self
    }

    /// Override theme-based primary tinting of the indicator and selected destination.
    pub fn dynamic_color(mut self, enabled: bool) -> Self {
        self.dynamic = Some(enabled);
        self
    }

    /// Override the selected icon and caption tint, including in dynamic themes.
    pub fn selected_color(mut self, color: Color32) -> Self {
        self.selected_color = Some(color);
        self
    }

    /// Override the tint of unselected icons and captions.
    pub fn unselected_color(mut self, color: Color32) -> Self {
        self.unselected_color = Some(color);
        self
    }

    /// Override the resting indicator fill, including its alpha.
    pub fn indicator_color(mut self, color: Color32) -> Self {
        self.indicator_color = Some(color);
        self
    }

    /// Override the pressed indicator fill, including its alpha.
    pub fn indicator_pressed_color(mut self, color: Color32) -> Self {
        self.indicator_pressed_color = Some(color);
        self
    }

    /// System text scale, independent of egui's global zoom. Badge labels
    /// scale continuously, while captions use the large style from 1.6.
    pub fn font_scale(mut self, scale: f32) -> Self {
        if scale.is_finite() && scale > 0. {
            self.font_scale = scale;
        }
        self
    }

    /// Horizontal distance before the indicator follows the pointer. Uses
    /// egui's configured click distance when no platform value is supplied.
    pub fn touch_slop(mut self, points: f32) -> Self {
        self.touch_slop = points.is_finite().then_some(points.max(0.));
        self
    }

    /// Let the application accept or reject a request from [Self::on_select].
    /// While controlled the bar never writes the supplied index. The indicator
    /// settles at the index supplied by the parent on the next frame.
    pub fn controlled(mut self, enabled: bool) -> Self {
        self.controlled = enabled;
        self
    }

    /// Called on each activation, including a tap on the selected tab.
    /// The egui response reports a change only when the index changes.
    pub fn on_select(mut self, select: impl FnMut(usize) + 'a) -> Self {
        self.on_select = Some(Box::new(select));
        self
    }
}

// PuredThinGlass, specialized for its three constant layers, in straight sRGB.
fn material(color: Color32, dark: bool, tint: Option<Color32>) -> Color32 {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let rgb = [r, g, b].map(|v| v.saturating_sub(if dark { 26 } else { 5 }) as f32 / 255.);
    let tint = tint.map(|color| {
        let [r, g, b, _] = color.to_srgba_unmultiplied();
        [r, g, b].map(|x| x as f32 / 255.)
    });
    let mixed = if dark {
        // Luminosity #66565656 with gamut clipping, then overlay #993f3f3f.
        let l = 86. / 255.;
        let delta = l - (0.3 * rgb[0] + 0.59 * rgb[1] + 0.11 * rgb[2]);
        let low = rgb.into_iter().fold(1., f32::min) + delta;
        let high = rgb.into_iter().fold(0., f32::max) + delta;
        std::array::from_fn::<_, 3, _>(|i| {
            let d = rgb[i];
            let mut c = d + delta;
            if low < 0. {
                c = l + (c - l) * l / (l - low);
            }
            if high > 1. {
                c = l + (c - l) * (1. - l) / (high - l);
            }
            let x = 0.6 * d + 0.4 * c;
            if let Some(layer) = tint {
                return 0.4 * x + 0.6 * layer[i];
            }
            let overlay = if x <= 0.5 {
                2. * x * 63. / 255.
            } else {
                1. - 2. * (1. - x) * 192. / 255.
            };
            0.4 * x + 0.6 * overlay
        })
    } else {
        // Soft light #99ffffff, hard light #66ffffff.
        std::array::from_fn(|i| {
            let d = rgb[i];
            let soft = if d <= 0.25 {
                ((16. * d - 12.) * d + 4.) * d
            } else {
                d.sqrt()
            };
            let x = 0.4 * d + 0.6 * soft;
            tint.map_or(0.6 * x + 0.4, |layer| 0.4 * x + 0.6 * layer[i])
        })
    };
    let [r, g, b] = mixed.map(|x| (x * 255.).round() as u8);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

// GlassShadows.Float and GlassEdgeStrokes.Middle. Sample their distance
// profiles along the contour normals, outside the captured backdrop.
fn glass_edges(painter: &Painter, contour: &[egui::Pos2], dark: bool, stroke: f32) {
    let density = painter.pixels_per_point();
    let reach = (24. / 3. * density).max(1.);
    // EdgeStrokeDrawing.kt biases both measures by half a physical pixel.
    let bevel = 1.5 * stroke * density + 0.5;
    let width = (stroke * density + 0.5).max(0.75);
    let (primary, secondary) = if dark { (0.4, 0.2) } else { (0.5, 0.3) };
    let light1 = vec2(-0.3, -0.2).normalized();
    let light2 = vec2(0.2, 0.1).normalized();
    let smooth = |x: f32| {
        let t = x.clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let distances = [
        reach,
        reach * 0.75,
        reach * 0.5,
        0.5,
        0.25,
        0.,
        -0.2 * bevel,
        -0.4 * bevel,
        -0.6 * bevel,
        -0.8 * bevel,
        -bevel,
    ];
    let profile = distances.map(|d| {
        let coverage = (0.5 - d).clamp(0., 1.);
        let shadow = 0.05 * (1. - d / reach).min(1.).powi(2) * (1. - coverage);
        let depth = smooth(1. + d / bevel);
        let xy2 = (bevel + d).powi(2);
        let normal_xy2 = xy2 / (xy2 + (bevel * bevel - depth * depth).max(0.));
        let flat = 0.1 * smooth(d + width).powi(2);
        (
            d / density,
            (255. * shadow).round() as u8,
            255. * coverage * flat,
            255. * coverage * normal_xy2.powi(2),
        )
    });
    let stride = profile.len() as u32;
    let n = contour.len();
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(n * profile.len());
    mesh.reserve_triangles(n * (profile.len() - 1) * 2);
    for (i, &point) in contour.iter().enumerate() {
        let before = (point - contour[(i + n - 1) % n]).normalized();
        let after = (contour[(i + 1) % n] - point).normalized();
        let normal = (before + after).normalized().rot90();
        let lights = primary * (-normal.y * normal.dot(light1)).max(0.).powi(2)
            + secondary * (normal.y * normal.dot(light2)).max(0.).powi(2);
        for (j, &(d, shadow, flat, bevel_light)) in profile.iter().enumerate() {
            // egui's premultiplied blending adds RGB and attenuates the
            // destination by alpha. This combines the additive rim and shade.
            let white = if stroke > 0.0 {
                (flat + lights * bevel_light).round() as u8
            } else {
                0
            };
            let color = Color32::from_rgba_premultiplied(white, white, white, shadow);
            mesh.colored_vertex(point + normal * d, color);
            if j > 0 {
                let a = i as u32 * stride + j as u32;
                let b = ((i + 1) % n) as u32 * stride + j as u32;
                mesh.add_triangle(a - 1, b - 1, b);
                mesh.add_triangle(a - 1, b, a);
            }
        }
    }
    painter.add(mesh);
}

fn surface(
    painter: &Painter,
    bar: Rect,
    color: Color32,
    dark: bool,
    style: &GlassNavigationBar<'_>,
) {
    if style.surface_alpha <= 0.0 {
        return;
    }
    let mut painter = painter.clone();
    painter.multiply_opacity(style.surface_alpha);
    let radius = style.radius.unwrap_or(bar.height() / 2.);
    let extension = if style.squircle { style.extension } else { 1. };
    let contour = squircle_points_with_extension(bar, radius, extension);
    if contour.len() < 3 {
        return;
    }
    if let Some(texture) = style.backdrop_texture {
        let screen = painter.ctx().screen_rect();
        if !screen.is_positive() || !painter.clip_rect().intersects(bar) {
            return;
        }
        let feather = painter.ctx().tessellation_options(|options| {
            if options.feathering {
                options.feathering_size_in_pixels
            } else {
                0.
            }
        }) / painter.pixels_per_point();
        let mut path = egui::epaint::tessellator::Path::default();
        path.add_line_loop(&contour);
        let mut mesh = Mesh::with_texture(texture);
        // Derive UVs from the final positions of both antialiasing rings.
        path.fill_with_uv(
            feather,
            Color32::WHITE,
            texture,
            |pos| ((pos - screen.min) / screen.size()).to_pos2(),
            &mut mesh,
        );
        painter.add(mesh);
        glass_edges(&painter, &contour, dark, style.stroke_width);
        return;
    }
    let shadow = egui::epaint::Shadow {
        blur: 24,
        color: Color32::from_black_alpha(13),
        ..Default::default()
    };
    painter.add(shadow.as_shape(bar, radius.round() as u8));
    painter.add(Shape::convex_polygon(contour, color, Stroke::NONE));
    if style.stroke_width == 0.0 {
        return;
    }
    // Approximate the middle edge stroke with a contour and two highlights.
    let rim =
        squircle_points_with_extension(bar.shrink(style.stroke_width * 0.5), radius, extension);
    if rim.len() < 3 {
        return;
    }
    painter.add(Shape::closed_line(
        rim.clone(),
        Stroke::new(style.stroke_width, Color32::from_white_alpha(26)),
    ));
    for (a, b) in rim.iter().zip(rim.iter().cycle().skip(1)) {
        let normal = (*b - *a).normalized().rot90();
        let opacity = if normal.y < 0. {
            if dark { 0.4 } else { 0.5 }
        } else if dark {
            0.2
        } else {
            0.3
        };
        let alpha = (255. * opacity * normal.y.abs().powi(4)).round() as u8;
        painter.line_segment(
            [*a, *b],
            Stroke::new(style.stroke_width, Color32::from_white_alpha(alpha)),
        );
    }
}

#[derive(Clone, Copy, Default)]
struct Spring {
    value: f32,
    velocity: f32,
    // Preserve the part of the displacement lost when adding a large
    // absolute coordinate for painting. A subpixel spring can otherwise
    // land on the same rounded position and velocity every frame.
    residual: f32,
}

impl Spring {
    fn at(value: f32) -> Self {
        Self {
            value,
            velocity: 0.,
            residual: 0.,
        }
    }

    // Analytical damped response, retaining velocity when a gesture reverses.
    fn step(
        &mut self,
        target: f32,
        (damping, response): (f32, f32),
        dt: f32,
        threshold: f32,
    ) -> bool {
        let x = (self.value - target) + self.residual;
        let v = self.velocity;
        if x == 0. && v == 0. {
            return false;
        }
        let omega = TAU / response;
        let decay = damping * omega;
        let frequency = omega * (1. - damping * damping).sqrt();
        let envelope = (-decay * dt).exp();
        let (s, c) = if frequency == 0. {
            (dt, 1.)
        } else {
            let (s, c) = (frequency * dt).sin_cos();
            (s / frequency, c)
        };
        let offset = envelope * (x * c + (v + decay * x) * s);
        self.value = target + offset;
        self.residual = offset - (self.value - target);
        self.velocity = envelope * (v * c - (omega * omega * x + decay * v) * s);
        // Compose estimates the remaining amplitude of an underdamped
        // spring. Crossing the target at speed does not end the animation.
        let settled = if damping < 1. {
            let y = (self.velocity + decay * offset) / frequency;
            offset * offset + y * y <= threshold * threshold
        } else {
            offset.abs() <= threshold && self.velocity.abs() <= threshold * omega
        };
        if settled {
            *self = Self::at(target);
            return false;
        }
        true
    }
}

type Contact = (egui::TouchDeviceId, egui::TouchId);

// egui hosts report the first touch both as a Touch and as a pointer button.
// Keep egui's pointer hit-testing for down, then follow only that contact.
// Touch and pointer events can be reported in either order in the same frame.
type PointerEvent = (egui::Pos2, TouchPhase, Option<Contact>);

pub(crate) fn navigation_events(input: &egui::InputState) -> Vec<(usize, PointerEvent)> {
    use egui::{Event, PointerButton};
    // Some platforms queue the touch before its pointer echo and some
    // queue it after. Each start belongs to at most one primary press.
    let mut starts: Vec<_> = input
        .events
        .iter()
        .enumerate()
        .filter_map(|(order, event)| match *event {
            Event::Touch {
                device_id,
                id,
                pos,
                phase: TouchPhase::Start,
                ..
            } => Some((pos, (device_id, id), order)),
            _ => None,
        })
        .collect();
    let mut events: Vec<_> = input
        .events
        .iter()
        .enumerate()
        .filter_map(|(order, event)| {
            let pointer = match *event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                } => {
                    let contact = starts
                        .iter()
                        .position(|(down, _, _)| *down == pos)
                        .map(|i| starts.remove(i).1);
                    Some((pos, TouchPhase::Start, contact))
                }
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } => Some((pos, TouchPhase::End, None)),
                Event::PointerMoved(pos) => Some((pos, TouchPhase::Move, None)),
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                } => Some((egui::Pos2::ZERO, TouchPhase::Cancel, None)),
                Event::Touch {
                    device_id,
                    id,
                    pos,
                    phase,
                    ..
                } if phase != TouchPhase::Start => Some((pos, phase, Some((device_id, id)))),
                _ => None,
            }?;
            Some((order, pointer))
        })
        .collect();
    // Keep unpaired native touch starts in their original event order.
    if !starts.is_empty() {
        events.extend(
            starts
                .into_iter()
                .map(|(pos, contact, order)| (order, (pos, TouchPhase::Start, Some(contact)))),
        );
        events.sort_unstable_by_key(|(order, _)| *order);
    }
    events
}

#[derive(Clone, Copy)]
struct Gesture {
    contact: Option<Contact>,
    previous_global: Option<egui::Pos2>,
    origin: f32,
    down: f32,
    last: f32,
    slot: f32,
    grab: f32,
    current: usize,
    pressed: usize,
    following: bool,
    long_touch: bool,
}

#[derive(Clone, Copy)]
struct DragLayout {
    edge: f32,
    sign: f32,
    width: f32,
    slot: f32,
    count: usize,
    density: f32,
    slop: f32,
}

fn index_at(x: f32, slot: f32, count: usize) -> usize {
    (((x - INSET) / slot) as usize).min(count - 1)
}

fn at_slot(i: usize, slot: f32) -> [f32; 2] {
    let left = EDGE + i as f32 * slot;
    [left, left + slot + 2. * OVERHANG]
}

/// Compose measures the indicator in whole pixels, then mirrors its placement
/// and scales the layer. Rounding the width instead would move its far edge.
fn indicator_rect(
    bar: Rect,
    edges: [f32; 2],
    selected: [f32; 2],
    rtl: bool,
    density: f32,
    scale: f32,
) -> Rect {
    let [left, right] = if edges[1] <= edges[0] {
        selected
    } else {
        edges
    };
    let width = (bar.width() * density).round();
    let inset = (EDGE * density).min(width * 0.5);
    let start = (left * density).clamp(inset, width - inset);
    let end = (right * density).clamp(start, width - inset);
    let (start, end) = if rtl {
        (width - end.round(), width - start.round())
    } else {
        (start.round(), end.round())
    };
    let top = (EDGE * density).round();
    let bottom = (bar.height() * density).round() - top;
    let chip = Rect::from_min_max(
        bar.min + vec2(start, top) / density,
        bar.min + vec2(end, bottom) / density,
    );
    Rect::from_center_size(chip.center(), chip.size() * scale)
}

fn drag_target(
    left: f32,
    width: f32,
    bar: f32,
    delta: f32,
    changed: bool,
    density: f32,
) -> [f32; 2] {
    let start = left.clamp(0., (bar - width).max(0.));
    let end = start + width;
    let trail = if changed {
        0.
    } else {
        (delta.abs() * 4.).min(60. / density)
    };
    [
        if delta > 0. && end < bar {
            start - trail
        } else {
            start
        },
        if delta < 0. && start > 0. {
            end + trail
        } else {
            end
        },
    ]
}

#[derive(Clone, Copy)]
struct Motion {
    timing: motion::Timing,
    edges: [Spring; 2],
    target: [f32; 2],
    specs: [(f32, f32); 2],
    scale: Spring,
    fill: Spring,
    gesture: Option<Gesture>,
    armed: [Option<usize>; 2],
    focus_target: Option<usize>,
    feedback: Option<(usize, bool)>,
    frame: u64,
}

impl Motion {
    fn new(target: [f32; 2]) -> Self {
        Self {
            edges: target.map(Spring::at),
            timing: motion::Timing::default(),
            target,
            specs: [LEAD, TRAIL],
            scale: Spring::at(1.),
            fill: Spring::default(),
            gesture: None,
            armed: [None; 2],
            focus_target: None,
            feedback: None,
            frame: u64::MAX,
        }
    }

    fn aim(&mut self, target: [f32; 2], follow: bool, direction: Option<bool>) {
        if self.target == target {
            return;
        }
        self.target = target;
        self.timing.changed = true;
        self.specs = if follow {
            [FOLLOW; 2]
        } else if direction.unwrap_or(target[0] > self.edges[0].value) {
            [TRAIL, LEAD]
        } else {
            [LEAD, TRAIL]
        };
    }

    fn press(&mut self, x: f32, layout: DragLayout, contact: Option<Contact>) {
        let local = layout.sign * (x - layout.edge);
        let current = index_at(local, layout.slot, layout.count);
        let target = at_slot(current, layout.slot);
        self.aim(target, false, None);
        self.gesture = Some(Gesture {
            contact,
            previous_global: None,
            origin: layout.edge,
            down: x,
            last: x,
            slot: layout.slot,
            grab: local - target[0],
            current,
            pressed: current,
            following: false,
            long_touch: false,
        });
    }

    fn move_to(&mut self, x: f32, layout: DragLayout) {
        let Some(mut drag) = self.gesture else { return };
        // Selection uses the press-time slots. Only the floating chip follows
        // a relocated or resized bar during the gesture.
        drag.pressed = index_at(layout.sign * (x - drag.origin), drag.slot, layout.count);
        if drag.following || (x - drag.down).abs() >= layout.slop {
            let delta = layout.sign * (x - drag.last);
            let changed = drag.current != drag.pressed;
            let target = drag_target(
                layout.sign * (x - layout.edge) - drag.grab,
                layout.slot + 2. * OVERHANG,
                layout.width,
                delta,
                changed,
                layout.density,
            );
            self.aim(target, !changed, Some(delta > 0.));
            self.timing.stationary = Some(drag_target(
                layout.sign * (x - layout.edge) - drag.grab,
                layout.slot + 2. * OVERHANG,
                layout.width,
                0.,
                false,
                layout.density,
            ));
            drag.following = true;
            drag.current = drag.pressed;
        }
        drag.last = x;
        self.gesture = Some(drag);
    }

    fn release(&mut self, x: f32, layout: DragLayout) -> Option<usize> {
        let drag = self.gesture.take()?;
        Some(index_at(
            layout.sign * (x - drag.origin),
            drag.slot,
            layout.count,
        ))
    }

    // egui synthesizes a click on every key-down, including OS repeats.
    // A tab owns its original key until key-up, cancellation or focus loss.
    fn keyboard(&mut self, ui: &Ui, items: &[Response], activations: &mut Vec<(usize, usize)>) {
        let Some(index) = items
            .iter()
            .position(|item| item.enabled() && item.has_focus())
        else {
            self.armed = [None; 2];
            return;
        };
        self.armed = self.armed.map(|slot| slot.filter(|owner| *owner == index));
        let rtl = ui.layout().prefer_right_to_left();
        let mut focus = index;
        let mut arrow = false;
        ui.input(|input| {
            for (order, event) in input.events.iter().enumerate() {
                let egui::Event::Key {
                    key,
                    pressed,
                    repeat,
                    ..
                } = *event
                else {
                    continue;
                };
                if matches!(key, Key::Enter | Key::Space) {
                    let armed = &mut self.armed[usize::from(key == Key::Space)];
                    if pressed && !repeat {
                        *armed = Some(focus);
                    } else if !pressed && armed.take() == Some(focus) {
                        activations.push((order, focus));
                    }
                } else if pressed {
                    let next = match key {
                        Key::Escape => {
                            self.armed = [None; 2];
                            continue;
                        }
                        Key::Home => 0,
                        Key::End => items.len() - 1,
                        Key::ArrowLeft | Key::ArrowRight => {
                            arrow = true;
                            if (key == Key::ArrowLeft) != rtl {
                                focus.saturating_sub(1)
                            } else {
                                (focus + 1).min(items.len() - 1)
                            }
                        }
                        _ => continue,
                    };
                    if next != focus {
                        self.armed = [None; 2];
                        focus = next;
                    }
                }
            }
        });
        if focus != index {
            if arrow {
                // egui also moves focus at the end of this pass, after
                // widget_info. Defer our focus change to the repaint so
                // that it neither skips a slot nor loses the focus event.
                ui.ctx().request_discard("Resolve glass navigation focus");
                if ui.ctx().will_discard() {
                    items[index].surrender_focus();
                    self.focus_target = Some(focus);
                }
            } else {
                items[focus].request_focus();
            }
        }
    }
}

pub(crate) fn nav_content(x: f32) -> f32 {
    // Cubic-bezier(0.33,0,0.67,1).
    let mut t = x;
    for _ in 0..3 {
        t -= (t * (0.99 + t * (0.03 - 0.02 * t)) - x) / (0.99 + 0.06 * t * (1. - t));
    }
    t * t * (3. - 2. * t)
}

impl Widget for GlassNavigationBar<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.render(ui, None)
    }
}

struct BarLayout {
    width: f32,
    center_shift: f32,
    gap: f32,
    capsule_width: f32,
    slot: f32,
    height: f32,
    label_size: f32,
    platform: bool,
    measured_icon: f32,
    items: Vec<(f32, Option<Arc<egui::Galley>>)>,
}

impl GlassNavigationBar<'_> {
    fn glyph(&self, index: usize) -> &str {
        self.icons.get(index).copied().unwrap_or("").trim()
    }

    fn measure(&self, ui: &Ui) -> BarLayout {
        let n = self.labels.len();
        let available = ui.available_width();
        let (left, right) = self.side_padding(ui);
        let width = if available.is_finite() {
            available.max(0.)
        } else {
            Self::max_width(n) + 2. * self.margin + left + right
        };
        let ppp = ui.pixels_per_point();
        let pixels = |value: f32| (value * ppp).round() / ppp;
        let rtl = ui.layout().prefer_right_to_left();
        let usable = (width - left - right - 2. * self.margin).max(0.);
        let w = usable.min(pixels(self.limit));
        // GlassNavigationBarLayout uses placeRelative((width - groupWidth) / 2).
        // Integer division leaves the odd pixel at the logical end.
        let spare = usable - w;
        let bias = ((spare * ppp).round() * 0.5).floor() / ppp - spare * 0.5;
        let center_shift = (left - right) * 0.5 + if rtl { -bias } else { bias };
        let slot = (w - 2. * INSET).max(0.) / n as f32;
        let measured_icon = pixels(ICON);
        let platform = crate::typography::uses_platform_metrics(ui);
        let padding = if platform { 2. * pixels(6.) } else { 12. };
        let mut height = if platform {
            pixels(self.min_height)
        } else {
            self.min_height
        };
        let label_size = if self.font_scale >= 1.6 { 16. } else { 11. };
        let visual_index = |i: usize| if rtl { n - 1 - i } else { i };
        let bounds = ui.available_rect_before_wrap();
        let center = if bounds.left().is_finite() {
            bounds.left() + width * 0.5
        } else {
            bounds.right() - width * 0.5
        };
        let row_start = center + center_shift - w * 0.5 + INSET;
        let items = self
            .labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let icon_height = if self.paint_icon.is_some() || !self.glyph(i).is_empty() {
                    measured_icon
                } else {
                    0.
                };
                if label.is_empty() {
                    height = height.max(icon_height + padding);
                    return (icon_height, None);
                }
                // Account for the extra pixel assigned to some weighted cells.
                let column = visual_index(i);
                let edge = |k: usize| pixels(row_start + k as f32 * slot);
                let cell_width = if platform {
                    layout::cell(0., w, i, n, rtl, ppp).1
                } else {
                    edge(column + 1) - edge(column)
                };
                let text_width = (cell_width - 2. * pixels(OVERHANG)).max(1.);
                let mut job = if platform {
                    crate::typography::TextStyle::new(label_size).layout_job(
                        ui,
                        label,
                        Color32::PLACEHOLDER,
                        text_width,
                    )
                } else {
                    let mut job = egui::text::LayoutJob::simple(
                        (*label).to_owned(),
                        FontId::proportional(label_size),
                        Color32::PLACEHOLDER,
                        text_width,
                    );
                    // The compact mobile caption uses a tracked mask.
                    job.sections[0].format.extra_letter_spacing = -0.4;
                    job
                };
                job.halign = Align::Center;
                job.wrap.max_rows = 2;
                let galley = ui.painter().layout_job(job);
                height = height.max(galley.size().y + icon_height + padding);
                (icon_height, Some(galley))
            })
            .collect();
        BarLayout {
            width,
            center_shift,
            gap: self.bottom_padding(ui),
            platform,
            capsule_width: w,
            slot,
            height,
            label_size,
            measured_icon,
            items,
        }
    }

    pub(crate) fn render(mut self, ui: &mut Ui, action: Option<&mut Option<usize>>) -> Response {
        let mut action = action;
        if let Some(fired) = action.as_deref_mut() {
            *fired = None;
        }
        let actions = action.is_some();
        let n = self.labels.len();
        if n == 0 {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        let BarLayout {
            width,
            center_shift,
            gap,
            capsule_width: w,
            slot,
            height,
            label_size,
            measured_icon,
            items: captions,
            platform,
        } = self.measure(ui);
        let rtl = ui.layout().prefer_right_to_left();
        let visual_index = |i: usize| if rtl { n - 1 - i } else { i };
        let ppp = ui.pixels_per_point();
        let pixels = |value: f32| (value * ppp).round() / ppp;
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, height + gap), Sense::hover());
        let top = if platform {
            pixels(rect.top())
        } else {
            rect.top()
        };
        let bar = Rect::from_center_size(
            pos2(rect.center().x + center_shift, top + height / 2.),
            vec2(w, height),
        );
        let id = response.id.with(("glass", n, actions, rtl));
        let mut active = (*self.selected).min(n - 1);
        let frame = ui.ctx().cumulative_frame_nr();
        let mut state = ui
            .data(|data| data.get_temp::<Motion>(id))
            // A missing or empty bar disposes the pointer handler. An extra
            // layout pass in the same frame still belongs to the same gesture.
            .filter(|motion| frame.wrapping_sub(motion.frame) <= 1)
            .unwrap_or_else(|| Motion::new(at_slot(active, slot)));
        // A host can shrink to less than the two insets during a drag.
        // Finish the existing contact with the original hit geometry, but
        // offer no new targets until the row has a positive slot width.
        if slot <= 0. && state.gesture.is_none() {
            return response;
        }
        let (release, cancel, key_down) = ui.input(|i| {
            (
                i.pointer.primary_released(),
                !i.focused
                    || (actions && i.key_pressed(Key::Escape))
                    || (i.pointer.primary_down() && !i.pointer.has_pointer()),
                i.key_pressed(Key::Enter) || i.key_pressed(Key::Space),
            )
        });
        let cancel =
            cancel || !ui.is_enabled() || !ui.memory(|m| m.allows_interaction(ui.layer_id()));
        let first_pass = state.frame != frame;
        let mut items = Vec::with_capacity(n);
        let mut capture = false;
        let mut activations = Vec::new();
        for i in 0..n {
            let column = visual_index(i);
            let (start, cell_width) = if platform {
                layout::cell(bar.left(), w, i, n, rtl, ppp)
            } else {
                (bar.left() + INSET + column as f32 * slot, slot)
            };
            let mut cell = Rect::from_min_size(pos2(start, bar.top()), vec2(cell_width, height));
            if !actions && column == 0 {
                cell.min.x = bar.left();
            }
            if !actions && column + 1 == n {
                cell.max.x = bar.right();
            }
            let mut item = ui.interact(
                cell,
                id.with(i),
                if actions {
                    Sense::click()
                } else {
                    Sense::click_and_drag()
                },
            );
            use egui::response::Flags;
            capture |= item.is_pointer_button_down_on();
            if !actions
                && item.long_touched()
                && let Some(drag) = &mut state.gesture
            {
                // egui clears pointer capture for a touch context menu. The
                // navigation gesture instead owns this contact through up.
                drag.long_touch = drag.contact.is_some();
                item.flags.remove(Flags::LONG_TOUCHED);
            }
            if key_down || cancel {
                item.flags.remove(Flags::FAKE_PRIMARY_CLICKED);
            }
            // Preserve accessibility activations. Pointer selection below
            // uses the release slot, which can differ from the hit at down.
            if !cancel && item.enabled() && item.clicked() && (actions || !release) {
                activations.push((usize::MAX, i));
            }
            items.push(item);
        }
        let consume_activation =
            !cancel && slot > 0. && items.iter().any(|i| i.has_focus() && i.enabled());
        let pending = state.focus_target.take();
        if cancel {
            state.armed = [None; 2];
        } else if first_pass && slot > 0. {
            state.keyboard(ui, &items, &mut activations);
        } else if let Some(target) = pending {
            items[target].request_focus();
        }
        capture |= state.gesture.is_some_and(|g| g.long_touch)
            && ui.input(|i| i.pointer.primary_down() && i.any_touches());
        if slot <= 0. {
            capture |= ui.input(|i| i.pointer.primary_down());
        }
        // Native touch streams need not have a paired mouse pointer. egui
        // only tracks pointer capture for the synthetic button path.
        let touch_only = ui.input(|i| {
            !i.pointer.primary_down()
                && !release
                && (i.any_touches()
                    || i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::Touch { .. })))
        });
        if actions || cancel || (!capture && !release && !touch_only) {
            state.gesture = None;
        } else if first_pass {
            let layout = DragLayout {
                edge: if rtl { bar.right() } else { bar.left() },
                sign: if rtl { -1. } else { 1. },
                width: w,
                slot,
                count: n,
                density: ui.pixels_per_point(),
                slop: self
                    .touch_slop
                    .unwrap_or_else(|| ui.ctx().options(|o| o.input_options.max_click_dist)),
            };
            let to_local = ui
                .ctx()
                .layer_transform_from_global(ui.layer_id())
                .unwrap_or_default();
            // egui drops capture if a complete drag arrives in one frame.
            // Preserve its event order, and recheck the actual down position
            // against the clip and the frontmost layer in that case.
            for (order, (global, phase, contact)) in ui.input(navigation_events) {
                let pos = to_local * global;
                // Compose expresses both pointer positions in the current
                // layer. Moving the parent changes the preview's local
                // position without changing the accumulated selection delta.
                if phase != TouchPhase::Start
                    && let Some(drag) = &mut state.gesture
                    && drag.contact == contact
                    && let Some(previous) = drag.previous_global.replace(global)
                {
                    let shift = (to_local * previous).x - drag.last;
                    drag.last += shift;
                    drag.down += shift;
                    drag.origin += shift;
                }
                match phase {
                    TouchPhase::Start => {
                        let coalesced = (release || (touch_only && contact.is_some()))
                            && ui.ctx().layer_id_at(global).is_some_and(|layer| {
                                layer == ui.layer_id()
                                    || ui.memory(|m| {
                                        m.areas().parent_layer(ui.layer_id()) == Some(layer)
                                    })
                            })
                            && ui.ctx().interaction_snapshot(|s| {
                                s.clicked
                                    .is_none_or(|id| items.iter().any(|item| item.id == id))
                            });
                        if slot > 0.
                            && state.gesture.is_none()
                            && (capture || coalesced)
                            && bar.intersect(ui.clip_rect()).contains(pos)
                        {
                            state.press(pos.x, layout, contact);
                            if let Some(drag) = &mut state.gesture {
                                drag.previous_global = Some(global);
                            }
                        }
                    }
                    TouchPhase::Cancel if contact.is_none() => state.gesture = None,
                    _ if state.gesture.is_none_or(|drag| drag.contact != contact) => continue,
                    TouchPhase::Move => state.move_to(pos.x, layout),
                    TouchPhase::Cancel => state.gesture = None,
                    TouchPhase::End => {
                        if let Some(index) = state.release(pos.x, layout) {
                            activations.push((order, index));
                        }
                    }
                }
            }
        }
        if consume_activation {
            // Remove handled keys only after merging pointer and keyboard
            // events, so their original positions still establish ordering.
            ui.input_mut(|i| {
                i.events.retain(|event| {
                    !matches!(
                        event,
                        egui::Event::Key {
                            key: Key::Enter | Key::Space,
                            ..
                        }
                    )
                })
            });
        }
        // egui may deliver multiple complete taps between redraws. Keep
        // each callback, including reselections, in the host's event order.
        activations.sort_unstable_by_key(|&(order, _)| order);
        let select = activations.last().map(|&(_, index)| index);
        if let Some(fired) = action {
            *fired = select;
        } else if first_pass {
            for &(_, index) in &activations {
                if !self.controlled {
                    active = index;
                }
                if !self.controlled && *self.selected != active {
                    *self.selected = active;
                    response.mark_changed();
                }
                if let Some(on_select) = self.on_select.as_mut() {
                    on_select(index);
                }
            }
        }
        // A discarded pass may require the visible response again, but
        // never invoke the application callback or fire the action twice.
        if first_pass {
            state.feedback = select.map(|index| (index, response.changed()));
        } else if let Some((index, changed)) = state.feedback {
            activations.push((usize::MAX, index));
            if changed {
                response.mark_changed();
            }
        }
        if slot <= 0. {
            state.frame = frame;
            ui.data_mut(|data| data.insert_temp(id, state));
            return response;
        }
        let p = Palette::of(ui);
        let theme = crate::Colors::of(ui);
        let dynamic = self.dynamic.unwrap_or_else(|| theme.is_dynamic());
        let tint = if dynamic {
            p.primary
        } else if p.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let alpha = if p.dark { 0.12..=0.26 } else { 0.06..=0.16 };
        let rest = self
            .indicator_color
            .unwrap_or_else(|| tint.gamma_multiply(*alpha.start()));
        let held = self
            .indicator_pressed_color
            .unwrap_or_else(|| tint.gamma_multiply(*alpha.end()));
        state.timing.fill_span =
            if self.indicator_color.is_none() && self.indicator_pressed_color.is_none() {
                f32::from(rest.a().abs_diff(held.a())) / 255.
            } else {
                // Custom fills can also animate hue, even at equal alpha.
                1.
            };
        state.animate(ui, self.min_height, at_slot(active, slot));
        ui.data_mut(|data| data.insert_temp(id, state));

        let body = self.backdrop.map_or(p.surface_container, |c| {
            material(
                c,
                p.dark,
                theme.is_dynamic().then_some(theme.surface_container_high),
            )
        });
        surface(ui.painter(), bar, body, p.dark, &self);
        let chip = indicator_rect(
            bar,
            state.edges.map(|edge| edge.value),
            at_slot(active, slot),
            rtl,
            ppp,
            state.scale.value,
        );
        if !actions {
            let fill = if self.indicator_color.is_none() && self.indicator_pressed_color.is_none() {
                let opacity =
                    egui::lerp(f32::from(rest.a())..=f32::from(held.a()), state.fill.value);
                tint.gamma_multiply(opacity / 255.)
            } else {
                crate::nav::mix_oklab(rest, held, state.fill.value)
            };
            fill_capsule(ui.painter(), chip, fill, self.squircle);
        }
        let unselected_color = self.unselected_color.unwrap_or(p.on_background);
        let selected_color =
            self.selected_color
                .unwrap_or(if dynamic { p.primary } else { p.on_background });
        for (i, (mut item, (icon_height, caption))) in items.into_iter().zip(captions).enumerate() {
            use egui::response::Flags;
            // Match the public response and accessibility events to the
            // actual activation, including a drag or a cancelled tap.
            if !activations.iter().any(|&(_, index)| i == index) {
                item.flags
                    .remove(Flags::CLICKED | Flags::FAKE_PRIMARY_CLICKED);
            } else if !item.clicked() {
                item.flags.insert(Flags::FAKE_PRIMARY_CLICKED);
            }
            let selected = !actions && i == active;
            item.widget_info(|| {
                let description = self
                    .descriptions
                    .get(i)
                    .copied()
                    .flatten()
                    .unwrap_or(self.labels[i]);
                if actions {
                    return WidgetInfo::labeled(WidgetType::Button, item.enabled(), description);
                }
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    item.enabled(),
                    selected,
                    description,
                )
            });
            let held = if actions {
                item.is_pointer_button_down_on() && item.enabled()
            } else {
                state.gesture.is_some_and(|g| g.pressed == i)
            };
            let mut color = motion::content(
                ui,
                item.id.with("tint"),
                if selected {
                    selected_color
                } else {
                    unselected_color
                },
                crate::nav::mix_oklab,
            );
            let strength =
                motion::content(ui, item.id.with("press"), f32::from(held), |a, b, t| {
                    egui::lerp(a..=b, t)
                });
            if actions && strength > 0. {
                let r = item.rect.expand2(vec2(OVERHANG, -EDGE));
                fill_squircle(
                    ui.painter(),
                    r,
                    r.height() / 2.,
                    tint.gamma_multiply(*alpha.end() * strength),
                );
            }
            let press_alpha = 1. - 0.4 * strength;
            color = color.gamma_multiply(press_alpha);
            let painter = ui.painter_at(item.rect);
            // Compose measures the weighted row in physical pixels, then
            // rounds each child's center within those measured slot edges.
            let edge = |n: usize| pixels(bar.left() + INSET + n as f32 * slot);
            let index = visual_index(i);
            let (start, width) = if platform {
                layout::cell(bar.left(), w, i, n, rtl, ppp)
            } else {
                (edge(index), edge(index + 1) - edge(index))
            };
            // Box centers the column, which in turn centers the icon. A row
            // and label of opposite parity may each contribute a half pixel.
            // Text layout can snap every glyph advance independently. Measure
            // the whole line in em units before snapping the column width.
            let column_width = caption
                .as_ref()
                .map_or(0., |g| {
                    if platform {
                        return crate::navigation::column_width(ui, g);
                    }
                    let font = FontId::proportional(label_size);
                    let line_width = ui.fonts(|fonts| {
                        let em = fonts.glyph_width(&font, '\u{3000}');
                        if em <= 0. || !fonts.has_glyph(&font, '\u{3000}') {
                            return g.size().x;
                        }
                        g.rows
                            .iter()
                            .map(|r| {
                                r.glyphs.iter().map(|ch| ch.advance_width).sum::<f32>() * label_size
                                    / em
                            })
                            .fold(0., f32::max)
                    });
                    pixels(line_width)
                })
                .max(icon_height)
                .min(width);
            let column = start + centered(width - column_width, ppp);
            let x = column + centered(column_width - measured_icon, ppp) + measured_icon * 0.5;
            let text_h = caption
                .as_ref()
                .map_or(0., |g| label_size * 1.12 * g.rows.len() as f32);
            let center = if platform {
                let top = layout::icon_top(ui, bar, icon_height, caption.as_deref());
                pos2(x, top + icon_height / 2.)
            } else {
                pos2(x, bar.center().y - text_h / 2.)
            };
            let icon = Rect::from_center_size(center, Vec2::splat(measured_icon));
            if let Some(draw) = &self.paint_icon {
                draw(&painter, i, icon, color, selected);
            } else if !self.glyph(i).is_empty() {
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    self.glyph(i),
                    FontId::proportional(ICON),
                    color,
                );
            }
            if icon_height > 0.
                && let Some(badge) = self.badges.get(i)
            {
                // BadgedBox is inside the pressed graphics layer. Its own
                // error color is independent of the animated icon tint.
                Badges::paint(ui, badge, icon, self.font_scale, press_alpha, self.squircle);
            }
            if platform && let Some(g) = caption.as_ref() {
                let bounds = Rect::from_min_size(
                    pos2(column, center.y + icon_height * 0.5),
                    vec2(column_width, g.size().y),
                );
                layout::label(ui, &painter, g, label_size, bounds, color);
            } else if let Some(g) = caption {
                let center = pos2(
                    // Snap within the same measured column as the icon.
                    // The column and the weighted slot can have opposite parity.
                    column + centered(column_width, ppp),
                    bar.center().y + icon_height / 2.,
                );
                let optical_center = pos2(column + column_width * 0.5, center.y);
                if !caption::paint(&painter, &g, optical_center, label_size, color) {
                    painter.galley(center - g.rect.center().to_vec2(), g, color);
                }
            }
            if item.has_focus() && !item.hovered() {
                let r = Rect::from_center_size(pos2(x, bar.center().y), vec2(slot, height - 10.));
                painter.add(Shape::closed_line(
                    squircle_points_with_extension(
                        r,
                        height / 2.,
                        if self.squircle { DEFAULT_EXTENSION } else { 1. },
                    ),
                    Stroke::new(1_f32, p.primary),
                ));
            }
            response |= item;
        }
        response.with_new_rect(rect)
    }
}

#[cfg(test)]
mod interaction_tests;

#[cfg(test)]
mod options_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_share_the_icon_anchor_and_do_not_move_the_five_destinations() {
        let labels = ["Home", "Icon", "Color", "TextStyle", "Settings"];
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 120.));
        for (palette, badge_color) in [
            (Palette::LIGHT, Color32::from_rgb(0xe9, 0x46, 0x34)),
            (Palette::DARK, Color32::from_rgb(0xf1, 0x25, 0x22)),
        ] {
            let ctx = egui::Context::default();
            palette.apply(&ctx);
            let render = |badges| {
                let mut selected = 0;
                let mut bounds = Rect::NOTHING;
                let icons = std::cell::RefCell::new([Rect::NOTHING; 5]);
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                let mut bar = GlassNavigationBar::new(&mut selected, &labels)
                                    .icon_painter(|_, i, rect, _, _| icons.borrow_mut()[i] = rect);
                                if badges {
                                    bar = bar
                                        .badge(1, Badge::new("8"))
                                        .badge(3, Badge::dot())
                                        .badge(usize::MAX, Badge::dot());
                                }
                                bounds = ui.add(bar).rect;
                                assert_eq!(ui.opacity(), 1.);
                            });
                    },
                );
                let shapes = output
                    .shapes
                    .iter()
                    .filter_map(|entry| {
                        if let Shape::Path(path) = &entry.shape
                            && path.fill == badge_color
                        {
                            return Some(Rect::from_points(&path.points));
                        }
                        None
                    })
                    .collect::<Vec<_>>();
                (bounds, icons.into_inner(), shapes)
            };
            let (plain, icons, empty) = render(false);
            let (bar, anchors, badges) = render(true);
            assert_eq!(bar, plain);
            assert_eq!(anchors, icons);
            assert!(empty.is_empty());
            assert_eq!(badges.len(), 2);
            assert!(badges[0].width() >= 16.);
            assert!((badges[0].height() - 16.).abs() < 0.001);
            assert!(
                badges[0]
                    .min
                    .distance(anchors[1].right_top() - vec2(12., 2.))
                    < 0.001
            );
            assert!((badges[1].size() - Vec2::splat(6.)).length() < 0.001);
            assert!(
                badges[1]
                    .min
                    .distance(anchors[3].right_top() - vec2(6., 0.))
                    < 0.001
            );
        }
    }

    #[test]
    fn fractional_density_rounds_each_icon_inside_its_measured_column() {
        let ctx = egui::Context::default();
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(720., 250.) / 1.75,
            )),
            ..Default::default()
        };
        input
            .viewports
            .entry(input.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(1.75);
        let bounds = std::cell::RefCell::new([Rect::NOTHING; 5]);
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let mut selected = 0;
                    ui.add(
                        GlassNavigationBar::new(&mut selected, &[""; 5]).icon_painter(
                            |_, i, r, _, _| {
                                bounds.borrow_mut()[i] = r;
                            },
                        ),
                    );
                });
        });
        for (icon, center) in bounds
            .into_inner()
            .iter()
            .zip([117., 239., 360., 482., 603.])
        {
            assert!((icon.center().x * 1.75 - center).abs() < 0.001, "{icon:?}");
            assert!((icon.width() * 1.75 - 44.).abs() < 0.001);
        }
    }

    #[test]
    fn labels_and_even_pixel_icons_share_the_measured_column_center() {
        // 25 dp becomes 44 physical pixels. The text and icon must have
        // identical physical centers even when the column width is odd.
        let labels = ["Home", "Icon", "Color", "TextStyle", "Settings"];
        let ctx = egui::Context::default();
        let density = 1.75;
        for width in [720., 724., 735.] {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(width / density, 120.),
                )),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let icons = std::cell::RefCell::new([0.; 5]);
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let mut active = 0;
                        ui.add(GlassNavigationBar::new(&mut active, &labels).icon_painter(
                            |_, i, r, _, _| {
                                icons.borrow_mut()[i] = r.center().x;
                            },
                        ));
                    });
            });
            let mut found = 0;
            for s in output.shapes {
                if let Shape::Text(text) = s.shape
                    && let Some(i) = labels.iter().position(|&s| s == text.galley.text())
                {
                    let text_center = text.pos.x + text.galley.rect.center().x;
                    let delta = (icons.borrow()[i] - text_center) * density;
                    assert!(
                        delta.abs() < 0.001,
                        "{} at {width}px drifts by {delta}px",
                        labels[i]
                    );
                    found += 1;
                }
            }
            assert_eq!(found, labels.len());
        }
    }

    #[test]
    fn glass_uses_screen_uvs_and_the_same_icon_tint_in_each_slot() {
        let labels = ["Home", "Icon", "Color", "TextStyle", "Settings"];
        let texture = TextureId::User(42);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 120.));
        for (palette, mut active) in [(Palette::LIGHT, 0), (Palette::DARK, 4)] {
            let ctx = egui::Context::default();
            palette.apply(&ctx);
            let icons = std::cell::RefCell::new(Vec::new());
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                icons.borrow_mut().clear();
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        ui.add(
                            GlassNavigationBar::new(&mut active, &labels)
                                .backdrop_texture(texture)
                                .icon_painter(|_, i, rect, color, selected| {
                                    icons.borrow_mut().push((i, rect, color, selected));
                                }),
                        );
                    });
            });
            assert_eq!(icons.borrow().len(), 5);
            for &(i, rect, color, selected) in icons.borrow().iter() {
                assert_eq!(selected, i == active);
                assert_eq!(color, palette.on_background);
                assert!((rect.width() - 25.).abs() < 0.01);
                // Center the column and icon separately. An even label width
                // can advance an odd-width icon by one additional pixel.
                let edge = |j: usize| (32. + 67.2 * j as f32).round();
                let ideal = (edge(i) + edge(i + 1) - 25.) / 2.;
                assert!((0.0..=1.0).contains(&(rect.left() - ideal)));
                assert_eq!(rect.left().fract(), 0.);
                assert!((rect.center().y - 20.5).abs() < 2.);
            }
            let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
            let mesh = jobs
                .iter()
                .find_map(|job| match &job.primitive {
                    egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == texture => Some(mesh),
                    _ => None,
                })
                .expect("textured glass capsule");
            assert!(
                mesh.vertices
                    .iter()
                    .any(|v| v.color == Color32::TRANSPARENT)
            );
            assert!(mesh.vertices.iter().any(|v| v.color == Color32::WHITE));
            for v in &mesh.vertices {
                let pos = screen.min + v.uv.to_vec2() * screen.size();
                assert!(pos.distance(v.pos) < 0.001);
            }
        }
    }

    #[test]
    fn preview_does_not_commit_until_release_and_escape_cancels() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let context = egui::Context::default();
        let mut selection = 0;
        let mut frame = |events| {
            let mut result = None;
            let _ = context.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(408., 320.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.style_mut().animation_time = 0.;
                        let r = ui.add(
                            GlassNavigationBar::new(&mut selection, &["A", "B", "C"])
                                .icons(&["1", "2", "3"]),
                        );
                        result = Some((r.rect, selection, r.changed()));
                    });
                },
            );
            result.unwrap()
        };
        let (rect, _, _) = frame(vec![]);
        assert_eq!(rect.height(), 75.);
        let first = rect.left_top() + vec2(72., 27.);
        let last = rect.right_top() + vec2(-72., 27.);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(first), button(first, true)]);
        assert_eq!(frame(vec![Event::PointerMoved(last)]), (rect, 0, false));
        assert_eq!(frame(vec![button(last, false)]), (rect, 2, true));
        frame(vec![Event::PointerMoved(first), button(first, true)]);
        frame(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(frame(vec![button(first, false)]), (rect, 2, false));
    }

    #[test]
    fn equal_slots_reach_both_outer_insets() {
        let bar = 392. - 48.;
        let slot = (bar - 16.) / 4.;
        assert_eq!(GlassNavigationBar::max_width(3), 262.);
        assert_eq!(GlassNavigationBar::max_width(5), 344.);
        assert_eq!(at_slot(0, slot), [3., 95.]);
        assert_eq!(at_slot(3, slot), [249., 341.]);
        assert_eq!(index_at(-200., slot, 4), 0);
        assert_eq!(index_at(90., slot, 4), 1);
        assert_eq!(index_at(500., slot, 4), 3);
    }

    fn drag_layout() -> DragLayout {
        DragLayout {
            edge: 0.,
            sign: 1.,
            width: 256.,
            slot: 80.,
            count: 3,
            density: 1.,
            slop: 8.,
        }
    }

    #[test]
    fn crossing_before_slop_only_changes_press_feedback() {
        let layout = drag_layout();
        let mut motion = Motion::new(at_slot(0, layout.slot));
        motion.press(87., layout, None);
        motion.move_to(89., layout);
        let drag = motion.gesture.unwrap();
        assert_eq!((drag.current, drag.pressed), (0, 1));
        assert_eq!(motion.target, [3., 93.]);
        motion.move_to(97., layout);
        assert_eq!(motion.target, [13., 103.]);
        assert_eq!(motion.specs, [TRAIL, LEAD]);
        assert_eq!(motion.release(175., layout), Some(2));
    }

    #[test]
    fn vertical_motion_removes_an_active_trail_and_resize_preserves_frozen_slots() {
        let layout = DragLayout {
            slop: 12.,
            ..drag_layout()
        };
        let mut motion = Motion::new(at_slot(1, layout.slot));
        motion.press(100., layout, None);
        motion.move_to(110., layout);
        assert_eq!(motion.target, [83., 173.]);
        motion.move_to(112., layout);
        assert_eq!(motion.target, [87., 185.]);
        assert_eq!(motion.specs, [FOLLOW; 2]);
        motion.move_to(112., layout);
        assert_eq!(motion.target, [95., 185.]);
        let wider = DragLayout {
            edge: 40.,
            width: 376.,
            slot: 120.,
            ..layout
        };
        motion.move_to(164., wider);
        assert_eq!(motion.target, [47., 237.]);
        assert_eq!(motion.release(170., wider), Some(2));
    }

    #[test]
    fn logical_rtl_direction_drives_both_the_springs_and_the_release() {
        let layout = DragLayout {
            edge: 256.,
            sign: -1.,
            ..drag_layout()
        };
        let mut motion = Motion::new(at_slot(0, layout.slot));
        motion.press(169., layout, None);
        motion.move_to(167., layout);
        motion.move_to(159., layout);
        assert_eq!(motion.target, [13., 103.]);
        assert_eq!(motion.specs, [TRAIL, LEAD]);
        assert_eq!(motion.release(48., layout), Some(2));
    }

    #[test]
    fn single_frame_drag_commits_once_and_reselection_is_an_activation() {
        use egui::{Event, Frame, Modifiers, PointerButton, RawInput};
        let ctx = egui::Context::default();
        let mut selected = 99;
        let mut draw = |events, enabled| {
            let mut notifications = vec![];
            let mut changed = false;
            let _ = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(256., 180.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            let bar = GlassNavigationBar::new(&mut selected, &["A", "B", "C"])
                                .horizontal_margin(0.)
                                .touch_slop(12.)
                                .on_select(|i| notifications.push(i));
                            changed = ui.add_enabled(enabled, bar).changed();
                        });
                },
            );
            (selected, changed, notifications)
        };
        let press = |x, pressed| Event::PointerButton {
            pos: pos2(x, 24.),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let drag = |from, to| {
            vec![
                press(from, true),
                Event::PointerMoved(pos2(to, 24.)),
                press(to, false),
            ]
        };
        assert_eq!(draw(vec![], true), (99, false, vec![]));
        assert_eq!(draw(drag(20., 210.), true), (2, true, vec![2]));
        assert_eq!(
            draw(
                vec![
                    press(210., true),
                    Event::PointerMoved(pos2(10., 24.)),
                    press(210., false)
                ],
                true
            ),
            (2, false, vec![2])
        );
        assert_eq!(draw(drag(-1., 20.), true), (2, false, vec![]));
        assert_eq!(draw(drag(210., 20.), false), (2, false, vec![]));
    }

    #[test]
    fn drag_trail_caps_physical_pixels_and_stops_at_edges() {
        assert_eq!(drag_target(100., 80., 300., 30., false, 2.), [70., 180.]);
        assert_eq!(drag_target(100., 80., 300., -5., false, 2.), [100., 200.]);
        assert_eq!(drag_target(100., 80., 300., -5., true, 2.), [100., 180.]);
        assert_eq!(drag_target(250., 80., 300., 5., false, 2.), [220., 300.]);
    }

    #[test]
    fn retarget_preserves_speed_and_critical_follow_settles() {
        let mut state = Motion::new([3., 95.]);
        state.aim([85., 177.], false, None);
        assert_eq!(state.specs, [TRAIL, LEAD]);
        assert!(state.edges[0].step(85., TRAIL, 0.05, 0.01));
        let old = state.edges[0].value;
        state.aim([3., 95.], false, None);
        assert_eq!(state.specs, [LEAD, TRAIL]);
        state.edges[0].step(3., LEAD, 0.001, 0.01);
        assert!(state.edges[0].value > old);
        assert!(!state.edges[0].step(3., FOLLOW, 1., 0.01));
        assert_eq!(state.edges[0].value, 3.);
    }

    #[test]
    fn navigation_material_options_preserve_the_default_capsule_and_allow_flat_edges() {
        let ctx = egui::Context::default();
        let texture = TextureId::User(7);
        let vertices = |radius: Option<f32>, extension: f32, alpha: f32| {
            let result = ctx.run(Default::default(), |ctx| {
                let mut selected = 0;
                let mut style = GlassNavigationBar::new(&mut selected, &["A", "B"])
                    .backdrop_texture(texture)
                    .corner_extension(extension)
                    .surface_alpha(alpha)
                    .stroke_width(0.);
                if let Some(radius) = radius {
                    style = style.corner_radius(radius);
                }
                let rect = Rect::from_min_size(pos2(10., 10.), vec2(300., 54.));
                surface(
                    &ctx.layer_painter(egui::LayerId::background()),
                    rect,
                    Color32::BLACK,
                    false,
                    &style,
                );
            });
            result
                .shapes
                .into_iter()
                .find_map(|s| {
                    if let Shape::Mesh(m) = s.shape
                        && m.texture_id == texture
                    {
                        Some(m.vertices.clone())
                    } else {
                        None
                    }
                })
                .unwrap_or_default()
        };
        let default = vertices(None, DEFAULT_EXTENSION, 1.);
        let half = vertices(Some(27.), DEFAULT_EXTENSION, 1.);
        assert_eq!(default, half);
        assert_ne!(default, vertices(Some(27.), 2., 1.));
        assert!(vertices(Some(0.), 1., 1.).len() < default.len());
        assert!(vertices(None, DEFAULT_EXTENSION, 0.).is_empty());
    }

    #[test]
    fn material_uses_three_ordered_layers() {
        assert_eq!(
            material(Color32::BLACK, false, None),
            Color32::from_gray(102)
        );
        assert_eq!(material(Color32::BLACK, true, None), Color32::from_gray(24));
        assert_eq!(
            material(Color32::WHITE, false, None),
            Color32::from_gray(253)
        );
    }
}
