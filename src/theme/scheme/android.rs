// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from DynamicColors.android.kt (Apache-2.0).

use super::{Colors, ThemeColorSpec, ThemeController, ThemePaletteStyle};
use egui::{Context, Id};
use material_colors::{color::Rgb, dynamic_color::SchemePalette, hct::Hct, palette::TonalPalette};
use std::sync::{Arc, OnceLock};

/// Values decoded by the host from `theme_customization_overlay_packages`.
/// Use empty strings for missing fields in a valid JSON object.
#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidPaletteSetting<'a> {
    /// `android.theme.customization.system_palette`, RRGGBB or AARRGGBB with optional #.
    pub system_palette: &'a str,
    /// `android.theme.customization.theme_style`, e.g. `SPRITZ` or `TONAL_SPOT`.
    pub theme_style: &'a str,
}

/// Snapshot of Android's five `system_*_500` resources as straight ARGB.
/// Android 12 uses all five resources. Android 13+ can use a seed instead.
#[derive(Clone, Copy, Debug)]
pub struct AndroidPalette<'a> {
    pub api_level: u32,
    pub accent1_500: u32,
    pub accent2_500: u32,
    pub accent3_500: u32,
    pub neutral1_500: u32,
    pub neutral2_500: u32,
    /// Pass `None` for missing, inaccessible or malformed settings. An empty
    /// JSON object is valid and corresponds to `Some(Default::default())`.
    pub setting: Option<AndroidPaletteSetting<'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Resources([u32; 5]),
    Seed(u32, ThemeColorSpec, ThemePaletteStyle),
}

fn style(name: &str) -> ThemePaletteStyle {
    use ThemePaletteStyle::*;
    [
        ("VIBRANT", Vibrant),
        ("EXPRESSIVE", Expressive),
        ("SPRITZ", Neutral),
        ("NEUTRAL", Neutral),
        ("RAINBOW", Rainbow),
        ("FRUIT_SALAD", FruitSalad),
        ("MONOCHROMATIC", Monochrome),
        ("MONOCHROME", Monochrome),
        ("FIDELITY", Fidelity),
        ("CONTENT", Content),
        ("CMF", Cmf),
    ]
    .into_iter()
    .find_map(|(key, style)| name.eq_ignore_ascii_case(key).then_some(style))
    .unwrap_or(TonalSpot)
}

impl AndroidPalette<'_> {
    fn seed(self) -> Option<Source> {
        let setting = self.setting?;
        let value = setting.system_palette;
        let seed = if value.trim().is_empty() {
            self.accent1_500
        } else {
            let hex = value.strip_prefix('#').unwrap_or(value);
            if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            u32::from_str_radix(hex, 16).ok()?
        };
        let spec = if self.api_level >= 36 {
            ThemeColorSpec::Spec2025
        } else {
            ThemeColorSpec::Spec2021
        };
        Some(Source::Seed(
            seed & 0xffffff,
            spec,
            style(setting.theme_style),
        ))
    }

    fn source(self) -> Option<Source> {
        if self.api_level < 31 {
            return None;
        }
        if self.api_level >= 33
            && let Some(seed) = self.seed()
        {
            return Some(seed);
        }
        Some(Source::Resources(
            [
                self.accent1_500,
                self.accent2_500,
                self.accent3_500,
                self.neutral1_500,
                self.neutral2_500,
            ]
            .map(|c| c & 0xffffff),
        ))
    }
}

impl Source {
    fn colors(self, dark: bool) -> Colors {
        match self {
            Self::Seed(key, spec, style) => Colors::from_seed_argb(key, spec, style, dark),
            Self::Resources(values) => {
                let [primary, secondary, tertiary, neutral, variant] = values.map(|argb| {
                    let [_, r, g, b] = argb.to_be_bytes();
                    TonalPalette::from_hct(Hct::new(Rgb::new(r, g, b)))
                });
                let error = TonalPalette::from_hue_and_chroma(25., 84.);
                Colors::cached_tones(dark, |slot, tone| {
                    match slot {
                        SchemePalette::Primary => primary,
                        SchemePalette::Secondary => secondary,
                        SchemePalette::Tertiary => tertiary,
                        SchemePalette::Neutral => neutral,
                        SchemePalette::NeutralVariant => variant,
                        SchemePalette::Error => error,
                    }
                    .tone(tone)
                })
            }
        }
    }
}

struct Installed {
    source: Source,
    colors: [OnceLock<Colors>; 2],
}

fn id() -> Id {
    Id::new("miuix.android.palette")
}

