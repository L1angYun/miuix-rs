// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Miuix color roles and typography, adapted from theme/Colors.kt and MiuixTheme.kt.
//! The page uses the upstream surface color, cards use surfaceVariant.
//! [TextStyles] can be installed independently of the active color scheme.

use egui::{Color32, Context, Id, Ui, Visuals};
mod scheme;
mod scope;
mod squircle;
mod squircle_surface;
pub use crate::text::{content_color, with_content_color};
pub use crate::typography::TextStyles;
pub use scheme::*;
use scope::Scheme;
pub use squircle::Squircle;
pub use squircle_surface::SquircleSurface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub dark: bool,
    pub primary: Color32,
    pub on_primary: Color32,
    pub background: Color32,
    pub surface: Color32,
    pub page_surface: Color32,
    pub surface_container: Color32,
    pub on_surface_container: Color32,
    pub surface_container_high: Color32,
    pub on_surface_container_high: Color32,
    pub surface_container_highest: Color32,
    pub on_background: Color32,
    pub on_background_variant: Color32,
    pub on_surface: Color32,
    pub secondary: Color32,
    pub secondary_variant: Color32,
    pub on_secondary: Color32,
    pub on_secondary_variant: Color32,
    pub outline: Color32,
    pub divider: Color32,
    pub disabled: Color32,
    pub disabled_text: Color32,
    pub disabled_primary: Color32,
    pub disabled_on_primary: Color32,
    pub disabled_on_primary_button: Color32,
    pub disabled_primary_slider: Color32,
    pub disabled_on_secondary: Color32,
    pub disabled_secondary_variant: Color32,
    pub disabled_on_secondary_variant: Color32,
    pub track: Color32,
    pub checked: Color32,
    pub unchecked: Color32,
    pub foreground_variant: Color32,
}

const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

impl Palette {
    pub const LIGHT: Self = Self {
        dark: false,
        page_surface: rgb(0xf7f7f7),
        surface_container: Color32::WHITE,
        on_background: Color32::BLACK,
        on_background_variant: rgb(0x8c93b0),
        on_surface_container: Color32::BLACK,
        surface_container_high: rgb(0xf0f0f0),
        on_surface_container_high: rgb(0xa2a2a2),
        surface_container_highest: rgb(0xe8e8e8),
        primary: rgb(0x3482ff),
        on_primary: Color32::WHITE,
        background: rgb(0xf7f7f7),
        surface: Color32::WHITE,
        on_surface: Color32::BLACK,
        secondary: rgb(0xe6e6e6),
        secondary_variant: rgb(0xf0f0f0),
        on_secondary: Color32::WHITE,
        on_secondary_variant: rgb(0x303030),
        outline: rgb(0xd9d9d9),
        divider: rgb(0xe0e0e0),
        disabled: rgb(0xf0f0f0),
        disabled_text: rgb(0xb2b2b2),
        disabled_primary: rgb(0xc2d9ff),
        disabled_on_primary: rgb(0xf3f8ff),
        disabled_on_primary_button: Color32::WHITE,
        disabled_primary_slider: rgb(0xb8cff5),
        disabled_on_secondary: rgb(0xfcfcfc),
        disabled_secondary_variant: rgb(0xf2f2f2),
        disabled_on_secondary_variant: rgb(0xb2b2b2),
        track: rgb(0xf0f0f0),
        checked: rgb(0x3482ff),
        unchecked: rgb(0xe6e6e6),
        foreground_variant: rgb(0x666666),
    };

    pub const DARK: Self = Self {
        dark: true,
        page_surface: Color32::BLACK,
        surface_container: rgb(0x242424),
        on_background: Color32::from_rgba_premultiplied(230, 230, 230, 230),
        on_background_variant: rgb(0x787e96),
        on_surface_container: Color32::from_rgba_premultiplied(230, 230, 230, 230),
        surface_container_high: rgb(0x292929),
        on_surface_container_high: rgb(0x666666),
        surface_container_highest: rgb(0x2d2d2d),
        primary: rgb(0x277af7),
        on_primary: Color32::WHITE,
        background: Color32::BLACK,
        surface: rgb(0x242424),
        on_surface: rgb(0xf2f2f2),
        secondary: rgb(0x505050),
        secondary_variant: rgb(0x434343),
        on_secondary: Color32::WHITE,
        on_secondary_variant: rgb(0xd9d9d9),
        outline: rgb(0x404040),
        divider: rgb(0x393939),
        disabled: rgb(0x3f3f3f),
        disabled_text: rgb(0x707170),
        disabled_primary: rgb(0x253e64),
        disabled_on_primary: rgb(0x677993),
        disabled_on_primary_button: rgb(0x677893),
        disabled_primary_slider: rgb(0x44587c),
        disabled_on_secondary: rgb(0x797979),
        disabled_secondary_variant: rgb(0x404040),
        disabled_on_secondary_variant: rgb(0x707170),
        track: rgb(0x434343),
        checked: rgb(0x277af7),
        unchecked: rgb(0x505050),
        foreground_variant: rgb(0xa0a0a0),
    };

