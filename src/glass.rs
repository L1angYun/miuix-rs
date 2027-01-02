// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 Miuix GlassNavigationBar, GlassMotion,
// GlassNavigationIndicator, NavigationDragTarget and GlassShader.kt.

//! Floating navigation using Miuix's glass capsule and independent edge springs.
//! The host can supply a full-screen glass texture or a uniform, pre-blurred
//! backdrop. Without either, the bar uses the theme surface container.

use crate::{
    Badge, EdgeStroke, GlassShadow, GlassShape, Palette,
    geometry::{DEFAULT_EXTENSION, squircle_points_with_extension},
    navigation::{Insets, centered},
};
use egui::{
    Color32, Key, Painter, Rect, Response, Sense, Shape, Stroke, TextureId, TouchPhase, Ui, Vec2,
    Widget, WidgetInfo, WidgetType, pos2, vec2,
};
use std::f32::consts::TAU;

mod backdrop;
mod caption;
mod effect;
mod insets;
mod layout;
mod motion;
pub mod motion_presets;
mod session;

use motion_presets::{FOLLOW, LEAD, TRAIL};
pub use motion_presets::{GlassEasing, GlassMotion, GlassTween};

const INSET: f32 = 8.;
const OVERHANG: f32 = 5.;
const EDGE: f32 = INSET - OVERHANG;
const ICON: f32 = 25.;
const HEIGHT: f32 = 54.;

type IconPainter<'a> = dyn Fn(&Painter, usize, Rect, Color32, bool) + 'a;

#[derive(Clone, Copy)]
pub(crate) enum BarStroke {
    Width(f32),
    Custom(Option<EdgeStroke>),
}

impl BarStroke {
    pub(crate) fn set_width(&mut self, width: f32) {
        if width.is_finite() {
            *self = Self::Width(width.max(0.));
        }
    }

    fn resolve(self, dark: bool) -> Option<EdgeStroke> {
        match self {
            // The width-only API scales the original Middle bevel with it.
            Self::Width(width) => Some(EdgeStroke {
                width,
                bevel: width * 1.5,
                ..EdgeStroke::middle(dark)
            }),
            Self::Custom(stroke) => stroke,
        }
        .filter(|stroke| stroke.width > 0. && stroke.width.is_finite())
    }
}

pub(crate) fn fill_capsule(painter: &Painter, rect: Rect, color: Color32, squircle: bool) {
    paint_capsule(painter, rect, color, Stroke::NONE, squircle, None);
}

