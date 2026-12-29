// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassTransformPopup.kt and GlassPopupSurface.kt.

//! Update a covered panel without mounting another egui popup or its dismiss
//! target. Only a new content version enters this path after the first drawing.

use super::{GlassPopup, Picture, RecordedRows, Reveal, TextStyles, dark_background, popup_rows};
use egui::{
    Color32, Context, LayerId, Order, Rect, Ui, UiBuilder, UiStackInfo, Vec2, emath::TSTransform,
    scroll_area::State, vec2,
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

// Disabled widgets ignore ordinary clicks. Custom rows can still consume keys,
// emit value announcements or call request_focus directly. Keep those effects
// local to the recording, including on an early return from the row closure.
fn paint_only<R>(ctx: &Context, draw: impl FnOnce() -> R) -> R {
    struct Restore<F: FnMut()>(F);
    impl<F: FnMut()> Drop for Restore<F> {
        fn drop(&mut self) {
            (self.0)();
        }
    }

    let focus = ctx.memory(|m| m.focused());
    let mut output = Default::default();
    let mut events = Default::default();
    let mut raw = Default::default();
    let mut pointer = Default::default();
    let mut keys = Default::default();
    let mut wheel = Vec2::ZERO;
    let mut smooth = Vec2::ZERO;
    let mut swap = || {
        use std::mem::swap;
        ctx.input_mut(|i| {
            swap(&mut i.events, &mut events);
            swap(&mut i.raw.events, &mut raw);
            swap(&mut i.pointer, &mut pointer);
            swap(&mut i.keys_down, &mut keys);
            swap(&mut i.raw_scroll_delta, &mut wheel);
            swap(&mut i.smooth_scroll_delta, &mut smooth);
        });
        ctx.output_mut(|o| swap(&mut o.events, &mut output));
    };
    swap();
    let _restore = Restore(|| {
        swap();
        ctx.memory_mut(|m| {
            if m.focused() != focus {
                if let Some(next) = m.focused() {
                    m.surrender_focus(next);
                }
                if let Some(previous) = focus {
                    m.request_focus(previous);
                }
            }
        });
    });
    draw()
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
                self.placement(host)(vec2(width, limits.max_height))
            },
            |p| p.area,
        );
        let offset = previous
            .as_ref()
            .and_then(|p| State::load(ctx, p.scroll))
            .map_or(Vec2::ZERO, |s| s.offset);
        let start = ctx.graphics_mut(|g| g.entry(layer).next_idx());
        let (area, scroll, palette, mask) = paint_only(ctx, || {
            let info = UiStackInfo::default().with_tag_value(RECORDING, offset);
            let mut ui = Ui::new(
                ctx.clone(),
                layer.id,
                UiBuilder::new()
                    .layer_id(layer)
                    .max_rect(bounds)
                    .ui_stack_info(info)
                    .closable()
                    .disabled(),
            );
            ui.set_opacity(1.);
            ui.set_width(bounds.width());
            let palette = crate::Palette::of(&ui);
            let mask = if dark_background(crate::Colors::of(&ui).background) {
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
                styles.scope(&mut ui, draw).inner
            } else {
                draw(&mut ui)
            };
            ctx.data_mut(|d| d.remove::<State>(temporary));
            if let Some(p) = &previous {
                (bounds, p.scroll, palette, mask)
            } else {
                // The caller can start in the stacked state. Capture once,
                // then translate the measured rows without a live sizing pass.
                let area = self.placement(host)(ui.min_rect().size().min(bounds.size()));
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
