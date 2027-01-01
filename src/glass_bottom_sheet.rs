// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassBottomSheet.kt and GlassBottomSheetSurface.kt (Apache-2.0).

//! A glass sheet sharing the normal bottom sheet's modal host and gestures.
//! Call `show` during both entry and exit. A host without a backdrop texture
//! gets the theme's opaque sheet color.
//!
//! ```
//! # fn example(ctx: &egui::Context, open: &mut bool, texture: egui::TextureId) {
//! use miuix::GlassBottomSheet;
//! GlassBottomSheet::new("downloads")
//!     .title("Downloads")
//!     .backdrop_texture(texture)
//!     .end_action(|ui| {
//!         if ui.button("Done").clicked() { ui.close(); }
//!     })
//!     .show(ctx, open, |ui| ui.label("No downloads"));
//! # }
//! ```

mod header;
mod surface;
#[cfg(test)]
mod tests;

pub use surface::{GlassBottomSheetDefaults, GlassBottomSheetSurface, glass_bottom_sheet_surface};

use crate::{
    glass_effect::{EdgeStroke, GlassColorLayer},
    sheets::{BottomSheet, BottomSheetResponse, SheetDecoration, SheetMotion, SheetPaint},
};
use egui::{
    Color32, Context, Rect, TextureId, Ui, Vec2, emath::GuiRounding as _, layers::ShapeIdx,
};
use std::hash::Hash;

pub type GlassBottomSheetResponse<R> = BottomSheetResponse<R>;

/// Pinned title and actions above a vertically scrolling body. In progressive
/// mode the header is overlaid and the body includes its top inset by default.
#[must_use = "Call show each frame, including the exit animation"]
pub struct GlassBottomSheet<'a> {
    sheet: BottomSheet<'a>,
    paint: Decoration,
}

struct Decoration {
    surface: GlassBottomSheetSurface,
    progressive: Option<TextureId>,
    capture: Option<fn(&Ui, TextureId) -> egui::PaintCallback>,
    sample_scrim: bool,
}

impl<'a> GlassBottomSheet<'a> {
    pub fn new(id: impl Hash) -> Self {
        Self {
            sheet: BottomSheet::new(("glass", id))
                .motion(SheetMotion::Glass)
                .inside_margin(GlassBottomSheetDefaults::INSIDE_MARGIN)
                .dim_color(GlassBottomSheetDefaults::SCRIM_COLOR),
            paint: Decoration {
                surface: GlassBottomSheetSurface::new(),
                progressive: None,
                capture: None,
                sample_scrim: false,
            },
        }
    }

    pub fn title(mut self, title: &'a str) -> Self {
        self.sheet = self.sheet.title(title);
        self
    }

    pub fn start_action(mut self, action: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.sheet = self.sheet.start_action(action);
        self
    }

    pub fn end_action(mut self, action: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.sheet = self.sheet.end_action(action);
        self
    }

