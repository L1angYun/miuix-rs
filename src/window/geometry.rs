// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from WindowComponentHost.kt, MiuixWindowContentDecoration.kt,
// MiuixWindowInfo.kt, MiuixWindowProperties.kt,
// UndecoratedWindowResizer.kt, LinuxWindowResizeOperation.kt and
// LinuxFallbackWindowMover.kt (Apache-2.0).

use super::{CaptionButtonsAlign, MIUIX_CAPTION_BAR_HEIGHT};
use egui::{Pos2, Rect, Vec2};

/// Logical dimensions and flags shared by the host window and its caption.
/// The host owns platform styling and applies the minimum size in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MiuixWindowProperties {
    pub min_size: Vec2,
    pub caption_bar_height: f32,
    /// Defaults to the caption height.
    pub caption_button_height: Option<f32>,
    pub caption_buttons_visible: bool,
    pub caption_button_is_dark_theme: Option<bool>,
    pub minimize_button_enabled: bool,
    pub maximize_or_restore_button_enabled: bool,
    pub moveable: bool,
    pub extra_display_scale: f32,
    pub extra_font_scale: f32,
}

impl Default for MiuixWindowProperties {
    fn default() -> Self {
        Self {
            min_size: Vec2::ZERO,
            caption_bar_height: MIUIX_CAPTION_BAR_HEIGHT,
            caption_button_height: None,
            caption_buttons_visible: true,
            caption_button_is_dark_theme: None,
            minimize_button_enabled: true,
            maximize_or_restore_button_enabled: true,
            moveable: true,
            extra_display_scale: 1.0,
            extra_font_scale: 1.0,
        }
    }
}

impl MiuixWindowProperties {
    pub fn constrain_size(self, requested: Vec2) -> Vec2 {
        requested.max(self.min_size).max(Vec2::ZERO)
    }

    /// Resolve scale factors against the original, unmodified host values.
    pub fn density(self, pixels_per_point: f32, font_scale: f32) -> Option<WindowDensity> {
        let density = WindowDensity {
            pixels_per_point: pixels_per_point * self.extra_display_scale,
            font_scale: font_scale * self.extra_font_scale,
        };
        [
            pixels_per_point,
            font_scale,
            density.pixels_per_point,
            density.font_scale,
        ]
        .iter()
        .all(|v| v.is_finite() && *v > 0.0)
        .then_some(density)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowDensity {
    pub pixels_per_point: f32,
    pub font_scale: f32,
}

/// Geometric information shared by caption content and the desktop host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MiuixWindowInfo {
    pub caption_bar_height: f32,
    pub caption_buttons_align: CaptionButtonsAlign,
    pub caption_buttons_full_width: f32,
}

impl Default for MiuixWindowInfo {
    fn default() -> Self {
        Self {
            caption_bar_height: MIUIX_CAPTION_BAR_HEIGHT,
            caption_buttons_align: CaptionButtonsAlign::End,
            caption_buttons_full_width: 0.0,
        }
    }
}

/// Client area used by components presented in a custom window.
/// Insets are physical sides in logical points, including any caption.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowComponentFrame {
    pub insets: crate::SafeInsets,
    pub top_corner_radius: f32,
    pub bottom_corner_radius: f32,
}

impl WindowComponentFrame {
    const TAG: &'static str = "miuix.window.component_frame";

    /// Resolve the client rectangle against this frame's current viewport.
    pub fn bounds(self, window: Rect) -> Rect {
        self.insets.apply(window)
    }

    /// A rectangular egui child can still win a pointer hit in a clipped
    /// corner. Test the host contour in global coordinates before dispatch.
    pub(crate) fn clipped_corner(self, window: Rect, pos: Pos2) -> bool {
        (self.top_corner_radius > 0. || self.bottom_corner_radius > 0.)
            && self.bounds(window).contains(pos)
            && !crate::material::clip::PreparedClip::new(&self.outline(window)).contains(pos)
    }

    /// Clockwise squircle contour, empty when the padding consumes the window.
    pub fn outline(self, window: Rect) -> Vec<Pos2> {
        let top = self.top_corner_radius;
        let bottom = self.bottom_corner_radius;
        // Compose scales an oversized vertical pair before capping each
        // corner at half the shorter side of the inset client area.
        crate::GlassShape::corners(top, top, bottom, bottom).contour(self.bounds(window), false)
    }

    /// Nearest frame supplied by [Self::scope] in this owner UI.
    pub fn of(ui: &egui::Ui) -> Option<Self> {
        ui.stack()
            .iter()
            .find_map(|node| node.tags().get_downcast::<Self>(Self::TAG).copied())
    }

    pub(crate) fn attach(self, info: egui::UiStackInfo) -> egui::UiStackInfo {
        info.with_tag_value(Self::TAG, self)
    }