fn paint_capsule(
    painter: &Painter,
    rect: Rect,
    fill: Color32,
    stroke: Stroke,
    squircle: bool,
    mask: Option<(&Ui, backdrop::UniformClip)>,
) {
    if (fill == Color32::TRANSPARENT && stroke.is_empty())
        || !painter.is_visible()
        || !painter.clip_rect().intersects(rect)
    {
        return;
    }
    let extension = if squircle { DEFAULT_EXTENSION } else { 1. };
    let points = squircle_points_with_extension(rect, rect.height() * 0.5, extension);
    if points.len() < 3 {
        return;
    }

    // A narrow cell turns a horizontal pill into a vertical one. Its
    // ends can now protrude even with the usual indicator insets. Check
    // the actual contour before paying for tessellation or a clip cache.
    let overflow = mask.filter(|(_, m)| {
        rect.width() < rect.height()
            && !m.contains(rect.expand(stroke.width * 0.5))
            && points.iter().any(|&p| {
                if stroke.is_empty() {
                    !crate::geometry::contains_uniform(m.bar, p, m.radius, m.extension)
                } else {
                    !m.contains(Rect::from_center_size(p, Vec2::splat(stroke.width)))
                }
            })
    });
    let first = painter.add(Shape::convex_polygon(points, fill, stroke));
    if let Some((ui, mask)) = overflow {
        mask.clip_from(ui, first);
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
}

#[derive(Clone, Copy)]
enum BarCorners {
    Uniform(Option<f32>),
    Custom(GlassShape),
}

/// Equal-width destinations with an animated indicator. Dragging previews the
/// hovered destination and commits only on release. Empty captions omit text.
#[must_use = "Add this widget to a Ui with ui.add(...)"]
pub struct GlassNavigationBar<'a> {
    selected: Option<&'a mut usize>,
    pub(crate) labels: &'a [&'a str],
    descriptions: Vec<Option<&'a str>>,
    icons: &'a [&'a str],
    #[cfg(feature = "accesskit")]
    pub(crate) action_icons: &'a [crate::Symbol],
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
    effect: Option<Box<crate::GlassEffect<'a>>>,
    corners: BarCorners,
    extension: f32,
    squircle: bool,
    inherit_squircle: bool,
    surface_alpha: f32,
    fade_fallback: bool,
    pub(crate) stroke: BarStroke,
    pub(crate) shadow: Option<GlassShadow>,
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
    /// Fills the available width after system insets. The example app adds
    /// an explicit 24-point [Self::horizontal_margin] on each side.
    pub fn new(selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self {
            selected: Some(selected),
            ..Self::actions(labels)
        }
    }

    /// The action row uses the same item layout without a selected destination.
    pub(crate) fn actions(labels: &'a [&'a str]) -> Self {
        Self {
            selected: None,
            labels,
            descriptions: Vec::new(),
            icons: &[],
            #[cfg(feature = "accesskit")]
            action_icons: &[],
            paint_icon: None,
            badges: Badges::default(),
            margin: 0.,
            insets: Insets::default(),
            bottom_cutout: 0.,
            caption_motion: std::cell::OnceCell::new(),
            limit: f32::INFINITY,
            min_height: HEIGHT,
            backdrop: None,
            backdrop_texture: None,
            effect: None,
            corners: BarCorners::Uniform(None),
            extension: DEFAULT_EXTENSION,
            squircle: true,
            inherit_squircle: true,
            surface_alpha: 1.0,
            fade_fallback: false,
            stroke: BarStroke::Width(0.8),
            shadow: Some(GlassShadow::FLOAT),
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
    /// Placement respects the top and trailing edges of the weighted item.
    pub fn badge(mut self, index: usize, badge: Badge<'a>) -> Self {
        self.badges.set(index, self.labels.len(), badge);
        self
    }

    /// Paint a vector icon using the animated color. Its 25-point square
    /// scales down to fit the padded destination when space is limited.
    /// For repeated captions, provide distinct content descriptions so
    /// keyboard focus can follow each painted destination when reordered.
    pub fn icon_painter(
        mut self,
        paint: impl Fn(&Painter, usize, Rect, Color32, bool) + 'a,
    ) -> Self {
        self.paint_icon = Some(Box::new(paint));
        self
    }

    /// Additional space on each side, outside the capsule. Defaults to zero.
    pub fn horizontal_margin(mut self, points: f32) -> Self {
        self.margin = crate::navigation::points(points);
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
        } else if self.labels.iter().all(|label| label.is_empty()) {
            (layout::icon_only_height(ui, self) + self.bottom_padding(ui)).round_ui()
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

    /// Set the outer shape for the face, rim, shadow and child clip.
    /// Logical corners follow the layout direction. Use [GlassShape::absolute]
    /// for physical left/right corners. The indicator keeps its capsule shape.
    ///
    /// This also sets the corner extension. Calling [Self::corner_extension]
    /// afterwards overrides that span without replacing the four radii.
    pub fn shape(mut self, shape: GlassShape) -> Self {
        self.extension = shape.extension;
        self.corners = BarCorners::Custom(shape);
        self
    }

    /// Override the capsule's default radius of half its measured height.
    /// Replaces a previously supplied [Self::shape] with a uniform radius.
    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.corners = BarCorners::Uniform(Some(radius.max(0.0)));
        self
    }

    /// Continuous corner span, from circular (1) to the maximum extension (2).
    pub fn corner_extension(mut self, extension: f32) -> Self {
        if extension.is_finite() {
            self.extension = extension.clamp(1.0, 2.0);
        }
        self
    }

    /// Override the inherited [crate::Squircle] for the body, indicator and badges.
    /// When disabled, all corners are circular regardless of corner extension.
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.inherit_squircle = false;
        self.squircle = enabled;
        self
    }

    /// Fade the material without changing the selected indicator or labels.
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.surface_alpha = alpha.clamp(0.0, 1.0);
            self.fade_fallback = false;
        }
        self
    }

    /// Fade the material over a backdrop, or the entire capsule on a flat
    /// fallback. The last valid call to this or [Self::surface_alpha] wins.
    /// A known flat fallback can use [crate::set_glass_popup_filter] to
    /// fade the group once. Without a compositor, or if the host declines a
    /// material at draw time, the surface and foreground fade separately.
    pub fn alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.surface_alpha = alpha.clamp(0., 1.);
            self.fade_fallback = true;
        }
        self
    }

    /// Use the theme's Middle lights with this width. Zero removes the rim.
    pub fn stroke_width(mut self, width: f32) -> Self {
        self.stroke.set_width(width);
        self
    }

    /// Set the bloom color, bevel and both lights. Pass `None` to remove
    /// the rim independently of the shadow. The last stroke setter wins.
    pub fn edge_stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.stroke = BarStroke::Custom(stroke.into());
        self
    }

    /// Set the capsule shadow independently of the rim and trailing action.
    /// The default is [GlassShadow::FLOAT]. Pass `None` to remove it. Offsets
    /// and radius use [GlassShadow]'s design units (three per logical point).
    pub fn shadow_style(mut self, shadow: impl Into<Option<GlassShadow>>) -> Self {
        self.shadow = shadow.into().filter(|s| {
            s.color.a() != 0
                && s.offset.is_finite()
                && s.radius.is_finite()
                && s.dispersion.is_finite()
        });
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
    /// scale up to 1.2, while captions use the large style from 1.6.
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

fn surface(
    painter: &Painter,
    bar: Rect,
    color: Color32,
    dark: bool,
    style: &GlassNavigationBar<'_>,
    rtl: bool,
) -> Option<std::sync::Arc<crate::material::clip::PreparedClip>> {
    // An invisible material can still have visible content to clip.
    let custom = matches!(style.corners, BarCorners::Custom(_));
    if !painter.is_visible() || (!custom && style.surface_alpha <= 0.0) {
        return None;
    }
    let mut painter = painter.clone();
    painter.multiply_opacity(style.surface_alpha);
    let radii = match style.corners {
        BarCorners::Uniform(radius) => [radius.unwrap_or(bar.height() / 2.); 4],
        BarCorners::Custom(shape) => shape.radii(bar.size(), rtl),
    };
    let extension = if style.squircle { style.extension } else { 1. };
    if !custom && style.backdrop_texture.is_none() && style.shadow == Some(GlassShadow::FLOAT) {
        let shadow = egui::epaint::Shadow {
            blur: 24,
            color: Color32::from_black_alpha(13),
            ..Default::default()
        }
        .as_shape(bar, radii[0].round() as u8);
        if !painter
            .clip_rect()
            .intersects(shadow.visual_bounding_rect())
        {
            return None;
        }
        painter.add(shadow);
    }
    backdrop::paint(
        &painter,
        bar,
        style.backdrop_texture,
        color,
        backdrop::Outline {
            radii,
            extension,
            custom,
        },
        style.stroke.resolve(dark),
        style.shadow,
    )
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
    // Suppress one synthetic press per matching touch, keeping the
    // original order of all native starts. A secondary contact can share
    // the next primary's position without having its own pointer echo.
    let mut touch_stream = input.any_touches();
    let mut starts: Vec<_> = input
        .events
        .iter()
        .filter_map(|event| match *event {
            Event::Touch { pos, phase, .. } => {
                touch_stream = true;
                (phase == TouchPhase::Start).then_some(pos)
            }
            _ => None,
        })
        .collect();
    input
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
                    if let Some(i) = starts.iter().position(|&down| down == pos) {
                        starts.swap_remove(i);
                        return None;
                    }
                    Some((pos, TouchPhase::Start, None))
                }
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } => Some((pos, TouchPhase::End, None)),
                Event::PointerMoved(pos) => Some((pos, TouchPhase::Move, None)),
                // CursorLeft and its synthetic off-window button-up can
                // arrive in one batch. A touch also emits PointerGone, but
                // that stream has its own ordered End/Cancel events.
                Event::PointerGone if !touch_stream => {
                    Some((egui::Pos2::ZERO, TouchPhase::Cancel, None))
                }
                // A window can regain focus before the next redraw. Cancel
                // before the desktop host's synthetic off-screen button up.
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                }
                | Event::WindowFocused(false) => Some((egui::Pos2::ZERO, TouchPhase::Cancel, None)),
                Event::Touch {
                    device_id,
                    id,
                    pos,
                    phase,
                    ..
                } => Some((pos, phase, Some((device_id, id)))),
                _ => None,
            }?;
            Some((order, pointer))
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Gesture {
    contact: Option<Contact>,
    density: f32,
    previous_global: Option<egui::Pos2>,
    origin: f32,
    down: f32,
    last: f32,
    slot_px: f32,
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

impl DragLayout {
    // Compose compares positions and slop in physical pixels. Converting
    // the difference instead can lose a pixel boundary at fractional DPI.
    fn delta_px(self, x: f32, origin: f32) -> f32 {
        self.sign * (x * self.density - origin * self.density)
    }

    fn index_at(self, x: f32, origin: f32, slot_px: f32) -> usize {
        let offset = self.delta_px(x, origin) - INSET * self.density;
        ((offset / slot_px) as usize).min(self.count - 1)
    }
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
    let limit = (bar - width).max(0.);
    let start = left.clamp(0., limit);
    let end = start + width;
    let trail = if changed {
        0.
    } else {
        (delta.abs() * 4.).min(60. / density)
    };
    [
        // At fractional densities (bar - width) + width can be less
        // than bar by one ulp. A clamped chip must never grow a trail.
        if delta > 0. && start < limit {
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
    input_rtl: bool,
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
            input_rtl: false,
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
        let content_px = (layout.width * layout.density).round() - 2. * INSET * layout.density;
        if content_px <= 0. {
            return;
        }
        let slot_px = content_px / layout.count as f32;
        let current = layout.index_at(x, layout.edge, slot_px);
        let target = at_slot(current, layout.slot);
        // A release and the next down may arrive between two animation
        // frames. The old drag's pending stretch reset belongs to it alone.
        self.timing.stationary = None;
        self.aim(target, false, None);
        self.gesture = Some(Gesture {
            contact,
            density: layout.density,
            previous_global: None,
            origin: layout.edge,
            down: x,
            last: x,
            slot_px,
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
        drag.pressed = layout.index_at(x, drag.origin, drag.slot_px);
        if drag.following || layout.delta_px(x, drag.down).abs() >= layout.slop * layout.density {
            let delta = layout.delta_px(x, drag.last) / layout.density;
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
        Some(layout.index_at(x, drag.origin, drag.slot_px))
    }

    // egui synthesizes a click on every key-down, including OS repeats.
    // A tab owns its original key until key-up, cancellation or focus loss.
    fn keyboard(
        &mut self,
        ui: &Ui,
        items: &[Response],
        index: usize,
        rtl: bool,
        activations: &mut Vec<(usize, usize)>,
    ) {
        self.armed = self.armed.map(|slot| slot.filter(|owner| *owner == index));
        let mut focus = index;
        let mut arrow = false;
        let mut moved = false;
        ui.input(|input| {
            for (order, event) in input.events.iter().enumerate() {
                if matches!(event, egui::Event::WindowFocused(false)) {
                    self.armed = [None; 2];
                    continue;
                }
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
                        moved = true;
                        self.armed = [None; 2];
                        focus = next;
                    }
                }
            }
        });
        // Opposite arrows in one batch may lead back to the same tab.
        // egui would still apply the last arrow at the end of this pass.
        if moved {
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
    rtl: bool,
    width: f32,
    center_shift: f32,
    gap: f32,
    capsule_width: f32,
    slot: f32,
    height: f32,
    label_size: f32,
    platform: bool,
    measured_icon: f32,
    row: layout::Row,
}

impl GlassNavigationBar<'_> {
    fn glyph(&self, index: usize) -> &str {
        self.icons.get(index).copied().unwrap_or("").trim()
    }

    fn measure(&self, ui: &Ui) -> BarLayout {
        let n = self.labels.len();
        let available = ui.available_width();
        // A slot can be packed in the opposite direction from the ambient
        // reading order. Resolve it once for layout, input and physical corners.
        let rtl = crate::controls::reading_rtl(ui);
        let (left, right) = self.side_padding(ui, rtl);
        let ppp = ui.pixels_per_point();
        let pixels = |value: f32| (value * ppp).round() / ppp;
        let margin = pixels(self.margin);
        let width = if available.is_finite() {
            available.max(0.)
        } else {
            Self::max_width(n) + 2. * margin + left + right
        };
        let usable = (width - left - right - 2. * margin).max(0.);
        let w = usable.min(pixels(self.limit));
        let spare = usable - w;
        let bias = if self.selected.is_none() {
            // GlassActionBar uses Box(Alignment.BottomCenter), which rounds
            // half a pixel up from physical left in either reading direction.
            crate::navigation::centered(spare, ppp) - spare * 0.5
        } else {
            // GlassNavigationBarLayout uses placeRelative with integer division.
            // The odd pixel stays at the logical end.
            let offset = ((spare * ppp).round() * 0.5).floor() / ppp - spare * 0.5;
            if rtl { -offset } else { offset }
        };
        let center_shift = (left - right) * 0.5 + bias;
        let slot = (w - 2. * INSET).max(0.) / n as f32;
        let measured_icon = pixels(ICON);
        let platform = crate::typography::uses_platform_metrics(ui);
        let min_height = if platform {
            pixels(self.min_height)
        } else {
            self.min_height
        };
        let label_size = if self.font_scale >= 1.6 { 16. } else { 11. };
        let bounds = ui.available_rect_before_wrap();
        let center = if bounds.left().is_finite() {
            bounds.left() + width * 0.5
        } else {
            bounds.right() - width * 0.5
        };
        let row_start = center + center_shift - w * 0.5 + INSET;
        let row = layout::Row::measure(ui, self, w, row_start, label_size, platform, rtl);
        BarLayout {
            rtl,
            width,
            center_shift,
            gap: self.bottom_padding(ui),
            platform,
            capsule_width: w,
            slot,
            height: min_height.max(row.height()),
            label_size,
            measured_icon,
            row,
        }
    }

    pub(crate) fn render(self, ui: &mut Ui, action: Option<&mut Option<usize>>) -> Response {
        self.render_with_bounds(ui, action).0
    }

    // The response reserves the full row, including insets. Filters and
    // the exit press guard follow only the measured glass surface.
    pub(crate) fn render_with_bounds(
        mut self,
        ui: &mut Ui,
        action: Option<&mut Option<usize>>,
    ) -> (Response, Rect) {
        if self.inherit_squircle {
            self.squircle = crate::Squircle::of(ui).enabled();
        }
        let mut action = action;
        if let Some(fired) = action.as_deref_mut() {
            *fired = None;
        }
        let n = self.labels.len();
        if n == 0 {
            // GlassNavigationBar.kt returns before measuring the row.
            // Even a zero-size allocation would advance by item_spacing.
            let id = ui.next_auto_id();
            ui.skip_ahead_auto_ids(1);
            let mut response = ui.interact(
                Rect::from_min_size(ui.next_widget_position(), Vec2::ZERO),
                id,
                Sense::hover(),
            );
            response.intrinsic_size = Some(Vec2::ZERO);
            return (response, Rect::NOTHING);
        }
        let layout = self.measure(ui);
        let size = vec2(layout.width, layout.height + layout.gap);
        let allocation = ui.allocate_exact_size(size, Sense::hover());
        let rect = allocation.0;
        let top = if layout.platform {
            let density = ui.pixels_per_point();
            (rect.top() * density).round() / density
        } else {
            rect.top()
        };
        let bar = Rect::from_center_size(
            pos2(
                rect.center().x + layout.center_shift,
                top + layout.height / 2.,
            ),
            vec2(layout.capsule_width, layout.height),
        );
        if self.fade_fallback
            && self.backdrop.is_none()
            && self.backdrop_texture.is_none()
            && layout.slot > 0.
            && ui.is_visible()
            && ui.opacity() > 0.
        {
            // A renderer might supply glass, even at alpha zero. In that case
            // let effect_surface decide what fades after resolving its texture.
            let alpha = if let Some(effect) = self.effect.as_deref_mut() {
                *effect = std::mem::take(effect).bar_defaults(
                    None,
                    Palette::of(ui).surface_container,
                    self.surface_alpha,
                );
                self.surface_alpha = 1.;
                effect.fallback_opacity()
            } else {
                self.surface_alpha
            };
            if alpha > 0. && alpha < 1. {
                let mut bounds = bar;
                if let Some(shadow) = self.shadow {
                    let reach = (shadow.radius / 3.).max(1. / ui.pixels_per_point());
                    bounds = bounds.union(bar.translate(shadow.offset / 3.).expand(reach));
                }
                let mut output = None;
                crate::glass_popup::paint_layer(
                    &ui.painter().clone(),
                    None,
                    bounds,
                    alpha,
                    0.,
                    |layer| {
                        if let Some(effect) = self.effect.as_deref_mut() {
                            *effect = std::mem::take(effect).alpha(layer.opacity());
                        } else {
                            self.surface_alpha = layer.opacity();
                        }
                        output = Some(self.render_row(ui, action, layout, allocation, bar));
                    },
                );
                return output.expect("a nonzero layer always draws its contents");
            }
        }
        self.render_row(ui, action, layout, allocation, bar)
    }

    fn render_row(
        mut self,
        ui: &mut Ui,
        action: Option<&mut Option<usize>>,
        layout: BarLayout,
        (rect, mut response): (Rect, Response),
        bar: Rect,
    ) -> (Response, Rect) {
        let BarLayout {
            rtl,
            capsule_width: w,
            slot,
            height,
            label_size,
            measured_icon,
            row,
            platform,
            ..
        } = layout;
        let actions = action.is_some();
        let n = self.labels.len();
        let visual_index = |i: usize| if rtl { n - 1 - i } else { i };
        let ppp = ui.pixels_per_point();
        let pixels = |value: f32| (value * ppp).round() / ppp;
        let id = response.id.with(("glass", n, actions, rtl));
        let mut active = self.selected.as_deref().copied().unwrap_or(0).min(n - 1);
        let viewport = ui.ctx().viewport_id();
        let frame = ui.ctx().cumulative_frame_nr_for(viewport);
        // The edge springs live in logical coordinates. Changing direction
        // mirrors their placement and restarts only the pointer handler.
        let motion_id = if actions {
            id
        } else {
            response.id.with("glass_motion")
        };
        let key = (viewport, motion_id);
        let mut session = session::Session::take(ui.ctx(), key, n, at_slot(active, slot));
        let count_changed = session.content.len() != n;
        if !actions {
            session.align_items(ui.ctx(), id, n, |i| {
                // GlassNavigationItem is a value key. A translated caption
                // replaces the item. Painter closures have no stable identity.
                egui::Id::new((
                    self.labels[i],
                    self.descriptions.get(i).copied().flatten(),
                    self.paint_icon.is_none().then(|| self.glyph(i)),
                ))
            });
        }
        let state = &mut session.motion;
        if count_changed || state.input_rtl != rtl {
            state.input_rtl = rtl;
            session.extra_touches.clear();
            state.gesture = None;
            state.timing.stationary = None;
            state.armed = [None; 2];
            state.focus_target = None;
            state.feedback = None;
            if state.frame == frame {
                // A second layout pass must not step the springs twice.
                ui.ctx().request_repaint();
            }
        }
        // Compose restarts pointerInput when the pixel insets and
        // overhang change. A width-only resize keeps the original slots.
        if state.gesture.is_some_and(|drag| drag.density != ppp) {
            state.gesture = None;
        }
        // A host can shrink to less than the two insets during a drag.
        // Finish the existing contact with the original hit geometry, but
        // offer no new targets until the row has a positive slot width.
        if slot <= 0. && state.gesture.is_none() {
            if state.frame == frame {
                // Preserve a release already handled by a sizing pass.
                session.save(ui.ctx(), key);
            }
            return (response, Rect::NOTHING);
        }
        let (release, cancel, key_down, action_start) = ui.input(|i| {
            let action_start = if actions && i.pointer.primary_pressed() {
                // A complete click can arrive in one pass, after egui has
                // cleared press_origin(). Validate the down, not the up.
                i.events.iter().rev().find_map(|event| match event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    } => Some(*pos),
                    _ => None,
                })
            } else {
                None
            };
            (
                i.pointer.primary_released(),
                !i.focused
                    || (actions && i.key_pressed(Key::Escape))
                    || (i.pointer.primary_down() && !i.pointer.has_pointer()),
                i.key_pressed(Key::Enter) || i.key_pressed(Key::Space),
                action_start,
            )
        });
        let cancel =
            cancel || !ui.is_enabled() || !ui.memory(|m| m.allows_interaction(ui.layer_id()));
        let p = Palette::of(ui);
        let theme = crate::Colors::of(ui);
        // GlassNavigationBarDefaults keys the material, rim and indicator
        // to the background's linear luminance, including in custom schemes.
        let [r, g, b, _] = egui::Rgba::from(theme.background).to_rgba_unmultiplied();
        let dark = 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5;
        let body = self.backdrop.map_or(p.surface_container, |c| {
            material(
                c,
                dark,
                theme.is_dynamic().then_some(theme.surface_container_high),
            )
        });
        // Compact hosts still measure in dp. Snap only the raster layer,
        // keeping the safe margin, pointer targets and label baselines fixed.
        let mut surface_rect = bar;
        if !platform
            && (self.backdrop_texture.is_some() || self.effect.is_some())
            && pixels(height) > 0.
        {
            surface_rect.max.y = pixels(bar.bottom());
            surface_rect.min.y = surface_rect.max.y - pixels(height);
        }
        let (clip, front) = if slot <= 0. {
            Default::default()
        } else if let Some(effect) = self.effect.take() {
            self.effect_surface(ui, surface_rect, *effect, body, dark, rtl)
        } else {
            let mut front = crate::glass_effect::GlassFront::default();
            if (actions || (self.fade_fallback && self.backdrop.is_none()))
                && self.surface_alpha < 1.
                && self.backdrop_texture.is_none()
            {
                front.action_fallback_alpha = Some(self.surface_alpha);
            }
            (
                surface(ui.painter(), surface_rect, body, dark, &self, rtl),
                front,
            )
        };
        let contains_down = |pos| match self.corners {
            BarCorners::Custom(_) => clip.as_ref().is_none_or(|clip| clip.contains(pos)),
            // glassPanel clips the pointerInput modifier even for
            // the default uniform shape or a transparent face.
            BarCorners::Uniform(radius) => crate::geometry::contains_uniform(
                bar,
                pos,
                radius.unwrap_or(bar.height() * 0.5),
                if self.squircle { self.extension } else { 1. },
            ),
        };
        // GlassActionBar uses clickable buttons inside the same clipped
        // panel. egui may keep a click candidate through a disabled frame.
        // Gate only pointer feedback and clicks, leaving accessibility and
        // keyboard activation on their own paths.
        let action_pointer = !actions || {
            let valid = !cancel
                && action_start.is_none_or(|global| {
                    let pos = ui
                        .ctx()
                        .layer_transform_from_global(ui.layer_id())
                        .map_or(global, |transform| transform * global);
                    ui.clip_rect().contains(pos) && contains_down(pos)
                });
            crate::remember_visibility_press_guard(ui, id.with(viewport), valid).allows_press()
        };
        let first_pass = state.frame != frame;
        let item_min = if platform {
            pixels(self.min_height)
        } else {
            self.min_height
        };
        let items = &mut session.hits;
        let mut capture = false;
        let mut activations = Vec::new();
        #[cfg(feature = "accesskit")]
        let list = if actions || slot <= 0. {
            None
        } else {
            crate::navigation::accessibility::TabList::new(ui, response.id, bar, false, n)
        };
        let sense = if !ui.is_enabled() {
            Sense::hover()
        } else if actions {
            Sense::click()
        } else {
            Sense::click_and_drag()
        };
        for (i, measured) in row.items().iter().enumerate() {
            let column = visual_index(i);
            let (start, cell_width) = if let Some((offset, width)) = measured.desktop_cell {
                (bar.left() + offset, width)
            } else {
                (bar.left() + INSET + column as f32 * slot, slot)
            };
            let mut cell = Rect::from_min_size(pos2(start, bar.top()), vec2(cell_width, height));
            // Actions click their own Box. The navigation gesture still
            // belongs to the full capsule, even above a shorter column.
            if actions {
                cell = measured.item_bounds(cell, item_min, ppp);
            }
            if !actions && column == 0 {
                cell.min.x = bar.left();
            }
            if !actions && column + 1 == n {
                cell.max.x = bar.right();
            }
            let item_id = id.with(session.keys.get(i).map_or(i, |entry| entry.1));
            #[cfg(feature = "accesskit")]
            if let Some(list) = &list {
                list.reserve(ui.ctx(), item_id, i);
            }
            let mut item = ui.interact(cell, item_id, sense);
            use egui::response::Flags;
            if !action_pointer {
                item.flags
                    .remove(Flags::IS_POINTER_BUTTON_DOWN_ON | Flags::CLICKED);
            }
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
            #[cfg(feature = "accesskit")]
            if !cancel && slot > 0. {
                crate::navigation::accessibility::clicks(ui, &mut item, |order| {
                    activations.push((order, i));
                });
            }
            if key_down || cancel {
                item.flags.remove(Flags::FAKE_PRIMARY_CLICKED);
            }
            // Preserve accessibility activations. Pointer selection below
            // uses the release slot, which can differ from the hit at down.
            if !cancel && item.enabled() && item.clicked() && (actions || !release) {
                activations.push((crate::navigation::release_order(ui), i));
            }
            items.push(item);
        }
        // Read focus once for the row. Response::has_focus would acquire
        // input and memory locks for every item, even with no focused tab.
        let focused = if !cancel && slot > 0. {
            ui.memory(|m| m.focused()).and_then(|id| {
                items
                    .iter()
                    .position(|item| item.enabled() && item.id == id)
            })
        } else {
            None
        };
        let pending = state.focus_target.take();
        if cancel {
            state.armed = [None; 2];
        } else if first_pass {
            if let Some(index) = focused {
                state.keyboard(ui, items, index, rtl, &mut activations);
            } else {
                state.armed = [None; 2];
            }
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
        let (touch_only, any_touches) = ui.input(|i| {
            let any_touches = i.any_touches();
            let touch_only = !i.pointer.primary_down()
                && !release
                && (any_touches
                    || i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::Touch { .. })));
            (touch_only, any_touches)
        });
        // A parent can take the drag while egui still lists this item as
        // a potential click. If up is next, only drag_stopped remembers
        // who consumed the gesture. Cancel the old contact before replaying
        // the batch so a later, independent down can still start a gesture.
        if state.gesture.is_some()
            && !touch_only
            && ui.ctx().interaction_snapshot(|s| {
                let owner = if release { s.drag_stopped } else { s.dragged };
                owner.is_some_and(|id| items.iter().all(|item| item.id != id))
            })
        {
            state.gesture = None;
        }
        if actions
            || cancel
            || (!capture && !release && !touch_only && session.extra_touches.is_empty())
        {
            state.gesture = None;
        } else if first_pass {
            let layout = DragLayout {
                edge: if rtl { bar.right() } else { bar.left() },
                sign: if rtl { -1. } else { 1. },
                width: w,
                slot,
                count: n,
                density: ppp,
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
                // Only the initial down must hit the visible shape. A drag
                // that starts inside keeps its owner while crossing the edge.
                if phase == TouchPhase::Start && !contains_down(pos) {
                    continue;
                }
                // awaitEachGesture commits on the initiating up, then waits
                // for every other contact on this capsule to lift. Never
                // transfer the gesture to a third finger in the meantime.
                if let Some(touch) = contact {
                    if matches!(phase, TouchPhase::End | TouchPhase::Cancel) {
                        session.extra_touches.retain(|&id| id != touch);
                    } else if phase == TouchPhase::Start
                        && (state.gesture.is_some() || !session.extra_touches.is_empty())
                    {
                        if bar.intersect(ui.clip_rect()).contains(pos)
                            && state.gesture.is_none_or(|drag| drag.contact != contact)
                            && !session.extra_touches.contains(&touch)
                        {
                            session.extra_touches.push(touch);
                        }
                        continue;
                    }
                }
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
                            && session.extra_touches.is_empty()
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
        if cancel || !any_touches {
            session.extra_touches.clear();
        }
        if focused.is_some() {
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
        if first_pass {
            if let Some(fired) = action {
                *fired = select;
            }
            for &(_, index) in &activations {
                if !actions
                    && !self.controlled
                    && let Some(selected) = self.selected.as_deref_mut()
                {
                    active = index;
                    if *selected != active {
                        *selected = active;
                        response.mark_changed();
                    }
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
            session.save(ui.ctx(), key);
            return (response, Rect::NOTHING);
        }
        let dynamic = self.dynamic.unwrap_or_else(|| theme.is_dynamic());
        let tint = if dynamic {
            // copy(alpha = ...) replaces the primary alpha for the
            // indicator only. Selected icons and captions keep it.
            p.primary.to_opaque()
        } else if dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let alpha = if dark { 0.12..=0.26 } else { 0.06..=0.16 };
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
        let mut content = state.animate(ui, self.min_height, active, slot, frame, ppp);

        // Without an isolated layer, the body and edge already include
        // surface alpha. Fade only the remaining foreground.
        let parent_opacity = ui.opacity();
        if let Some(alpha) = front.action_fallback_alpha {
            ui.multiply_opacity(alpha);
        }
        let mut clip = clip.map(|clip| {
            let first = ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).next_idx());
            (clip, first)
        });
        let uniform = if let BarCorners::Uniform(radius) = self.corners
            && ui.is_visible()
            && slot > 0.
        {
            Some(backdrop::UniformClip {
                bar: surface_rect,
                radius: radius.unwrap_or(surface_rect.height() * 0.5),
                extension: if self.squircle { self.extension } else { 1. },
            })
        } else {
            None
        };
        let mask = uniform.map(|m| (&*ui, m));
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
            paint_capsule(ui.painter(), chip, fill, Stroke::NONE, self.squircle, mask);
        }
        let unselected_color = self.unselected_color.unwrap_or(p.on_background);
        let selected_color =
            self.selected_color
                .unwrap_or(if dynamic { p.primary } else { p.on_background });
        let tracked_caption = row.tracked_caption();
        let visible = ui.is_visible();
        let focus_ring = if !cancel && (focused.is_some() || pending.is_some()) {
            ui.memory(|m| m.focused())
        } else {
            None
        };
        for (i, (mut item, measured)) in items.drain(..).zip(row.items()).enumerate() {
            use egui::response::Flags;
            let icon_height = measured.icon_height;
            let caption = &measured.caption;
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
                let icon = self.glyph(i);
                #[cfg(feature = "accesskit")]
                let icon = self
                    .action_icons
                    .get(i)
                    .map_or(icon, |symbol| symbol.name());
                let description = crate::navigation::destination_name(
                    self.descriptions.get(i).copied().flatten(),
                    self.labels[i],
                    icon,
                );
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
            #[cfg(feature = "accesskit")]
            if let Some(list) = &list {
                list.finish(&item, selected);
            }
            let pressed = if actions {
                item.enabled()
                    && (item.is_pointer_button_down_on() || state.armed.contains(&Some(i)))
            } else {
                state.gesture.is_some_and(|g| g.pressed == i)
            };
            let (color, strength) = if actions {
                let (fill, strength) = content.action(&mut session.content[i], held, pressed);
                if fill != Color32::TRANSPARENT {
                    // GlassActionBar rounds each modifier separately while
                    // keeping the button's hit box at the weighted cell.
                    let r = item.rect.expand2(vec2(pixels(OVERHANG), -pixels(EDGE)));
                    paint_capsule(ui.painter(), r, fill, Stroke::NONE, self.squircle, mask);
                }
                (unselected_color, strength)
            } else {
                let tint = if selected {
                    selected_color
                } else {
                    unselected_color
                };
                content.sample(&mut session.content[i], tint, pressed)
            };
            // Preserve activation, accessibility and the transition clock
            // for clipped tabs. A badge may still extend outside its cell.
            if !visible || (!item.rect.intersects(ui.clip_rect()) && self.badges.get(i).is_none()) {
                response |= item;
                continue;
            }
            let press_alpha = 1. - 0.4 * strength;
            let painter = ui.painter_at(item.rect);
            // Compose measures the weighted row in physical pixels, then
            // rounds each child's center within those measured slot edges.
            let edge = |n: usize| pixels(bar.left() + INSET + n as f32 * slot);
            let index = visual_index(i);
            let (start, width) = if let Some((offset, width)) = measured.desktop_cell {
                (bar.left() + offset, width)
            } else {
                (edge(index), edge(index + 1) - edge(index))
            };
            // Box centers the column, which in turn centers the icon. A row
            // and label of opposite parity may each contribute a half pixel.
            let available = (width - 2. * pixels(OVERHANG)).max(0.);
            let column_width = measured.width.max(icon_height).min(available);
            let column = start + centered(width - column_width, ppp);
            let side = measured_icon.min(column_width);
            let x = column + centered(column_width - side, ppp) + side * 0.5;
            // The weighted heightIn Box supplies badgeBounds before padding.
            // End destinations have wider hit targets extending into the inset.
            let bounds = if actions {
                item.rect
            } else {
                let cell = Rect::from_min_size(pos2(start, bar.top()), vec2(width, height));
                measured.item_bounds(cell, item_min, ppp)
            };
            let center = if platform || (!tracked_caption && caption.is_some()) {
                let top = layout::icon_top(ui, bounds, icon_height, caption.as_deref());
                pos2(x, top + icon_height / 2.)
            } else {
                let text_h = caption
                    .as_ref()
                    .map_or(0., |g| label_size * 1.12 * g.rows.len() as f32);
                pos2(x, bar.center().y - text_h / 2.)
            };
            let paint = |press_alpha| {
                let color = color.gamma_multiply(press_alpha);
                // Icon uses ContentScale.Fit, but BadgedBox retains the full height.
                if side > 0. {
                    if let Some(draw) = &self.paint_icon {
                        let icon = Rect::from_center_size(center, Vec2::splat(side));
                        let paint = || draw(&painter, i, icon, color, selected);
                        if let Some(mask) = uniform.filter(|m| !m.contains(painter.clip_rect())) {
                            mask.icon(ui, paint);
                        } else {
                            paint();
                        }
                    } else {
                        let glyph = self.glyph(i);
                        if !glyph.is_empty() {
                            let size = ICON * (side / measured_icon);
                            measured.paint_glyph(&painter, glyph, center, color, size);
                        }
                    }
                }
                if icon_height > 0.
                    && let Some(badge) = self.badges.get(i)
                {
                    // GlassActionBar shares the content but supplies no rulers.
                    // Keep clipping at the capsule, independent of placement.
                    let badge = if actions { badge } else { badge.within(bounds) };
                    let icon = Rect::from_center_size(center, vec2(side, icon_height));
                    let paint = || {
                        badge.overlay(ui, icon, self.font_scale, press_alpha, self.squircle, None);
                    };
                    if let Some(mask) = uniform {
                        mask.badge(ui, paint);
                    } else {
                        paint();
                    }
                }
                let caption = caption.as_ref().filter(|_| available > 0.);
                if !tracked_caption && let Some(g) = caption {
                    let bounds = Rect::from_min_size(
                        pos2(column, center.y + icon_height * 0.5),
                        vec2(column_width, g.size().y),
                    );
                    layout::label(&painter, g, measured, bounds, color);
                } else if let Some(g) = caption {
                    let center = pos2(
                        // Snap within the same measured column as the icon.
                        // The column and the weighted slot can have opposite parity.
                        column + centered(column_width, ppp),
                        bar.center().y + icon_height / 2.,
                    );
                    let optical_center = pos2(column + column_width * 0.5, center.y);
                    if !caption::paint(&painter, g, optical_center, label_size, color) {
                        painter.galley(center - g.rect.center().to_vec2(), g.clone(), color);
                    }
                }
            };
            // Press alpha belongs to the graphicsLayer around BadgedBox and
            // the label. Fading the two opaque fills separately would let
            // the icon show through the badge where their contours overlap.
            if press_alpha < 1.
                && icon_height > 0.
                && self.badges.get(i).is_some()
                && ui.opacity() > 0.
            {
                crate::glass_popup::paint_layer(
                    ui.painter(),
                    None,
                    surface_rect,
                    press_alpha,
                    0.,
                    |layer| {
                        paint(layer.opacity());
                        // Clip source shapes before the host inserts layer markers.
                        if let Some((path, first)) = &clip {
                            path.children(ui, *first, surface_rect);
                        }
                    },
                );
                if let Some((_, first)) = &mut clip {
                    *first = ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).next_idx());
                }
            } else {
                paint(press_alpha);
            }
            if focus_ring == Some(item.id) && !item.hovered() {
                let r = Rect::from_center_size(pos2(x, bar.center().y), vec2(slot, height - 10.));
                paint_capsule(
                    &painter,
                    r,
                    Color32::TRANSPARENT,
                    Stroke::new(1_f32, p.primary),
                    self.squircle,
                    mask,
                );
            }
            response |= item;
        }
        if let Some((clip, first)) = clip {
            clip.children(ui, first, surface_rect);
        }
        if front.action_fallback_alpha.is_some() {
            ui.set_opacity(parent_opacity);
        }
        // DrawBackdropModifier calls drawFront after drawContent.
        front.paint(ui.painter());
        session.save(ui.ctx(), key);
        if content.moving {
            ui.ctx().request_repaint();
        }
        (response.with_new_rect(rect), bar)
    }
}

#[cfg(test)]
mod interaction_tests;

#[cfg(test)]
mod options_tests;

#[cfg(test)]
mod shape_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_stroke_folds_at_half_the_measured_pixel_extent() {
        let density = 1.75;
        let draw_style =
            |height: f32, origin: egui::Pos2, dark: bool, stroke: Option<EdgeStroke>| {
                let bar = Rect::from_min_size(origin, vec2(208., height) / density);
                let path =
                    squircle_points_with_extension(bar, bar.height() * 0.5, DEFAULT_EXTENSION);
                let mut input = egui::RawInput {
                    screen_rect: Some(bar.expand(24.)),
                    ..Default::default()
                };
                input
                    .viewports
                    .entry(input.viewport_id)
                    .or_default()
                    .native_pixels_per_point = Some(density);
                let result = egui::Context::default().run(input, |ctx| {
                    let mut selected = 0;
                    let mut style = GlassNavigationBar::new(&mut selected, &["A", "B"])
                        .backdrop_texture(TextureId::User(71));
                    if let Some(stroke) = stroke {
                        style = style.edge_stroke(stroke);
                    }
                    let _ = surface(
                        &ctx.layer_painter(egui::LayerId::background()),
                        bar,
                        Color32::BLACK,
                        dark,
                        &style,
                        false,
                    );
                });
                let mesh = result
                    .shapes
                    .iter()
                    .find_map(|entry| match &entry.shape {
                        Shape::Mesh(mesh) if mesh.texture_id == TextureId::default() => Some(mesh),
                        _ => None,
                    })
                    .expect("lit edge");
                assert!(mesh.is_valid());
                let stride = mesh.vertices.len() / path.len();
                let sample = |y: f32, sign: f32| {
                    let anchor = path.iter().position(|p| p.y == y).unwrap();
                    let ring = &mesh.vertices[anchor * stride..(anchor + 1) * stride];
                    let at = |inset: f32| {
                        ring.iter()
                            .find(|v| ((v.pos.y - y) * density * sign - inset).abs() < 0.01)
                            .unwrap()
                    };
                    assert_eq!(at(0.).pos, path[anchor]);
                    assert!(at(-0.5).color.a() > 0);
                    assert_eq!(at(0.5).color.a(), 0);
                    [at(0.5).color.r(), at(1.5).color.r()]
                };
                [sample(bar.top(), 1.), sample(bar.bottom(), -1.)]
            };
        // EdgeStrokeShader.kt at d = -0.5 and -1.5, MiddleDark / MiddleLight. The
        // 2.6 px bevel uses opposite half-pixel offsets only at odd heights.
        // The composited straight portion uses alpha 26/255 from EdgeStroke.
        let draw = |h, origin, dark| draw_style(h, origin, dark, None);
        for origin in [pos2(25., 30.), pos2(31.125, 803.75)] {
            assert_eq!(draw(64., origin, true), [[34, 4], [34, 4]]);
            assert_eq!(draw(65., origin, true), [[30, 3], [38, 6]]);
            assert_eq!(draw(64., origin, false), [[36, 5], [36, 5]]);
            assert_eq!(draw(65., origin, false), [[31, 3], [41, 7]]);
            // Same physical width and bevel, but the Small/Big presets
            // light the lower arc from behind the plane (negative Z).
            let sample = |s| draw_style(64., origin, false, Some(s));
            assert_eq!(sample(EdgeStroke::small(false)), [[22, 3], [57, 16]]);
            assert_eq!(sample(EdgeStroke::small(true)), [[22, 3], [48, 12]]);
            assert_eq!(sample(EdgeStroke::big(false)), [[35, 4], [39, 6]]);
            assert_eq!(sample(EdgeStroke::big(true)), [[32, 4], [33, 4]]);
        }
    }

    #[test]
    fn width_only_stroke_keeps_the_middle_lights_and_last_setter_wins() {
        for dark in [false, true] {
            let mut selected = 0;
            let bar = GlassNavigationBar::new(&mut selected, &["A"]);
            assert_eq!(bar.stroke.resolve(dark), Some(EdgeStroke::middle(dark)));
            let bar = bar.edge_stroke(None);
            assert_eq!(bar.stroke.resolve(dark), None);
            let bar = bar.stroke_width(2.);
            assert_eq!(
                bar.stroke.resolve(dark),
                Some(EdgeStroke {
                    width: 2.,
                    bevel: 3.,
                    ..EdgeStroke::middle(dark)
                })
            );
            let custom = EdgeStroke::small(!dark);
            let bar = bar.edge_stroke(custom);
            assert_eq!(bar.stroke.resolve(dark), Some(custom));
            assert_eq!(bar.stroke_width(0.).stroke.resolve(dark), None);
        }
    }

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
                        GlassNavigationBar::new(&mut selected, &[""; 5])
                            .horizontal_margin(24.)
                            .icon_painter(|_, i, r, _, _| {
                                bounds.borrow_mut()[i] = r;
                            }),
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
                                .horizontal_margin(24.)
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
        let layout = DragLayout {
            width: bar,
            slot,
            count: 4,
            ..drag_layout()
        };
        assert_eq!(layout.index_at(-200., 0., slot), 0);
        assert_eq!(layout.index_at(90., 0., slot), 1);
        assert_eq!(layout.index_at(500., 0., slot), 3);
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
    fn the_last_destination_stops_stretching_at_fractional_scale() {
        for (pixels, density) in [(314., 1.25), (383., 1.5), (437., 1.75)] {
            let width = pixels / density;
            for rtl in [false, true] {
                let layout = DragLayout {
                    edge: if rtl { width } else { 0. },
                    sign: if rtl { -1. } else { 1. },
                    slot: (width - 2. * INSET) / 3.,
                    width,
                    density,
                    ..drag_layout()
                };
                let x = |logical| if rtl { width - logical } else { logical };
                let mut motion = Motion::new(at_slot(2, layout.slot));
                motion.press(x(width - 40.), layout, None);
                motion.move_to(x(width - 20.), layout);
                let chip = layout.slot + 2. * OVERHANG;
                assert_eq!(motion.target[0], width - chip);
                assert_eq!(motion.specs, [FOLLOW; 2]);
                assert_eq!(motion.release(x(width / 2.), layout), Some(1));
            }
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
    fn slop_and_release_include_the_exact_physical_boundary() {
        // 306 px at 1.5x leaves three 94 px slots after the 12 px
        // insets. The third starts at x = 200 px. Keep the adjacent
        // subpixel position on the second destination.
        for rtl in [false, true] {
            let layout = DragLayout {
                width: 204.,
                density: 1.5,
                edge: if rtl { 204. } else { 0. },
                sign: if rtl { -1. } else { 1. },
                slot: 94. / 1.5,
                ..drag_layout()
            };
            let x = |px: f32| (if rtl { 306. - px } else { px }) / 1.5;
            let mut motion = Motion::new(at_slot(0, layout.slot));
            motion.press(x(38.), layout, None);
            motion.move_to(x(49.75), layout);
            assert!(!motion.gesture.unwrap().following);
            motion.move_to(x(50.), layout);
            assert!(motion.gesture.unwrap().following);
            motion.move_to(x(199.75), layout);
            assert_eq!(motion.gesture.unwrap().pressed, 1);
            assert_eq!(motion.release(x(200.), layout), Some(2));

            motion.press(x(200.), layout, None);
            assert_eq!(motion.gesture.unwrap().current, 2);
            assert_eq!(motion.release(x(199.75), layout), Some(1));
        }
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
                let _ = surface(
                    &ctx.layer_painter(egui::LayerId::background()),
                    rect,
                    Color32::BLACK,
                    false,
                    &style,
                    false,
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