impl Colors {
    /// Read the system Monet colors for one appearance. This consults the
    /// host snapshot installed by [ThemeController::set_android_palette]
    /// and falls back to [Self::platform_dynamic] on other platforms.
    pub fn platform_dynamic_in(ctx: &Context, dark: bool) -> Self {
        let Some(installed) = ctx.data(|d| d.get_temp::<Arc<Installed>>(id())) else {
            return Self::platform_dynamic(dark);
        };
        // Resolve tones outside the context lock. Replacing the source
        // retires both caches, including any outstanding computations.
        *installed.colors[dark as usize].get_or_init(|| installed.source.colors(dark))
    }
}

impl ThemeController {
    /// Supply the system palette for Monet modes without an explicit key color.
    /// Call on initial configuration and on host resource or setting changes.
    /// Returns true and requests repaint when the source changes. Passing `None`
    /// or an API level below 31 restores [Colors::platform_dynamic].
    ///
    /// The host reads the resources, parses the JSON object and owns the
    /// subscription. Reapply the controller at the start of each pass.
    /// Changes affect [Colors::platform_dynamic_in] and subsequent controller
    /// resolutions, leaving any already applied colors intact.
    ///
    /// ```
    /// use miuix::{AndroidPalette, ColorSchemeMode, ThemeController, egui};
    /// let ctx = egui::Context::default();
    /// let snapshot = AndroidPalette {
    ///     api_level: 32,
    ///     accent1_500: 0xff387ac2, accent2_500: 0xff637791, accent3_500: 0xff826d97,
    ///     neutral1_500: 0xff76777a, neutral2_500: 0xff707782, setting: None,
    /// };
    /// ThemeController::set_android_palette(&ctx, Some(snapshot));
    /// let theme = ThemeController { mode: ColorSchemeMode::MonetSystem, ..Default::default() };
    /// let _ = ctx.run(Default::default(), |ctx| { theme.apply(ctx); });
    /// ```
    pub fn set_android_palette(ctx: &Context, palette: Option<AndroidPalette<'_>>) -> bool {
        let next = palette.and_then(AndroidPalette::source);
        let changed = ctx.data_mut(|data| {
            let id = id();
            if data.get_temp::<Arc<Installed>>(id).map(|p| p.source) == next {
                return false;
            }
            if let Some(source) = next {
                data.insert_temp(
                    id,
                    Arc::new(Installed {
                        source,
                        colors: Default::default(),
                    }),
                );
            } else {
                data.remove::<Arc<Installed>>(id);
            }
            true
        });
        if changed {
            ctx.request_repaint();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ColorSchemeMode;
    use egui::Color32;

    const SYSTEM: AndroidPalette<'static> = AndroidPalette {
        api_level: 31,
        accent1_500: 0xffee0000,
        accent2_500: 0xff008800,
        accent3_500: 0xff0000ee,
        neutral1_500: 0xff6323a5,
        neutral2_500: 0xff037885,
        setting: Some(AndroidPaletteSetting {
            system_palette: "345678",
            theme_style: "vibrant",
        }),
    };

    #[test]
    fn five_independent_resources_feed_the_monet_roles() {
        let ctx = Context::default();
        assert!(ThemeController::set_android_palette(&ctx, Some(SYSTEM)));
        for dark in [false, true] {
            let theme = ThemeController {
                mode: ColorSchemeMode::MonetSystem,
                is_dark: Some(dark),
                ..Default::default()
            };
            let c = theme.resolve(&ctx);
            assert!(c.is_dynamic());
            for (role, rgb, light_tone, dark_tone) in [
                (c.primary, Rgb::new(238, 0, 0), 42, 78),
                (c.secondary_container_variant, Rgb::new(0, 136, 0), 86, 35),
                (c.tertiary_container, Rgb::new(0, 0, 238), 91, 29),
                (c.background, Rgb::new(99, 35, 165), 98, 6),
                (c.secondary, Rgb::new(3, 120, 133), 88, 32),
            ] {
                let tone = if dark { dark_tone } else { light_tone };
                let expected = TonalPalette::from_hct(Hct::new(rgb)).tone(tone);
                assert_eq!(
                    role,
                    Color32::from_rgb(expected.red, expected.green, expected.blue)
                );
            }
            let error =
                TonalPalette::from_hue_and_chroma(25., 84.).tone(if dark { 80 } else { 40 });
            assert_eq!(
                c.error,
                Color32::from_rgb(error.red, error.green, error.blue)
            );
            assert_eq!(c.slider_background.a(), if dark { 38 } else { 15 });
            assert_eq!(theme.apply(&ctx).checked, c.primary);
            assert_eq!(Colors::installed_in(&ctx), Some(c));
        }
    }

    #[test]
    fn decoded_setting_obeys_platform_gates_and_falls_back_on_bad_hex() {
        use ThemeColorSpec::{Spec2021, Spec2025};
        use ThemePaletteStyle::{Neutral, TonalSpot, Vibrant};
        let source = |api_level, setting| {
            AndroidPalette {
                api_level,
                setting,
                ..SYSTEM
            }
            .source()
        };
        assert!(source(30, SYSTEM.setting).is_none());
        let resources = source(32, SYSTEM.setting);
        assert_eq!(resources, source(33, None));
        assert_eq!(
            source(33, Some(AndroidPaletteSetting::default())),
            Some(Source::Seed(0xee0000, Spec2021, TonalSpot))
        );
        let setting = |system_palette, theme_style| {
            Some(AndroidPaletteSetting {
                system_palette,
                theme_style,
            })
        };
        assert_eq!(resources, source(36, setting("#12xx34", "VIBRANT")));
        assert_eq!(resources, source(36, setting("#fea", "VIBRANT")));
        assert_eq!(
            source(33, SYSTEM.setting),
            Some(Source::Seed(0x345678, Spec2021, Vibrant))
        );
        assert_eq!(
            source(35, setting("", "spritz")),
            Some(Source::Seed(0xee0000, Spec2021, Neutral))
        );
        assert_eq!(
            source(36, setting("#00123456", "unknown")),
            Some(Source::Seed(0x123456, Spec2025, TonalSpot))
        );
        assert_eq!(style("Monochromatic"), ThemePaletteStyle::Monochrome);
    }

    #[test]
    fn system_updates_reach_scoped_widgets_without_replacing_the_parent() {
        let ctx = Context::default();
        let parent = Colors::fixed(true);
        let controller = ThemeController {
            mode: ColorSchemeMode::MonetLight,
            ..Default::default()
        };
        for (system_palette, seed) in [("#00112233", 0x112233), ("ee8040", 0xee8040)] {
            let snapshot = AndroidPalette {
                api_level: 33,
                setting: Some(AndroidPaletteSetting {
                    system_palette,
                    theme_style: "FRUIT_SALAD",
                }),
                ..SYSTEM
            };
            assert!(ThemeController::set_android_palette(&ctx, Some(snapshot)));
            let expected = Colors::from_seed_argb(
                seed,
                ThemeColorSpec::Spec2021,
                ThemePaletteStyle::FruitSalad,
                false,
            );
            assert_eq!(Colors::platform_dynamic_in(&ctx, false), expected);
            let _ = ctx.run(Default::default(), |ctx| {
                parent.apply(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    controller.scope(ui, |ui| {
                        assert_eq!(Colors::of(ui), expected);
                        assert_eq!(ColorSchemeMode::of(ui), Some(ColorSchemeMode::MonetLight));
                    });
                    assert_eq!(Colors::of(ui), parent);
                });
            });
        }
    }

