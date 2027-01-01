// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 basic/ColorPicker.kt.

use super::{ColorBinding, with_alpha};
use crate::{
    Palette,
    color_space::{
        Hsv, OkHsv, OkLab, OkLch, generate_hsv_hue_colors, generate_ok_hsv_hue_colors,
        generate_ok_lch_hue_colors,
    },
    controls::{
        SliderFeedback, SliderHapticEffect, SliderScale, reading_rtl, slider_fraction,
        slider_pointer,
    },
    geometry::squircle_points_with_extension,
    typography::platform_dp,
};
use egui::{
    Color32, ColorImage, CursorIcon, EventFilter, Id, Key, Mesh, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, WidgetInfo, pos2, vec2,
};
use std::sync::{Arc, OnceLock};

mod channel;
pub use channel::{ColorSlider, HsvChannel, OkLabChannel, OkLchChannel};

const ALPHA: usize = 3;

pub(super) const PITCH: f32 = 38.;
pub(super) const HEIGHT: f32 = 26.;
const CAP: f32 = HEIGHT * 0.5;

// Compose rounds each track and intervening gap separately. The gradient
// and the drag math still use the unrounded 26.dp.toPx().
pub(super) fn pitch(ui: &Ui) -> f32 {
    platform_dp(ui, HEIGHT) + platform_dp(ui, PITCH - HEIGHT)
}

/// The four channel layouts in Miuix's ColorPicker, in display order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorSpace {
    #[default]
    Hsv,
    OkHsv,
    OkLab,
    OkLch,
}

type StopKey = (ColorSpace, usize, [u32; 3]);

#[derive(Default)]
struct Gradients;

impl egui::cache::ComputerMut<StopKey, Arc<[Color32]>> for Gradients {
    fn compute(&mut self, (space, channel, bits): StopKey) -> Arc<[Color32]> {
        space.gradient(channel, bits.map(f32::from_bits)).into()
    }
}

