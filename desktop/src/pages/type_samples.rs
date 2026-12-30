// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from TextStylePage.kt (Apache-2.0).

use super::{catalog_label, catalog_metrics::Metrics, inset};
use egui::{Color32, Frame, Galley, Margin, Rect, Sense, Ui, Vec2, vec2};
use miuix::{
    Card, Divider, Palette,
    typography::{FontWeight, TextStyle, TextStyles},
};
use std::sync::Arc;

struct Grid {
    scale: TextStyles,
    ink: Color32,
    summary: Color32,
    gap: f32,
    row_padding: f32,
    density: f32,
    native: bool,
}

pub(super) struct Sample {
    size: Vec2,
    name: &'static str,
    detail: String,
    label: Arc<Galley>,
    info: Arc<Galley>,
    info_width: f32,
    label_height: f32,
    info_height: f32,
    before_samples: f32,
    samples: [(Arc<Galley>, Color32, f32); 3],
}

impl Grid {
    fn spacing(&self, dp: f32) -> f32 {
        if self.native {
            (dp * self.density).round() / self.density
        } else {
            dp
        }
    }

    fn measure(&self, ui: &Ui, name: &'static str, style: TextStyle, width: f32) -> Sample {
        let scale = self.scale;
        let mut detail = format!("{}sp", style.font_size);
        if style.font_weight == FontWeight::Bold {
            detail.push_str(" / Bold");
        }
        if let Some(em) = style.line_height_em {
            detail.push_str(&format!(" / lineHeight {em}em"));
        }
        let layout = |s: TextStyle, text: &str, fg, max_width| {
            ui.painter()
                .layout_job(s.layout_job(ui, text, fg, max_width))
        };
        // The unweighted description is measured before the weighted name.
        let info = layout(scale.footnote2, &detail, self.summary, width);
        let info_width = if info.rows.len() == 1 {
            scale
                .footnote2
                .single_line_width(ui, &detail)
                .unwrap_or(info.size().x)
        } else {
            info.size().x
        };
        let label = layout(
            scale.footnote1,
            name,
            self.ink,
            (width - info_width).max(1.),
        );
        let label_height = scale.footnote1.line_height_for(ui) * label.rows.len() as f32;
        let info_height = scale.footnote2.line_height_for(ui) * info.rows.len() as f32;
        let before_samples = self.row_padding + label_height.max(info_height) + self.spacing(8.);
        let line_height = style.line_height_for(ui);
        let samples = [
            ("天地玄黄 宇宙洪荒", self.ink),
            ("The Quick Brown Fox Jumps", self.ink),
            ("0123456789 !@#$%&", self.summary),
        ]
        .map(|(text, fg)| {
            let galley = style.layout_galley(ui, text, fg, width);
            let height = line_height * galley.rows.len() as f32;
            (galley, fg, height)
        });
        // Accumulate nominal line boxes, including wrapped
        // lines, before snapping individual glyph baselines.
        let height = before_samples
            + (samples.len() - 1) as f32 * self.gap
            + self.row_padding
            + samples.iter().map(|(_, _, h)| *h).sum::<f32>();
        Sample {
            size: vec2(width, height),
            name,
            detail,
            label,
            info,
            info_width,
            label_height,
            info_height,
            before_samples,
            samples,
        }
    }

    fn paint(&self, ui: &Ui, id: egui::Id, rect: Rect, style: TextStyle, row: &Sample) {
        let width = row.size.x;
        let heading = row.label_height.max(row.info_height);
        let painter = ui.painter().with_clip_rect(rect);
        let start = rect.min + vec2(0., self.row_padding);
        let name_width = (width - row.info_width).max(0.);
        let name_box = Rect::from_min_size(start, vec2(name_width, heading));
        let detail_box =
            Rect::from_min_size(name_box.right_top(), vec2(width - name_width, heading));
        catalog_label(ui, id.with("name"), name_box, row.name);
        catalog_label(ui, id.with("description"), detail_box, &row.detail);
        let heading_offset = |s: TextStyle, g: &Galley, height: f32| {
            self.row_padding + self.spacing((heading - height) * 0.5) + s.galley_offset(ui, g).y
        };
        miuix::typography::paint_galley(
            &painter,
            rect.left_top()
                + vec2(
                    0.,
                    heading_offset(self.scale.footnote1, &row.label, row.label_height),
                ),
            row.label.clone(),
            self.ink,
        );
        miuix::typography::paint_galley(
            &painter,
            rect.right_top()
                + vec2(
                    -row.info_width,
                    heading_offset(self.scale.footnote2, &row.info, row.info_height),
                ),
            row.info.clone(),
            self.summary,
        );
        let mut pos = rect.min + vec2(0., row.before_samples);
        for (i, (sample, color, height)) in row.samples.iter().enumerate() {
            catalog_label(
                ui,
                id.with(i),
                Rect::from_min_size(pos, vec2(width, *height)),
                sample.text(),
            );
            miuix::typography::paint_galley(
                &painter,
                pos + style.galley_offset(ui, sample),
                sample.clone(),
                *color,
            );
            pos.y += *height + self.gap;
        }
    }
}

