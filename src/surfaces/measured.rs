// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the two BasicComponent action slots.

use super::{Align, Color32, Layout, Preference, Rect, TextStyle, Ui, UiBuilder, vec2};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default)]
struct Slots {
    header: f32,
    inset: f32,
    start: f32,
    end: f32,
}

fn offset(slot: f32, header: f32, scale: f32) -> f32 {
    ((header - slot) * scale * 0.5 + 0.001).floor() / scale
}

impl Preference<'_> {
    pub(super) fn measured_slots<R>(
        &mut self,
        ui: &mut Ui,
        start: Option<impl FnOnce(&mut Ui)>,
        trailing: impl FnOnce(&mut Ui) -> R,
        colors: (Color32, Color32),
        rtl: bool,
    ) -> R {
        let scale = ui.pixels_per_point();
        let dp = |value: f32| (value * scale).round() / scale;
        let top = dp(self.margin.top as f32);
        let bottom = dp(self.margin.bottom as f32);
        let minimum = if self.above_track { 0. } else { dp(56.) };
        let gap = dp(8.);
        let title_style = TextStyle::new(17.).medium();
        let summary_style = TextStyle::new(14.);
        let one_line = title_style.line_height_for(ui)
            + self
                .summary
                .map_or(0., |_| summary_style.line_height_for(ui));
        let width = ui.available_width().max(0.);
        let left = dp(self.margin.left as f32).min(width * 0.45);
        let right = dp(self.margin.right as f32).min(width * 0.45);
        let origin = ui.min_rect().min;
        let mut area = Rect::from_min_size(
            origin + vec2(left, top),
            vec2((width - left - right).max(0.), one_line),
        );
        let bottom_action = self.bottom.is_some();
        let row_height = |content: f32| {
            if bottom_action {
                content
            } else {
                content.max(minimum - top - bottom)
            }
        };
        // Cached positions only help place immediate-mode children.
        // Always measure current intrinsic sizes from scratch.
        let slot_id = ui.unique_id().with("preference.action_slots");
        let prev = ui.data(|d| d.get_temp::<Slots>(slot_id)).unwrap_or(Slots {
            header: one_line,
            inset: dp((row_height(one_line) - one_line) * 0.5),
            start: one_line,
            end: one_line,
        });
        let slot_rect = |mut bounds: Rect, h: f32| {
            bounds.min.y += prev.inset + offset(h, prev.header, scale);
            bounds.max.y = bounds.min.y + one_line;
            bounds
        };
        let viewport = ui.clip_rect();
        let clip = |mut bounds: Rect| {
            bounds.min.y = viewport.top();
            bounds.max.y = viewport.bottom();
            bounds
        };
        let mut text = area;
        let mut start_height = 0.;
        let layout = |ltr: bool| {
            if ltr {
                Layout::left_to_right(Align::Min)
            } else {
                Layout::right_to_left(Align::Min)
            }
        };
        // Align::Center counts the whole available vertical span as a
        // widget's minimum height. Align each measured slot as a unit.
        if let Some(start) = start {
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt("preference.start")
                    .max_rect(slot_rect(area, prev.start))
                    .layout(layout(!rtl))
                    .ui_stack_info(crate::menus::direction_info(rtl)),
            );
            child.shrink_clip_rect(clip(area));
            start(&mut child);
            let used = dp(child.min_size().x).min(area.width());
            if used > 0. {
                if rtl {
                    text.max.x = (text.max.x - used - gap).max(text.min.x);
                } else {
                    text.min.x = (text.min.x + used + gap).min(text.max.x);
                }
                start_height = dp(child.min_size().y);
            }
        }
        let hard_cap = (((text.width() - gap).max(0.) * scale).round() * 0.6).floor() / scale;
        let mut end = text;
        if rtl {
            end.max.x = end.min.x + hard_cap;
        } else {
            end.min.x = end.max.x - hard_cap;
        }
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt("preference.end")
                .max_rect(slot_rect(end, prev.end))
                .layout(layout(rtl))
                .ui_stack_info(
                    crate::menus::direction_info(rtl)
                        .with_tag_value("miuix.preference.clip", viewport),
                ),
        );
        child.shrink_clip_rect(clip(end));
        let inner = trailing(&mut child);
        let used = dp(child.min_size().x).min(hard_cap);
        let mut end_height = 0.;
        if used > 0. {
            if rtl {
                text.min.x = (text.min.x + used + gap).min(text.max.x);
            } else {
                text.max.x = (text.max.x - used - gap).max(text.min.x);
            }
            end_height = dp(child.min_size().y);
        }
        let measure = |style: TextStyle, label: &str, ink: Color32| {
            let mut job = style.layout_job(ui, label, ink, text.width().max(1.));
            if rtl {
                job.halign = Align::Max;
            }
            ui.painter().layout_job(job)
        };
        let title = measure(title_style, self.title, colors.0);
        let summary = self.summary.map(|s| measure(summary_style, s, colors.1));
        let center_height = dp(title.size().y + summary.as_ref().map_or(0., |g| g.size().y));
        // Each placeable is centered by integer division inside the row.
        // Column's outer Arrangement.Center then rounds any extra room.
        let header = center_height.max(start_height).max(end_height);
        let mut height = top + header + bottom;
        if let Some(action) = self.bottom.take() {
            // The bottom action participates in Column's centering, too.
            area.min.y += prev.inset + header + gap;
            area.max.y = ui.max_rect().bottom().max(area.min.y);
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt("preference.bottom")
                    .max_rect(area)
                    .layout(Layout::top_down(if rtl { Align::Max } else { Align::Min })),
            );
            action(&mut child);
            height += gap + dp(child.min_size().y);
        }
        let extra = (minimum - height).max(0.);
        let inset = (extra * scale * 0.5 + 0.001).round() / scale;
        let moved = |before: f32, after: f32| {
            after > 0.
                && (inset + offset(after, header, scale)
                    - prev.inset
                    - offset(before, prev.header, scale))
                .abs()
                    * scale
                    >= 0.5
        };
        if moved(prev.start, start_height)
            || moved(prev.end, end_height)
            || (bottom_action && (inset - prev.inset).abs() * scale >= 0.5)
        {
            ui.ctx()
                .request_discard("Miuix preference action placement");
        }
        ui.data_mut(|d| {
            d.insert_temp(
                slot_id,
                Slots {
                    header,
                    inset,
                    start: start_height,
                    end: end_height,
                },
            )
        });
        text.min.y += inset;
        text.max.y = text.min.y + header;
        if ui.is_rect_visible(text) {
            let painter = ui.painter().with_clip_rect(text);
            let mut origin = egui::pos2(
                if rtl { text.right() } else { text.left() },
                text.top() + offset(center_height, header, scale),
            );
            let next = title.size().y;
            painter.galley(
                origin + title_style.galley_offset(ui, &title),
                title,
                colors.0,
            );
            if let Some(g) = summary {
                origin.y += next;
                painter.galley(origin + summary_style.galley_offset(ui, &g), g, colors.1);
            }
        }
        ui.set_min_size(vec2(width, height.max(minimum)));
        inner
    }
}
