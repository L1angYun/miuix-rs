// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 Colors.kt, ThemeController.kt and MonetMapping.kt.

//! Color roles and native Material You theme generation.
//!
//! ```
//! use miuix::{ColorSchemeMode, ThemeController, ThemePaletteStyle, egui};
//! let ctx = egui::Context::default();
//! let theme = ThemeController {
//!     mode: ColorSchemeMode::MonetDark,
//!     key_color: Some(egui::Color32::from_rgb(52, 130, 255)),
//!     palette_style: ThemePaletteStyle::Vibrant,
//!     ..Default::default()
//! };
//! let input = egui::RawInput {
//!     system_theme: Some(egui::Theme::Light),
//!     ..Default::default()
//! };
//! let _ = ctx.run(input, |ctx| {
//!     let palette = theme.apply(ctx);
//!     egui::CentralPanel::default().show(ctx, |ui| {
//!         assert!(palette.dark && ui.visuals().dark_mode);
//!         assert_eq!(ui.visuals().panel_fill, palette.background);
//!         assert_eq!(ColorSchemeMode::of(ui), Some(theme.mode));
//!     });
//! });
//! ```

use super::{Palette, Scheme};
use egui::{Color32, Context, Id, Ui};
pub use material_colors::dynamic_color::Variant as ThemePaletteStyle;
use material_colors::{
    color::Rgb,
    dynamic_color::{DynamicScheme, Platform, SchemePalette, SpecVersion},
    hct::Hct,
};

