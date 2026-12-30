// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassColorBlend.kt and GlassColorBlendTest.kt (Apache-2.0).

use super::{
    ColorPass, GlassColorBlendMode::*, GlassMaterial, GlassMaterialLayer as Layer, map_rgb,
    set_luminosity,
};
use crate::glass_effect::{GlassMaterialRequest, GlassShape, dither};
use egui::{Color32, ColorImage, Pos2, Rect, vec2};

// Independent reference for LIGHT_STEPS and DARK_STEPS. Keep the algebraic
// folds here so the CPU path can use one implementation for all materials.
fn folded(
    mut rgb: [f32; 3],
    dark: bool,
    popup: bool,
    mask: bool,
    tint: Option<u32>,
    alpha: f32,
) -> [f32; 3] {
    if mask {
        rgb = rgb.map(|v| {
            let d = v.clamp(0., 1.);
            if dark {
                let burn = 1. - ((1. - d) / 0.0001).min(1.);
                (d + (burn - d) * (117. / 255.)) * (173. / 255.)
            } else {
                (d + 0.19058824 * d.min(1. - d)) * (76. / 255.) + 179. / 255.
            }
        });
    }
    let subtract = if dark { 26. } else { 5. };
    rgb = rgb.map(|v| (v - subtract / 255. * alpha).clamp(0., 1.));
    if dark {
        let target = if popup { 108. } else { 86. };
        let lum = set_luminosity(rgb, target / 255.);
        let weight = if popup { 0.6 } else { 0.4 };
        for (v, l) in rgb.iter_mut().zip(lum) {
            *v = (*v + (l - *v) * (weight * alpha)).clamp(0., 1.);
        }
    } else {
        rgb = rgb.map(|d| {
            let dd = if !mask && d <= 0.25 {
                ((16. * d - 12.) * d + 4.) * d
            } else {
                d.sqrt()
            };
            d + (dd - d) * (0.6 * alpha)
        });
    }
    if let Some(argb) = tint {
        let [a, r, g, b] = argb.to_be_bytes().map(|x| f32::from(x) / 255.);
        for (v, s) in rgb.iter_mut().zip([r, g, b]) {
            *v += (s - *v) * (a * alpha);
        }
        rgb
    } else if dark {
        let s = if popup { 6. } else { 63. };
        rgb.map(|d| {
            let contrast = if popup { d * (1. - d) } else { d.min(1. - d) };
            d - (0.6 * alpha) * (1. - 2. * s / 255.) * contrast
        })
    } else {
        let weight = if popup { 0.6 } else { 0.4 };
        rgb.map(|d| d + (1. - d) * (weight * alpha))
    }
}

#[test]
fn folded_glass_matches_fading_presets_with_both_tints_and_dither() {
    let samples = [
        Color32::BLACK,
        Color32::RED,
        Color32::from_gray(68),
        Color32::from_gray(69),
        Color32::from_rgba_premultiplied(0, 64, 64, 64),
        Color32::from_rgb(254, 63, 177),
        Color32::WHITE,
        Color32::WHITE,
        Color32::TRANSPARENT,
    ];
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(samples.len() as f32, 1.));
    for (dark, popup, mask) in [
        (false, false, false),
        (false, false, true),
        (false, true, false),
        (false, true, true),
        (true, false, false),
        (true, false, true),
        (true, true, false),
    ] {
        let underlay = mask.then(|| GlassMaterial::action_bar_mask(dark));
        for tint in [Some(0x99a193db), Some(0xeb1875ff), None] {
            let mut material = if popup {
                GlassMaterial::dialog_glass(dark)
            } else {
                GlassMaterial::pured_thin_glass(dark)
            };
            if let Some(argb) = tint {
                material.layers[2] = Some(Layer::from_argb(argb, SrcOver));
            }
            if let Some(mask) = underlay {
                material = material.with_underlay_blur(mask);
            }
            for alpha in [0., 0.63, 1.] {
                for noise in [0., 0.004, 0.05] {
                    let panel = GlassMaterialRequest {
                        material,
                        underlay,
                        alpha,
                        noise_coefficient: noise,
                        pixels_per_point: 1.,
                        rect,
                        screen_rect: rect,
                        shape: GlassShape::RECTANGLE,
                        right_to_left: false,
                        shading: false,
                    };
                    let mut image = ColorImage::new([samples.len(), 1], samples.to_vec());
                    panel.apply_to_blurred(&mut image);
                    for (x, pixel) in samples.iter().enumerate() {
                        let expected = map_rgb(*pixel, |rgb| {
                            let rgb = folded(rgb, dark, popup, mask, tint, alpha);
                            dither(rgb, x as f32 + 0.5, 0.5, noise)
                        });
                        let actual = image[(x, 0)];
                        assert_eq!(actual.a(), expected.a());
                        assert!(
                            (0..3).all(|c| actual[c].abs_diff(expected[c]) <= 1),
                            "{panel:?}, pixel={pixel:?}, actual={actual:?}, expected={expected:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn every_stack_depth_keeps_the_underlay_at_full_strength() {
    fn stack(n: usize, layer: Layer) -> GlassMaterial {
        // Style-only requests use a transparent placeholder for no surface.
        match n {
            0 => GlassMaterial::new(0., Layer::from_argb(0, SrcOver)),
            1 => GlassMaterial::new(0., layer),
            _ => GlassMaterial::new(0., layer).with_overlays(layer, (n == 3).then_some(layer)),
        }
    }
    let red = Layer::from_argb(0x40ff0000, PlusLighter);
    let green = Layer::from_argb(0xff00ff00, SrcOver);
    for bottom in 0..=3 {
        for top in (0..=3).rev() {
            let underlay = (bottom > 0).then(|| stack(bottom, red));
            let pass = ColorPass::new(underlay, stack(top, green), 0.5);
            assert_eq!(pass.is_empty(), bottom + top == 0);
            let transmission = 1. / (1_u32 << top) as f32;
            let expected = Color32::from_rgb(
                (bottom as f32 * 64. * transmission).round() as u8,
                ((1. - transmission) * 255.).round() as u8,
                0,
            );
            assert_eq!(
                map_rgb(Color32::BLACK, |rgb| pass.apply(rgb)),
                expected,
                "bottom={bottom}, top={top}"
            );
        }
    }
}

#[test]
fn switching_masks_keeps_custom_first_layer_and_resets_the_underlay() {
    let transparent = Layer::from_argb(0, SrcOver);
    for dark in [false, true] {
        let mut custom = GlassMaterial::pured_thin_glass(dark);
        custom.layers[0] = Some(Layer::from_argb(0x782367ab, PlusDarker));
        let mask = GlassMaterial::action_bar_mask(dark);
        let rgb = [0.5, 0.8, 0.3];
        let unmasked = custom.blend_rgb(rgb, 0.63);
        for underlay in [None, Some(mask), None] {
            let actual = ColorPass::new(underlay, custom, 0.63).apply(rgb);
            let mut reference = underlay.unwrap_or(GlassMaterial::new(0., transparent));
            if underlay.is_some() {
                reference.layers[2] = Some(transparent);
                assert_ne!(actual, unmasked);
            } else {
                assert_eq!(actual, unmasked);
            }
            assert_eq!(actual, custom.blend_rgb(reference.blend_rgb(rgb, 1.), 0.63));
        }
    }
}
