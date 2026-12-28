// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from internal/Shaders.kt (Apache-2.0).

//! CPU counterpart of the standard, extended and ramped blend shaders.
//! Keep premultiplied sRGBA in float precision across the whole stack.

use super::{BlurBlendMode, BlurColors};
use egui::Color32;
use std::array::from_fn;

type Rgb = [f32; 3];
type Rgba = [f32; 4];

#[derive(Clone, Copy, Default)]
struct Layer {
    mode: BlurBlendMode,
    color: Rgba,
    // Straight source color, already converted to normalized Lab for mode 107.
    source: Rgb,
}

/// Blend a single isolated paint layer. Premultiplied mesh output must not
/// round-trip through straight 8-bit color, especially on antialiased edges.
pub(super) fn composite_content(dst: &mut [Color32], src: &[Color32], mode: BlurBlendMode) {
    debug_assert_eq!(dst.len(), src.len());
    debug_assert!(mode as u8 <= BlurBlendMode::Luminosity as u8);
    match mode {
        BlurBlendMode::Clear => return dst.fill(Color32::TRANSPARENT),
        BlurBlendMode::Src => return dst.copy_from_slice(src),
        BlurBlendMode::Dst => return,
        BlurBlendMode::DstIn => {
            for (pixel, mask) in dst.iter_mut().zip(src) {
                *pixel = pixel.gamma_multiply_u8(mask.a());
            }
            return;
        }
        _ => {}
    }
    let pass = BlendPass::new(&BlurColors::default());
    let rgba = |p: Color32| p.to_array().map(|v| v as f32 / 255.);
    for (pixel, &top) in dst.iter_mut().zip(src) {
        let layer = Layer {
            mode,
            color: rgba(top),
            ..Default::default()
        };
        let [r, g, b, a] = pass
            .compose(&layer, rgba(*pixel))
            .map(|v| (v * 255.).round() as u8);
        *pixel = Color32::from_rgba_premultiplied(r, g, b, a);
    }
}

pub(super) struct BlendPass {
    layers: [Layer; BlurColors::MAX_LAYERS],
    count: usize,
    brightness: f32,
    saturation: f32,
}

impl BlendPass {
    pub fn new(colors: &BlurColors) -> Self {
        let mut layers = [Layer::default(); BlurColors::MAX_LAYERS];
        for (layer, entry) in layers.iter_mut().zip(colors.layers()) {
            let color = entry.premultiplied_srgba();
            let mut source = straight(color);
            if entry.mode == BlurBlendMode::LinearLightLab {
                source = normalized_lab(source);
            }
            *layer = Layer {
                mode: entry.mode,
                color,
                source,
            };
        }
        Self {
            layers,
            count: colors.layers().len(),
            brightness: colors.brightness,
            saturation: colors.saturation,
        }
    }

    pub fn apply(&self, pixel: Color32, ramp: Option<f32>) -> Color32 {
        self.apply_sample(pixel.to_array().map(f32::from), ramp)
    }

    /// Premultiplied byte-range samples may still carry fractional coverage
    /// from the final blur tap. Keep it through the ramp's alpha test.
    pub fn apply_sample(&self, sample: Rgba, ramp: Option<f32>) -> Color32 {
        let mut original = sample.map(|v| v / 255.);
        // The ramp shader recovers coverage from a filtered input, including
        // its clear end. Flat blends preserve the incoming alpha instead.
        if ramp.is_some() && original[3] > 0.0039 && original[3] < 0.996 {
            original = rgba(straight(original), 1.);
        }
        let mut current = original;
        if ramp.is_none_or(|weight| weight > 0.001) {
            for layer in &self.layers[..self.count] {
                current = self.compose(layer, current);
            }
            if let Some(weight) = ramp {
                current = from_fn(|i| mix(original[i], current[i], weight));
            }
        }
        let [r, g, b, a] = current.map(|v| (v * 255.).round() as u8);
        Color32::from_rgba_premultiplied(r, g, b, a)
    }