impl ColorSpace {
    pub const ALL: [Self; 4] = [Self::Hsv, Self::OkHsv, Self::OkLab, Self::OkLch];
    pub const LABELS: [&'static str; 4] = ["HSV", "OKHSV", "OKLAB", "OKLCH"];

    fn names(self) -> [&'static str; 3] {
        match self {
            Self::Hsv | Self::OkHsv => ["Hue", "Saturation", "Value"],
            Self::OkLab => ["Lightness", "Green–red", "Blue–yellow"],
            Self::OkLch => ["Hue", "Lightness", "Chroma"],
        }
    }

    // Native units in the Rust color types, expressed as (span, position
    // of zero). OkLab's ±0.3 slider spans ±75 of its ±100 component units.
    fn units(self, channel: usize) -> (f32, f32) {
        match (self, channel) {
            (_, ALPHA) => (1., 0.),
            (Self::Hsv | Self::OkHsv | Self::OkLch, 0) => (360., 0.),
            (Self::OkLab, 1 | 2) => (150., 0.5),
            _ => (100., 0.),
        }
    }

    fn position(self, channel: usize, value: f32) -> f32 {
        let (span, zero) = self.units(channel);
        if value.is_finite() {
            value / span + zero
        } else {
            zero
        }
    }

    fn component(self, channel: usize, position: f32) -> f32 {
        let (span, zero) = self.units(channel);
        (position - zero) * span
    }

    // Keep the underlying OkLab coordinates outside the thumb range when
    // necessary. The sliders span ±0.3 but pure blue has b below -0.3.
    fn channels(self, base: Color32) -> [f32; 3] {
        let values = match self {
            Self::Hsv => {
                let hsv = Hsv::from(base);
                [hsv.h, hsv.s, hsv.v]
            }
            Self::OkHsv => {
                let hsv = OkHsv::from(base);
                [hsv.h, hsv.s, hsv.v]
            }
            Self::OkLab => {
                let lab = OkLab::from(base);
                [lab.l, lab.a, lab.b]
            }
            Self::OkLch => {
                let lch = OkLch::from(base);
                [lch.h, lch.l, lch.c]
            }
        };
        std::array::from_fn(|i| self.position(i, values[i]))
    }

    fn color(self, channels: [f32; 3]) -> Color32 {
        let [x, y, z]: [f32; 3] = std::array::from_fn(|i| self.component(i, channels[i]));
        match self {
            Self::Hsv => Hsv::new(x, y, z).to_color(),
            Self::OkHsv => OkHsv::new(x, y, z).to_color(),
            Self::OkLab => OkLab::new(x, y, z).to_color(),
            Self::OkLch => OkLch::new(y, z, x).to_color(),
        }
    }

    // Match ColorPicker.kt's remember dependencies. Dragging a thumb never
    // changes its own gradient. In particular, neither HSV hue ramp depends
    // on any channel, and the saturation ramp is independent of brightness.
    fn stops(self, ctx: &egui::Context, channel: usize, mut values: [f32; 3]) -> Arc<[Color32]> {
        if channel != ALPHA {
            values[channel] = 0.;
        }
        if matches!(self, Self::Hsv | Self::OkHsv) {
            match channel {
                0 => values = [0.; 3],
                1 => values[2] = 1.,
                _ => {}
            }
        }
        crate::presented::get::<_, Gradients, _>(ctx, (self, channel, values.map(f32::to_bits)))
    }

    fn gradient(self, channel: usize, mut values: [f32; 3]) -> Vec<Color32> {
        match (self, channel) {
            (_, ALPHA) => return vec![Color32::TRANSPARENT, self.color(values)],
            (Self::Hsv, 0) => return generate_hsv_hue_colors().to_vec(),
            (Self::OkHsv, 0) => return generate_ok_hsv_hue_colors().to_vec(),
            (Self::OkLch, 0) => return generate_ok_lch_hue_colors(values[1], values[2], 36),
            // The saturation strip is kept bright even when the value is zero.
            (Self::Hsv | Self::OkHsv, 1) => values[2] = 1.,
            _ => {}
        }
        let steps = match (self, channel) {
            (Self::OkLab, 0) => 7,
            (Self::OkLab, _) => 8,
            _ => 1,
        };
        (0..=steps)
            .map(|i| {
                values[channel] = i as f32 / steps as f32;
                self.color(values)
            })
            .collect()
    }
}

#[derive(Clone, Copy)]
struct Selection {
    space: ColorSpace,
    channels: [f32; 3],
    base: Color32,
}

pub(super) fn show(
    ui: &mut Ui,
    binding: ColorBinding<'_>,
    width: f32,
    space: ColorSpace,
    show_preview: bool,
    alpha: bool,
    haptic_effect: SliderHapticEffect,
) -> Response {
    let pitch = pitch(ui);
    let track_height = platform_dp(ui, HEIGHT);
    let size = vec2(width, 2. * pitch + track_height);
    let id = ui.auto_id_with("channel_picker");
    let (sections, mut response) =
        super::visibility::Sections::allocate(ui, id, size, show_preview, alpha);
    let mut color = *binding.packed;
    let previous = ui.data(|d| d.get_temp::<Selection>(id));
    let base = binding.base(previous.map(|s| s.base));
    // Keep user edits to invisible channels at black or gray. Switching
    // models or receiving a different RGB replaces all three channels.
    let mut selection = previous
        .filter(|s| s.space == space && s.base == base)
        .unwrap_or_else(|| Selection {
            space,
            base,
            channels: space.channels(base),
        });
    let old_channels = selection.channels;
    let names = space.names();
    let tracks: [_; 3] = std::array::from_fn(|i| {
        let y = pitch * i as f32;
        let area = Rect::from_min_size(sections.origin + vec2(0., y), vec2(width, track_height));
        let track = interact(
            ui,
            id.with((space, i)),
            area,
            &mut selection.channels[i],
            haptic_effect,
        );
        describe(&track.0, selection.channels[i], names[i]);
        track
    });
    if old_channels != selection.channels {
        selection.base = space.color(selection.channels);
        color = with_alpha(selection.base, color.a());
    }
    for (i, (hit, state)) in tracks.into_iter().enumerate() {
        if ui.is_rect_visible(hit.rect) {
            let stops = space.stops(ui.ctx(), i, selection.channels);
            paint(ui, &hit, &stops, selection.channels[i], state);
        }
        response |= hit;
    }
    let extension = crate::Squircle::of(ui).extension();
    sections.draw(
        ui,
        &mut response,
        selection.base,
        &mut color,
        haptic_effect,
        extension,
    );
    ui.data_mut(|d| d.insert_temp(id, selection));
    binding.finish(&mut response, color, selection.base, selection.base != base);
    response
}

pub(super) fn preview(
    ui: &Ui,
    slot: egui::layers::ShapeIdx,
    rect: Rect,
    color: Color32,
    extension: f32,
) {
    let preview = Rect::from_min_size(rect.min, vec2(rect.width(), platform_dp(ui, HEIGHT)));
    if color != Color32::TRANSPARENT
        && ui.is_visible()
        && ui.clip_rect().intersect(preview).is_positive()
    {
        let points = squircle_points_with_extension(preview, preview.height() * 0.5, extension);
        if points.len() >= 3 {
            ui.painter().set(
                slot,
                egui::Shape::convex_polygon(points, color, Stroke::NONE),
            );
        }
    }
}

pub(super) fn bottom(rect: Rect) -> Rect {
    Rect::from_min_size(
        rect.left_bottom() - vec2(0., HEIGHT),
        vec2(rect.width(), HEIGHT),
    )
}

#[derive(Clone, Copy, Hash)]
pub(super) enum ImageKey {
    Checkerboard { mask: bool },
    Palette((usize, usize, bool)),
}

#[derive(Default)]
struct Textures;

type TextureSlot = Arc<OnceLock<TextureHandle>>;

impl egui::cache::ComputerMut<ImageKey, TextureSlot> for Textures {
    fn compute(&mut self, _: ImageKey) -> TextureSlot {
        TextureSlot::default()
    }
}

pub(super) fn visible_texture(ui: &Ui, key: ImageKey) -> TextureSlot {
    crate::presented::get::<TextureSlot, Textures, _>(ui.ctx(), key)
}

// AnimatedVisibility disposes the thumb when fully closed. On re-entry
// an externally changed opacity supplies both its initial position and
// the tap exclusion radius, even without the themed frame clock.
pub(super) fn reset_alpha_indicator(ui: &Ui, id: Id, color: Color32) {
    let value = f32::from(color.a()) / 255.;
    ui.data_mut(|d| d.insert_temp(id.with("painted_progress"), value));
    crate::motion::snap(ui, id.with("indicator"), value * 10.);
}

pub(super) fn alpha_slider(
    ui: &Ui,
    id: Id,
    mut rect: Rect,
    base: Color32,
    color: &mut Color32,
    interactive: Option<SliderHapticEffect>,
    extension: f32,
) -> Response {
    rect.min.y = rect.bottom() - platform_dp(ui, HEIGHT);
    let old = f32::from(color.a()) / 255.;
    let mut alpha = old;
    let (hit, state) = if let Some(effect) = interactive {
        let track = interact(ui, id, rect, &mut alpha, effect);
        describe(&track.0, alpha, "Alpha");
        track
    } else {
        // The outgoing layer keeps its colors but no longer accepts edits.
        (
            ui.interact(rect, id, Sense::hover()),
            TrackPaint {
                dragging: false,
                focus_visible: false,
            },
        )
    };
    if alpha != old {
        *color = with_alpha(base, (255. * alpha).round() as u8);
    }
    if ui.is_rect_visible(rect) {
        checkerboard(ui, rect, extension);
        paint(ui, &hit, &[Color32::TRANSPARENT, base], alpha, state);
    }
    hit
}

/// A repeating transparency background for a color preview or custom control.
///
/// Paint the checkerboard first, then draw the content over the same rectangle.
/// The top-left cell is light. Dark cells overlay the light color, so either
/// color may be translucent.
///
/// ```
/// # fn preview(ui: &mut egui::Ui, color: egui::Color32) {
/// use miuix::Checkerboard;
/// let (rect, _) = ui.allocate_exact_size(egui::vec2(96., 24.), egui::Sense::hover());
/// Checkerboard { cell_size: 4., ..Default::default() }.paint(ui, rect);
/// ui.painter().rect_filled(rect, 0., color);
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Checkerboard {
    /// Side length in logical points, at least one physical pixel.
    pub cell_size: f32,
    pub light_color: Color32,
    pub dark_color: Color32,
}

impl Default for Checkerboard {
    fn default() -> Self {
        Self {
            cell_size: 3.,
            light_color: Color32::from_gray(0xcc),
            dark_color: Color32::from_gray(0xaa),
        }
    }
}

impl Checkerboard {
    fn period(self, ui: &Ui) -> f32 {
        2. * self.cell_size.max(1. / ui.pixels_per_point())
    }

