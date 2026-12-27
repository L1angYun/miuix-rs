// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassNavigationBarInsets.*.kt and NavigationBarInsets.kt (Apache-2.0).

use super::GlassNavigationBar;
use crate::navigation::points;
use egui::{Ui, emath::GuiRounding};

impl GlassNavigationBar<'_> {
    /// Union of the navigation-bar and display-cutout insets on each
    /// logical side, in points. The caller's horizontal margin is additional.
    pub fn horizontal_insets(mut self, start: f32, end: f32) -> Self {
        self.insets.start = points(start);
        self.insets.end = points(end);
        self
    }

    /// The system navigation inset in points. Except on iOS, this may
    /// already include the display cutout. Defaults to zero on desktop.
    pub fn bottom_inset(mut self, value: f32) -> Self {
        self.insets.bottom = points(value);
        self
    }

    /// A bottom display cutout is never reduced for the iOS home indicator.
    pub fn bottom_cutout_inset(mut self, value: f32) -> Self {
        self.bottom_cutout = points(value);
        self
    }

    /// Window caption at the bottom of the screen, animated over 300 ms.
    /// The iOS safe-area policy ignores caption bars.
    pub fn caption_inset(mut self, value: f32) -> Self {
        self.insets.caption = points(value);
        self
    }

    /// Physical screen corner radius in points. An unknown radius uses
    /// the standard 21-point gap. This does not change the capsule shape.
    pub fn screen_corner_radius(mut self, radius: f32) -> Self {
        self.insets.screen_radius = points(radius);
        self
    }

    pub(super) fn side_padding(&self, ui: &Ui) -> (f32, f32) {
        if self.insets.disabled {
            return (0., 0.);
        }
        let ppp = ui.pixels_per_point();
        let start = self.insets.start.round_to_pixels(ppp);
        let end = self.insets.end.round_to_pixels(ppp);
        if ui.layout().prefer_right_to_left() {
            (end, start)
        } else {
            (start, end)
        }
    }

    pub(super) fn bottom_padding(&self, ui: &Ui) -> f32 {
        let ppp = ui.pixels_per_point();
        if cfg!(target_os = "ios") {
            return if self.insets.disabled {
                0.
            } else {
                ios_bottom(self.insets.bottom, self.bottom_cutout, ppp)
            };
        }
        // height() may be called before a pager consumes other auto IDs.
        // The rendered bar must observe the very same caption animation.
        let id = *self
            .caption_motion
            .get_or_init(|| ui.auto_id_with("glass-caption-inset"));
        let padding = self
            .insets
            .floating_bottom_padding(ui, id, self.bottom_cutout);
        // Preserve the desktop API's exact logical gap at fractional DPI.
        // Its physical height still rounds to the same pixel as Compose.
        if self.insets.screen_radius == 0. && padding == 21_f32.round_to_pixels(ppp) {
            21.
        } else {
            padding
        }
    }
}

fn ios_bottom(navigation: f32, cutout: f32, ppp: f32) -> f32 {
    // WindowInsets.exclude and union operate on integer pixels. Only
    // navigationBars is allowed to overlap the capsule by 13 points.
    let safe = (navigation * ppp).round() - (13. * ppp).round();
    let required = safe.max((cutout * ppp).round());
    if required <= (21. * ppp).round() {
        21.
    } else {
        required / ppp
    }
}

#[cfg(test)]
mod tests;
