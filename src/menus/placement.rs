// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ListPopup.kt, ListPopupLayout.kt, CascadingListPopupLayout.kt,
// CascadingMorphContent.kt and MorphHeaderRow.kt in compose-miuix-ui (Apache-2.0).

pub use crate::list_popup::{PopupPosition, PopupPositionProvider};
use crate::{
    ListPopupAlign,
    list_popup::{pivot, safe_bounds, valid_margins},
};
use egui::epaint::MarginF32;
use egui::{Popup, Pos2, Rect, Response, Vec2, emath::TSTransform, lerp, pos2, vec2};

#[cfg(test)]
mod tests;

const MIN_WIDTH: f32 = 200.;
const MAX_WIDTH: f32 = 288.;
const MIN_HEIGHT: f32 = 50.;
const CORNER: f32 = 16.;
const OUTER_PADDING: f32 = 20.;
const INNER_PADDING: f32 = 12.;

/// Measurement and placement in window coordinates, in egui logical points.
/// Start with the safe window, then use [Self::bounds] for each nested host.
#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct MenuPlacement {
    anchor: Rect,
    visible: Rect,
    align: ListPopupAlign,
    margin: Option<MarginF32>,
    rtl: bool,
    min_width: f32,
    max_height: Option<f32>,
    constrain_height: bool,
    cascading: bool,
}

impl MenuPlacement {
    /// Preferences use end alignment and an eight-point vertical gap.
    pub fn new(anchor: Rect, visible: Rect) -> Self {
        Self {
            anchor: normalized(anchor),
            visible: normalized(visible),
            align: ListPopupAlign::End,
            margin: None,
            rtl: false,
            min_width: MIN_WIDTH,
            max_height: None,
            constrain_height: false,
            cascading: false,
        }
    }

    /// Use the clipped interaction rectangle after applying the layer transform.
    pub fn from_response(response: &Response) -> Self {
        let anchor = Popup::from_response(response)
            .get_anchor_rect()
            .unwrap_or(response.rect);
        Self::new(anchor, response.ctx.screen_rect())
    }

    // Both Compose list layouts use parent.positionInWindow() + parent.size.
    // Scrolling clips the hit target, not the measured size of the parent.
    // Custom providers retain the documented egui interaction rectangle.
    pub(crate) fn for_popup(
        response: &Response,
        provider: Option<&PopupPositionProvider<'_>>,
    ) -> Self {
        if provider.is_some() {
            return Self::from_response(response);
        }
        let rect = response.rect;
        let origin = response
            .ctx
            .layer_transform_to_global(response.layer_id)
            .map_or(rect.min, |transform| transform * rect.min);
        Self::new(
            Rect::from_min_size(origin, rect.size()),
            response.ctx.screen_rect(),
        )
    }

    pub fn anchor(self) -> Rect {
        self.anchor
    }

    pub fn visible(self) -> Rect {
        self.visible
    }

    pub fn bounds(mut self, host: Rect) -> Self {
        self.visible = normalized(self.visible.intersect(host));
        self
    }

    pub fn align(mut self, align: ListPopupAlign) -> Self {
        self.align = align;
        self
    }

    pub fn rtl(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }

    /// Override horizontal and vertical margins at both the anchor and host.
    pub fn margin(self, margin: Vec2) -> Self {
        self.margin_sides(margin.into())
    }

    /// Set physical clearances for both panels, before measurement.
    pub fn margin_sides(mut self, margins: MarginF32) -> Self {
        if let Some(valid) = valid_margins(margins) {
            self.margin = Some(valid);
        }
        self
    }

    fn margins(self) -> MarginF32 {
        self.margin.unwrap_or_else(|| self.align.margins())
    }