    /// Draw inside `rect` without allocating space or registering interaction.
    pub fn paint(self, ui: &Ui, rect: Rect) {
        if !rect.is_positive() || !rect.is_finite() || !ui.is_rect_visible(rect) {
            return;
        }
        let defaults = Self::default();
        let mask =
            self.light_color != defaults.light_color || self.dark_color != defaults.dark_color;
        let tint = if mask {
            ui.painter().rect_filled(rect, 0., self.light_color);
            self.dark_color
        } else {
            Color32::WHITE
        };
        let uv = Rect::from_min_size(Pos2::ZERO, rect.size() / self.period(ui));
        with_checker_tile(ui, mask, |tile| {
            ui.painter().image(tile.id(), rect, uv, tint);
        });
    }
}

// Keep the original opaque slider tile and a single reusable mask. Tinting
// the latter per draw keeps animated colors out of the texture cache.
fn with_checker_tile(ui: &Ui, mask: bool, paint: impl FnOnce(&TextureHandle)) {
    let slot = visible_texture(ui, ImageKey::Checkerboard { mask });
    let tile = slot.get_or_init(|| {
        let (light, dark) = if mask {
            (Color32::TRANSPARENT, Color32::WHITE)
        } else {
            let style = Checkerboard::default();
            (style.light_color, style.dark_color)
        };
        let image = ColorImage::new([2, 2], vec![light, dark, dark, light]);
        ui.ctx()
            .load_texture("Transparency grid", image, TextureOptions::NEAREST_REPEAT)
    });
    paint(tile);
}

fn checkerboard(ui: &Ui, rect: Rect, extension: f32) {
    let period = Checkerboard::default().period(ui);
    with_checker_tile(ui, false, |tile| {
        texture(ui, rect, CAP, extension, tile, |pos| {
            ((pos - rect.min) / period).to_pos2()
        });
    });
}

pub(super) fn texture(
    ui: &Ui,
    rect: Rect,
    radius: f32,
    extension: f32,
    handle: &TextureHandle,
    uv: impl Fn(Pos2) -> Pos2,
) {
    let contour = squircle_points_with_extension(rect, radius, extension);
    if contour.len() < 3 {
        return;
    }
    let mut mesh = Mesh::with_texture(handle.id());
    let mut path = egui::epaint::tessellator::Path::default();
    path.add_line_loop(&contour);
    path.fill_with_uv(
        1. / ui.pixels_per_point(),
        Color32::WHITE,
        handle.id(),
        uv,
        &mut mesh,
    );
    ui.painter().add(mesh);
}

fn describe(hit: &Response, value: f32, name: &str) {
    hit.widget_info(|| WidgetInfo::slider(hit.enabled(), f64::from(value), name));
}

struct TrackPaint {
    dragging: bool,
    focus_visible: bool,
}

fn interact(
    ui: &Ui,
    id: Id,
    rect: Rect,
    value: &mut f32,
    haptic_effect: SliderHapticEffect,
) -> (Response, TrackPaint) {
    let mut hit = if rect.is_positive() {
        ui.interact(rect, id, Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand)
    } else {
        ui.interact(rect, id, Sense::hover())
    };
    let rtl = reading_rtl(ui);
    let gesture = slider_pointer(ui, &hit, false, || id.with((rtl, haptic_effect)));
    gesture.filter_click(&mut hit);
    let pointer = gesture.edit.as_ref();
    let dragging = pointer.is_some_and(|p| !p.tap && !p.released);
    if hit.enabled() && rect.is_positive() {
        // ColorSlider.onSizeChanged supplies an integer pixel width, while
        // pointer positions and the 26dp cap diameter retain subpixels.
        // egui's 1/32-point layout grid can otherwise put a center tap
        // just below halfway, turning alpha 128 into 127.
        let (scale, left, width) = if (gesture.pressed || pointer.is_some())
            && crate::typography::uses_platform_metrics(ui)
        {
            let scale = ui.pixels_per_point();
            (
                scale,
                (rect.left() * scale).round(),
                (rect.width() * scale).round(),
            )
        } else {
            (1., rect.left(), rect.width())
        };
        let cap = CAP * scale;
        let travel = (width - HEIGHT * scale).max(0.);
        let logical_x = |p: Pos2| {
            let local = p.x * scale - left;
            if rtl { width - local } else { local }
        };
        let position = |x: f32| {
            if travel > 0. {
                ((x - cap) / travel).clamp(0., 1.)
            } else {
                0.
            }
        };
        // ColorPicker.kt captures the local position, width and visible
        // thumb on down. A reflow before release must not redirect a tap.
        let down = gesture
            .pending
            .or_else(|| pointer.filter(|p| p.tap).map(|p| p.origin));
        let tap = down.and_then(|origin| {
            let target = if gesture.pressed {
                let progress = ui
                    .data(|d| d.get_temp::<f32>(id.with("painted_progress")))
                    .unwrap_or(*value)
                    .clamp(0., 1.);
                let x = logical_x(origin);
                let thumb_x = cap + travel * progress;
                ((x - thumb_x).abs() > 10. * scale).then(|| position(x))
            } else {
                None
            };
            gesture.grabbed(ui, id, target)
        });
        // A controlled picker can change externally during a drag. Only a
        // new horizontal delta may override it, never an idle frame or up.
        if pointer.is_some_and(|p| p.moved) {
            hit.request_focus();
        }
        for pointer in gesture.samples().filter(|p| p.moved) {
            let previous = *value;
            if pointer.tap {
                if let Some(target) = tap {
                    *value = target;
                }
            } else {
                *value = position(logical_x(pointer.pos));
            }
            if !pointer.tap || *value != previous {
                SliderFeedback {
                    effect: haptic_effect,
                    scale: SliderScale {
                        min: 0.,
                        max: 1.,
                        steps: 0,
                    },
                    marks: None,
                }
                .sample(ui, id, None, pointer, previous, *value);
            }
        }
        if hit.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            keyboard(ui, rtl, value);
        }
    }
    gesture.clear_values::<Option<f32>>(ui, id);
    // A pointer gesture still owns the arrow keys. Only keyboard focus
    // should draw an additional outline around the colored track.
    let focus_visible = gesture.focus_visible(ui, &hit);
    (
        hit,
        TrackPaint {
            dragging,
            focus_visible,
        },
    )
}

