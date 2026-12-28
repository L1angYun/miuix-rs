// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 basic/{Switch,Checkbox,RadioButton,Slider}.kt.

use super::{Color32, Colors, Palette, Ui};

/// Track and thumb colors for all four checked/enabled combinations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwitchColors {
    pub checked_thumb: Color32,
    pub unchecked_thumb: Color32,
    pub disabled_checked_thumb: Color32,
    pub disabled_unchecked_thumb: Color32,
    pub checked_track: Color32,
    pub unchecked_track: Color32,
    pub disabled_checked_track: Color32,
    pub disabled_unchecked_track: Color32,
}

impl SwitchColors {
    /// Resolve the defaults in the current UI without modifying its theme.
    pub fn of(ui: &Ui) -> Self {
        Self::from_palette(Palette::of(ui))
    }

    pub(super) fn from_palette(p: Palette) -> Self {
        Self {
            checked_thumb: p.on_primary,
            unchecked_thumb: p.on_secondary,
            disabled_checked_thumb: p.disabled_on_primary,
            disabled_unchecked_thumb: p.disabled_on_secondary,
            checked_track: p.checked,
            unchecked_track: p.unchecked,
            disabled_checked_track: p.disabled_primary,
            disabled_unchecked_track: p.disabled,
        }
    }

    pub(super) fn pair(self, enabled: bool, checked: bool) -> (Color32, Color32) {
        match (enabled, checked) {
            (true, true) => (self.checked_track, self.checked_thumb),
            (true, false) => (self.unchecked_track, self.unchecked_thumb),
            (false, true) => (self.disabled_checked_track, self.disabled_checked_thumb),
            (false, false) => (self.disabled_unchecked_track, self.disabled_unchecked_thumb),
        }
    }
}

/// Per-checkbox colors. An indeterminate checkbox uses the checked pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckboxColors {
    pub checked_foreground: Color32,
    pub unchecked_foreground: Color32,
    pub disabled_checked_foreground: Color32,
    pub disabled_unchecked_foreground: Color32,
    pub checked_background: Color32,
    pub unchecked_background: Color32,
    pub disabled_checked_background: Color32,
    pub disabled_unchecked_background: Color32,
}

impl CheckboxColors {
    /// Resolve the defaults in the current UI without modifying its theme.
    pub fn of(ui: &Ui) -> Self {
        let p = Palette::of(ui);
        Self {
            checked_foreground: p.on_primary,
            unchecked_foreground: p.secondary,
            disabled_checked_foreground: p.disabled_on_primary,
            disabled_unchecked_foreground: p.disabled_on_primary,
            checked_background: p.checked,
            unchecked_background: p.unchecked,
            disabled_checked_background: p.disabled_primary,
            disabled_unchecked_background: p.disabled,
        }
    }

    pub(super) fn pair(self, enabled: bool, checked: bool) -> (Color32, Color32) {
        match (enabled, checked) {
            (true, true) => (self.checked_background, self.checked_foreground),
            (true, false) => (self.unchecked_background, self.unchecked_foreground),
            (false, true) => (
                self.disabled_checked_background,
                self.disabled_checked_foreground,
            ),
            (false, false) => (
                self.disabled_unchecked_background,
                self.disabled_unchecked_foreground,
            ),
        }
    }
}

/// Per-radio-button colors for the selected mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RadioButtonColors {
    pub selected: Color32,
    pub disabled_selected: Color32,
}

impl RadioButtonColors {
    pub fn of(ui: &Ui) -> Self {
        let p = Palette::of(ui);
        Self {
            selected: p.primary,
            disabled_selected: p.disabled_primary,
        }
    }
}

/// Track, thumb and key point colors shared by single and range sliders.
/// Disabled key points use 60% and 30% of the disabled thumb's alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliderColors {
    pub foreground: Color32,
    pub disabled_foreground: Color32,
    pub background: Color32,
    pub disabled_background: Color32,
    pub thumb: Color32,
    pub disabled_thumb: Color32,
    pub key_point: Color32,
    pub key_point_foreground: Color32,
}

impl SliderColors {
    /// Use the installed scheme's slider roles or the legacy palette.
    pub fn of(ui: &Ui) -> Self {
        Self::for_scheme(ui, Colors::installed(ui).as_ref())
    }

    pub(super) fn for_scheme(ui: &Ui, scheme: Option<&Colors>) -> Self {
        let p = Palette::of(ui);
        Self {
            foreground: p.primary,
            disabled_foreground: p.disabled_primary_slider,
            background: scheme.map_or(p.track, |c| c.slider_background),
            disabled_background: p.disabled,
            thumb: p.on_primary,
            disabled_thumb: p.disabled_on_primary,
            key_point: scheme.map_or_else(
                || p.foreground_variant.gamma_multiply(0.48),
                |c| c.slider_key_point,
            ),
            key_point_foreground: scheme.map_or_else(
                || p.on_primary.gamma_multiply(0.48),
                |c| c.slider_key_point_foreground,
            ),
        }
    }
}