    pub fn min_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.min_width = width.max(0.);
        }
        self
    }

    /// A non-finite height clears the explicit limit.
    pub fn max_height(mut self, height: f32) -> Self {
        self.max_height = height.is_finite().then_some(height);
        self
    }

    /// Window popups always reserve the vertical margins. Overlay popups
    /// may release them to honor an explicit height on a small host.
    pub fn constrain_height_to_viewport(mut self, constrain: bool) -> Self {
        self.constrain_height = constrain;
        self
    }

    /// Cascading menus measure both panels with a zero minimum height.
    pub fn cascading(mut self, cascading: bool) -> Self {
        self.cascading = cascading;
        self
    }

    pub fn constraints(self) -> MenuConstraints {
        let available = (self.visible.size() - self.margins().sum()).max(Vec2::ZERO);
        let height = match self.max_height {
            None => available.y,
            Some(requested) => {
                let limit = if self.constrain_height {
                    available.y
                } else {
                    self.visible.height()
                };
                requested.max(MIN_HEIGHT).min(limit)
            }
        };
        // ListPopupColumn allows a larger parent minimum to override its
        // intrinsic width cap. A compact host still has final say.
        let width = self.min_width.max(MAX_WIDTH).min(available.x);
        MenuConstraints {
            min: vec2(
                self.min_width.min(width),
                if self.cascading {
                    0.
                } else {
                    MIN_HEIGHT.min(height)
                },
            ),
            max: vec2(width, height),
        }
    }

    /// Measure, then prefer below, above, or centered over the anchor.
    /// Explicit corner alignments select a side before edge clamping.
    pub fn primary(self, natural_size: Vec2) -> MenuLayout {
        self.primary_position(natural_size).resolve(None)
    }

    /// Supply a measured primary position without changing the anchor used
    /// for the reveal. Secondary placement still follows the selected row.
    pub fn primary_with(
        self,
        natural_size: Vec2,
        provider: &PopupPositionProvider<'_>,
    ) -> MenuLayout {
        self.primary_position(natural_size).resolve(Some(provider))
    }

    pub(crate) fn primary_position(self, natural_size: Vec2) -> PopupPosition {
        PopupPosition {
            anchor: self.anchor,
            bounds: self.visible,
            size: self.constraints().fit(natural_size),
            margins: self.margins(),
            align: self.align,
            rtl: self.rtl,
        }
    }

    /// Measure the submenu at least as wide as the primary. The row belongs
    /// to the unscaled primary layer, including any current scroll offset.
    pub fn secondary(
        self,
        primary: Rect,
        anchor_row: Rect,
        natural_size: Vec2,
    ) -> CascadingMenuLayout {
        let primary = normalized(primary);
        let anchor = normalized(anchor_row);
        let size = self
            .cascading(true)
            .min_width(primary.width())
            .constraints()
            .fit(natural_size);
        let secondary = secondary_rect(anchor, size, self.visible, self.margins(), self.rtl);
        CascadingMenuLayout {
            primary,
            anchor,
            secondary,
            union: primary.union(secondary),
        }
    }

    /// Use a separate animation fraction for the faster chevron spring.
    pub fn arrow_rotation_degrees(self, fraction: f32) -> f32 {
        fraction * super::CascadingPopupDefaults::arrow_rotation_degrees(self.rtl)
    }
}

impl PopupPosition {
    pub(crate) fn resolve(self, provider: Option<&PopupPositionProvider<'_>>) -> MenuLayout {
        let origin = provider.map_or_else(|| self.default_position(), |f| self.provided_origin(f));
        MenuLayout::resolve(self.anchor, Rect::from_min_size(origin, self.size))
    }
}

fn normalized(rect: Rect) -> Rect {
    if rect.is_finite() && rect.size().is_finite() {
        Rect::from_min_max(rect.min, rect.max.max(rect.min))
    } else {
        Rect::ZERO
    }
}

/// The size available to the menu, before its scrollable body is measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuConstraints {
    pub min: Vec2,
    pub max: Vec2,
}

impl MenuConstraints {
    pub fn fit(self, natural_size: Vec2) -> Vec2 {
        natural_size.max(self.min).min(self.max)
    }
}

/// Final placement and directional reveal pivot after edge clamping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuLayout {
    pub rect: Rect,
    /// Window-space scale origin.
    pub pivot: Pos2,
    /// The same origin relative to the popup, in 0..=1 on each axis.
    pub pivot_fraction: Vec2,
    pub show_below: bool,
    pub show_above: bool,
    pub right_aligned: bool,
}