    /// Sets the primary action and selected state together.
    pub fn accent(mut self, color: Color32) -> Self {
        self.primary = color;
        self.checked = color;
        self
    }

    /// Apply at the start of each [Context::run] pass, before creating panels.
    /// egui selects its active style from the incoming system appearance.
    /// To follow the system theme, use [ThemeController::apply].
    pub fn apply(self, ctx: &Context) {
        self.install(ctx, None);
    }

    fn visuals(self) -> Visuals {
        let mut v = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        v.override_text_color = Some(self.on_surface);
        // The palette already provides the final colors for disabled controls.
        v.disabled_alpha = 1.0;
        v.panel_fill = self.background;
        v.window_fill = self.surface;
        v.extreme_bg_color = self.secondary_variant;
        v.selection.bg_fill = self.primary.gamma_multiply(0.28);
        v.hyperlink_color = self.primary;
        v
    }

    fn install(self, ctx: &Context, scheme: Option<Scheme>) {
        // A controller may be resolved every pass. Keep the shared egui style
        // and the stored role tables intact when there was no change.
        let visuals = self.visuals();
        let changed_visuals = ctx.style().visuals != visuals;
        if changed_visuals {
            ctx.set_visuals(visuals);
        }
        let changed_roles = ctx.data_mut(|d| {
            let palette_id = Id::new("miuix.palette");
            let scheme_id = Scheme::id();
            if d.get_temp::<Self>(palette_id) == Some(self)
                && d.get_temp::<Scheme>(scheme_id) == scheme
            {
                return false;
            }
            d.insert_temp(palette_id, self);
            if let Some(scheme) = scheme {
                d.insert_temp(scheme_id, scheme);
            } else {
                d.remove::<Scheme>(scheme_id);
            }
            true
        });
        if changed_visuals || changed_roles {
            ctx.request_repaint();
        }
    }

    pub(crate) fn installed(ui: &Ui) -> Option<Self> {
        if let Some(local) = Scheme::local(ui) {
            return Some(Self::from(local.colors));
        }
        let dark = ui.visuals().dark_mode;
        ui.data(|d| d.get_temp::<Self>(Id::new("miuix.palette")))
            .filter(|p| p.dark == dark)
    }

    pub(crate) fn host_default(ui: &Ui) -> Self {
        if ui.visuals().dark_mode {
            Self::DARK
        } else {
            Self::LIGHT
        }
    }

    /// When no custom palette has been installed, follow egui's local visuals.
    pub fn of(ui: &Ui) -> Self {
        Self::installed(ui).unwrap_or_else(|| Self::host_default(ui))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_disabled_labels_match_the_field_ink_in_both_appearances() {
        use crate::{BasicComponentColors, TextFieldPreferenceColors};

        let ctx = Context::default();
        for fixed in [Palette::LIGHT, Palette::DARK] {
            let mut colors = Colors::fixed(fixed.dark);
            assert_eq!(fixed.disabled_text, colors.disabled_on_secondary_variant);
            for ink in [colors.disabled_on_secondary_variant, Color32::GREEN] {
                colors.disabled_on_secondary_variant = ink;
                let palette = Palette::from(colors);
                assert_eq!(palette.disabled_on_secondary, colors.disabled_on_secondary);
                let _ = ctx.run(Default::default(), |ctx| {
                    palette.apply(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert_eq!(BasicComponentColors::title(ui).resolve(false), ink);
                        assert_eq!(BasicComponentColors::summary(ui).resolve(false), ink);
                        let field = TextFieldPreferenceColors::of(ui);
                        assert_eq!(field.text_color(false), ink);
                        assert_eq!(field.placeholder_color(false), ink);
                    });
                });
            }
        }
    }

    #[test]
    fn custom_accent_is_scoped_to_the_context() {
        let ctx = Context::default();
        let custom = Palette::LIGHT.accent(Color32::RED);
        custom.apply(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert_eq!(Palette::of(ui), custom);
                assert_eq!(Palette::of(ui).checked, Color32::RED);
                assert_eq!(ui.visuals().disabled_alpha(), 1.0);
                ui.visuals_mut().dark_mode = true;
                assert_eq!(Palette::of(ui), Palette::DARK);
            });
        });
    }
}
