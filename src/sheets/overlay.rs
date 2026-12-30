// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Paint order and measurement from BottomSheetContentLayout.kt (Apache-2.0).

use super::{BottomSheet, BottomSheetSurfaceScope};
use egui::{Rect, Shape, Ui, layers::ShapeIdx, vec2};

/// Geometry in screen coordinates, in logical points. By default the body
/// includes the measured header inset, which scrolls with its content.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct BottomSheetLayerScope {
    /// Full-width layer bounds. Only the background includes the stretch
    /// exposed by pulling the handle upwards.
    pub rect: Rect,
    /// Pinned handle, title, actions and header bottom content.
    pub header_rect: Rect,
    /// Current vertical body offset, or the supplied [BottomSheet::scroll_offset].
    pub scroll_offset: f32,
    /// Requested radius of the two top corners.
    pub corner_radius: f32,
}

impl<'a> BottomSheet<'a> {
    /// Let content scroll behind the pinned header. [Self::show] places the
    /// first item below it. [Self::show_with_padding] lets the body do that.
    /// The stacked layout (default) ignores all four overlay paint hooks.
    ///
    /// ```
    /// use miuix::{BottomSheet, egui::{Color32, Context, Shape}};
    /// fn downloads(ctx: &Context, open: &mut bool) {
    ///     BottomSheet::new("downloads")
    ///         .title("Downloads")
    ///         .corner_radius(0.)
    ///         .overlay_header(true)
    ///         .header_background(|s| {
    ///             let alpha = (s.scroll_offset / 24.).clamp(0., 1.);
    ///             Shape::rect_filled(s.header_rect, 0., Color32::from_black_alpha((80. * alpha) as u8))
    ///         })
    ///         .foreground_surface(|s| {
    ///             let edge = [s.rect.left_bottom(), s.rect.right_bottom()];
    ///             Shape::line_segment(edge, (1., Color32::GRAY))
    ///         })
    ///         .show(ctx, open, |ui| {
    ///             for i in 1..=80 {
    ///                 ui.label(format!("File {i}"));
    ///             }
    ///         });
    /// }
    /// ```
    pub fn overlay_header(mut self, enabled: bool) -> Self {
        self.overlay_header = enabled;
        self
    }

    /// Override the reading for the overlay hooks, e.g. for the current
    /// pager tab. This does not move the scroller. Nonfinite values restore
    /// automatic tracking, even if nested drag dismissal is disabled.
    pub fn scroll_offset(mut self, points: f32) -> Self {
        self.scroll_offset = points.is_finite().then_some(points);
        self
    }

    /// Draw above the body, before the pinned header. Use `header_rect`
    /// for the measured band. A gradient can extend below it up to `rect`.
    /// Requires [Self::overlay_header].
    pub fn header_background(
        mut self,
        paint: impl FnOnce(BottomSheetLayerScope) -> Shape + 'a,
    ) -> Self {
        self.layers.get_or_insert_default().header.paint = Some(Box::new(paint));
        self
    }

    /// Paint last, above the header and body. The whole stretched surface is
    /// passed once, including with [Self::surface_with_overscroll].
    /// Requires [Self::overlay_header].
    pub fn foreground_surface(
        mut self,
        paint: impl FnOnce(BottomSheetSurfaceScope) -> Shape + 'a,
    ) -> Self {
        self.layers.get_or_insert_default().foreground = Some(Box::new(paint));
        self
    }

    /// Paint-only counterpart of Compose's `backgroundModifier`. Insert a
    /// shape or a renderer capture callback after the surface and before the
    /// body. Requires [Self::overlay_header].
    pub fn background_modifier(
        mut self,
        paint: impl FnOnce(BottomSheetLayerScope) -> Shape + 'a,
    ) -> Self {
        self.layers.get_or_insert_default().background.paint = Some(Box::new(paint));
        self
    }

    /// Paint-only counterpart of Compose's `bodyModifier`. Insert a shape
    /// or a renderer capture callback after the body but before the header
    /// background. Requires [Self::overlay_header].
    pub fn body_modifier(
        mut self,
        paint: impl FnOnce(BottomSheetLayerScope) -> Shape + 'a,
    ) -> Self {
        self.layers.get_or_insert_default().body.paint = Some(Box::new(paint));
        self
    }
}

// Reserve each command at its compositing boundary. Shapes are built only
// after both the scroll state and the final header measurement are available.
#[derive(Default)]
struct Layer<'a> {
    paint: Option<Box<dyn FnOnce(BottomSheetLayerScope) -> Shape + 'a>>,
    slot: Option<ShapeIdx>,
}

impl Layer<'_> {
    fn reserve(&mut self, ui: &Ui) {
        if self.paint.is_some() {
            self.slot = Some(ui.painter().add(Shape::Noop));
        }
    }

    fn draw(self, ui: &Ui, scope: BottomSheetLayerScope) {
        if let Some((slot, paint)) = self.slot.zip(self.paint)
            && ui.is_rect_visible(scope.rect)
        {
            ui.painter_at(scope.rect).set(slot, paint(scope));
        }
    }
}

#[derive(Default)]
pub(super) struct Layers<'a> {
    background: Layer<'a>,
    body: Layer<'a>,
    header: Layer<'a>,
    foreground: Option<Box<dyn FnOnce(BottomSheetSurfaceScope) -> Shape + 'a>>,
}

impl Layers<'_> {
    pub(super) fn after_background(&mut self, ui: &Ui) {
        self.background.reserve(ui);
    }

    pub(super) fn before_header(&mut self, ui: &Ui) {
        self.body.reserve(ui);
        self.header.reserve(ui);
    }

    pub(super) fn paint(
        self,
        ui: &Ui,
        panel: BottomSheetSurfaceScope,
        body: Rect,
        header_height: f32,
        scroll_offset: f32,
    ) {
        let scope = BottomSheetLayerScope {
            rect: body,
            header_rect: Rect::from_min_size(body.min, vec2(body.width(), header_height)),
            scroll_offset,
            corner_radius: panel.corner_radius,
        };
        self.background.draw(
            ui,
            BottomSheetLayerScope {
                rect: panel.rect,
                ..scope
            },
        );
        self.body.draw(ui, scope);
        self.header.draw(ui, scope);
        if let Some(paint) = self.foreground
            && ui.is_rect_visible(panel.rect)
        {
            ui.painter_at(panel.rect).add(paint(panel));
        }
    }
}
