// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 LocalSquircleEnabled.kt.

use crate::geometry::{
    DEFAULT_EXTENSION, fill_squircle_with_corners, squircle_points_with_extension,
};
use egui::{Color32, InnerResponse, Painter, Pos2, Rect, Shape, Stroke, Ui, UiBuilder};

const TAG: &str = "miuix.squircle";

/// Corner preference of a UI subtree. Nearest scope wins. Widget-level
/// overrides take precedence over the surrounding preference.
///
/// ```
/// # fn settings(ui: &mut egui::Ui) {
/// use miuix::{Card, Squircle};
/// Squircle::new(false).scope(ui, |ui| {
///     Card::new().show(ui, |ui| {
///         ui.label("Circular corners");
///         Squircle::default().scope(ui, |ui| {
///             ui.add(miuix::ProgressIndicator::new(0.5));
///         });
///     });
/// });
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Squircle(bool);

impl Default for Squircle {
    fn default() -> Self {
        Self(true)
    }
}

impl Squircle {
    pub const fn new(enabled: bool) -> Self {
        Self(enabled)
    }

    /// Read the nearest setting. Continuous corners are enabled by default.
    pub fn of(ui: &Ui) -> Self {
        ui.stack()
            .iter()
            .find_map(|node| node.tags().get_downcast::<Self>(TAG))
            .copied()
            .unwrap_or_default()
    }

    pub const fn enabled(self) -> bool {
        self.0
    }

    /// Corner span for custom paths and `squircle_border_with_extension`.
    pub const fn extension(self) -> f32 {
        if self.0 { DEFAULT_EXTENSION } else { 1. }
    }

    /// Attach to an existing child or detached root without replacing its
    /// other tags, layout, layer, or ID. No setting is stored in Context.
    pub fn attach(self, mut builder: UiBuilder) -> UiBuilder {
        builder.ui_stack_info = builder.ui_stack_info.with_tag_value(TAG, self);
        builder
    }

    /// Override corners for this subtree, including nested layouts.
    pub fn scope<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        ui.scope_builder(self.attach(UiBuilder::new()), content)
    }

    pub fn points(self, rect: Rect, radius: f32) -> Vec<Pos2> {
        squircle_points_with_extension(rect, radius, self.extension())
    }

    pub fn fill(self, painter: &Painter, rect: Rect, radius: f32, color: Color32) {
        fill_squircle_with_corners(painter, rect, [radius; 4], self.extension(), color);
    }

    // Keep both translucent passes and their antialiasing intact. During
    // a press the track and tint need just one hull and one paint-list lock.
    pub(crate) fn fill_with_overlay(
        self,
        painter: &Painter,
        rect: Rect,
        radius: f32,
        base: Color32,
        overlay: Color32,
    ) {
        if overlay == Color32::TRANSPARENT {
            return self.fill(painter, rect, radius, base);
        }
        if base == Color32::TRANSPARENT {
            return self.fill(painter, rect, radius, overlay);
        }
        if painter.is_visible() && painter.clip_rect().intersect(rect).is_positive() {
            let points = self.points(rect, radius);
            if points.len() >= 3 {
                painter.extend([
                    Shape::convex_polygon(points.clone(), base, Stroke::NONE),
                    Shape::convex_polygon(points, overlay, Stroke::NONE),
                ]);
            }
        }
    }

    pub(crate) fn shape(self, rect: Rect, radius: f32, color: Color32) -> Shape {
        let points = self.points(rect, radius);
        if points.len() < 3 {
            Shape::Noop
        } else {
            Shape::convex_polygon(points, color, Stroke::NONE)
        }
    }
}

#[cfg(test)]
mod tests;