    fn clips_click(self, ui: &egui::Ui) -> bool {
        if !ui.is_enabled() || (self.top_corner_radius <= 0. && self.bottom_corner_radius <= 0.) {
            return false;
        }
        let ctx = ui.ctx();
        let Some(pos) = ctx.input(|i| {
            let pointer = &i.pointer;
            pointer
                .interact_pos()
                .filter(|_| pointer.any_click() && !pointer.any_down())
        }) else {
            return false;
        };
        if !self.clipped_corner(ctx.screen_rect(), pos) {
            return false;
        }
        // A disjoint sibling can share this layer. Use the scope's last
        // allocation so that a click elsewhere remains visible to its UI.
        let scope = ui.response().interact_rect;
        ctx.interaction_snapshot(|hits| {
            if hits.dragged.is_some() || hits.drag_stopped.is_some() {
                None
            } else {
                hits.clicked
            }
        })
        .and_then(|id| ctx.read_response(id))
        .is_some_and(|hit| {
            hit.layer_id == ui.layer_id()
                // A custom control can use ui.interact without allocating space.
                && (!scope.is_positive() || scope.intersect(hit.interact_rect).is_positive())
        })
    }

    /// Provide geometry to descendant window components. The owner keeps
    /// its painting and input behavior even when the radii are nonzero.
    /// For a layer clipped to this frame, see [Self::scope_with_corner_click_filter].
    ///
    /// ```
    /// # fn show(ui: &mut egui::Ui, open: &mut bool) {
    /// let frame = miuix::MiuixWindowInfo::default()
    ///     .component_frame(miuix::SafeInsets::default(), 12.);
    /// frame.scope(ui, |ui| {
    ///     miuix::BottomSheet::new("downloads")
    ///         .window(true)
    ///         .show_in_ui(ui, open, |ui| ui.label("Downloads"));
    /// });
    /// # }
    /// ```
    pub fn scope<R>(
        self,
        ui: &mut egui::Ui,
        content: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let info = self.attach(egui::UiStackInfo::default());
        ui.scope_builder(egui::UiBuilder::new().ui_stack_info(info), content)
    }

    /// Like [Self::scope], for a host that already clips this layer to
    /// [Self::outline]. When an ordinary click ends in a clipped corner,
    /// content runs without pointer state. Raw events and keyboard actions
    /// remain available. This does not mask hover or drag initiation.
    pub fn scope_with_corner_click_filter<R>(
        self,
        ui: &mut egui::Ui,
        content: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        self.scope(ui, |ui| {
            let _guard = self.clips_click(ui).then(|| CornerClick::hide(ui.ctx()));
            content(ui)
        })
    }
}

// egui builds the CLICKED response flag from the pointer's release events.
// Keep the UI enabled and the keyboard, focus, close requests and output live.
struct CornerClick {
    ctx: egui::Context,
    viewport: egui::ViewportId,
    pointer: egui::PointerState,
}

impl CornerClick {
    fn hide(ctx: &egui::Context) -> Self {
        Self {
            ctx: ctx.clone(),
            viewport: ctx.viewport_id(),
            pointer: ctx.input_mut(|i| std::mem::take(&mut i.pointer)),
        }
    }
}

impl Drop for CornerClick {
    fn drop(&mut self) {
        self.ctx.input_mut_for(self.viewport, |i| {
            std::mem::swap(&mut self.pointer, &mut i.pointer);
        });
    }
}

/// Resolved geometry of a caption bar.
///
/// Paint the background over `rect`, center or align title content inside
/// `content_rect`, and reserve `buttons_rect` for caption controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptionBarLayout {
    pub rect: Rect,
    pub content_rect: Rect,
    pub buttons_rect: Rect,
}

impl MiuixWindowInfo {
    /// Add the caption to the host's client insets. A visible caption owns
    /// the upper corners, so the layer immediately below it has a flat top.
    pub fn component_frame(
        self,
        mut client_insets: crate::SafeInsets,
        corner_radius: f32,
    ) -> WindowComponentFrame {
        let caption = self.caption_bar_height.max(0.);
        client_insets.top = client_insets.top.max(0.) + caption;
        let radius = corner_radius.max(0.);
        WindowComponentFrame {
            insets: client_insets,
            top_corner_radius: if caption == 0. { radius } else { 0. },
            bottom_corner_radius: radius,
        }
    }

    /// Reject a hidden or unmeasurable caption.
    pub fn caption_rect(self, bounds: Rect) -> Option<Rect> {
        if !self.caption_bar_height.is_finite()
            || self.caption_bar_height <= 0.0
            || !bounds.min.is_finite()
            || !bounds.width().is_finite()
            || !bounds.is_positive()
        {
            return None;
        }

        let mut rect = bounds;
        rect.max.y = (bounds.min.y + self.caption_bar_height).min(bounds.max.y);
        Some(rect)
    }