    pub fn header_bottom_content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.sheet = self.sheet.header_bottom_content(content);
        self
    }

    /// Header material opacity inherited by [`crate::GlassIconButton`].
    /// The stacked header stays at zero. In progressive mode only the glass,
    /// stroke and shadow fade during scroll. Outside header slots this is one.
    pub fn header_material_progress(ui: &Ui) -> f32 {
        crate::sheets::header_material(ui).map_or(1., |material| material.alpha)
    }

    /// Replace all material settings including the corner radius.
    pub fn surface(mut self, surface: GlassBottomSheetSurface) -> Self {
        self.sheet = self.sheet.corner_radius(surface.radius);
        self.paint.surface = surface;
        self
    }

    /// A screen-space texture of the page and bars behind the sheet.
    pub fn backdrop_texture(mut self, id: TextureId) -> Self {
        self.paint.surface = self.paint.surface.backdrop_texture(id);
        self
    }

    /// Use this for a page recorded *before* drawing the modal's scrim.
    /// Leave it off for live captures which already include the animated dim.
    pub fn sample_scrim(mut self, enabled: bool) -> Self {
        self.paint.sample_scrim = enabled;
        self
    }

    pub fn container_color(mut self, color: Color32) -> Self {
        self.paint.surface = self.paint.surface.container_color(color);
        self
    }

    pub fn material(mut self, layers: impl IntoIterator<Item = GlassColorLayer>) -> Self {
        self.paint.surface = self.paint.surface.material(layers);
        self
    }

    pub fn stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.paint.surface = self.paint.surface.stroke(stroke);
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.sheet = self.sheet.corner_radius(radius);
        self.paint.surface = self.paint.surface.corner_radius(radius);
        self
    }

    /// Enable the floating header. [Self::show] pads the first body item
    /// automatically. [Self::show_with_padding] passes the inset to the body.
    pub fn progressive_blur(mut self, enabled: bool) -> Self {
        self.sheet = self.sheet.overlay_header(enabled);
        self
    }

    /// A second, untinted live capture of the panel and body, strongest at
    /// the top. The sheet adds the theme's surface-container scrim.
    /// The title, actions and edge are painted after the capture. Without
    /// this texture, progressive mode uses an opaque-to-clear gradient.
    pub fn progressive_texture(mut self, id: TextureId) -> Self {
        self.paint.progressive = Some(id);
        self
    }

    /// Supply a renderer marker immediately before the progressive texture.
    /// Only active bands with a live backdrop emit this callback. The marker
    /// can scope blur settings to this sheet without affecting later layers.
    pub fn progressive_capture(
        mut self,
        capture: fn(&Ui, TextureId) -> egui::PaintCallback,
    ) -> Self {
        self.paint.capture = Some(capture);
        self
    }

    /// Override the internal scroll reading, e.g. for the current pager tab.
    pub fn scroll_offset(mut self, offset: f32) -> Self {
        self.sheet = self.sheet.scroll_offset(offset);
        self
    }

    /// Preserve independent scroll positions when changing a sheet's active
    /// page. See [BottomSheet::body_viewport] for the current offset.
    pub fn body_scroll_id(mut self, id: impl Hash) -> Self {
        self.sheet = self.sheet.body_scroll_id(id);
        self
    }

    /// Control the body's scroll bar without changing nested scrolling.
    pub fn scroll_bar_visibility(
        mut self,
        visibility: egui::scroll_area::ScrollBarVisibility,
    ) -> Self {
        self.sheet = self.sheet.scroll_bar_visibility(visibility);
        self
    }

    pub fn enable_window_dim(mut self, enabled: bool) -> Self {
        self.sheet = self.sheet.enable_window_dim(enabled);
        self
    }

    pub fn dim_color(mut self, color: Color32) -> Self {
        self.sheet = self.sheet.dim_color(color);
        self
    }

    pub fn drag_handle_color(mut self, color: Color32) -> Self {
        self.sheet = self.sheet.drag_handle_color(color);
        self
    }

    pub fn inside_margin(mut self, margin: Vec2) -> Self {
        self.sheet = self.sheet.inside_margin(margin);
        self
    }

    pub fn outside_margin(mut self, margin: Vec2) -> Self {
        self.sheet = self.sheet.outside_margin(margin);
        self
    }

    pub fn sheet_max_width(mut self, width: f32) -> Self {
        self.sheet = self.sheet.sheet_max_width(width);
        self
    }

    /// Restrict the visible panel and scrim to this screen-space client area.
    pub fn window_bounds(mut self, bounds: Rect) -> Self {
        self.sheet = self.sheet.window_bounds(bounds);
        self
    }

    /// Use the viewport (default) or the nearest scaffold for [Self::show_in_ui].
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.sheet = self.sheet.render_in_root_scaffold(root);
        self
    }

    /// Share the plain sheet's local host. Backdrop textures remain in
    /// screen coordinates. See [BottomSheet::show_in_ui].
    pub fn show_in_ui<R>(
        mut self,
        ui: &Ui,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> GlassBottomSheetResponse<R> {
        self.sheet = self.sheet.in_owner(ui);
        self.show(ui.ctx(), open, content)
    }

    /// Inherit the owner and scaffold while letting the body place the
    /// floating header inset. See [Self::show_with_padding].
    pub fn show_in_ui_with_padding<R>(
        mut self,
        ui: &Ui,
        open: &mut bool,
        content: impl FnOnce(&mut Ui, f32) -> R,
    ) -> GlassBottomSheetResponse<R> {
        self.sheet = self.sheet.in_owner(ui);
        self.show_with_padding(ui.ctx(), open, content)
    }

    /// Apply automatic keyboard padding. The top safe area remains independent.
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.sheet = self.sheet.default_window_insets_padding(enabled);
        self
    }

    /// Safe area above the panel and keyboard height below it, in points.
    pub fn window_insets(mut self, top: f32, bottom: f32) -> Self {
        self.sheet = self.sheet.window_insets(top, bottom);
        self
    }

    pub fn allow_dismiss(mut self, allow: bool) -> Self {
        self.sheet = self.sheet.allow_dismiss(allow);
        self
    }

    pub fn enable_nested_scroll(mut self, enabled: bool) -> Self {
        self.sheet = self.sheet.enable_nested_scroll(enabled);
        self
    }

    /// Pass zero on cancellation or set the open flag to false on commit.
    pub fn back_progress(mut self, fraction: f32) -> Self {
        self.sheet = self.sheet.back_progress(fraction);
        self
    }

    pub fn show<R>(
        self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> GlassBottomSheetResponse<R> {
        let blurred = self.paint.surface.texture.is_some();
        self.sheet
            .show_with(ctx, open, Some(&self.paint), true, |ui, _| {
                crate::material::GlassCard::sheet_content(ui, blurred, content)
            })
    }

    /// Supply the measured top padding to the body, in points. This is zero
    /// unless [Self::progressive_blur] is enabled. Apply it inside each page
    /// of a pager as needed. See [BottomSheet::show_with_padding].
    pub fn show_with_padding<R>(
        self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui, f32) -> R,
    ) -> GlassBottomSheetResponse<R> {
        let blurred = self.paint.surface.texture.is_some();
        self.sheet
            .show_with(ctx, open, Some(&self.paint), false, |ui, top| {
                crate::material::GlassCard::sheet_content(ui, blurred, |ui| content(ui, top))
            })
    }
}

impl SheetDecoration for Decoration {
    fn header_backdrop(&self) -> Option<TextureId> {
        // Buttons and tabs sample their own glass. The progressive texture
        // is specific to the header band and already includes its blur ramp.
        self.surface.texture
    }

    fn panel(&self, ui: &mut Ui, mut surface: SheetPaint) {
        if !self.sample_scrim {
            surface.scrim = Color32::TRANSPARENT;
        }
        // egui lays out the Area in 1/32 pt increments. At 3x a full
        // 1220 px sheet ends at 1219.96875 px, leaving the last pixel
        // inside the AA fringe. Compose paints at integer pixel bounds.
        surface.rect = surface.rect.round_to_pixels(ui.pixels_per_point());
        self.surface.decorate(ui, surface);
    }

    fn header(&self, ui: &Ui, header: Rect, radius: f32, mask: f32, slots: [ShapeIdx; 3]) {
        let header = header.round_to_pixels(ui.pixels_per_point());
        self.paint_band(ui, header, radius, mask, slots);
    }
}
