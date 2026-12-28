// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Reference values from GlassDefaults.kt and GlassStyles.kt (Apache-2.0).

use super::*;

#[test]
fn default_and_theme_selection_preserve_the_authored_optics() {
    let light = GlassDefaults::style(false);
    let dark = GlassDefaults::style(true);
    assert_eq!(GlassStyle::default(), GlassDefaults::STYLE);
    assert_eq!(GlassDefaults::STYLE, light);
    assert_eq!(light, GlassStyles::COMMON_MEDIUM_REGULAR_LOW_LIGHT);
    assert_eq!(dark, GlassStyles::COMMON_MEDIUM_REGULAR_DARK);
    // Compose's sRGB constructor rounds 0.9 * 255 to 230.
    assert_eq!(light.inner.tint, Color32::from_gray(230));
    assert_eq!(dark.inner.tint, Color32::from_gray(15));
    assert_eq!(light.blend.saturation, 2.0);
    assert_eq!(dark.blend.saturation, 3.0);
    assert_eq!(light.light.opposite_intensity, 0.8);
    assert_eq!(dark.light.opposite_intensity, 1.6);
    assert_eq!(light.blur, dark.blur);
    assert_eq!(light.blur.small / GlassDefaults::SOURCE_DENSITY, 12.0);
    assert_eq!(dark.edge.width / GlassDefaults::SOURCE_DENSITY, 20.0);
}

#[test]
fn custom_theme_pair_is_const_and_preserves_independent_copies() {
    const LIGHT: GlassStyle = GlassStyles::TINT_PURPLE;
    const DARK: GlassStyle = GlassStyles::TINT_BLACK_HEAVY;
    const SELECTED: GlassStyle = GlassStyles::for_theme(true, LIGHT, DARK);
    assert_eq!(SELECTED, DARK);
    assert_eq!(GlassStyles::for_theme(false, LIGHT, DARK), LIGHT);
    assert_eq!(LIGHT.inner.tint, Color32::from_rgb(112, 94, 255));
    let mut style = SELECTED;
    style.edge.reflect_offset = LIGHT.edge.reflect_offset;
    assert_eq!(style.edge.reflect_offset, 600.0);
    assert_eq!(SELECTED.edge.reflect_offset, 1000.0);
}

#[test]
fn motion_tints_retain_distinct_blurs_and_strengths_above_one() {
    let normal = GlassStyles::TINT_BLUE_NORMAL;
    let motion = GlassStyles::TINT_BLUE_MOTION;
    assert_eq!(normal.inner.tint, Color32::from_rgb(51, 130, 255));
    assert_eq!(normal.inner.tint, motion.inner.tint);
    assert_eq!(normal.inner.tint_strength, 1.5);
    assert_eq!(motion.inner.tint_strength, 1.0);
    assert_eq!(
        normal.blur,
        GlassBlur {
            small: 30.0,
            big: 500.0
        }
    );
    assert_eq!(
        motion.blur,
        GlassBlur {
            small: 120.0,
            big: 120.0
        }
    );
    assert_eq!(normal.refract.ior, 1.5);
    assert_eq!(motion.refract.ior, 4.0);
    let bionic = GlassStyles::BIONIC_MEDIUM_SEMIBOLD_MOTION;
    assert_eq!(bionic.inner.tint_strength, 1.4);
    assert_eq!(bionic.light.direction_x, -0.4);
    assert_eq!(bionic.background.burn, 0.0);
}