fn keyboard(ui: &Ui, rtl: bool, value: &mut f32) {
    // Native key repeats can be batched with Home/End. Apply the commands
    // in order, consuming only keys owned by the focused slider.
    ui.input_mut(|input| {
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if modifiers.command || modifiers.ctrl || modifiers.alt || modifiers.mac_cmd {
                return true;
            }
            let step = if modifiers.shift { 0.1 } else { 0.01 };
            let right = if rtl { -step } else { step };
            *value = match key {
                Key::Home => 0.,
                Key::End => 1.,
                Key::ArrowUp => *value + step,
                Key::ArrowDown => *value - step,
                Key::ArrowRight => *value + right,
                Key::ArrowLeft => *value - right,
                _ => return true,
            }
            .clamp(0., 1.);
            false
        });
    });
}

fn paint_gradient(ui: &Ui, rect: Rect, stops: &[Color32], rtl: bool) {
    // The brush keeps its two half-height insets even when the endpoints
    // meet or cross. Only the thumb's travel is clamped to zero.
    let span = rect.width() - HEIGHT;
    let color_at = |i: usize| stops[if rtl { stops.len() - 1 - i } else { i }];
    if span == 0. {
        crate::Squircle::of(ui).fill(ui.painter(), rect, CAP, color_at(stops.len() - 1));
        return;
    }
    // Constant endpoint caps flank the gradient's full thumb travel.
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(2 * stops.len());
    mesh.reserve_triangles(2 * (stops.len() - 1));
    for i in 0..stops.len() {
        let x = rect.left() + CAP + span * i as f32 / (stops.len() - 1) as f32;
        let color = color_at(i);
        mesh.colored_vertex(pos2(x, rect.top()), color);
        mesh.colored_vertex(pos2(x, rect.bottom()), color);
        if i > 0 {
            let k = 2 * i as u32;
            mesh.add_triangle(k - 2, k, k + 1);
            mesh.add_triangle(k - 2, k + 1, k - 1);
        }
    }
    ui.painter().add(mesh);
    if span < 0. {
        let edge = rect.width() - CAP;
        if edge > 0. {
            let size = vec2(edge, rect.height());
            ui.painter().rect_filled(
                Rect::from_min_size(rect.min, size),
                0.,
                color_at(stops.len() - 1),
            );
            ui.painter().rect_filled(
                Rect::from_min_size(rect.min + vec2(CAP, 0.), size),
                0.,
                color_at(0),
            );
        }
        return;
    }
    let left = rect.left_center() + vec2(CAP, 0.);
    let right = rect.right_center() - vec2(CAP, 0.);
    for (center, color, start) in [
        (left, color_at(0), rect.min),
        (
            right,
            color_at(stops.len() - 1),
            rect.right_top() - vec2(CAP, 0.),
        ),
    ] {
        ui.painter_at(Rect::from_min_size(start, vec2(CAP, rect.height())))
            .circle_filled(center, rect.height() * 0.5, color);
    }
}

