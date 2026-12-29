// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the standalone sliders in basic/ColorPicker.kt.

use super::{ALPHA, ColorSpace, HEIGHT, checkerboard, describe, interact, paint};
use crate::{
    color::picker_width,
    color_space::{Hsv, OkHsv, OkLab, OkLch},
    controls::SliderHapticEffect,
    typography::platform_dp,
};
use egui::{Response, Sense, Ui, Widget, vec2};

/// Components shared by [`ColorSlider::hsv`] and [`ColorSlider::ok_hsv`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HsvChannel {
    Hue,
    Saturation,
    Value,
    Alpha,
}

/// Components of an [`OkLab`] slider. A is the green–red axis, B is blue–yellow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OkLabChannel {
    Lightness,
    A,
    B,
    Alpha,
}

/// Components of an [`OkLch`] slider in picker display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OkLchChannel {
    Hue,
    Lightness,
    Chroma,
    Alpha,
}

/// A standalone color channel using the same gradients and thumb as [`crate::ColorPicker`].
///
/// Bind a color-space value directly to keep fractional channels, hue at zero
/// saturation, and the original color at zero alpha. Only the requested field
/// changes. Hue uses degrees, alpha uses `0..=1`, and other unsigned channels
/// use `0..=100`. The OkLab axes span `-75..=75` (±0.3 in the OkLab transform).
///
/// Arrow keys step by 1% of the track, or 10% with Shift. Home and End select
/// the endpoints. Horizontal keys follow the layout direction.
///
/// ```
/// use miuix::{Hsv, OkLab, color::{ColorSlider, HsvChannel, OkLabChannel}};
///
/// fn editor(ui: &mut egui::Ui, tint: &mut Hsv, accent: &mut OkLab) {
///     ui.add(ColorSlider::hsv(tint, HsvChannel::Hue));
///     ui.add(ColorSlider::hsv(tint, HsvChannel::Alpha));
///     if ui.add(ColorSlider::ok_lab(accent, OkLabChannel::A).width(240.)).changed() {
///         let preview = accent.to_color();
///         ui.colored_label(preview, "Accent");
///     }
/// }
/// ```
#[must_use = "add the color slider to a Ui"]
pub struct ColorSlider<'a> {
    value: &'a mut f32,
    space: ColorSpace,
    channel: usize,
    channels: [f32; 3],
    width: Option<f32>,
    haptic_effect: SliderHapticEffect,
}

impl<'a> ColorSlider<'a> {
    /// Edit one HSV channel, keeping hue in degrees even at black or gray.
    pub fn hsv(color: &'a mut Hsv, channel: HsvChannel) -> Self {
        Self::bind(
            ColorSpace::Hsv,
            channel as usize,
            [&mut color.h, &mut color.s, &mut color.v, &mut color.alpha],
        )
    }

    /// Edit one perceptual HSV channel in [`OkHsv`]'s native units.
    pub fn ok_hsv(color: &'a mut OkHsv, channel: HsvChannel) -> Self {
        Self::bind(
            ColorSpace::OkHsv,
            channel as usize,
            [&mut color.h, &mut color.s, &mut color.v, &mut color.alpha],
        )
    }

    /// Edit lightness, a signed color axis, or opacity in OkLab.
    pub fn ok_lab(color: &'a mut OkLab, channel: OkLabChannel) -> Self {
        Self::bind(
            ColorSpace::OkLab,
            channel as usize,
            [&mut color.l, &mut color.a, &mut color.b, &mut color.alpha],
        )
    }

    /// Edit hue, lightness, chroma, or opacity in OkLCH.
    pub fn ok_lch(color: &'a mut OkLch, channel: OkLchChannel) -> Self {
        Self::bind(
            ColorSpace::OkLch,
            channel as usize,
            [&mut color.h, &mut color.l, &mut color.c, &mut color.alpha],
        )
    }

    /// Use a fixed width in points, limited to the space in the row.
    /// The default fills the available width.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Set pointer feedback. Defaults to [`SliderHapticEffect::Edge`].
    pub fn haptic_effect(mut self, effect: SliderHapticEffect) -> Self {
        self.haptic_effect = effect;
        self
    }

    // Components appear in the same order as the tracks in ColorPicker.
    // Capture the other channels once for the gradient, without packing RGB.
    fn bind(space: ColorSpace, channel: usize, fields: [&'a mut f32; 4]) -> Self {
        let channels = std::array::from_fn(|i| space.position(i, *fields[i]));
        let [x, y, z, alpha] = fields;
        let value = match channel {
            0 => x,
            1 => y,
            2 => z,
            ALPHA => alpha,
            _ => unreachable!(),
        };
        Self {
            value,
            space,
            channel,
            channels,
            width: None,
            haptic_effect: SliderHapticEffect::default(),
        }
    }
}

impl Widget for ColorSlider<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        // The standalone slider fills its slot, including slots too narrow
        // for thumb travel. The composite picker has its own minimum width.
        let width = self
            .width
            .filter(|n| n.is_finite())
            .unwrap_or_else(|| picker_width(ui, None))
            .clamp(0., ui.available_width().max(0.));
        let size = vec2(width, platform_dp(ui, HEIGHT));
        let (rect, slot) = ui.allocate_exact_size(size, Sense::hover());
        let id = slot.id.with(("color_slider", self.space, self.channel));
        let before = self.space.position(self.channel, *self.value);
        let mut position = before;
        let (mut hit, dragging) = interact(ui, id, rect, &mut position, self.haptic_effect);
        if position != before {
            let next = self.space.component(self.channel, position);
            if next != *self.value {
                *self.value = next;
                hit.mark_changed();
            }
        }
        let name = if self.channel == ALPHA {
            "Alpha"
        } else {
            self.space.names()[self.channel]
        };
        describe(&hit, *self.value, name);
        if rect.is_positive() && ui.is_rect_visible(rect) {
            if self.channel == ALPHA {
                checkerboard(ui, rect, crate::Squircle::of(ui).extension());
            }
            let stops = self.space.stops(ui.ctx(), self.channel, self.channels);
            paint(ui, &hit, &stops, position, dragging);
        }
        hit
    }
}

#[cfg(test)]
mod tests;
