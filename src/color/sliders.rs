// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 basic/ColorPicker.kt.

use super::with_alpha;
use crate::{
    Palette,
    color_space::{
        Hsv, OkHsv, OkLab, OkLch, generate_hsv_hue_colors, generate_ok_hsv_hue_colors,
        generate_ok_lch_hue_colors,
    },
    geometry::{fill_squircle, squircle_points},
    motion::{snap, spring},
};
use egui::{
    Color32, ColorImage, CursorIcon, EventFilter, Id, Key, Mesh, PointerButton, Pos2, Rect,
    Response, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, WidgetInfo, pos2, vec2,
};

pub(super) const PITCH: f32 = 38.;
pub(super) const HEIGHT: f32 = 26.;
const CAP: f32 = HEIGHT * 0.5;

/// The four channel layouts in Miuix's ColorPicker, in display order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorSpace {
    #[default]
    Hsv,
    OkHsv,
    OkLab,
    OkLch,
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

    // Keep the underlying OkLab coordinates outside the thumb range when
    // necessary. The sliders span ±0.3 but pure blue has b below -0.3.
    fn channels(self, base: Color32) -> [f32; 3] {
        match self {
            Self::Hsv => {
                let hsv = Hsv::from(base);
                [hsv.h / 360., hsv.s / 100., hsv.v / 100.]
            }
            Self::OkHsv => OkHsv::from(base).to_normalized(),
            Self::OkLab => {
                let lab = OkLab::from(base);
                [lab.l / 100., 0.5 + lab.a / 150., 0.5 + lab.b / 150.]
            }
            Self::OkLch => {
                let lch = OkLch::from(base);
                [lch.h / 360., lch.l / 100., lch.c / 100.]
            }
        }
    }

    fn color(self, [x, y, z]: [f32; 3]) -> Color32 {
        match self {
            Self::Hsv => Hsv::new(x * 360., y * 100., z * 100.).to_color(),
            Self::OkHsv => OkHsv::from_normalized(x, y, z).to_color(),
            Self::OkLab => OkLab::new(x * 100., (y - 0.5) * 150., (z - 0.5) * 150.).to_color(),
            Self::OkLch => OkLch::new(y * 100., z * 100., x * 360.).to_color(),
        }
    }

    fn gradient(self, channel: usize, mut values: [f32; 3]) -> Vec<Color32> {
        match (self, channel) {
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
    last: Color32,
}

impl Selection {
    // Only decode external changes. Re-decoding the clamped, premultiplied
    // output every frame loses both the user's hue and the original opacity.
    fn read(color: Color32, space: ColorSpace, previous: Option<Self>) -> Self {
        let base = if let Some(saved) = previous
            && (saved.last == color || with_alpha(saved.base, color.a()) == color)
        {
            if saved.space == space {
                return Self {
                    last: color,
                    ..saved
                };
            }
            saved.base
        } else {
            with_alpha(color, 255)
        };
        let mut channels = space.channels(base);
        if let Some(saved) = previous.filter(|saved| saved.space == space) {
            match space {
                ColorSpace::Hsv | ColorSpace::OkHsv => {
                    if channels[1] == 0. {
                        channels[0] = saved.channels[0];
                    }
                    if channels[2] == 0. {
                        channels[1] = saved.channels[1];
                    }
                }
                ColorSpace::OkLch if channels[2] == 0. => channels[0] = saved.channels[0],
                _ => {}
            }
        }
        Self {
            space,
            channels,
            base,
            last: color,
        }
    }
}

pub(super) fn show(
    ui: &mut Ui,
    color: &mut Color32,
    width: f32,
    space: ColorSpace,
    show_preview: bool,
    alpha: bool,
) -> Response {
    let height = (2. + f32::from(show_preview) + f32::from(alpha)) * PITCH + HEIGHT;
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let id = response.id.with("channel_picker");
    let before = *color;
    let mut selection = Selection::read(before, space, ui.data(|d| d.get_temp(id)));
    let old_channels = selection.channels;
    let mut tracks = Vec::with_capacity(3);
    for (i, name) in space.names().into_iter().enumerate() {
        let y = PITCH * (i as f32 + f32::from(show_preview));
        let area = Rect::from_min_size(rect.min + vec2(0., y), vec2(width, HEIGHT));
        let hit = interact(
            ui,
            id.with((space, i)),
            area,
            &mut selection.channels[i],
            name,
        );
        tracks.push((area, hit));
    }
    if old_channels != selection.channels {
        selection.base = space.color(selection.channels);
        *color = with_alpha(selection.base, before.a());
    }
    for (i, (area, hit)) in tracks.into_iter().enumerate() {
        if ui.is_rect_visible(area) {
            let stops = space.gradient(i, selection.channels);
            paint(ui, &hit, &stops, selection.channels[i]);
        }
        response |= hit;
    }
    if alpha {
        response |= alpha_slider(ui, id.with("alpha"), bottom(rect), selection.base, color);
    }
    if show_preview {
        preview(ui, rect, *color);
    }
    selection.last = *color;
    ui.data_mut(|d| d.insert_temp(id, selection));
    if before != *color {
        response.mark_changed();
    }
    response
}

pub(super) fn preview(ui: &Ui, rect: Rect, color: Color32) {
    let preview = Rect::from_min_size(rect.min, vec2(rect.width(), HEIGHT));
    fill_squircle(ui.painter(), preview, CAP, color);
}

pub(super) fn bottom(rect: Rect) -> Rect {
    Rect::from_min_size(
        rect.left_bottom() - vec2(0., HEIGHT),
        vec2(rect.width(), HEIGHT),
    )
}

pub(super) fn solid(ui: &Ui, id: Id, color: Color32) -> Color32 {
    ui.data(|d| d.get_temp::<Color32>(id))
        .filter(|&saved| with_alpha(saved, color.a()) == color)
        .unwrap_or_else(|| with_alpha(color, 255))
}

pub(super) fn alpha_slider(
    ui: &Ui,
    id: Id,
    rect: Rect,
    base: Color32,
    color: &mut Color32,
) -> Response {
    let old = f32::from(color.a()) / 255.;
    let mut alpha = old;
    let hit = interact(ui, id, rect, &mut alpha, "Alpha");
    if alpha != old {
        *color = with_alpha(base, (255. * alpha).round() as u8);
    }
    if ui.is_rect_visible(rect) {
        let checker_id = Id::new("miuix::color::checkerboard");
        let checker = ui
            .data(|d| d.get_temp::<TextureHandle>(checker_id))
            .unwrap_or_else(|| {
                let light = Color32::from_gray(0xcc);
                let dark = Color32::from_gray(0xaa);
                let image = ColorImage::new([2, 2], vec![light, dark, dark, light]);
                let handle = ui.ctx().load_texture(
                    "Transparency grid",
                    image,
                    TextureOptions::NEAREST_REPEAT,
                );
                ui.data_mut(|d| d.insert_temp(checker_id, handle.clone()));
                handle
            });
        texture(ui, rect, CAP, &checker, |pos| {
            ((pos - rect.min) / 6.).to_pos2()
        });
        paint(ui, &hit, &[Color32::TRANSPARENT, base], alpha);
    }
    hit
}

pub(super) fn texture(
    ui: &Ui,
    rect: Rect,
    radius: f32,
    handle: &TextureHandle,
    uv: impl Fn(Pos2) -> Pos2,
) {
    let contour = squircle_points(rect, radius);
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

fn interact(ui: &Ui, id: Id, rect: Rect, value: &mut f32, name: &str) -> Response {
    let hit = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let rtl = ui.layout().prefer_right_to_left();
    let travel = rect.width() - HEIGHT;
    if hit.enabled() {
        let drag =
            hit.dragged_by(PointerButton::Primary) || hit.drag_stopped_by(PointerButton::Primary);
        if (drag || hit.clicked_by(PointerButton::Primary))
            && let Some(p) = hit.interact_pointer_pos()
        {
            hit.request_focus();
            let x = if rtl {
                rect.right() - p.x
            } else {
                p.x - rect.left()
            };
            let thumb = CAP + travel * value.clamp(0., 1.);
            // A tap anywhere on the indicator must not move the slider.
            if travel > 0. && (drag || (x - thumb).abs() > 10.) {
                *value = ((x - CAP) / travel).clamp(0., 1.);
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
            ui.input(|input| {
                let delta =
                    |plus, minus| input.num_presses(plus) as f32 - input.num_presses(minus) as f32;
                let dx = delta(Key::ArrowRight, Key::ArrowLeft);
                let direction = delta(Key::ArrowUp, Key::ArrowDown) + if rtl { -dx } else { dx };
                if input.key_pressed(Key::Home) {
                    *value = 0.;
                } else if input.key_pressed(Key::End) {
                    *value = 1.;
                } else if direction != 0. {
                    let step = if input.modifiers.shift { 0.1 } else { 0.01 };
                    *value = (*value + direction * step).clamp(0., 1.);
                }
            });
        }
    }
    hit.widget_info(|| WidgetInfo::slider(hit.enabled(), f64::from(*value), name));
    hit
}

fn paint(ui: &Ui, hit: &Response, stops: &[Color32], value: f32) {
    let rect = hit.rect;
    let rtl = ui.layout().prefer_right_to_left();
    let travel = rect.width() - HEIGHT;
    let color_at = |i: usize| stops[if rtl { stops.len() - 1 - i } else { i }];
    // Constant endpoint caps flank the gradient's full thumb travel.
    let mut mesh = Mesh::default();
    for i in 0..stops.len() {
        let x = rect.left() + CAP + travel * i as f32 / (stops.len() - 1) as f32;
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
        ui.painter_at(Rect::from_min_size(start, vec2(CAP, HEIGHT)))
            .circle_filled(center, CAP, color);
    }
    ui.painter().rect_stroke(
        rect,
        13,
        Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(128, 128, 128, 26)),
        StrokeKind::Inside,
    );
    if hit.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.),
            15,
            Stroke::new(1.5_f32, Palette::of(ui).primary),
            StrokeKind::Outside,
        );
    }
    let key = hit.id.with("indicator");
    let target = value.clamp(0., 1.);
    if hit.dragged() {
        snap(ui, key, target);
    }
    let progress = spring(ui, key, target).clamp(0., 1.);
    let center = left + vec2(travel * if rtl { 1. - progress } else { progress }, 0.);
    indicator(ui, center, 25.);
}

pub(super) fn indicator(ui: &Ui, center: Pos2, scale: f32) {
    let scale = scale.clamp(0., 25.);
    let radius = 0.28 * scale;
    for (width, alpha) in [(0.40, 16), (0.36, 23), (0.31, 28)] {
        ui.painter().circle_stroke(
            center,
            radius,
            Stroke::new(width * scale, Color32::from_black_alpha(alpha)),
        );
    }
    ui.painter()
        .circle_stroke(center, radius, Stroke::new(0.24 * scale, Color32::WHITE));
}