fn paint(ui: &Ui, hit: &Response, stops: &[Color32], value: f32, state: TrackPaint) {
    let rect = hit.rect;
    let rtl = reading_rtl(ui);
    let travel = (rect.width() - HEIGHT).max(0.);
    let clip = (rect.width() < HEIGHT).then(|| ui.painter().add(egui::Shape::Noop));
    paint_gradient(ui, rect, stops, rtl);
    ui.painter().rect_stroke(
        rect,
        13,
        Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(128, 128, 128, 26)),
        StrokeKind::Inside,
    );
    let target = value.clamp(0., 1.);
    let id = hit.id.with("indicator");
    let progress = if crate::Colors::installed(ui).is_some() {
        // ColorPicker.kt uses the same animateFloatAsState clock as Slider.kt.
        // A new channel value updates the color now, before the ring moves.
        let (damping, stiffness) = if state.dragging {
            (0.9, 1755.)
        } else {
            (0.96, 322.)
        };
        // Match the 0.0001 visibility threshold used by SliderMotion::fraction.
        (crate::motion::target_spring(ui, id, target * 10., damping, stiffness) / 10.).clamp(0., 1.)
    } else {
        slider_fraction(ui, id, target, state.dragging)
    };
    ui.data_mut(|d| d.insert_temp(hit.id.with("painted_progress"), progress));
    let (x, y) = if crate::typography::uses_platform_metrics(ui) {
        let scale = ui.pixels_per_point();
        let diameter = (20. * scale).round();
        let travel_px = ((rect.width() * scale).round() - HEIGHT * scale).max(0.);
        let left = ((CAP - 10.) * scale + travel_px * progress).round();
        let top = (((HEIGHT * scale).round() - diameter) * 0.5).round();
        (
            (left + diameter * 0.5) / scale,
            (top + diameter * 0.5) / scale,
        )
    } else {
        (CAP + travel * progress, rect.height() * 0.5)
    };
    let center = rect.min + vec2(if rtl { rect.width() - x } else { x }, y);
    indicator(ui, center, 25.);
    if let Some(first) = clip {
        crate::material::clip::children(
            ui,
            first,
            rect,
            &crate::Squircle::of(ui).points(rect, CAP),
            false,
        );
    }
    if state.focus_visible {
        ui.painter().rect_stroke(
            rect.expand(2.),
            15,
            Stroke::new(1.5_f32, Palette::of(ui).primary),
            StrokeKind::Outside,
        );
    }
}

