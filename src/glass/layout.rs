// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop placement for GlassBarItemContent. The row distributes rounding
//! remainders in logical order before it measures the inner centered Column.

use super::{INSET, centered};
use crate::{
    navigation::weighted_slot,
    typography::{TextStyle, mask::platform_label},
};
use egui::{Color32, Galley, Painter, Rect, Ui, emath::GuiRounding, pos2};
use std::sync::Arc;

pub(super) fn cell(
    left: f32,
    width: f32,
    index: usize,
    count: usize,
    rtl: bool,
    density: f32,
) -> (f32, f32) {
    let inset = INSET.round_to_pixels(density);
    let usable = (width - 2. * inset).max(0.);
    let (offset, size) = weighted_slot(usable, count as f32, index, density);
    let start = inset + offset;
    (left + if rtl { width - start - size } else { start }, size)
}

pub(super) fn icon_top(ui: &Ui, bar: Rect, icon: f32, caption: Option<&Galley>) -> f32 {
    let density = ui.pixels_per_point();
    let label = caption.map_or(0., |g| g.size().y.round_to_pixels(density));
    bar.top() + centered(bar.height() - icon - label, density)
}

pub(super) fn label(
    ui: &Ui,
    painter: &Painter,
    g: &Arc<Galley>,
    size: f32,
    bounds: Rect,
    color: Color32,
) {
    let style = TextStyle::new(size);
    let offset = style.galley_offset(ui, g);
    let origin = pos2(bounds.center().x - g.rect.center().x, bounds.top()) + offset;
    if let Some(row) = g.rows.first()
        && let Some(first) = row.glyphs.first()
        && platform_label(
            painter,
            g,
            pos2(bounds.center().x, origin.y + row.pos.y + first.pos.y),
            color,
        )
    {
        return;
    }
    painter.galley_with_override_text_color(origin, g.clone(), color);
}