    /// Reserve native or custom controls on the correct side for the layout.
    pub fn caption_bar(self, bounds: Rect, rtl: bool) -> Option<CaptionBarLayout> {
        let rect = self.caption_rect(bounds)?;
        let width = self.caption_buttons_full_width.max(0.0).min(rect.width());

        let reserve_left = (self.caption_buttons_align == CaptionButtonsAlign::Start) != rtl;

        let mut content_rect = rect;
        let mut buttons_rect = rect;

        if reserve_left {
            let split = (rect.min.x + width).min(rect.max.x);
            content_rect.min.x = split;
            buttons_rect.max.x = split;
        } else {
            let split = (rect.max.x - width).max(rect.min.x);
            content_rect.max.x = split;
            buttons_rect.min.x = split;
        }

        Some(CaptionBarLayout {
            rect,
            content_rect,
            buttons_rect,
        })
    }
}

/// The resize operation requested from the desktop host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowResizeEdge {
    #[default]
    None,
    Left,
    Top,
    Right,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl WindowResizeEdge {
    /// Hit-test the interior border in points. Pass zero in fullscreen or
    /// when maximized. Right and bottom edges exclude the outer boundary.
    pub fn hit_test(window: Rect, pointer: Pos2, thickness: f32) -> Self {
        if !thickness.is_finite()
            || thickness <= 0.0
            || !window.is_finite()
            || !(window.left()..window.right()).contains(&pointer.x)
            || !(window.top()..window.bottom()).contains(&pointer.y)
        {
            return Self::None;
        }

        let x = thickness.min(window.width() * 0.5);
        let y = thickness.min(window.height() * 0.5);

        let left = pointer.x < window.min.x + x;
        let right = pointer.x >= window.max.x - x;
        let top = pointer.y < window.min.y + y;
        let bottom = pointer.y >= window.max.y - y;

        match (left, right, top, bottom) {
            (true, _, true, _) => Self::TopLeft,
            (_, true, true, _) => Self::TopRight,
            (true, _, _, true) => Self::BottomLeft,
            (_, true, _, true) => Self::BottomRight,
            (true, _, _, _) => Self::Left,
            (_, true, _, _) => Self::Right,
            (_, _, true, _) => Self::Top,
            (_, _, _, true) => Self::Bottom,
            _ => Self::None,
        }
    }

    /// The cursor the host can display over this resize region.
    pub const fn cursor_icon(self) -> Option<egui::CursorIcon> {
        use egui::CursorIcon;

        match self {
            Self::None => None,
            Self::Left | Self::Right => Some(CursorIcon::ResizeHorizontal),
            Self::Top | Self::Bottom => Some(CursorIcon::ResizeVertical),
            Self::TopLeft | Self::BottomRight => Some(CursorIcon::ResizeNwSe),
            Self::TopRight | Self::BottomLeft => Some(CursorIcon::ResizeNeSw),
        }
    }
    /// Recompute from the original screen bounds and total pointer travel.
    /// When clamped, the edge opposite the grabbed edge stays fixed.
    pub fn resize(self, start: Rect, delta: Vec2, min_size: Vec2) -> Rect {
        use WindowResizeEdge::*;
        let mut rect = start;
        if !delta.is_finite() || !min_size.is_finite() {
            return start;
        }
        let min = min_size.max(Vec2::ZERO);
        match self {
            Left | TopLeft | BottomLeft => {
                rect.min.x = (start.min.x + delta.x).min(start.max.x - min.x)
            }
            Right | TopRight | BottomRight => {
                rect.max.x = (start.max.x + delta.x).max(start.min.x + min.x)
            }
            _ => {}
        }
        match self {
            Top | TopLeft | TopRight => {
                rect.min.y = (start.min.y + delta.y).min(start.max.y - min.y)
            }
            Bottom | BottomLeft | BottomRight => {
                rect.max.y = (start.max.y + delta.y).max(start.min.y + min.y)
            }
            _ => {}
        }
        rect
    }
}

/// Pointer anchor for a host implementing window movement itself. Pass the
/// restored size when a drag begins on a maximized window. Keep the horizontal
/// fraction under the pointer and the vertical offset within the caption.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowDrag {
    size: Vec2,
    anchor: Vec2,
}

impl WindowDrag {
    pub fn new(start: Rect, press: Pos2, restored_size: Option<Vec2>) -> Self {
        let size = restored_size
            .filter(|s| s.is_finite() && s.min_elem() > 0.0)
            .unwrap_or(start.size());
        let mut anchor = press - start.min;
        if start.width() > 0.0 {
            anchor.x *= size.x / start.width();
        }
        Self { size, anchor }
    }

    pub fn bounds_at(self, pointer: Pos2) -> Rect {
        Rect::from_min_size(pointer - self.anchor, self.size)
    }
}