// Like PaletteGrid's normalized glow brush, the angular samples and their
// topology are shared by every ring at a given tessellation density.
#[derive(Default)]
struct Glow;

impl egui::cache::ComputerMut<u32, Mesh> for Glow {
    fn compute(&mut self, segments: u32) -> Mesh {
        let mut glow = Mesh::default();
        glow.reserve_vertices(4 * segments as usize);
        glow.reserve_triangles(6 * segments as usize);
        for i in 0..segments {
            let step = egui::Vec2::angled(std::f32::consts::TAU * i as f32 / segments as f32);
            for (r, alpha) in [(0.08, 0), (0.16, 64), (0.4, 64), (0.48, 0)] {
                glow.colored_vertex((step * r).to_pos2(), Color32::from_black_alpha(alpha));
            }
            for j in 0..3 {
                let a = 4 * i + j;
                let b = 4 * ((i + 1) % segments) + j;
                glow.add_triangle(a, a + 1, b);
                glow.add_triangle(b, a + 1, b + 1);
            }
        }
        glow
    }
}

pub(super) fn indicator(ui: &Ui, center: Pos2, scale: f32) {
    let scale = scale.clamp(0., 25.);
    if scale <= 0. {
        return;
    }
    // PaletteGrid normalizes the same 20dp ring and 2dp glow to a 25dp cell.
    // Both edges of the shadow use a linear radial gradient.
    let segments = (12. * (0.48 * scale * ui.pixels_per_point()).sqrt())
        .ceil()
        .clamp(16., 96.) as u32;
    let mut glow = crate::presented::get::<Mesh, Glow, _>(ui.ctx(), segments);
    glow.transform(egui::emath::TSTransform::new(center.to_vec2(), scale));
    ui.painter().add(glow);
    // epaint 0.32 tessellates circle strokes outside their radius. Use
    // the inner radius here instead of Compose's stroke centerline.
    ui.painter().circle_stroke(
        center,
        0.16 * scale,
        Stroke::new(0.24 * scale, Color32::WHITE),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ColorPicker,
        typography::{FontWeight, set_platform_metrics},
    };
    use egui::{CentralPanel, Context, Event, Frame, Modifiers, PointerButton, RawInput, Shape};

    #[test]
    fn checkerboard_shares_the_alpha_tile_and_clamps_cells_to_one_pixel() {
        let ctx = Context::default();
        ctx.set_pixels_per_point(2.);
        let bounds = Rect::from_min_size(pos2(3., 7.), vec2(30., 12.));
        let out = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let before = ui.cursor();
                crate::Checkerboard::default().paint(ui, bounds);
                crate::Checkerboard {
                    cell_size: 0.1,
                    ..Default::default()
                }
                .paint(ui, bounds);
                assert_eq!(ui.cursor(), before);
                checkerboard(ui, bounds, 1.);
            });
        });
        let meshes = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => Some(m),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(meshes.len(), 3);
        assert!(meshes.iter().all(|m| m.texture_id == meshes[0].texture_id));
        assert_eq!(meshes[0].vertices[0].uv, Pos2::ZERO);
        assert_eq!(meshes[0].vertices[3].uv, pos2(5., 2.));
        assert_eq!(meshes[1].vertices[3].uv, pos2(30., 12.));
        let (_, delta) = out
            .textures_delta
            .set
            .iter()
            .find(|(id, _)| *id == meshes[0].texture_id)
            .unwrap();
        assert_eq!(delta.options, TextureOptions::NEAREST_REPEAT);
        let egui::ImageData::Color(image) = &delta.image;
        let (a, b) = (Color32::from_gray(0xcc), Color32::from_gray(0xaa));
        assert_eq!(image.pixels, [a, b, b, a]);
    }

    #[test]
    fn checkerboard_colors_are_per_draw_and_unused_masks_are_freed() {
        let ctx = Context::default();
        let render = |light: Color32, dark: Color32| {
            ctx.run(Default::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    for (i, (light_color, dark_color)) in
                        [(light, dark), (dark, light)].into_iter().enumerate()
                    {
                        let rect =
                            Rect::from_min_size(pos2(10. + 32. * i as f32, 10.), vec2(30., 12.));
                        Checkerboard {
                            cell_size: 2.5,
                            light_color,
                            dark_color,
                        }
                        .paint(ui, rect);
                    }
                });
            })
        };
        let dark = Color32::from_black_alpha(128);
        let first = render(Color32::RED, dark);
        let mut tiles = vec![];
        let mut fills = vec![];
        for item in first.shapes {
            match item.shape {
                Shape::Rect(r) if r.rect.size() == vec2(30., 12.) => fills.push(r.fill),
                Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                    assert_eq!(m.vertices[3].uv.x, 6.);
                    tiles.push((m.texture_id, m.vertices[0].color));
                }
                _ => {}
            }
        }
        assert_eq!(fills, [Color32::RED, dark]);
        let id = tiles[0].0;
        assert_eq!(tiles, [(id, dark), (id, Color32::RED)]);
        let (_, delta) = first
            .textures_delta
            .set
            .iter()
            .find(|(key, _)| *key == id)
            .unwrap();
        let egui::ImageData::Color(image) = &delta.image;
        let (a, b) = (Color32::TRANSPARENT, Color32::WHITE);
        assert_eq!(image.pixels, [a, b, b, a]);
        for gray in 0..16 {
            let out = render(Color32::from_gray(gray), Color32::BLUE);
            assert!(
                out.textures_delta
                    .set
                    .iter()
                    .all(|(key, _)| *key == egui::TextureId::default())
            );
        }
        assert!(ctx.tex_manager().read().meta(id).is_some());
        let _ = ctx.run(Default::default(), |_| {});
        assert!(ctx.tex_manager().read().meta(id).is_none());
    }

    #[test]
    fn gradient_cache_respects_channel_dependencies_and_releases_unused_stops() {
        let ctx = Context::default();
        let initial = [0.25, 0.50, 0.75];
        let mut saved = Vec::new();
        let _ = ctx.run(Default::default(), |ctx| {
            for space in ColorSpace::ALL {
                for channel in 0..3 {
                    let a = space.stops(ctx, channel, initial);
                    assert_eq!(&*a, space.gradient(channel, initial));
                    let mut values = initial;
                    values[channel] = 0.;
                    if matches!(space, ColorSpace::Hsv | ColorSpace::OkHsv) {
                        if channel == 0 {
                            values = [0.; 3];
                        } else if channel == 1 {
                            values[2] = 0.;
                        }
                    }
                    let b = space.stops(ctx, channel, values);
                    assert!(Arc::ptr_eq(&a, &b));
                    saved.push(Arc::downgrade(&a));
                }
            }
            let a = ColorSpace::OkLch.stops(ctx, 0, initial);
            let b = ColorSpace::OkLch.stops(ctx, 0, [initial[0], 0.25, initial[2]]);
            assert_ne!(a, b);
        });
        assert!(saved.iter().all(|s| s.upgrade().is_some()));
        let _ = ctx.run(Default::default(), |_| {});
        assert!(saved.iter().all(|s| s.upgrade().is_none()));
    }

    #[test]
    fn fractional_density_rounds_tracks_and_gaps_separately_and_keeps_ring_inside() {
        for density in [1., 1.25, 1.75, 2.] {
            let ctx = Context::default();
            let mut fonts = egui::FontDefinitions::default();
            let regular = fonts.families[&egui::FontFamily::Proportional].clone();
            fonts.families.insert(FontWeight::Normal.family(), regular);
            ctx.set_fonts(fonts);
            ctx.set_pixels_per_point(density);
            set_platform_metrics(&ctx, true);
            let mut value = Color32::RED;
            let mut rect = Rect::NOTHING;
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    rect = ui
                        .add(
                            ColorPicker::new(&mut value)
                                .color_space(ColorSpace::Hsv)
                                .width(266.)
                                .show_preview(false),
                        )
                        .rect;
                });
            });
            let height = (26. * density).round();
            let gap = (12. * density).round();
            assert_eq!((rect.height() * density).round(), 4. * height + 3. * gap);
            let rings = out
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    Shape::Circle(c) if c.stroke.color == Color32::WHITE => Some(c),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(rings.len(), 4);
            for (i, ring) in rings.iter().enumerate() {
                assert_eq!(ring.radius + ring.stroke.width, 10.);
                assert_eq!(ring.stroke.width, 6.);
                let y = (ring.center.y - rect.top()) * density;
                let top = i as f32 * (height + gap);
                assert!((y - top - 0.5 * height).abs() < 0.6);
            }
        }
    }

    #[test]
    fn fractional_density_alpha_uses_pixel_width_and_preserves_subpixel_taps() {
        const SCALE: f32 = 1.75;
        for palette in [false, true] {
            for rtl in [false, true] {
                for (x, alpha) in [(359.75, 127), (360., 128), (360.25, 128)] {
                    let ctx = crate::typography::test_metrics_context(true);
                    let mut color = Color32::from_rgb(187, 0, 0);
                    let mut frame = |events| {
                        let mut input = RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                Pos2::ZERO,
                                vec2(720. / SCALE, 440.),
                            )),
                            events,
                            ..Default::default()
                        };
                        input
                            .viewports
                            .get_mut(&input.viewport_id)
                            .unwrap()
                            .native_pixels_per_point = Some(SCALE);
                        let mut track_y = 0.;
                        let _ = ctx.run(input, |ctx| {
                            CentralPanel::default()
                                .frame(Frame::NONE.inner_margin(egui::Margin::symmetric(28, 0)))
                                .show(ctx, |ui| {
                                    let align = if rtl {
                                        egui::Align::Max
                                    } else {
                                        egui::Align::Min
                                    };
                                    ui.with_layout(egui::Layout::top_down(align), |ui| {
                                        let response = if palette {
                                            ui.add(
                                                crate::ColorPalette::grid(&mut color)
                                                    .show_preview(false),
                                            )
                                        } else {
                                            ui.add(ColorPicker::new(&mut color).show_preview(false))
                                        };
                                        track_y = response.rect.bottom() - CAP;
                                    });
                                });
                        });
                        track_y
                    };
                    // The 49px insets leave exactly 622px. Do not round a
                    // fractional input to the center before computing alpha.
                    let px = if rtl { 720. - x } else { x };
                    let pos = pos2(px / SCALE, frame(vec![]));
                    let button = |pressed| Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    };
                    frame(vec![Event::PointerMoved(pos), button(true)]);
                    frame(vec![button(false)]);
                    assert_eq!(color.a(), alpha, "palette={palette}, rtl={rtl}, x={x}");
                }
            }
        }
    }

    #[test]
    fn themed_hue_drag_updates_color_immediately_and_tracks_the_compose_frame_clock() {
        // Replay color-hue.tsv at 60 Hz. Compose's 622 px strip starts at x=49.
        const SCALE: f32 = 1.75;
        let at = |x: f32| pos2((x - 49.) / SCALE, 23. / SCALE);
        let button = |x, pressed| Event::PointerButton {
            pos: at(x),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for (dark, initial, early, selected) in [
            (false, 419.5, 301.5, Color32::from_rgb(103, 255, 52)),
            (true, 417.5, 300.5, Color32::from_rgb(91, 247, 39)),
        ] {
            let ctx = crate::typography::test_metrics_context(true);
            ctx.set_pixels_per_point(SCALE);
            let mut color = crate::Colors::fixed(dark).apply(&ctx).primary;
            for frame in 0..=60 {
                let events = match frame {
                    6 => vec![Event::PointerMoved(at(419.))],
                    7 => vec![button(419., true)],
                    9 => vec![Event::PointerMoved(at(370.))],
                    10 => vec![Event::PointerMoved(at(300.))],
                    11 => vec![Event::PointerMoved(at(240.))],
                    12 => vec![button(240., false)],
                    _ => vec![],
                };
                let out = ctx.run(
                    RawInput {
                        time: Some(f64::from(frame) / 60.),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            ui.add(
                                ColorPicker::new(&mut color)
                                    .color_space(ColorSpace::Hsv)
                                    .width(622. / SCALE)
                                    .show_preview(false),
                            );
                        });
                    },
                );
                if frame >= 11 {
                    assert_eq!(color, selected, "dark={dark} frame={frame}");
                }
                let expected = match frame {
                    5 | 8 | 11 | 12 => initial,
                    15 => early,
                    21 => 239.5,
                    60 => 240.5,
                    _ => continue,
                };
                let x = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Circle(c) if c.stroke.color == Color32::WHITE => Some(c.center.x),
                        _ => None,
                    })
                    .unwrap()
                    * SCALE
                    + 49.;
                assert!(
                    (x - expected).abs() < 0.01,
                    "dark={dark} frame={frame}: x={x}"
                );
            }
        }
    }

    #[test]
    fn pressing_a_moving_thumb_cannot_redirect_a_pending_tap() {
        let ctx = Context::default();
        let mut value = Color32::RED;
        let mut draw = |events| {
            let output = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ui.add(
                            ColorPicker::new(&mut value)
                                .color_space(ColorSpace::Hsv)
                                .width(266.)
                                .show_preview(false),
                        );
                    });
                },
            );
            let center = output
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    Shape::Circle(c) if c.stroke.color == Color32::WHITE => Some(c.center),
                    _ => None,
                })
                .unwrap();
            (center, value)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let start = draw(vec![]).0;
        let green = start + vec2(80., 0.);
        let (thumb, selected) = draw(vec![
            Event::PointerMoved(green),
            button(green, true),
            button(green, false),
        ]);
        assert_eq!(selected, Color32::GREEN);
        assert!(start.x < thumb.x && thumb.x < green.x - 10.);
        draw(vec![Event::PointerMoved(thumb), button(thumb, true)]);
        assert_eq!(draw(vec![button(thumb, false)]).1, Color32::GREEN);

        // A vertical swipe crossing a color track belongs to the scroll view.
        draw(vec![Event::PointerMoved(start), button(start, true)]);
        let below = start + vec2(4., 32.);
        assert_eq!(draw(vec![Event::PointerMoved(below)]).1, Color32::GREEN);
        assert_eq!(draw(vec![button(below, false)]).1, Color32::GREEN);
    }
}