pub(super) fn show(ui: &mut Ui, sizes: &mut Metrics) {
    let scale = sizes.begin(ui);
    let entries = scale.entries();
    let p = Palette::of(ui);
    let summary = miuix::Colors::of(ui).on_surface_variant_summary;
    let density = ui.pixels_per_point();
    let physical = |dp: f32| (dp * density).round() / density;
    let gap = physical(2.);
    let native = miuix::typography::uses_platform_metrics(ui);
    let spacing = |dp: f32| if native { physical(dp) } else { dp };
    let row_padding = spacing(10.);
    let grid = Grid {
        scale,
        ink: p.on_surface,
        summary,
        gap,
        row_padding,
        density,
        native,
    };
    // Scrolling changes the origin and clip, not these five jobs per row.
    // Metrics::begin checks the font atlas and format before any reuse.
    let mut measured = std::mem::take(&mut sizes.visible);
    measured.resize_with(entries.len(), || None);
    let mut keep = [false; 14];
    for (title, indices) in [
        ("Title Styles", 0..4),
        ("Headline Styles", 4..6),
        ("Body Styles", 6..12),
        ("Footnote Styles", 12..entries.len()),
        ("All Styles Overview", 0..entries.len()),
    ] {
        sizes.heading(ui, title);
        inset(ui, |ui| {
            Card::new().show(ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin::symmetric(16, 0))
                    .show(ui, |ui| {
                        for (index, key) in indices.enumerate() {
                            if index > 0 {
                                ui.add_space(gap);
                                ui.add(Divider);
                                // The mobile sample snaps each spacer even when
                                // the host leaves ordinary dp sizes fractional.
                                let stroke = Divider::THICKNESS;
                                ui.add_space(gap + physical(stroke) - spacing(stroke));
                            }
                            let width = ui.available_width().max(1.0);
                            let (name, style) = entries[key];
                            if let Some(size) = sizes.clipped(ui, name, width) {
                                ui.allocate_exact_size(size, Sense::hover());
                                continue;
                            }
                            let slot = &mut measured[key];
                            if slot.as_ref().is_some_and(|row| row.size.x != width) {
                                *slot = None;
                            }
                            let row = slot.get_or_insert_with(|| {
                                let row = grid.measure(ui, name, style, width);
                                sizes.record(name, width, row.size);
                                row
                            });
                            let (rect, _) = ui.allocate_exact_size(row.size, Sense::hover());
                            // Match the conservative boundary in Metrics::clipped.
                            let visible = ui.is_rect_visible(rect);
                            keep[key] |= visible || ui.is_rect_visible(rect.expand(1. / density));
                            if visible {
                                grid.paint(ui, ui.id().with((title, name)), rect, style, row);
                            }
                        }
                    });
            });
        });
        ui.add_space(12.0);
    }
    for (slot, retain) in measured.iter_mut().zip(keep) {
        if !retain {
            *slot = None;
        }
    }
    sizes.visible = measured;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::Pages;
    use egui::{CentralPanel, Context, Id, Pos2, RawInput, Shape, ViewportId};

    #[derive(Debug, PartialEq)]
    struct Page {
        bottom: f32,
        next: Id,
        labels: Vec<(Arc<Galley>, Pos2)>,
    }

    fn frame(ctx: &Context, pages: &mut Pages, width: f32, density: f32, scroll: f32) -> Page {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 320.))),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(density);
        let mut bounds = None;
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.add_space(-scroll);
                pages.show(ui, 3);
                bounds = Some((ui.next_widget_position().y, ui.next_auto_id()));
            });
        });
        let (bottom, next) = bounds.unwrap();
        let labels = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) => Some((t.galley.clone(), t.pos)),
                _ => None,
            })
            .collect();
        Page {
            bottom,
            next,
            labels,
        }
    }

    #[test]
    fn clipped_headings_keep_their_exact_height_across_scroll_and_reflow() {
        let ctx = Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        miuix::typography::set_platform_metrics(&ctx, true);
        let mut pages = Pages::default();
        for (width, scale) in [(344., 1.75), (164., 1.75), (164., 1.25)] {
            let first = frame(&ctx, &mut pages, width, scale, 0.);
            assert_eq!(pages.sample_sizes.skipped_headings, 0);
            for scroll in [0., 127.5, first.bottom - 340.] {
                let warm = frame(&ctx, &mut pages, width, scale, scroll);
                assert!(pages.sample_sizes.skipped_headings > 0);
                assert_eq!(
                    warm,
                    frame(&ctx, &mut Pages::default(), width, scale, scroll)
                );
            }
        }
    }

    #[test]
    fn overview_reuses_measurements_and_scroll_keeps_glyph_positions_and_ids() {
        let ctx = Context::default();
        let mut pages = Pages::default();
        let cold = frame(&ctx, &mut pages, 344., 1., 0.);
        assert_eq!(pages.sample_sizes.len(), 14);
        assert_eq!(pages.sample_sizes.measured, 14);
        let warm = frame(&ctx, &mut pages, 344., 1., 0.);
        assert_eq!(warm, cold);
        assert_eq!(pages.sample_sizes.measured, 0);
        assert!(pages.sample_sizes.visible[0].is_some());
        let moved = frame(&ctx, &mut pages, 344., 1., 8.);
        assert_eq!(moved, frame(&ctx, &mut Pages::default(), 344., 1., 8.));
        let scroll = cold.bottom - 340.;
        let overview = frame(&ctx, &mut pages, 344., 1., scroll);
        assert!(!overview.labels.is_empty());
        assert!((1..14).contains(&pages.sample_sizes.measured));
        assert!(pages.sample_sizes.visible[0].is_none());
        pages.sample_sizes = Metrics::default();
        assert_eq!(overview, frame(&ctx, &mut pages, 344., 1., scroll));
        pages.retain_pager_resources(1., miuix::Colors::from(Palette::LIGHT));
        assert_eq!(pages.sample_sizes.len(), 0);
        assert!(pages.sample_sizes.visible.is_empty());
    }

    #[test]
    fn offscreen_rows_follow_width_font_scale_density_and_palette() {
        let ctx = Context::default();
        Palette::LIGHT.apply(&ctx);
        let mut pages = Pages::default();
        let wide = frame(&ctx, &mut pages, 460., 1., 0.);
        let narrow = frame(&ctx, &mut pages, 248., 1., 0.);
        assert!(narrow.bottom > wide.bottom);
        assert_eq!(pages.sample_sizes.measured, 14);
        let mut styles = TextStyles::default();
        styles.body1.font_size += 12.;
        styles.apply(&ctx);
        let changed = frame(&ctx, &mut pages, 248., 1., 0.);
        assert!(changed.bottom > narrow.bottom);
        assert_eq!(pages.sample_sizes.measured, 14);
        let scaled = frame(&ctx, &mut pages, 248., 1.25, 0.);
        assert_eq!(pages.sample_sizes.measured, 14);
        // Without a normal family, the host-metrics request still resolves
        // to the same fallback. The warm cache must remain valid.
        miuix::typography::set_platform_metrics(&ctx, true);
        assert_eq!(scaled, frame(&ctx, &mut pages, 248., 1.25, 0.));
        assert_eq!(pages.sample_sizes.measured, 0);
        miuix::typography::set_platform_metrics(&ctx, false);
        // Change the atlas first, then enable host metrics independently.
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        frame(&ctx, &mut pages, 248., 1.25, 0.);
        assert_eq!(pages.sample_sizes.measured, 14);
        miuix::typography::set_platform_metrics(&ctx, true);
        let native = frame(&ctx, &mut pages, 248., 1.25, 0.);
        assert_eq!(pages.sample_sizes.measured, 14);
        assert_eq!(native, frame(&ctx, &mut pages, 248., 1.25, 0.));
        assert_eq!(pages.sample_sizes.measured, 0);
        Palette::DARK.apply(&ctx);
        let final_page = frame(&ctx, &mut pages, 248., 1.25, 0.);
        assert_eq!(pages.sample_sizes.measured, 14);
        assert_eq!(pages.sample_sizes.len(), 14);
        assert_eq!(
            final_page,
            frame(&ctx, &mut Pages::default(), 248., 1.25, 0.)
        );
    }
}
