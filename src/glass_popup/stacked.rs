// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassTransformPopup.kt and GlassPopupSurface.kt.

//! Update a covered panel without mounting another egui popup or its dismiss
//! target. Only a new content version enters this path after the first drawing.

use super::{GlassPopup, Picture, RecordedRows, Reveal, TextStyles, dark_background, popup_rows};
use crate::list_popup::inert_popup_ui;
use egui::{
    Color32, LayerId, Order, Rect, Ui, UiStackInfo, Vec2, emath::TSTransform, scroll_area::State,
    vec2,
};

const RECORDING: &str = "miuix.glass.stacked.recording";

pub(super) fn recording_offset(ui: &Ui) -> Option<Vec2> {
    if ui.is_enabled() {
        return None;
    }
    ui.stack()
        .iter()
        .find_map(|s| s.tags().get_downcast::<Vec2>(RECORDING).copied())
}

impl GlassPopup<'_> {
    pub(super) fn record_stacked<R>(
        &self,
        state: &mut Reveal,
        parent: LayerId,
        host: Rect,
        styles: Option<TextStyles>,
        content: impl FnOnce(&mut Ui) -> R,
    ) {
        let ctx = &self.anchor.ctx;
        let previous = state.picture.take();
        let layer = LayerId::new(Order::Background, parent.id.with(RECORDING));
        // Retain the coordinates of the clicked row. The existing host refit
        // then moves the primary and secondary pictures together, even in RTL.
        let bounds = previous.as_ref().map_or_else(
            || {
                let limits = self.sizing.constrained(host, ctx.pixels_per_point());
                let width = self
                    .width
                    .unwrap_or(limits.min_width)
                    .clamp(limits.min_width, limits.max_width);
                let bounds = self.placement(host)(vec2(width, limits.max_height));
                self.row_layout(host, bounds)
            },
            |p| p.area,
        );
        let offset = previous
            .as_ref()
            .and_then(|p| State::load(ctx, p.scroll))
            .map_or(Vec2::ZERO, |s| s.offset);
        let start = ctx.graphics_mut(|g| g.entry(layer).next_idx());
        let info = UiStackInfo::default().with_tag_value(RECORDING, offset);
        let (area, scroll, palette, mask) = inert_popup_ui(ctx, layer, bounds, info, |ui| {
            ui.set_width(bounds.width());
            let palette = crate::Palette::of(ui);
            let mask = if dark_background(crate::Colors::of(ui).background) {
                Color32::BLACK
            } else {
                Color32::WHITE
            };
            let draw = |ui: &mut Ui| {
                let (_, scroll, _) = popup_rows(
                    ui,
                    bounds.height(),
                    self.padding,
                    self.rtl,
                    Some(false),
                    content,
                );
                scroll
            };
            let temporary = if let Some(styles) = styles {
                styles.scope(ui, draw).inner
            } else {
                draw(ui)
            };
            ctx.data_mut(|d| d.remove::<State>(temporary));
            if let Some(p) = &previous {
                (bounds, p.scroll, palette, mask)
            } else {
                // The caller can start in the stacked state. Capture once,
                // then translate the measured rows without a live sizing pass.
                let area = self.placement(host)(ui.min_rect().size().min(bounds.size()));
                let area = self.row_layout(host, area);
                let shift = TSTransform::from_translation(area.min - bounds.min);
                ctx.graphics_mut(|g| {
                    let list = g.entry(layer);
                    list.transform_range(start, list.next_idx(), shift);
                });
                (area, temporary, palette, mask)
            }
        });
        let original_host = previous.as_ref().map_or(host, |p| p.rows.host);
        state.picture = Some(Picture {
            area,
            replay: area,
            palette,
            mask,
            scroll,
            rows: RecordedRows::capture(
                ctx,
                layer,
                start.0,
                original_host,
                previous.map(|p| p.rows),
            ),
        });
    }
}
