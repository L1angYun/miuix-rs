// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassShader.kt and MaterialAgsl.kt (Apache-2.0).

use super::Shader;
use egui::Color32;

pub(super) type Rgb = [f32; 3];

pub(super) fn smooth(start: f32, end: f32, value: f32) -> f32 {
    if start == end {
        return if value >= end { 1.0 } else { 0.0 };
    }
    let t = ((value - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| mix(a[i], b[i], t))
}

// The luminance curve and MaterialAgsl.luma intentionally differ slightly.
fn curve_luma([r, g, b]: Rgb) -> f32 {
    0.2125 * r + 0.7153 * g + 0.0721 * b
}

fn luma([r, g, b]: Rgb) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn distance([r, g, b]: Rgb, gray: f32) -> f32 {
    ((r - gray).powi(2) + (g - gray).powi(2) + (b - gray).powi(2)).sqrt()
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Sample {
    pub rgb: Rgb,
    pub alpha: f32,
}

impl Sample {
    pub fn opaque(rgb: Rgb) -> Self {
        Self { rgb, alpha: 1.0 }
    }

    pub fn mix(self, other: Self, t: f32) -> Self {
        Self {
            rgb: mix_rgb(self.rgb, other.rgb, t),
            alpha: mix(self.alpha, other.alpha, t),
        }
    }

    pub fn add_light(&mut self, light: Rgb, strength: f32) {
        let amount = strength * mix(0.3, 1.0, smooth(0.2, 1.0, distance(self.rgb, 1.0)));
        self.rgb = std::array::from_fn(|i| self.rgb[i] + light[i] * amount);
    }

    pub fn output(self, opacity: f32) -> Color32 {
        let alpha = (self.alpha * opacity).clamp(0.0, 1.0) * 255.0;
        let [r, g, b] = self.rgb.map(|v| (v.clamp(0.0, 1.0) * alpha).round() as u8);
        Color32::from_rgba_premultiplied(r, g, b, alpha.round() as u8)
    }

    fn adjust(self, saturation: f32, brightness: f32) -> Rgb {
        let gray = curve_luma(self.rgb);
        self.rgb
            .map(|value| mix(gray, value, saturation) + brightness * self.alpha)
    }
}

impl Shader {
    pub(super) fn darken(&self, mut sample: Sample) -> Sample {
        let blend = self.style.blend;
        if blend.darker == 0.0 {
            return sample;
        }
        let amount = smooth(blend.darker_start, blend.darker_end, luma(sample.rgb)) * blend.darker;
        sample.rgb = mix_rgb(sample.rgb, [0.07874, 0.02848, 0.09278], amount);
        sample
    }

    pub(super) fn tint_from(&self, sample: Sample) -> Sample {
        let bg = self.style.background;
        let inner = self.style.inner;
        let wide = mix_rgb(
            sample.adjust(bg.saturation, bg.brightness),
            [1.0; 3],
            inner.color_white,
        );
        let luminance = luma(wide).clamp(0.0, 1.0);
        let burn = luminance.powf(bg.burn.max(0.5)) - 0.5;
        let amount = 0.8 * mix(luminance, 1.0, 1.587 * burn.powi(3) + 0.5);
        let ratio = mix_rgb([1.0; 3], wide, amount);
        let mean = (ratio[0] + ratio[1] + ratio[2]) / 3.0;
        let ratio = mix_rgb([mean; 3], ratio, smooth(0.0, 0.4, distance(wide, mean)));
        Sample {
            // The preset's tint strength may intentionally exceed one.
            rgb: mix_rgb(ratio, self.tint, inner.tint_strength),
            alpha: inner.color_mix * amount,
        }
    }

    pub(super) fn grade(&self, mut material: Sample, tint: Sample, y: f32) -> Sample {
        let blend = self.style.blend;
        let inner = self.style.inner;
        if blend.amount != 0.0 {
            let a = material.alpha.max(0.0001);
            let straight = material.rgb.map(|value| value / a);
            let l = curve_luma(straight).clamp(0.0, 1.0);
            let curve =
                ((blend.curve_a * l + blend.curve_b) * l + blend.curve_c) * l + blend.curve_d;
            let scale = curve.clamp(0.0, 1.0) / l.max(0.01) * smooth(0.0, 0.1, l);
            material.rgb = straight.map(|v| mix(v, v * scale, blend.amount) * a);
        }
        let graded = material.adjust(blend.saturation, blend.brightness);
        let bottom = smooth(1.0, 0.0, 1.0 - y / self.shape.size.y.max(1.0));
        let glow = bottom * bottom * inner.bottom;
        let gamma = |v: f32| {
            let value = v.max(0.0);
            if inner.color_pow == 1.0 {
                value
            } else {
                value.powf(inner.color_pow)
            }
        };
        let rgb = std::array::from_fn(|i| {
            let v = mix(graded[i] * tint.rgb[i], tint.rgb[i], tint.alpha);
            gamma(v + glow).clamp(0.0, 1.0)
        });
        Sample {
            rgb: mix_rgb(rgb, self.tint, self.style.background.un_shade),
            alpha: gamma(material.alpha),
        }
    }
}