    fn compose(&self, layer: &Layer, dst: Rgba) -> Rgba {
        use BlurBlendMode::*;
        let src = layer.color;
        let (sa, da) = (src[3], dst[3]);
        let alpha = sa + (1. - sa) * da;
        let weighted = |x: f32, y: f32| from_fn(|i| src[i] * x + dst[i] * y);
        match layer.mode {
            Clear => [0.; 4],
            Src => src,
            Dst | MiLuminance => dst,
            SrcOver => weighted(1., 1. - sa),
            DstOver => weighted(1. - da, 1.),
            SrcIn => src.map(|v| v * da),
            DstIn => dst.map(|v| v * sa),
            SrcOut => src.map(|v| v * (1. - da)),
            DstOut => dst.map(|v| v * (1. - sa)),
            SrcAtop => weighted(da, 1. - sa),
            DstAtop => weighted(1. - da, sa),
            Xor => weighted(1. - da, 1. - sa),
            Plus => from_fn(|i| (src[i] + dst[i]).min(1.)),
            Modulate => from_fn(|i| src[i] * dst[i]),
            Screen => from_fn(|i| src[i] + (1. - src[i]) * dst[i]),
            SoftLight if da == 0. => src,
            SoftLight => rgba(from_fn(|i| soft_light(src[i], sa, dst[i], da)), alpha),
            Hue | Saturation | Color | Luminosity => {
                let s = from_fn(|i| src[i] * da);
                let d = from_fn(|i| dst[i] * sa);
                let (hue_sat, lum) = match layer.mode {
                    Hue => (set_saturation(s, d), d),
                    Saturation => (set_saturation(d, s), d),
                    Color => (s, d),
                    _ => (d, s),
                };
                let rgb = set_luminance(hue_sat, luminance(lum), sa * da);
                rgba(from_fn(|i| rgb[i] + dst[i] - d[i] + src[i] - s[i]), alpha)
            }
            // The two extended plus modes use source-over coverage. Their
            // RGB expressions already include the final premultiplication.
            PlusDarker | PlusLighter => {
                if alpha == 0. {
                    return [0.; 4];
                }
                let rgb = from_fn(|i| {
                    if layer.mode == PlusLighter {
                        (src[i] + dst[i]).min(1.)
                    } else {
                        (1. - ((1. - dst[i]) * da + (1. - src[i]) * sa)).max(0.)
                    }
                });
                rgba(rgb, alpha)
            }
            LinearLight
            | LinearLightWithGreyscale
            | MiDifference
            | LabLightenWithGreyscale
            | LabDarkenWithGreyscale
            | Lab
            | LinearLightLab
            | MiColorDodge
            | MiColorBurn
            | AlphaBlend
            | MiSaturation
            | MiBrightness => self.extended(layer, dst),
            mode => {
                let rgb = from_fn(|i| {
                    let (s, d) = (src[i], dst[i]);
                    let overlap = match mode {
                        Overlay => overlay(s, sa, d, da),
                        HardLight => overlay(d, da, s, sa),
                        Darken => (s * da).min(d * sa),
                        Lighten => (s * da).max(d * sa),
                        ColorDodge if (sa - s).abs() < MIN_NORMAL_HALF => da * sa,
                        ColorDodge => sa * da.min(d * sa / (sa - s + EPSILON)),
                        ColorBurn if s.abs() < MIN_NORMAL_HALF => 0.,
                        ColorBurn => sa * (da - da.min((da - d) * sa / (s + EPSILON))),
                        Difference => (s * da - d * sa).abs(),
                        Exclusion => s * da + d * sa - 2. * s * d,
                        Multiply => s * d,
                        _ => unreachable!(),
                    };
                    overlap + d * (1. - sa) + s * (1. - da)
                });
                rgba(rgb, alpha)
            }
        }
    }

    fn extended(&self, layer: &Layer, dst: Rgba) -> Rgba {
        use BlurBlendMode::*;
        let (src, bg) = (layer.source, straight(dst));
        let (amount, mut alpha) = (layer.color[3], dst[3]);
        let result = match layer.mode {
            LinearLight => from_fn(|i| linear_light(bg[i], src[i])),
            LinearLightWithGreyscale => {
                let gray = luminance(bg);
                from_fn(|i| mix(bg[i], linear_light(bg[i], src[i]), gray))
            }
            MiDifference => from_fn(|i| (bg[i] - src[i]).abs()),
            LabLightenWithGreyscale | LabDarkenWithGreyscale | Lab => {
                let mut lab = rgb_to_lab(bg);
                lab[0] = match layer.mode {
                    LabLightenWithGreyscale => lab[0] + 40. * luminance(bg) * (100. - lab[0]) / 55.,
                    LabDarkenWithGreyscale => (1. - luminance(bg) / 3.) * lab[0],
                    _ => (src[1] - src[0]) * lab[0] + 100. * src[0],
                };
                lab_to_rgb(lab)
            }
            LinearLightLab => {
                alpha = mix(alpha, 1., amount);
                let lab = normalized_lab(bg);
                let [l, a, b]: Rgb = from_fn(|i| linear_light(lab[i], src[i]));
                lab_to_rgb([100. * l, 255. * a - 128., 255. * b - 128.])
            }
            MiColorDodge => from_fn(|i| {
                if src[i] == 1. {
                    1.
                } else {
                    (bg[i] / (1. - src[i])).min(1.)
                }
            }),
            MiColorBurn => from_fn(|i| {
                if src[i] == 0. {
                    0.
                } else {
                    (1. - (1. - bg[i]) / src[i]).max(0.)
                }
            }),
            AlphaBlend => {
                let mask = (1. - amount) * (1. - bg[0]) + bg[0];
                return rgba(
                    from_fn(|i| mix(bg[i], src[i], amount) * mask * alpha),
                    alpha,
                );
            }
            MiSaturation => {
                let lum = 0.2125 * bg[0] + 0.7153 * bg[1] + 0.0721 * bg[2];
                bg.map(|c| mix(lum, c, self.saturation))
            }
            MiBrightness => bg.map(|c| c + self.brightness * alpha),
            _ => unreachable!(),
        };
        rgba(from_fn(|i| mix(bg[i], result[i], amount) * alpha), alpha)
    }
}

