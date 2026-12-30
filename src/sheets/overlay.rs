// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Paint order and measurement from BottomSheetContentLayout.kt (Apache-2.0).

use super::{BottomSheet, BottomSheetSurfaceScope};
use egui::{Rect, Shape, Ui, UiBuilder, layers::ShapeIdx, vec2};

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

impl BottomSheetLayerScope {
    pub(super) fn new(
        rect: Rect,
        header_height: f32,
        scroll_offset: f32,
        corner_radius: f32,
    ) -> Self {
        Self {
            rect,
            header_rect: Rect::from_min_size(rect.min, vec2(rect.width(), header_height)),
            scroll_offset,
            corner_radius,
        }
    }
}

impl<'a> BottomSheet<'a> {
    /// Let content scroll behind the pinned header. [Self::show] places the
    /// first item below it. [Self::show_with_padding] lets the body do that.
    /// The stacked layout (default) ignores the overlay paint and UI hooks.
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

    /// Lay out a full-size child after [Self::background_modifier], behind
    /// the scrollable body. The child includes upward stretch. Its widgets
    /// receive input only where the body and header leave it uncovered.
    ///
    /// Runs before scrolling, using the last scroll position or [Self::scroll_offset].
    /// The title wraps at the current width. Custom content below it uses its
    /// last measurement until the sheet's usual sizing pass corrects it.
    /// The child is clipped and never changes the sheet height or scroll range.
    /// Requires [Self::overlay_header].
    pub fn background_ui(mut self, add: impl FnOnce(&mut Ui, BottomSheetLayerScope) + 'a) -> Self {
        self.layers.get_or_insert_default().background_ui = Some(Box::new(add));
        self
    }

    /// Lay out a child over the body, after [Self::header_background] and
    /// below the pinned header. Its width matches the sheet and its height
    /// can extend past the header up to the natural body height. The child
    /// sees the current scroll offset and the same header inset as the body.
    /// Requires [Self::overlay_header].
    pub fn header_background_ui(
        mut self,
        add: impl FnOnce(&mut Ui, BottomSheetLayerScope) + 'a,
    ) -> Self {
        self.layers.get_or_insert_default().header_ui = Some(Box::new(add));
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

type LayerUi<'a> = Box<dyn FnOnce(&mut Ui, BottomSheetLayerScope) + 'a>;

#[derive(Default)]
pub(super) struct Layers<'a> {
    background: Layer<'a>,
    background_ui: Option<LayerUi<'a>>,
    body: Layer<'a>,
    header: Layer<'a>,
    header_ui: Option<LayerUi<'a>>,
    foreground: Option<Box<dyn FnOnce(BottomSheetSurfaceScope) -> Shape + 'a>>,
}

impl Layers<'_> {
    pub(super) fn has_ui(&self) -> bool {
        self.background_ui.is_some() || self.header_ui.is_some()
    }

    pub(super) fn skip_ui(&mut self) {
        self.background_ui = None;
        self.header_ui = None;
    }

    // Register each child in paint order so egui hit testing follows the
    // same order. Use the outer UI, leaving the column's cursor and IDs intact.
    fn child(
        ui: &mut Ui,
        column: &Ui,
        fixed: bool,
        scope: BottomSheetLayerScope,
        add: LayerUi<'_>,
    ) {
        if !ui.is_rect_visible(scope.rect) {
            return;
        }
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("sheet background", fixed))
                .layout(*column.layout())
                .ui_stack_info(crate::nav::page_stack_info(column, column.is_enabled()))
                .max_rect(scope.rect),
        );
        child.shrink_clip_rect(scope.rect);
        child.set_width(scope.rect.width());
        if fixed {
            child.set_height(scope.rect.height());
        }
        add(&mut child, scope);
    }

    pub(super) fn after_background(
        &mut self,
        ui: &mut Ui,
        column: &Ui,
        scope: impl FnOnce(&Ui) -> BottomSheetLayerScope,
    ) {
        self.background.reserve(ui);
        if let Some(add) = self.background_ui.take() {
            let scope = scope(ui);
            Self::child(ui, column, true, scope, add);
        } else if self.header_ui.is_some() {
            // Keep the header child's automatic widget IDs stable on toggles.
            ui.skip_ahead_auto_ids(1);
        }
    }

    pub(super) fn before_header(
        &mut self,
        ui: &mut Ui,
        column: &Ui,
        scope: impl FnOnce(&Ui) -> BottomSheetLayerScope,
    ) {
        self.body.reserve(ui);
        self.header.reserve(ui);
        if let Some(add) = self.header_ui.take() {
            let scope = scope(ui);
            Self::child(ui, column, false, scope, add);
        }
    }

    pub(super) fn paint(
        self,
        ui: &Ui,
        panel: BottomSheetSurfaceScope,
        body: Rect,
        header_height: f32,
        scroll_offset: f32,
    ) {
        let scope =
            BottomSheetLayerScope::new(body, header_height, scroll_offset, panel.corner_radius);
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
