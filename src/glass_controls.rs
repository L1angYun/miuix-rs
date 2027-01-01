// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Adapted from the Apache-2.0 GlassTabRow.kt and GlassTextField.kt.

//! Individual glass tabs, a segmented track and a tonal text field.
//! The optional backdrop is a full-screen, prefiltered glass texture.
//!
//! ```
//! use miuix::{GlassTabRow, GlassTextField};
//! fn edit(ui: &mut egui::Ui, current: &mut usize, name: &mut String) {
//!     ui.add(GlassTabRow::new(current, &["Profile", "Account"]).segmented(true));
//!     ui.add(GlassTextField::new(name).label("Name").single_line(true));
//! }
//! ```

use crate::geometry::squircle_points;
use egui::{Painter, Rect, Shape, Stroke, Ui};

mod field;
mod secure;
mod tabs;
pub use field::GlassTextField;
pub(crate) use field::{awaiting_focus_tap, desktop_caret};
pub use secure::GlassSecureTextField;
pub use tabs::{GlassTabColors, GlassTabRow};

#[cfg(test)]
mod tests;

fn available_width(ui: &Ui, requested: Option<f32>) -> f32 {
    let available = ui.available_width();
    let natural = if available.is_finite() {
        available
    } else {
        ui.clip_rect().width()
    };
    requested.unwrap_or(natural).min(available).max(0.)
}

fn outline(painter: &Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let inset = stroke.width / 2.;
    let path = squircle_points(rect.shrink(inset), radius - inset);
    if path.len() >= 3 && stroke.width > 0. {
        painter.add(Shape::closed_line(path, stroke));
    }
}