    #[test]
    fn updates_are_context_local_and_leave_explicit_seed_and_fixed_modes_alone() {
        let ctx = Context::default();
        let other = Context::default();
        let mut theme = ThemeController {
            mode: ColorSchemeMode::MonetDark,
            ..Default::default()
        };
        let set = |input| ThemeController::set_android_palette(&ctx, input);
        assert!(set(Some(SYSTEM)));
        let installed = || ctx.data(|d| d.get_temp::<Arc<Installed>>(id())).unwrap();
        let initial = installed();
        assert!(initial.colors.iter().all(|c| c.get().is_none()));
        let old = theme.resolve(&ctx);
        assert_eq!(initial.colors[1].get(), Some(&old));
        assert!(initial.colors[0].get().is_none());
        assert!(!set(Some(SYSTEM)));
        assert!(!set(Some(AndroidPalette {
            accent2_500: SYSTEM.accent2_500 & 0xffffff,
            setting: None,
            ..SYSTEM
        })));
        assert!(Arc::ptr_eq(&initial, &installed()));
        assert!(set(Some(AndroidPalette {
            api_level: 36,
            ..SYSTEM
        })));
        let seed = Colors::from_seed_argb(
            0x345678,
            ThemeColorSpec::Spec2025,
            ThemePaletteStyle::Vibrant,
            true,
        );
        assert_eq!(theme.resolve(&ctx), seed);
        assert_ne!(old, seed);
        assert_eq!(theme.resolve(&other), Colors::platform_dynamic(true));
        theme.key_color = Some(Color32::GREEN);
        assert_eq!(theme.resolve(&ctx), theme.resolve(&other));
        theme.mode = ColorSchemeMode::Dark;
        assert_eq!(theme.resolve(&ctx), Colors::fixed(true));
        assert!(set(Some(AndroidPalette {
            api_level: 30,
            ..SYSTEM
        })));
        assert!(!set(None));
        assert_eq!(
            Colors::platform_dynamic_in(&ctx, true),
            Colors::platform_dynamic(true)
        );
        assert!(set(Some(SYSTEM)));
        assert!(set(None));
        assert_eq!(
            Colors::platform_dynamic_in(&ctx, false),
            Colors::platform_dynamic(false)
        );
    }
}