const MIN_NORMAL_HALF: f32 = 1. / 16384.;
const EPSILON: f32 = 1e-8;

fn rgba([r, g, b]: Rgb, alpha: f32) -> Rgba {
    [r, g, b, alpha]
}

fn straight([r, g, b, a]: Rgba) -> Rgb {
    if a > 0.0001 {
        [r / a, g / a, b / a]
    } else {
        [0.; 3]
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + t * (b - a)
}

fn linear_light(base: f32, blend: f32) -> f32 {
    // Earlier brightness, saturation or plus modes can put the straight
    // backdrop outside [0, 1]. Burn and dodge each bound just one side.
    if blend < 0.5 {
        (base + 2. * blend - 1.).max(0.)
    } else {
        (base + 2. * (blend - 0.5)).min(1.)
    }
}

fn overlay(s: f32, sa: f32, d: f32, da: f32) -> f32 {
    if 2. * d <= da {
        2. * s * d
    } else {
        sa * da - 2. * (da - d) * (sa - s)
    }
}

// Shaders.kt guards the *premultiplied* denominator. Factoring this into
// a straight-color curve loses the guard when earlier masks make da tiny.
fn soft_light(s: f32, sa: f32, d: f32, da: f32) -> f32 {
    let delta = sa - 2. * s;
    if delta >= 0. {
        d * d * delta / (da + EPSILON) + (1. - da) * s + d * (1. - delta)
    } else if 4. * d <= da {
        let da2 = da * da;
        let d2 = d * d;
        let numerator = da2 * (s - d * (3. * delta - 1.)) + 12. * da * d2 * delta
            - 16. * d2 * d * delta
            - da2 * da * s;
        numerator / (da2 + EPSILON)
    } else {
        d * (1. + delta) + s - (da * d).sqrt() * delta - da * s
    }
}

fn luminance([r, g, b]: Rgb) -> f32 {
    0.3 * r + 0.59 * g + 0.11 * b
}

fn range([r, g, b]: Rgb) -> (f32, f32) {
    (r.min(g).min(b), r.max(g).max(b))
}

fn set_saturation(hue: Rgb, reference: Rgb) -> Rgb {
    let (lo, hi) = range(hue);
    let (min, max) = range(reference);
    if hi > lo {
        hue.map(|v| (v - lo) * (max - min) / (hi - lo))
    } else {
        [0.; 3]
    }
}

fn set_luminance(hue: Rgb, lum: f32, alpha: f32) -> Rgb {
    let delta = lum - luminance(hue);
    let mut rgb = hue.map(|v| v + delta);
    let (lo, hi) = range(rgb);
    if lo < 0. && lum != lo {
        rgb = rgb.map(|v| lum + (v - lum) * lum / (lum - lo + MIN_NORMAL_HALF + EPSILON));
    }
    if hi > alpha && hi != lum {
        rgb = rgb.map(|v| lum + (v - lum) * (alpha - lum) / (hi - lum + MIN_NORMAL_HALF + EPSILON));
    }
    rgb
}

// Miuix uses the rounded D65 matrices below, including for the Lab lightness
// helpers. Keep these operations in float through the inverse sRGB transfer.
fn rgb_to_lab(rgb: Rgb) -> Rgb {
    let [r, g, b] = rgb.map(|v| {
        if v > 0.04045 {
            ((v + 0.055) / 1.055).powf(2.4)
        } else {
            v / 12.92
        }
    });
    let [x, y, z] = [
        (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047,
        0.2126 * r + 0.7152 * g + 0.0722 * b,
        (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883,
    ]
    .map(|v| {
        if v > 0.008856 {
            v.cbrt()
        } else {
            7.787 * v + 16. / 116.
        }
    });
    [116. * y - 16., 500. * (x - y), 200. * (y - z)]
}

fn normalized_lab(rgb: Rgb) -> Rgb {
    let [l, a, b] = rgb_to_lab(rgb);
    [l / 100., (a + 128.) / 255., (b + 128.) / 255.]
}

fn lab_to_rgb([l, a, b]: Rgb) -> Rgb {
    let y = (l + 16.) / 116.;
    let [x, y, z] = [y + a / 500., y, y - b / 200.].map(|v| {
        let cube = v * v * v;
        if cube > 0.008856 {
            cube
        } else {
            (v - 16. / 116.) / 7.787
        }
    });
    let (x, z) = (x * 0.95047, z * 1.08883);
    [
        3.2406 * x - 1.5372 * y - 0.4986 * z,
        -0.9689 * x + 1.8758 * y + 0.0415 * z,
        0.0557 * x - 0.2040 * y + 1.0570 * z,
    ]
    .map(|v| {
        let encoded = if v > 0.0031308 {
            1.055 * v.powf(1. / 2.4) - 0.055
        } else {
            12.92 * v
        };
        encoded.clamp(0., 1.)
    })
}
