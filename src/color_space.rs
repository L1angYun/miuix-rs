// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 Miuix color-space types and transforms.

//! Miuix color-space conversions with straight alpha in `0.0..=1.0`.
//!
//! Public hue values use degrees, saturation and value use percentages.
//! Miuix applies its OkLab matrix directly to sRGB components, while
//! OkHSV additionally applies the sRGB transfer functions.

use egui::Color32;

fn unit(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

fn degrees(h: f32) -> f32 {
    h.rem_euclid(360.0) % 360.0
}

fn direction(h: f32) -> (f64, f64) {
    let (sin, cos) = f64::from(degrees(h)).to_radians().sin_cos();
    (cos, sin)
}

macro_rules! color_space {
    ($name:ident($x:ident, $y:ident, $z:ident), $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $name {
            pub $x: f32,
            pub $y: f32,
            pub $z: f32,
            /// Straight alpha, from transparent to opaque.
            pub alpha: f32,
        }

        impl $name {
            /// Creates an opaque color.
            pub const fn new($x: f32, $y: f32, $z: f32) -> Self {
                Self {
                    $x,
                    $y,
                    $z,
                    alpha: 1.0,
                }
            }

            pub fn with_alpha(mut self, alpha: f32) -> Self {
                self.alpha = unit(alpha);
                self
            }

            pub fn from_color(color: Color32) -> Self {
                Rgb::unpack(color).into()
            }

            pub fn to_color(self) -> Color32 {
                Rgb::from(self).pack()
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new(0.0, 0.0, 0.0)
            }
        }

        impl From<Color32> for $name {
            fn from(color: Color32) -> Self {
                Self::from_color(color)
            }
        }

        impl From<$name> for Color32 {
            fn from(color: $name) -> Self {
                color.to_color()
            }
        }
    };
}

color_space!(Rgb(r, g, b), "Straight sRGB components in `0..=1`.");
color_space!(
    Hsv(h, s, v),
    "HSV with hue in degrees and saturation/value in `0..=100`."
);
color_space!(
    OkHsv(h, s, v),
    "Perceptual HSV with hue in degrees and saturation/value in `0..=100`."
);
color_space!(
    OkLab(l, a, b),
    "Lightness in `0..=100` and signed axes in `-100..=100`, scaled to ±0.4."
);
color_space!(
    OkLch(l, c, h),
    "Lightness and chroma in `0..=100`, with hue in degrees. Full chroma is 0.4."
);

impl Rgb {
    pub fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        Self::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
    }

    fn unpack(color: Color32) -> Self {
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        Self::from_rgb8(r, g, b).with_alpha(a as f32 / 255.0)
    }

    fn pack(self) -> Color32 {
        let byte = |x| (unit(x) * 255.0).round() as u8;
        Color32::from_rgba_unmultiplied(byte(self.r), byte(self.g), byte(self.b), byte(self.alpha))
    }

    fn channels(self) -> [f64; 3] {
        [self.r, self.g, self.b].map(|x| f64::from(unit(x)))
    }

    fn from_channels(rgb: [f64; 3], alpha: f32) -> Self {
        let [r, g, b] = rgb.map(|x| unit(x as f32));
        Self::new(r, g, b).with_alpha(alpha)
    }
}

impl From<Rgb> for Hsv {
    fn from(rgb: Rgb) -> Self {
        let [r, g, b] = rgb.channels();
        let v = r.max(g).max(b);
        let d = v - r.min(g).min(b);
        let h = if d == 0.0 {
            0.0
        } else if v == r {
            (g - b) / d
        } else if v == g {
            2.0 + (b - r) / d
        } else {
            4.0 + (r - g) / d
        };
        let s = if v > 0.0 { d / v } else { 0.0 };
        Self::new(
            degrees((60.0 * h) as f32),
            (100.0 * s) as f32,
            (100.0 * v) as f32,
        )
        .with_alpha(rgb.alpha)
    }
}

impl From<Hsv> for Rgb {
    fn from(hsv: Hsv) -> Self {
        let h = degrees(hsv.h) / 60.0;
        let s = unit(hsv.s / 100.0);
        let v = unit(hsv.v / 100.0);
        let channel = |offset: f32| {
            let k = (offset + h) % 6.0;
            v * (1.0 - s * unit(k.min(4.0 - k)))
        };
        Self::new(channel(5.0), channel(3.0), channel(1.0)).with_alpha(hsv.alpha)
    }
}

