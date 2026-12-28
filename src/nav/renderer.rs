// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavExpandRenderer.kt and NavExpandTransition.kt (Apache-2.0).

use super::{
    NavExpandFrame, NavExpandOptions, NavExpandSourceBounds, NavLayer, NavLifecycle,
    NavSourceShape, NavTransitionSource, nav_expansion_container_color,
};
use egui::{Color32, Painter, Pos2, Rect, Shape, Ui, emath::TSTransform, layers::ShapeIdx};

/// Finish a compositing group opened with a placeholder shape. Window-space
/// vertices can form a concave polygon. Apply opacity once, after clipping.
pub type NavFilter = fn(&Painter, ShapeIdx, &[Pos2], f32);

impl NavTransitionSource {
    /// Opening starts from the full, pressed element. Returning follows the
    /// live clip and remembers the last placement across a gap in visibility.
    pub fn frame(
        &self,
        lifecycle: &mut NavLifecycle,
        entry: egui::Id,
        host: Rect,
        progress: f32,
        returning: bool,
        live: Option<&Self>,
    ) -> Option<NavExpandFrame> {
        let landing =
            lifecycle.return_bounds(entry, self.anchor, returning, live.map(|s| s.bounds));
        let bounds = if returning {
            landing
        } else {
            Some(
                NavExpandSourceBounds::new(self.bounds.full, self.bounds.full)
                    .with_live_visibility(live.is_some_and(|s| s.bounds.is_live_visible)),
            )
        };
        let mut options = NavExpandOptions::default();
        if let NavSourceShape::Corners(corners) = self.shape {
            options.source_corners = Some(corners);
            options.source_radius = corners.into_iter().fold(0., f32::max);
        }
        options.resolve(host, bounds, progress)
    }

    fn replay(&self, painter: &Painter, frame: &NavExpandFrame, filter: NavFilter, squircle: bool) {
        let (Some(transform), Some(source)) = (frame.source_transform(), frame.source_bounds)
        else {
            return;
        };
        if !self.bounds.full.is_positive()
            || self.recording.is_empty()
            || !self.belongs_to(painter.ctx())
        {
            return;
        }
        let factor = source.width() / self.bounds.full.width();
        let transform = transform
            * TSTransform::new(
                source.min.to_vec2() - self.bounds.full.min.to_vec2() * factor,
                factor,
            );
        let outline: Vec<_> = self
            .shape
            .outline(self.bounds.full, squircle)
            .into_iter()
            .map(|p| transform * p)
            .collect();
        let start = painter.add(Shape::Noop);
        for command in self.recording.iter() {
            let mut shape = command.shape.clone();
            shape.transform(transform);
            painter
                .with_clip_rect(transform * command.clip_rect)
                .add(shape);
        }
        filter(painter, start, &outline, 1.);
    }
}

/// A resolved moving surface. The host provides the same offscreen group
/// compositor for both the source and the destination, including text.
pub struct NavExpansion<'a> {
    pub source: &'a NavTransitionSource,
    pub frame: NavExpandFrame,
    pub squircle: bool,
    pub filter: NavFilter,
}

impl NavExpansion<'_> {
    pub fn show<K, R>(
        &self,
        layer: &NavLayer<'_, K>,
        ui: &mut Ui,
        background: Color32,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<R> {
        let frame = &self.frame;
        let viewport = frame.host;
        let Some(color) = nav_expansion_container_color(Some(background), Some(self.source.color))
        else {
            return Some(layer.show(ui, viewport, background, content));
        };
        if frame.progress <= 0. {
            return None;
        }
        let painter = ui.painter().with_clip_rect(viewport);
        if layer.scrim > 0. {
            painter.rect_filled(
                viewport,
                0.,
                Color32::from_black_alpha((layer.scrim * 255.).round() as u8),
            );
        }
        let mut page = NavLayer {
            scrim: 0.,
            translation: 0.,
            opacity: 1.,
            ..*layer
        };
        if frame.progress >= 1. {
            return Some(page.show(ui, viewport, color, content));
        }
        let start = painter.add(Shape::Noop);
        let src =
            nav_expansion_container_color(Some(self.source.color), Some(color)).unwrap_or(color);
        let surface = if frame.has_source {
            mix(src, color, frame.color_fraction)
        } else {
            color
        };
        painter.rect_filled(frame.bounds, 0., surface);
        if frame.source_cover < 1. {
            self.source
                .replay(&painter, frame, self.filter, self.squircle);
            painter.rect_filled(frame.bounds, 0., surface.gamma_multiply(frame.source_cover));
        }
        // Avoid leaving full-window hit targets on a scaled partial page.
        page.interactive = false;
        let body = painter.add(Shape::Noop);
        let result = page.show(ui, viewport, color, content);
        nav_transform_group(&painter, body, frame.page_transform());
        if frame.page_alpha < 1. {
            (self.filter)(
                &painter,
                body,
                &[
                    viewport.left_top(),
                    viewport.right_top(),
                    viewport.right_bottom(),
                    viewport.left_bottom(),
                ],
                frame.page_alpha,
            );
        }
        let outline =
            self.source
                .shape
                .morph_cached(ui.ctx(), frame, self.squircle, ui.pixels_per_point());
        (self.filter)(&painter, start, &outline, frame.container_alpha);
        Some(result)
    }
}

/// Transform the commands and the associated clips as one unit.
pub fn nav_transform_group(painter: &Painter, start: ShapeIdx, transform: TSTransform) {
    painter.ctx().graphics_mut(|g| {
        let list = g.entry(painter.layer_id());
        list.transform_range(start, list.next_idx(), transform);
    });
}

pub(crate) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    use crate::color_space::{OkLab, Rgb};
    use egui::Rgba;

    if t <= 0. || a == b {
        return a;
    }
    if t >= 1. {
        return b;
    }
    // Compose Color.lerp uses Oklab and straight alpha. The picker applies
    // its matrix directly to its inputs, so supply linear sRGB here.
    let lab = |color: Color32| {
        let [r, g, b, alpha] = Rgba::from(color).to_rgba_unmultiplied();
        OkLab::from(Rgb::new(r, g, b).with_alpha(alpha))
    };
    let (a, b) = (lab(a), lab(b));
    let channel = |x, y| egui::lerp(x..=y, t);
    let rgb = Rgb::from(
        OkLab::new(channel(a.l, b.l), channel(a.a, b.a), channel(a.b, b.b))
            .with_alpha(channel(a.alpha, b.alpha)),
    );
    Rgba::from_rgba_unmultiplied(rgb.r, rgb.g, rgb.b, rgb.alpha).into()
}

#[cfg(test)]
mod tests;