impl MenuLayout {
    /// Resolve the reveal origin from the actual rect if the host has moved
    /// the popup after measurement.
    pub fn resolve(anchor: Rect, rect: Rect) -> Self {
        let anchor = normalized(anchor);
        let rect = normalized(rect);
        let pivot = pivot(anchor, rect);
        let right_aligned =
            (rect.right() - anchor.right()).abs() < (rect.left() - anchor.left()).abs();
        let x = if rect.width() > 0. {
            (pivot.x - rect.left()) / rect.width()
        } else {
            f32::from(right_aligned)
        };
        let y = if rect.height() > 0. {
            (pivot.y - rect.top()) / rect.height()
        } else {
            0.
        };
        let show_below =
            rect.top() >= anchor.bottom() || (y == 0. && rect.bottom() > anchor.bottom());
        let show_above = !show_below
            && (rect.bottom() <= anchor.top() || (y == 1. && rect.top() < anchor.top()));
        Self {
            rect,
            pivot,
            pivot_fraction: vec2(x, y),
            show_below,
            show_above,
            right_aligned,
        }
    }

    /// A spring can overshoot the final scale. The reveal clip stays within
    /// the scaled content even on those frames.
    pub fn reveal(self, fraction: f32) -> (TSTransform, Rect) {
        let scale = 0.15 + 0.85 * fraction.max(0.);
        let transform = TSTransform::new(self.pivot.to_vec2() * (1. - scale), scale);
        let t = fraction.clamp(0., 1.);
        let band = self
            .rect
            .with_min_y(lerp(self.pivot.y..=self.rect.top(), t))
            .with_max_y(lerp(self.pivot.y..=self.rect.bottom(), t));
        (transform, transform * band)
    }
}

// A cascading menu overlays the selected row. When there is no room at
// its leading edge, the upstream LTR and RTL fallback rules are asymmetric.
fn secondary_rect(anchor: Rect, size: Vec2, visible: Rect, margin: MarginF32, rtl: bool) -> Rect {
    let safe = safe_bounds(visible, size, margin);
    let last = (safe.max - size).max(safe.min);
    let x = if rtl {
        if anchor.right() - size.x >= safe.left() {
            anchor.right() - size.x
        } else if anchor.left() + size.x <= safe.right() {
            anchor.left()
        } else {
            last.x
        }
    } else if anchor.left() + size.x <= safe.right() {
        anchor.left()
    } else if anchor.right() - size.x >= safe.left() {
        last.x
    } else {
        safe.left()
    };
    let y = if anchor.top() + size.y <= safe.bottom() {
        anchor.top()
    } else if anchor.bottom() - size.y >= safe.top() {
        anchor.bottom() - size.y
    } else {
        last.y
    };
    Rect::from_min_size(pos2(x, y).clamp(safe.min, last), size)
}

/// The union keeps the moving surface alive even when the original row
/// lies outside the final submenu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CascadingMenuLayout {
    pub primary: Rect,
    pub anchor: Rect,
    pub secondary: Rect,
    pub union: Rect,
}

impl CascadingMenuLayout {
    /// Pass first/last relative to the whole list, skipping empty groups.
    pub fn morph(self, fraction: f32, first: bool, last: bool) -> MenuMorph {
        let t = fraction.clamp(0., 1.);
        let rect = Rect::from_min_max(
            self.anchor.min.lerp(self.secondary.min, t),
            self.anchor.max.lerp(self.secondary.max, t),
        );
        MenuMorph {
            rect,
            content: Rect::from_min_size(rect.min, self.secondary.size()),
            top_radius: if first { CORNER } else { CORNER * t },
            bottom_radius: if last { CORNER } else { CORNER * t },
            primary_scale: super::CascadingPopupDefaults::primary_scale(t),
            header_padding_top: if first {
                OUTER_PADDING
            } else {
                lerp(INNER_PADDING..=OUTER_PADDING, t)
            },
            fraction: t,
            anchor_height: self.anchor.height(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuMorph {
    /// Interpolated surface clip.
    pub rect: Rect,
    /// The content slides at its final width instead of reflowing each frame.
    pub content: Rect,
    pub top_radius: f32,
    pub bottom_radius: f32,
    pub primary_scale: f32,
    pub header_padding_top: f32,
    fraction: f32,
    anchor_height: f32,
}

impl MenuMorph {
    /// Height of the entire clickable header, including its animated padding.
    pub fn header_height(self, label_height: f32) -> f32 {
        let intrinsic = label_height.max(0.) + OUTER_PADDING + INNER_PADDING;
        if self.anchor_height <= 0. {
            intrinsic
        } else {
            lerp(self.anchor_height..=intrinsic, self.fraction)
        }
    }
}