fn rgb_to_lab([r, g, b]: [f64; 3]) -> [f64; 3] {
    if r == g && g == b {
        return [r.cbrt(), 0.0, 0.0];
    }
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

const LMS_TO_RGB: [[f64; 3]; 3] = [
    [4.0767416621, -3.3077115913, 0.2309699292],
    [-1.2684380046, 2.6097574011, -0.3413193965],
    [-0.0041960863, -0.7034186147, 1.7076147010],
];

fn lms_direction(a: f64, b: f64) -> [f64; 3] {
    [
        0.3963377774 * a + 0.2158037573 * b,
        -0.1055613458 * a - 0.0638541728 * b,
        -0.0894841775 * a - 1.2914855480 * b,
    ]
}

// Keep intermediate RGB unbounded for the OkHSV gamut calculations.
fn lab_to_rgb(lightness: f64, a: f64, b: f64) -> [f64; 3] {
    let [l, m, s] = lms_direction(a, b).map(|x| (lightness + x).powi(3));
    LMS_TO_RGB.map(|[x, y, z]| x * l + y * m + z * s)
}

impl From<Rgb> for OkLab {
    fn from(rgb: Rgb) -> Self {
        let [l, a, b] = rgb_to_lab(rgb.channels());
        Self::new((l * 100.0) as f32, (a * 250.0) as f32, (b * 250.0) as f32).with_alpha(rgb.alpha)
    }
}

impl From<OkLab> for Rgb {
    fn from(lab: OkLab) -> Self {
        let l = f64::from(unit(lab.l / 100.0));
        let axis = |x: f32| f64::from(x.clamp(-100.0, 100.0)) / 250.0;
        Self::from_channels(lab_to_rgb(l, axis(lab.a), axis(lab.b)), lab.alpha)
    }
}

impl OkLch {
    /// Clamps lightness and chroma and wraps hue into `[0, 360)`.
    pub fn normalized(self) -> Self {
        Self::new(
            self.l.clamp(0.0, 100.0),
            self.c.clamp(0.0, 100.0),
            degrees(self.h),
        )
        .with_alpha(self.alpha)
    }
}

impl From<OkLab> for OkLch {
    fn from(lab: OkLab) -> Self {
        let c = lab.a.hypot(lab.b);
        let h = if c == 0.0 {
            0.0
        } else {
            degrees(lab.b.atan2(lab.a).to_degrees())
        };
        Self::new(lab.l, c, h).with_alpha(lab.alpha)
    }
}

impl From<OkLch> for OkLab {
    fn from(lch: OkLch) -> Self {
        let (a, b) = direction(lch.h);
        Self::new(lch.l, lch.c * a as f32, lch.c * b as f32).with_alpha(lch.alpha)
    }
}

impl From<Rgb> for OkLch {
    fn from(rgb: Rgb) -> Self {
        Self::from(OkLab::from(rgb)).normalized()
    }
}

impl From<OkLch> for Rgb {
    fn from(lch: OkLch) -> Self {
        Self::from(OkLab::from(lch.normalized()))
    }
}

fn linearize(x: f64) -> f64 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(x: f64) -> f64 {
    if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

const K1: f64 = 0.206;
const K2: f64 = 0.03;
const K3: f64 = (1.0 + K1) / (1.0 + K2);
const S0: f64 = 0.5;

fn toe(x: f64) -> f64 {
    let y = K3 * x - K1;
    0.5 * (y + (y * y + 4.0 * K2 * K3 * x).sqrt())
}

fn toe_inv(x: f64) -> f64 {
    x * (x + K1) / (K3 * (x + K2))
}

fn scale_l(l: f64, c: f64, a: f64, b: f64) -> f64 {
    let [r, g, blue] = lab_to_rgb(l, c * a, c * b);
    r.max(g).max(blue).recip().cbrt()
}

// Estimate the limiting channel, then refine saturation with Halley's method.
fn gamut(a: f64, b: f64) -> (f64, f64) {
    let (channel, [k0, k1, k2, k3, k4]) = if -1.88170328 * a - 0.80936493 * b > 1.0 {
        (
            0,
            [1.19086277, 1.76576728, 0.59662641, 0.75515197, 0.56771245],
        )
    } else if 1.81444104 * a - 1.19445276 * b > 1.0 {
        (
            1,
            [0.73956515, -0.45954404, 0.08285427, 0.1254107, 0.14503204],
        )
    } else {
        (
            2,
            [1.35733652, -0.00915799, -1.1513021, -0.50559606, 0.00692167],
        )
    };
    let mut s = k0 + k1 * a + k2 * b + k3 * a * a + k4 * a * b;
    let direction = lms_direction(a, b);
    // A single step can underestimate the cusp near blue. Our bounded
    // percent representation would then clip valid input saturations to 100.
    for _ in 0..3 {
        let (mut f, mut df, mut ddf) = (0.0, 0.0, 0.0);
        for (w, k) in LMS_TO_RGB[channel].into_iter().zip(direction) {
            let x = 1.0 + s * k;
            f += w * x.powi(3);
            df += 3.0 * w * k * x * x;
            ddf += 6.0 * w * k * k * x;
        }
        if f.abs() < 1e-12 {
            break;
        }
        s -= f * df / (df * df - 0.5 * f * ddf);
    }
    let l = scale_l(1.0, s, a, b);
    (l * s / (1.0 - l), 1.0 - S0 / s)
}

fn value_scale(lv: f64, cv: f64, a: f64, b: f64) -> f64 {
    let l = toe_inv(lv);
    scale_l(l, cv * l / lv, a, b)
}

impl OkHsv {
    /// Creates a color using the upstream transform's normalized units.
    pub fn from_normalized(h: f32, s: f32, v: f32) -> Self {
        Self::new(h * 360.0, s * 100.0, v * 100.0)
    }

    /// Returns hue in turns and saturation/value in `0..=1`.
    pub fn to_normalized(self) -> [f32; 3] {
        [
            degrees(self.h) / 360.0,
            unit(self.s / 100.0),
            unit(self.v / 100.0),
        ]
    }
}

impl From<Rgb> for OkHsv {
    fn from(rgb: Rgb) -> Self {
        let [l, x, y] = rgb_to_lab(rgb.channels().map(linearize));
        let c = x.hypot(y);
        if c == 0.0 {
            return Self::new(0.0, 0.0, (100.0 * toe(l)) as f32).with_alpha(rgb.alpha);
        }
        // Transforms.srgbToOkhsv uses the unrounded OkLab direction. Wrap
        // before narrowing the angle: rounding twice at the blue primary can
        // select the red-channel cusp instead of the green one on decoding.
        let (a, b) = (x / c, y / c);
        let h = y.atan2(x).to_degrees().rem_euclid(360.0) as f32 % 360.0;
        let (t_max, k) = gamut(a, b);
        let t = t_max / (c + l * t_max);
        let (lv, cv) = (t * l, t * c);
        let v = toe(l / value_scale(lv, cv, a, b)) / lv;
        let s = (S0 + t_max) * cv / (t_max * (S0 + k * cv));
        Self::new(h, 100.0 * unit(s as f32), 100.0 * unit(v as f32)).with_alpha(rgb.alpha)
    }
}

impl From<OkHsv> for Rgb {
    fn from(hsv: OkHsv) -> Self {
        let s = f64::from(unit(hsv.s / 100.0));
        let v = f64::from(unit(hsv.v / 100.0));
        if s == 0.0 || v == 0.0 {
            let gray = encode(toe_inv(v).powi(3));
            return Self::from_channels([gray; 3], hsv.alpha);
        }
        let (a, b) = direction(hsv.h);
        let (t_max, k) = gamut(a, b);
        let d = S0 + t_max - t_max * k * s;
        let lv = 1.0 - s * S0 / d;
        let cv = s * t_max * S0 / d;
        let l = toe_inv(v * lv) * value_scale(lv, cv, a, b);
        let c = l * cv / lv;
        Self::from_channels(lab_to_rgb(l, c * a, c * b).map(encode), hsv.alpha)
    }
}

/// Samples the HSV hue wheel at ten-degree intervals.
pub fn generate_hsv_hue_colors() -> [Color32; 36] {
    std::array::from_fn(|i| Hsv::new(i as f32 * 10.0, 100.0, 100.0).to_color())
}

/// Samples the perceptual HSV hue wheel at ten-degree intervals.
pub fn generate_ok_hsv_hue_colors() -> [Color32; 36] {
    std::array::from_fn(|i| OkHsv::new(i as f32 * 10.0, 100.0, 100.0).to_color())
}

/// Samples OkLCH hues using normalized lightness and chroma proportions.
pub fn generate_ok_lch_hue_colors(l: f32, c: f32, steps: usize) -> Vec<Color32> {
    (0..steps)
        .map(|i| {
            OkLch::new(
                unit(l) * 100.0,
                unit(c) * 100.0,
                i as f32 * 360.0 / steps as f32,
            )
            .to_color()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(color: Color32) {
        for result in [
            Rgb::from(color).to_color(),
            Hsv::from(color).to_color(),
            OkHsv::from(color).to_color(),
            OkLab::from(color).to_color(),
            OkLch::from(color).to_color(),
        ] {
            assert_eq!(result.a(), color.a());
            for (actual, expected) in result.to_array().into_iter().zip(color.to_array()) {
                assert!(actual.abs_diff(expected) <= 1, "{color:?} -> {result:?}");
            }
        }
    }

    #[test]
    fn primary_and_translucent_round_trips() {
        for color in [
            Color32::RED,
            Color32::from_rgb(0, 255, 0),
            Color32::BLUE,
            Color32::from_rgb(37, 128, 219),
            Color32::from_rgba_unmultiplied(193, 71, 142, 127),
            Color32::TRANSPARENT,
        ] {
            round_trip(color);
        }
    }

    #[test]
    fn ok_hsv_preserves_saturated_blues_and_their_neighbors() {
        // The limiting RGB channel changes close to the blue primary.
        for blue in [16, 64, 128, 192, 255] {
            for green in 0..=blue / 2 {
                for red in [0, 1, 5] {
                    let color = Color32::from_rgb(red, green, blue);
                    let hsv = OkHsv::from(color);
                    let [h, s, v] = hsv.to_normalized();
                    for result in [hsv.to_color(), OkHsv::from_normalized(h, s, v).to_color()] {
                        for (actual, expected) in
                            result.to_array().into_iter().zip(color.to_array())
                        {
                            assert!(
                                actual.abs_diff(expected) <= 1,
                                "{color:?} -> {hsv:?} -> {result:?}"
                            );
                        }
                    }
                }
            }
        }
        round_trip(Color32::from_rgba_unmultiplied(0, 0, 255, 127));
        round_trip(Color32::from_rgba_unmultiplied(1, 61, 255, 191));
    }

    // OkHsvTransformsTest checks exact packed bytes, including the normalized
    // channel representation used by OkHsvColorPicker.
    fn exact_ok_hsv_round_trip(color: Color32) -> OkHsv {
        let hsv = OkHsv::from(color);
        assert!(
            [hsv.h, hsv.s, hsv.v].into_iter().all(f32::is_finite),
            "{color:?} -> {hsv:?}"
        );
        assert_eq!(hsv.to_color(), color, "{hsv:?}");
        let [h, s, v] = hsv.to_normalized();
        assert_eq!(OkHsv::from_normalized(h, s, v).to_color(), color, "{hsv:?}");
        hsv
    }

    #[test]
    fn all_grays_are_achromatic_and_finite() {
        for gray in 0..=255 {
            let color = Color32::from_gray(gray);
            let hsv = exact_ok_hsv_round_trip(color);
            assert_eq!((hsv.h, hsv.s), (0.0, 0.0));
            assert!((0.0..=100.0).contains(&hsv.v));
            assert_eq!(OkLch::from(color).c, 0.0);
            round_trip(color);
        }
    }

    #[test]
    fn ok_hsv_preserves_blue_and_near_gray_exactly() {
        for color in [
            Color32::from_rgb(0x34, 0x82, 0xff),
            Color32::from_rgb(0xeb, 0xea, 0xea),
        ] {
            assert!(exact_ok_hsv_round_trip(color).s > 0.0);
        }
    }

    #[test]
    fn ok_hsv_zero_value_is_black_before_byte_conversion() {
        for saturation in [0.0, 0.5, 1.0] {
            let hsv = OkHsv::from_normalized(0.3, saturation, 0.0).with_alpha(0.4);
            assert_eq!(
                Rgb::from(hsv),
                Rgb::new(0.0, 0.0, 0.0).with_alpha(0.4),
                "{hsv:?}"
            );
        }
    }

    #[test]
    fn reference_values_and_hue_wrapping() {
        let red = OkLab::from(Color32::RED);
        assert!((red.l - 62.7955).abs() < 0.001);
        assert!((red.a - 56.2158).abs() < 0.001);
        assert!((red.b - 31.4616).abs() < 0.001);
        assert_eq!(Hsv::new(-120.0, 100.0, 100.0).to_color(), Color32::BLUE);
        assert_eq!(
            OkLab::new(50.0, 0.0, 0.0).to_color(),
            Color32::from_gray(32)
        );
        assert_eq!(OkHsv::new(90.0, 100.0, 0.0).to_color(), Color32::BLACK);
    }

    #[test]
    fn out_of_gamut_colors_clip_and_preserve_alpha() {
        let lab = OkLab::new(50.0, 100.0, 100.0).with_alpha(0.5);
        assert_eq!(
            lab.to_color(),
            Color32::from_rgba_unmultiplied(255, 0, 0, 128)
        );
        let lch = OkLch::new(50.0, 150.0, -330.0).with_alpha(0.5);
        assert_eq!(
            lch.normalized(),
            OkLch::new(50.0, 100.0, 30.0).with_alpha(0.5)
        );
        let rgb = Rgb::from(lch);
        assert!(
            [rgb.r, rgb.g, rgb.b]
                .iter()
                .all(|x| (0.0..=1.0).contains(x))
        );
        assert_eq!(rgb.alpha, 0.5);
        round_trip(rgb.to_color());
    }
}
