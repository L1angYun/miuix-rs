// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ListPopup.kt and ListPopupLayout.kt (Apache-2.0).

use egui::{Pos2, Rect, Vec2, epaint::MarginF32, pos2};

/// Start and End prefer below, then above, then centered on the anchor.
/// Top corners place the menu below the anchor, bottom corners above it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListPopupAlign {
    #[default]
    Start,
    End,
    TopStart,
    TopEnd,
    BottomStart,
    BottomEnd,
}

impl ListPopupAlign {
    pub(crate) fn margins(self) -> MarginF32 {
        match self {
            Self::Start | Self::End => MarginF32::symmetric(0., 8.),
            _ => MarginF32::ZERO,
        }
    }

    pub(crate) fn position(
        self,
        anchor: Rect,
        bounds: Rect,
        size: Vec2,
        margins: MarginF32,
        rtl: bool,
    ) -> Pos2 {
        PopupPosition {
            anchor,
            bounds,
            size,
            margins,
            align: self,
            rtl,
        }
        .default_position()
    }
}

/// Inputs to a primary menu's position provider, in logical window points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupPosition {
    /// Clipped interaction rectangle after the anchor's layer transform.
    pub anchor: Rect,
    /// Safe window intersected with the containing scaffold or host.
    pub bounds: Rect,
    /// Measured viewport, before the reveal transform.
    pub size: Vec2,
    /// Physical left, right, top and bottom clearances after resolving direction.
    pub margins: MarginF32,
    pub align: ListPopupAlign,
    pub rtl: bool,
}

/// Returns the top-left corner of the primary menu in logical window points.
/// The function is borrowed for the current pass and never retained on dismissal.
pub type PopupPositionProvider<'a> = dyn Fn(PopupPosition) -> Pos2 + 'a;

impl PopupPosition {
    /// The built-in placement, useful when customizing just one axis.
    pub fn default_position(self) -> Pos2 {
        use ListPopupAlign::*;
        let Self {
            anchor,
            bounds,
            size,
            margins,
            align,
            rtl,
        } = self;
        let end = matches!(align, End | TopEnd | BottomEnd) ^ rtl;
        let x = if end {
            anchor.right() - margins.right - size.x
        } else {
            anchor.left() + margins.left
        };
        let below = anchor.bottom() + margins.bottom;
        let above = anchor.top() - margins.top - size.y;
        let y = match align {
            TopStart | TopEnd => anchor.bottom() + margins.top,
            BottomStart | BottomEnd => anchor.top() - margins.bottom - size.y,
            _ if below + size.y <= bounds.bottom() => below,
            _ if above >= bounds.top() => above,
            _ => anchor.center().y - size.y / 2.,
        };
        self.clamp(pos2(x, y))
    }

    pub(crate) fn provided_origin(self, provider: &PopupPositionProvider<'_>) -> Pos2 {
        if self.size.x > 0. && self.size.y > 0. {
            let origin = provider(self);
            if origin.is_finite() {
                return self.clamp(origin);
            }
        }
        self.default_position()
    }

    pub(crate) fn clamp(self, origin: Pos2) -> Pos2 {
        let safe = safe_bounds(self.bounds, self.size, self.margins);
        origin.clamp(safe.min, (safe.max - self.size).max(safe.min))
    }
}

pub(crate) fn valid_margins(margins: MarginF32) -> Option<MarginF32> {
    margins.sum().is_finite().then(|| MarginF32 {
        left: margins.left.max(0.),
        right: margins.right.max(0.),
        top: margins.top.max(0.),
        bottom: margins.bottom.max(0.),
    })
}

// Release margins independently on each axis before clipping a compact panel.
pub(crate) fn safe_bounds(bounds: Rect, size: Vec2, margins: MarginF32) -> Rect {
    let available = bounds.size() - margins.sum();
    let mut safe = bounds - margins;
    for axis in 0..2 {
        if size[axis] > available[axis] {
            safe.min[axis] = bounds.min[axis];
            safe.max[axis] = bounds.max[axis];
        }
    }
    safe
}

/// Use the actually placed edges after clamping. A panel straddling the anchor
/// opens around its center rather than jumping to the requested corner.
pub(crate) fn pivot(anchor: Rect, area: Rect) -> Pos2 {
    let x = if area.left() < anchor.left() && area.right() > anchor.right() {
        anchor.center().x
    } else if (area.right() - anchor.right()).abs() < (area.left() - anchor.left()).abs() {
        area.right()
    } else {
        area.left()
    };
    area.clamp(pos2(x, anchor.center().y))
}
