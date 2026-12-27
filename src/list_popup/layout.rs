// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ListPopup.kt and ListPopupLayout.kt (Apache-2.0).

use egui::{Pos2, Rect, Vec2, pos2, vec2};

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
    pub(crate) fn margins(self) -> Vec2 {
        match self {
            Self::Start | Self::End => vec2(0., 8.),
            _ => Vec2::ZERO,
        }
    }

    pub(crate) fn position(
        self,
        anchor: Rect,
        bounds: Rect,
        size: Vec2,
        margin: Vec2,
        rtl: bool,
    ) -> Pos2 {
        let end = matches!(self, Self::End | Self::TopEnd | Self::BottomEnd) ^ rtl;
        let x = if end {
            anchor.right() - margin.x - size.x
        } else {
            anchor.left() + margin.x
        };
        let below = anchor.bottom() + margin.y;
        let above = anchor.top() - margin.y - size.y;
        let y = match self {
            Self::TopStart | Self::TopEnd => below,
            Self::BottomStart | Self::BottomEnd => above,
            _ if below + size.y <= bounds.bottom() => below,
            _ if above >= bounds.top() => above,
            _ => anchor.center().y - size.y / 2.,
        };
        // On compact hosts release a margin before clipping the panel itself.
        let clamp = |x: f32, start: f32, end: f32, size: f32, margin: f32| {
            let room = end - start - size;
            let inset = if room >= 2. * margin { margin } else { 0. };
            x.clamp(start + inset, (end - inset - size).max(start + inset))
        };
        pos2(
            clamp(x, bounds.left(), bounds.right(), size.x, margin.x),
            clamp(y, bounds.top(), bounds.bottom(), size.y, margin.y),
        )
    }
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
