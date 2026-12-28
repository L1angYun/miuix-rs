// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the two BasicComponent action slots.

use super::{Align, Color32, Layout, Preference, Rect, TextStyle, Ui, UiBuilder, vec2};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(super) struct TrackLayout {
    pub remaining_height: f32,
    pub has_title: bool,
}

#[derive(Clone, Copy, Default)]
struct Slots {
    header: f32,
    inset: f32,
    start: f32,
    center: f32,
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
        rtl: bool,
    ) -> R {
        let scale = ui.pixels_per_point();
        let platform = crate::typography::uses_platform_metrics(ui);
        let dp = |value: f32| {
            if platform {
                (value * scale).round() / scale
            } else {
                value
            }
        };
        let place = |slot, header| {
            if platform {
                offset(slot, header, scale)
            } else {
                (header - slot) * 0.5
            }
        };
        let top = dp(self.margin.top as f32);
        let bottom = dp(self.margin.bottom as f32);
        // The track occupies the rest of BasicComponent's column in a sibling frame.
        let minimum = (dp(56.) - self.above_track.map_or(0., |t| t.remaining_height)).max(0.);
        let custom = self.content.is_some();
        let has_title = !custom && self.above_track.is_none_or(|t| t.has_title);
        let gap = dp(8.);
        let (title_style, summary_style, colors) =
            if has_title || (!custom && self.summary.is_some()) {
                // BasicComponent overrides only the sizes and the title's weight.
                // Both labels inherit main's remaining attributes, including leading.
                let styles = crate::typography::TextStyles::of(ui);
                let label = |font_size| TextStyle {
                    font_size,
                    ..styles.main
                };
                // Scale the compact 24pt heading and 20pt summary with the text.
                // An explicit line height overrides either host's default metrics.
                let line = |mut style: TextStyle, size: f32, height: f32| {
                    if !platform && style.line_height_em.is_none() {
                        if style.font_size == size {
                            return (style, height);
                        }
                        style = style.line_height(height / size);
                    }
                    (style, style.line_height_for(ui))
                };
                let title_style =
                    has_title.then(|| line(label(styles.headline1.font_size).medium(), 17., 24.));
                let summary_style = self
                    .summary
                    .map(|_| line(label(styles.body2.font_size), 14., 20.));
                (title_style, summary_style, self.label_colors(ui))
            } else {
                (None, None, (Color32::TRANSPARENT, Color32::TRANSPARENT))
            };
        let one_line = title_style.map_or(0., |(_, height)| height)
            + summary_style.map_or(0., |(_, height)| height);
        // Controls can extend into the symmetric vertical inset, as on
        // the original 56/76pt rows, without changing the text baseline.
        let allowance = if platform || !has_title {
            0.
        } else {
            2. * top.min(bottom).min(if self.bottom.is_some() {
                gap
            } else {
                f32::INFINITY
            })
        };
        let slot_height = one_line + allowance;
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
            start: slot_height,
            center: one_line,
            end: slot_height,
        });
        let slot_rect = |mut bounds: Rect, h: f32| {
            bounds.min.y += prev.inset + place(h, prev.header);
            bounds.max.y = bounds.min.y + slot_height;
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
            let align = if platform || !has_title {
                Align::Min
            } else {
                Align::Center
            };
            if ltr {
                Layout::left_to_right(align)
            } else {
                Layout::right_to_left(align)
            }
        };
        // Compact headers with a title center controls in the one-line span.
        // Without a title, a slot may determine the entire header height.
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
        let remaining = (text.width() - gap).max(0.);
        let hard_cap = if platform {
            ((remaining * scale).round() * 0.6).floor() / scale
        } else {
            remaining * 0.6
        };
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
        let measure = |style: TextStyle, label: &str, ink: Color32, line_height: f32| {
            // A leading action can consume the entire row. Don't expand the
            // height one glyph per line for a label with no visible width.
            let width = if text.width() > 0. {
                text.width()
            } else {
                f32::INFINITY
            };
            let measured = platform || style.line_height_em.is_some();
            let mut job = if measured {
                style.layout_job(ui, label, ink, width)
            } else {
                let mut job = egui::text::LayoutJob::simple(
                    label.to_owned(),
                    style.control_font_id(ui),
                    ink,
                    width,
                );
                job.sections[0].format.extra_letter_spacing = -0.16;
                job
            };
            if rtl {
                job.halign = Align::Max;
            }
            let g = crate::typography::layout_paragraph(ui, job);
            let (height, shift) = if measured {
                (g.size().y, style.galley_offset(ui, &g))
            } else {
                let h = line_height * g.rows.len().max(1) as f32;
                (h, vec2(0., (h - g.size().y) * 0.5))
            };
            (g, height, shift)
        };
        let title = title_style.map(|(style, height)| measure(style, self.title, colors.0, height));
        let summary = self
            .summary
            .zip(summary_style)
            .map(|(s, (style, height))| measure(style, s, colors.1, height));
        let center_height = if let Some(content) = self.content.take() {
            // Component.kt measures the center column with the width left by
            // both actions. Only its vertical placement depends on the last pass.
            let mut bounds = text;
            bounds.min.y += prev.inset + place(prev.center, prev.header);
            bounds.max.y = ui.max_rect().bottom().max(bounds.min.y);
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt("preference.content")
                    .max_rect(bounds)
                    .layout(Layout::top_down(if rtl { Align::Max } else { Align::Min }))
                    .ui_stack_info(crate::menus::direction_info(rtl)),
            );
            child.shrink_clip_rect(clip(text));
            child.spacing_mut().item_spacing.y = 0.;
            content(&mut child);
            dp(child.min_size().y)
        } else {
            dp(title.as_ref().map_or(0., |(_, height, _)| *height)
                + summary.as_ref().map_or(0., |(_, height, _)| *height))
        };
        // Each placeable is centered by integer division inside the row.
        // Column's outer Arrangement.Center then rounds any extra room.
        let header = center_height.max(start_height.max(end_height) - allowance);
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
        let inset = if platform {
            (extra * scale * 0.5 + 0.001).round() / scale
        } else {
            extra * 0.5
        };
        let moved = |before: f32, after: f32| {
            after > 0.
                && (inset + place(after, header) - prev.inset - place(before, prev.header)).abs()
                    * scale
                    >= 0.5
        };
        if moved(prev.start, start_height)
            || moved(prev.end, end_height)
            || (custom && moved(prev.center, center_height))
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
                    center: center_height,
                    end: end_height,
                },
            )
        });
        text.min.y += inset;
        text.max.y = text.min.y + header;
        if !custom && text.is_positive() && ui.is_rect_visible(text) {
            let painter = ui.painter().with_clip_rect(text);
            let mut origin = egui::pos2(
                if rtl { text.right() } else { text.left() },
                text.top() + place(center_height, header),
            );
            if let Some((g, height, shift)) = title {
                crate::typography::paint_galley(&painter, origin + shift, g, colors.0);
                origin.y += height;
            }
            if let Some((g, _, shift)) = summary {
                crate::typography::paint_galley(&painter, origin + shift, g, colors.1);
            }
        }
        // Only the leading half of the extra height belongs above a track.
        // The enclosing slider frame reserves the other half below it.
        let occupied = if self.above_track.is_some() {
            height + inset
        } else {
            height.max(minimum)
        };
        ui.set_min_size(vec2(width, occupied));
        inner
    }
}