/// Palette styles in the order used by Miuix settings.
pub const PALETTE_STYLES: [ThemePaletteStyle; 10] = {
    use ThemePaletteStyle::*;
    [
        TonalSpot, Neutral, Vibrant, Expressive, Rainbow, FruitSalad, Monochrome, Fidelity,
        Content, Cmf,
    ]
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorSchemeMode {
    #[default]
    System,
    Light,
    Dark,
    MonetSystem,
    MonetLight,
    MonetDark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeColorSpec {
    #[default]
    Spec2021,
    Spec2025,
}

impl ThemeColorSpec {
    pub fn effective_year(self, style: ThemePaletteStyle) -> u16 {
        use ThemePaletteStyle::*;
        match style {
            Cmf => 2026,
            TonalSpot | Neutral | Vibrant | Expressive if self == Self::Spec2025 => 2025,
            _ => 2021,
        }
    }
}

fn from_argb(value: u32) -> Color32 {
    let [a, r, g, b] = value.to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn argb(c: Color32, original: u32) -> u32 {
    if c == from_argb(original) {
        return original;
    }
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    u32::from_be_bytes([a, r, g, b])
}

/// Label, straight ARGB and optional foreground/background partner index.
pub type ColorSwatch = (&'static str, u32, Option<usize>);

// A single role list defines both fixed schemes and the dynamic tone mapping.
// Each row holds light/dark ARGB, the two tones and optional alpha values.
macro_rules! roles {
    ($($field:ident: $light:literal,$dark:literal,$palette:ident($lt:literal,$dt:literal)
       $(,alpha($slot:literal,$la:literal,$da:literal))? => $label:literal,$pair:expr;)+) => {
        /// Color roles with their original Miuix names. Unlike the legacy
        /// widget palette, `surface` here is the page and `background` is the card.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct Colors {
            pub dark:bool,
            dynamic: bool,
            // A premultiplied Color32 cannot reproduce every original ARGB.
            // Retain these six straight values for the swatch labels and clipboard.
            translucent: [u32; 6],
            $(pub $field: Color32,)+
        }

        impl Colors {
            pub fn fixed(dark:bool)->Self {
                let mut translucent = [0; 6];
                $($(translucent[$slot] = if dark {$dark}else{$light};)?)+
                Self {dark, dynamic: false, translucent, $($field: from_argb(if dark {$dark}else{$light}),)+}
            }
            fn map_tones(dark:bool, mut tone:impl FnMut(SchemePalette,usize)->Rgb)->Self {
                let mut translucent = [0; 6];
                Self{dark,dynamic: true,$($field: {
                    let c=tone(SchemePalette::$palette,if dark {$dt}else{$lt});
                    let a=roles!(@alpha dark $(,$la,$da)?);
                    $(translucent[$slot] = u32::from_be_bytes([a,c.red,c.green,c.blue]);)?
                    Color32::from_rgba_unmultiplied(c.red,c.green,c.blue,a)
                },)+ translucent}
            }
            /// The first 52 roles appear in the example. Slider Background
            /// was added to the color scheme separately.
            pub fn swatches(&self)->[ColorSwatch;53] {
                [$(($label,roles!(@argb self,$field $(,$slot)?),$pair),)+]
            }
        }
    };
    (@argb $this:ident,$field:ident) => {{
        let [r,g,b,a] = $this.$field.to_srgba_unmultiplied();
        u32::from_be_bytes([a,r,g,b])
    }};
    (@argb $this:ident,$field:ident,$slot:literal) => {
        argb($this.$field, $this.translucent[$slot])
    };
    (@alpha $dark:ident) => {255};
    (@alpha $dark:ident,$la:literal,$da:literal) => {if $dark {$da}else{$la}};
}

roles! {
    primary: 0xff3482ff, 0xff277af7, Primary(42, 78) => "Primary", Some(1);
    on_primary: 0xffffffff, 0xffffffff, Primary(100, 14) => "On Primary", Some(0);
    primary_variant: 0xff3482ff, 0xff0073dd, Primary(36, 85) => "Primary Variant", Some(3);
    on_primary_variant: 0xffaecdff, 0xff99c7f1, Primary(100, 14) => "On Primary Variant", Some(2);
    error: 0xffe94634, 0xfff12522, Error(40, 80) => "Error", Some(5);
    on_error: 0xffffffff, 0xffffffff, Error(100, 20) => "On Error", Some(4);
    error_container: 0xfffdf6f4, 0xff2e0603, Error(92, 28) => "Error Container", Some(7);
    on_error_container: 0xff410002, 0xffffdad6, Error(15, 94) => "On Error Container", Some(6);
    disabled_primary: 0xffc2d9ff, 0xff253e64, Neutral(90, 24) => "Disabled Primary", None;
    disabled_on_primary: 0xfff3f8ff, 0xff677993, Neutral(72, 43) => "Disabled On Primary", None;
    disabled_primary_button: 0xffc2d9ff, 0xff253e64, Neutral(90, 24) => "Disabled Primary Button", None;
    disabled_on_primary_button: 0xffffffff, 0xff677893, Neutral(72, 43) => "Disabled On Primary Button", None;
    disabled_primary_slider: 0xffb8cff5, 0xff44587c, Neutral(83, 32) => "Disabled Primary Slider", None;
    primary_container: 0xff5d9bff, 0xff338fe4, Primary(90, 32) => "Primary Container", Some(14);
    on_primary_container: 0xffffffff, 0xffffffff, Primary(15, 94) => "On Primary Container", Some(13);
    secondary: 0xffe6e6e6, 0xff505050, NeutralVariant(88, 32) => "Secondary", Some(16);
    on_secondary: 0xffffffff, 0xffffffff, NeutralVariant(47, 78) => "On Secondary", Some(15);
    secondary_variant: 0xfff0f0f0, 0xff434343, Neutral(92, 17) => "Secondary Variant", Some(18);
    on_secondary_variant: 0xff303030, 0xffd9d9d9, Neutral(10, 94) => "On Secondary Variant", Some(17);
    disabled_secondary: 0xfff0f0f0, 0xff3f3f3f, Neutral(91, 21) => "Disabled Secondary", None;
    disabled_on_secondary: 0xfffcfcfc, 0xff797979, Neutral(72, 43) => "Disabled On Secondary", None;
    disabled_secondary_variant: 0xfff2f2f2, 0xff404040, Neutral(95, 14) => "Disabled Secondary Variant", None;
    disabled_on_secondary_variant: 0xffb2b2b2, 0xff707170, Neutral(72, 43) => "Disabled On Secondary Variant", None;
    secondary_container: 0xfff0f0f0, 0xff434343, Neutral(90, 25) => "Secondary Container", Some(24);
    on_secondary_container: 0xffa9a9a9, 0xff7c7c7c, Neutral(68, 50) => "On Secondary Container", Some(23);
    secondary_container_variant: 0xfff0f0f0, 0xff4f4f4f, Secondary(86, 35) => "Secondary Container Variant", Some(26);
    on_secondary_container_variant: 0xffa8a8a8, 0xff959595, Secondary(25, 90) => "On Secondary Container Variant", Some(25);
    tertiary_container: 0xffeaf2ff, 0xff2b3b54, Tertiary(91, 29) => "Tertiary Container", Some(28);
    on_tertiary_container: 0xff3482ff, 0xff4788ff, Tertiary(22, 91) => "On Tertiary Container", Some(27);
    tertiary_container_variant: 0xffeaf2ff, 0xff505050, Tertiary(86, 35) => "Tertiary Container Variant", None;
    background: 0xffffffff, 0xff242424, Neutral(98, 6) => "Background", Some(31);
    on_background: 0xff000000, 0xe6ffffff, Neutral(10, 94) => "On Background", Some(30);
    on_background_variant: 0xff8c93b0, 0xff787e96, Primary(42, 78) => "On Background Variant", None;
    surface: 0xfff7f7f7, 0xff000000, Neutral(97, 7) => "Surface", Some(34);
    on_surface: 0xff000000, 0xfff2f2f2, Neutral(10, 94) => "On Surface", Some(33);
    surface_variant: 0xffffffff, 0xff242424, Neutral(89, 9) => "Surface Variant", None;
    on_surface_secondary: 0xcc000000, 0xccffffff, Neutral(10, 94), alpha(0, 204, 204) => "On Surface Secondary", None;
    on_surface_variant_summary: 0x99000000, 0x80ffffff, Neutral(10, 94), alpha(1, 166, 166) => "On Surface Variant Summary", None;
    on_surface_variant_actions: 0x66000000, 0x66ffffff, Neutral(10, 94), alpha(2, 115, 115) => "On Surface Variant Actions", None;
    disabled_on_surface: 0xffb2b2b2, 0xff666666, Neutral(72, 43) => "Disabled On Surface", None;
    surface_container: 0xffffffff, 0xff242424, Neutral(94, 15) => "Surface Container", Some(41);
    on_surface_container: 0xff000000, 0xe6ffffff, Neutral(10, 94) => "On Surface Container", Some(40);
    on_surface_container_variant: 0xff959595, 0xff737373, NeutralVariant(42, 77) => "On Surface Container Variant", None;
    surface_container_high: 0xfff0f0f0, 0xff292929, Neutral(92, 17) => "Surface Container High", Some(44);
    on_surface_container_high: 0xffa2a2a2, 0xff666666, NeutralVariant(42, 77) => "On Surface Container High", Some(43);
    surface_container_highest: 0xffe8e8e8, 0xff2d2d2d, Neutral(87, 22) => "Surface Container Highest", Some(46);
    on_surface_container_highest: 0xff000000, 0xffe9e9e9, Neutral(10, 94) => "On Surface Container Highest", Some(45);
    outline: 0xffd9d9d9, 0xff404040, NeutralVariant(54, 57) => "Outline", None;
    divider_line: 0xffe0e0e0, 0xff393939, Neutral(83, 25) => "Divider Line", None;
    window_dimming: 0x4d000000, 0x99000000, Neutral(0, 0), alpha(3, 77, 153) => "Window Dimming", None;
    slider_key_point: 0x4da3b3cd, 0x4d7a8aa6, NeutralVariant(65, 55), alpha(4, 77, 77) => "Slider Key Point", None;
    slider_key_point_foreground: 0xff6eb5ff, 0xff5daaff, Primary(70, 62) => "Slider Key Point Foreground", None;
    slider_background: 0x0f000000, 0x26ffffff, Neutral(10, 94), alpha(5, 15, 38) => "Slider Background", None;
}

impl Colors {
    fn cached_tones(dark: bool, mut resolve: impl FnMut(SchemePalette, i32) -> Rgb) -> Self {
        // Several roles use the same tonal color with different opacities.
        // Keep straight RGB until each role applies its alpha. The table is
        // local to this scheme and bounded by the six palettes and 0..=100.
        let mut tones = [[None; 101]; SchemePalette::COUNT];
        Self::map_tones(dark, |palette, level| {
            *tones[palette as usize][level].get_or_insert_with(|| resolve(palette, level as i32))
        })
    }

    /// Whether components should use their dynamic materials. Controllers
    /// select them by mode, standalone seed palettes by their origin.
    pub fn is_dynamic(&self) -> bool {
        self.dynamic
    }

    pub(super) fn with_mode(mut self, mode: ColorSchemeMode) -> Self {
        self.dynamic = mode.is_dynamic();
        self
    }

    pub fn from_seed(
        seed: Color32,
        spec: ThemeColorSpec,
        style: ThemePaletteStyle,
        dark: bool,
    ) -> Self {
        let [r, g, b, _] = seed.to_srgba_unmultiplied();
        Self::from_seed_argb(u32::from_be_bytes([255, r, g, b]), spec, style, dark)
    }

    /// Generate a palette directly from a straight ARGB seed. Alpha is
    /// ignored before conversion to HCT, even for a fully transparent key.
    pub fn from_seed_argb(
        seed: u32,
        spec: ThemeColorSpec,
        style: ThemePaletteStyle,
        dark: bool,
    ) -> Self {
        let [_, r, g, b] = seed.to_be_bytes();
        let spec = match spec.effective_year(style) {
            2026 => SpecVersion::Spec2026,
            2025 => SpecVersion::Spec2025,
            _ => SpecVersion::Spec2021,
        };
        let scheme = DynamicScheme::from_spec(
            Hct::new(Rgb::new(r, g, b)),
            style,
            dark,
            Some(0.),
            Platform::Phone,
            spec,
        );
        Self::cached_tones(scheme.is_dark, |palette, level| {
            scheme.palette(palette).tone(level)
        })
    }

    /// Upstream desktop fallback used when there is no key color.
    /// Use [Self::platform_dynamic_in] to also honor host palette updates.
    pub fn platform_dynamic(dark: bool) -> Self {
        static SCHEMES: [std::sync::OnceLock<Colors>; 2] =
            [const { std::sync::OnceLock::new() }; 2];
        *SCHEMES[dark as usize].get_or_init(|| {
            Self::from_seed(
                Color32::from_rgb(0x67, 0x50, 0xa4),
                ThemeColorSpec::Spec2021,
                ThemePaletteStyle::TonalSpot,
                dark,
            )
        })
    }

    pub fn apply(self, ctx: &Context) -> Palette {
        Scheme::new(self, None).apply(ctx)
    }

    /// Full role set, if the host installed one for the current appearance.
    pub fn installed(ui: &Ui) -> Option<Self> {
        Scheme::of(ui).map(|s| s.colors)
    }

    /// Read the current role set in a renderer, after the UI pass has ended.
    /// A palette applied without its originating scheme clears this value.
    pub fn installed_in(ctx: &Context) -> Option<Self> {
        let dark = ctx.style().visuals.dark_mode;
        ctx.data(|d| d.get_temp::<Scheme>(Scheme::id()))
            .map(|s| s.colors)
            .filter(|c| c.dark == dark)
    }

    pub fn of(ui: &Ui) -> Self {
        Self::installed(ui).unwrap_or_else(|| Self::from(Palette::of(ui)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeController {
    pub mode: ColorSchemeMode,
    pub light: Colors,
    pub dark: Colors,
    pub key_color: Option<Color32>,
    pub color_spec: ThemeColorSpec,
    pub palette_style: ThemePaletteStyle,
    pub is_dark: Option<bool>,
}

impl Default for ThemeController {
    fn default() -> Self {
        Self {
            mode: ColorSchemeMode::System,
            light: Colors::fixed(false),
            dark: Colors::fixed(true),
            key_color: None,
            color_spec: ThemeColorSpec::Spec2021,
            palette_style: ThemePaletteStyle::TonalSpot,
            is_dark: None,
        }
    }
}

impl ThemeController {
    pub fn resolve(&self, ctx: &Context) -> Colors {
        use ColorSchemeMode::*;
        let dark = match self.mode {
            Dark | MonetDark => true,
            Light | MonetLight => false,
            System | MonetSystem => self
                .is_dark
                .unwrap_or_else(|| ctx.system_theme() == Some(egui::Theme::Dark)),
        };
        if !self.mode.is_dynamic() {
            return (if dark { self.dark } else { self.light }).with_mode(self.mode);
        }
        let Some(seed) = self.key_color else {
            return Colors::platform_dynamic_in(ctx, dark);
        };
        // Keep two seeds per appearance so a nested preview and its parent
        // do not evict each other's HCT table every pass.
        let id = Id::new(("miuix.tonal", dark));
        type Cache = ((Color32, u16, ThemePaletteStyle), Colors);
        let key = (
            seed,
            self.color_spec.effective_year(self.palette_style),
            self.palette_style,
        );
        if let Some((_, colors)) = ctx.data(|d| {
            d.get_temp::<Cache>(id)
                .filter(|entry| entry.0 == key)
                .or_else(|| {
                    d.get_temp::<Cache>(id.with("previous"))
                        .filter(|entry| entry.0 == key)
                })
        }) {
            return colors;
        }
        let colors = Colors::from_seed(seed, self.color_spec, self.palette_style, dark);
        ctx.data_mut(|d| {
            if let Some(previous) = d.get_temp::<Cache>(id) {
                d.insert_temp(id.with("previous"), previous);
            }
            d.insert_temp(id, (key, colors));
        });
        colors
    }

    /// Apply at the start of a pass to follow the latest system appearance.
    /// Use [Self::scope] for a preview inside an existing UI.
    pub fn apply(&self, ctx: &Context) -> Palette {
        Scheme::new(self.resolve(ctx), Some(self.mode)).apply(ctx)
    }
}

mod android;
pub use android::{AndroidPalette, AndroidPaletteSetting};

impl From<Colors> for Palette {
    fn from(c: Colors) -> Self {
        Self {
            dark: c.dark,
            primary: c.primary,
            on_primary: c.on_primary,
            background: c.surface,
            surface: c.surface_variant,
            page_surface: c.surface,
            surface_container: c.surface_container,
            on_surface_container: c.on_surface_container,
            surface_container_high: c.surface_container_high,
            on_surface_container_high: c.on_surface_container_high,
            surface_container_highest: c.surface_container_highest,
            on_background: c.on_background,
            on_background_variant: c.on_background_variant,
            on_surface: c.on_surface,
            secondary: c.secondary,
            secondary_variant: c.secondary_variant,
            on_secondary: c.on_secondary,
            on_secondary_variant: c.on_secondary_variant,
            outline: c.outline,
            divider: c.divider_line,
            disabled: c.disabled_secondary,
            // BasicComponent title and summary share this role with
            // TextFieldPreference's disabled text and placeholder.
            disabled_text: c.disabled_on_secondary_variant,
            disabled_primary: c.disabled_primary,
            disabled_on_primary: c.disabled_on_primary,
            disabled_on_primary_button: c.disabled_on_primary_button,
            disabled_primary_slider: c.disabled_primary_slider,
            disabled_on_secondary: c.disabled_on_secondary,
            disabled_secondary_variant: c.disabled_secondary_variant,
            disabled_on_secondary_variant: c.disabled_on_secondary_variant,
            track: c.secondary_variant,
            checked: c.primary,
            unchecked: c.secondary,
            foreground_variant: if c.dark {
                Color32::from_gray(160)
            } else {
                Color32::from_gray(102)
            },
        }
    }
}

impl From<Palette> for Colors {
    fn from(p: Palette) -> Self {
        Self {
            dark: p.dark,
            primary: p.primary,
            on_primary: p.on_primary,
            surface_variant: p.surface,
            surface: p.page_surface,
            surface_container: p.surface_container,
            on_surface_container: p.on_surface_container,
            surface_container_high: p.surface_container_high,
            on_surface_container_high: p.on_surface_container_high,
            surface_container_highest: p.surface_container_highest,
            on_background: p.on_background,
            on_background_variant: p.on_background_variant,
            on_surface: p.on_surface,
            secondary: p.secondary,
            secondary_variant: p.secondary_variant,
            on_secondary: p.on_secondary,
            on_secondary_variant: p.on_secondary_variant,
            outline: p.outline,
            divider_line: p.divider,
            disabled_secondary: p.disabled,
            disabled_primary: p.disabled_primary,
            disabled_on_primary: p.disabled_on_primary,
            disabled_on_primary_button: p.disabled_on_primary_button,
            disabled_primary_slider: p.disabled_primary_slider,
            disabled_on_secondary: p.disabled_on_secondary,
            disabled_secondary_variant: p.disabled_secondary_variant,
            disabled_on_secondary_variant: p.disabled_on_secondary_variant,
            background: p.surface,
            disabled_primary_button: p.disabled_primary,
            ..Self::fixed(p.dark)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_dynamic_tone_is_resolved_once_and_matches_uncached_roles() {
        for style in PALETTE_STYLES {
            for (seed, spec) in [
                (Rgb::new(0x67, 0x50, 0xa4), ThemeColorSpec::Spec2021),
                (Rgb::new(0x34, 0x82, 0xff), ThemeColorSpec::Spec2025),
                (Rgb::new(0xff, 0x58, 0x18), ThemeColorSpec::Spec2025),
            ] {
                let version = match spec.effective_year(style) {
                    2026 => SpecVersion::Spec2026,
                    2025 => SpecVersion::Spec2025,
                    _ => SpecVersion::Spec2021,
                };
                for dark in [false, true] {
                    let scheme = DynamicScheme::from_spec(
                        Hct::new(seed),
                        style,
                        dark,
                        Some(0.),
                        Platform::Phone,
                        version,
                    );
                    let direct = Colors::map_tones(dark, |palette, level| {
                        scheme.palette(palette).tone(level as i32)
                    });
                    let mut seen = std::collections::HashSet::new();
                    let cached = Colors::cached_tones(dark, |palette, level| {
                        assert!(seen.insert((palette, level)));
                        scheme.palette(palette).tone(level)
                    });
                    assert_eq!(cached, direct, "{style:?} {spec:?} {seed:?} dark={dark}");
                    assert_eq!(cached.swatches(), direct.swatches());
                    assert!(seen.len() < direct.swatches().len());
                }
            }
        }
    }

    #[test]
    fn dynamic_materials_follow_the_installed_scheme_not_its_rgb_values() {
        let ctx = Context::default();
        for dark in [false, true] {
            let colors = Colors::platform_dynamic(dark);
            let palette = Palette::from(colors);
            assert!(colors.is_dynamic());
            assert!(!Colors::fixed(dark).is_dynamic());
            assert!(!Colors::from(palette).is_dynamic());
            colors.apply(&ctx);
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(Colors::of(ui).is_dynamic());
                });
            });
            palette.apply(&ctx);
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(!Colors::of(ui).is_dynamic());
                });
            });
        }
    }

    #[test]
    fn fixed_roles_keep_palette_defaults_and_straight_argb() {
        for p in [Palette::LIGHT, Palette::DARK] {
            let c = Colors::fixed(p.dark);
            assert_eq!(Palette::from(c), p);
            assert_eq!(Colors::from(p), c);
            let roles = c.swatches();
            assert_eq!(roles[0].1, if p.dark { 0xff277af7 } else { 0xff3482ff });
            assert_eq!(roles[50].1, if p.dark { 0x4d7a8aa6 } else { 0x4da3b3cd });
            assert_eq!(roles[52].1, if p.dark { 0x26ffffff } else { 0x0f000000 });
            for (index, (_, _, partner)) in roles.iter().enumerate() {
                if let Some(other) = partner {
                    assert_eq!(roles[*other].2, Some(index));
                }
            }
        }
    }

    #[test]
    fn dynamic_swatches_keep_unpremultiplied_rgb_and_ignore_seed_alpha() {
        let style = ThemePaletteStyle::Monochrome;
        let spec = ThemeColorSpec::Spec2021;
        let colors = Colors::from_seed_argb(0x003482ff, spec, style, false);
        let swatches = colors.swatches();
        let summary = swatches
            .iter()
            .find(|s| s.0 == "On Surface Variant Summary")
            .unwrap()
            .1;
        assert_eq!(summary, 0xa61b1b1b);
        let style = ThemePaletteStyle::Vibrant;
        assert_eq!(
            Colors::from_seed_argb(0x003482ff, spec, style, true),
            Colors::from_seed_argb(0xff3482ff, spec, style, true)
        );
        let mut custom = colors;
        custom.on_surface_variant_summary = Color32::RED;
        assert_eq!(
            custom
                .swatches()
                .iter()
                .find(|s| s.0 == "On Surface Variant Summary")
                .unwrap()
                .1,
            0xffff0000
        );
    }

    #[test]
    fn variants_follow_controller_fallback_rules() {
        let seed = Color32::from_rgb(52, 130, 255);
        for (i, style) in PALETTE_STYLES.into_iter().enumerate() {
            let y = ThemeColorSpec::Spec2025.effective_year(style);
            assert_eq!(
                y,
                match i {
                    0..=3 => 2025,
                    9 => 2026,
                    _ => 2021,
                }
            );
            for dark in [false, true] {
                let c = Colors::from_seed(seed, ThemeColorSpec::Spec2025, style, dark);
                if i >= 4 {
                    assert_eq!(
                        Colors::from_seed(seed, ThemeColorSpec::Spec2021, style, dark),
                        c
                    );
                }
                assert_ne!(c.primary, c.on_primary);
                assert_eq!(c.on_background, c.on_surface);
                assert_eq!(c.disabled_primary_button, c.disabled_primary);
                assert_eq!(c.window_dimming.a(), if dark { 153 } else { 77 });
                assert_eq!(c.slider_background.a(), if dark { 38 } else { 15 });
                assert_eq!(c.on_surface_variant_summary.a(), 166);
            }
        }
    }

    #[test]
    fn switching_seeds_and_modes_replaces_all_installed_roles() {
        let ctx = Context::default();
        let mut controller = ThemeController {
            mode: ColorSchemeMode::MonetSystem,
            is_dark: Some(true),
            ..Default::default()
        };
        let platform = controller.resolve(&ctx);
        assert_eq!(platform, Colors::platform_dynamic(true));
        controller.key_color = Some(Color32::RED);
        let seed = controller.resolve(&ctx);
        assert_ne!(seed.primary_container, platform.primary_container);
        assert_eq!(controller.apply(&ctx).checked, seed.primary);
        let get = || {
            let mut actual = None;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| actual = Some(Colors::of(ui)));
            });
            actual.unwrap()
        };
        assert_eq!(get(), seed);
        controller.mode = ColorSchemeMode::Light;
        controller.apply(&ctx);
        assert_eq!(get(), Colors::fixed(false));
        Palette::DARK.apply(&ctx);
        assert_eq!(get(), Colors::fixed(true));
    }
}
