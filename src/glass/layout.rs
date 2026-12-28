// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop placement for GlassBarItemContent. The row distributes rounding
//! remainders in logical order before it measures the inner centered Column.

use super::{GlassNavigationBar, ICON, INSET, OVERHANG, centered};
use crate::{
    navigation::weighted_slot,
    typography::{TextStyle, mask::platform_label},
};
use egui::{
    Align, Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Ui, Vec2,
    cache::ComputerMut,
    emath::GuiRounding,
    epaint::{TextureAtlas, mutex::Mutex},
    pos2,
};
use std::sync::{Arc, OnceLock, Weak};

// A host can query height before adding the widget, and the same captions
// stay on screen through every indicator frame. Cache their layout without
// the animated color or any of the caller's icon-painting callbacks.
#[derive(Clone, Copy, Hash)]
struct Key<'a> {
    atlas: usize,
    labels: &'a [&'a str],
    glyphs: Option<&'a [&'a str]>,
    density: u32,
    width: u32,
    start: u32,
    size: u32,
    platform: bool,
    rtl: bool,
}

#[derive(Default)]
struct Rows;

#[derive(Clone, Default)]
pub(super) struct Row(Arc<OnceLock<Measured>>);

struct Measured {
    // Galley UVs are only valid for this atlas. Hold its address without
    // keeping the texture alive across font replacement or atlas rollover.
    _atlas: Weak<Mutex<TextureAtlas>>,
    items: Vec<Item>,
    height: f32,
}

impl ComputerMut<Key<'_>, Row> for Rows {
    fn compute(&mut self, _: Key<'_>) -> Row {
        Row::default()
    }
}

pub(super) struct Item {
    pub(super) icon_height: f32,
    pub(super) caption: Option<Arc<Galley>>,
    pub(super) width: f32,
    pub(super) offset: Vec2,
    glyph: OnceLock<Arc<Galley>>,
}

impl Item {
    pub(super) fn paint_glyph(&self, painter: &Painter, text: &str, center: Pos2, color: Color32) {
        // As in Painter::text, but lay out on first paint only and apply the
        // current tint when drawing. A height query never needs the glyph.
        let glyph = self.glyph.get_or_init(|| {
            painter.layout_no_wrap(
                text.to_owned(),
                FontId::proportional(ICON),
                Color32::PLACEHOLDER,
            )
        });
        let rect = Align2::CENTER_CENTER.anchor_size(center, glyph.size());
        painter.galley(rect.min, glyph.clone(), color);
    }
}

impl Row {
    pub(super) fn measure(
        ui: &Ui,
        bar: &GlassNavigationBar<'_>,
        width: f32,
        start: f32,
        size: f32,
        platform: bool,
    ) -> Self {
        let density = ui.pixels_per_point();
        let rtl = ui.layout().prefer_right_to_left();
        let atlas = ui.fonts(|fonts| fonts.texture_atlas());
        let key = Key {
            atlas: Arc::as_ptr(&atlas) as usize,
            labels: bar.labels,
            glyphs: bar.paint_icon.is_none().then_some(bar.icons),
            density: density.to_bits(),
            width: width.to_bits(),
            // Only mobile cell widths depend on snapped absolute edges.
            start: if platform { 0 } else { start.to_bits() },
            size: size.to_bits(),
            platform,
            rtl,
        };
        let row = crate::presented::get::<Self, Rows, _>(ui.ctx(), key);
        // Layout itself needs the context. Do it outside the cache lock.
        row.0.get_or_init(|| {
            let count = bar.labels.len();
            let slot = (width - 2. * INSET).max(0.) / count as f32;
            let pixels = |value: f32| (value * density).round() / density;
            let edge = |k: usize| pixels(start + k as f32 * slot);
            let style = TextStyle::new(size);
            let items: Vec<_> = bar
                .labels
                .iter()
                .enumerate()
                .map(|(i, &label)| {
                    let mut item = Item {
                        icon_height: if bar.paint_icon.is_some() || !bar.glyph(i).is_empty() {
                            pixels(ICON)
                        } else {
                            0.
                        },
                        caption: None,
                        width: 0.,
                        offset: Vec2::ZERO,
                        glyph: OnceLock::new(),
                    };
                    if label.is_empty() {
                        return item;
                    }
                    let cell_width = if platform {
                        cell(0., width, i, count, rtl, density).1
                    } else {
                        let column = if rtl { count - 1 - i } else { i };
                        edge(column + 1) - edge(column)
                    };
                    let text_width = (cell_width - 2. * pixels(OVERHANG)).max(1.);
                    let mut job = if platform {
                        style.layout_job(ui, label, Color32::PLACEHOLDER, text_width)
                    } else {
                        let mut job = egui::text::LayoutJob::simple(
                            label.to_owned(),
                            FontId::proportional(size),
                            Color32::PLACEHOLDER,
                            text_width,
                        );
                        // The compact mobile caption uses a tracked mask.
                        job.sections[0].format.extra_letter_spacing = -0.4;
                        job
                    };
                    job.halign = Align::Center;
                    job.wrap.max_rows = 2;
                    let galley = ui.painter().layout_job(job);
                    item.width = if platform {
                        item.offset = style.galley_offset(ui, &galley);
                        crate::navigation::column_width(ui, &galley)
                    } else {
                        pixels(mobile_width(ui, &galley, size))
                    };
                    item.caption = Some(galley);
                    item
                })
                .collect();
            let padding = if platform { 2. * pixels(6.) } else { 12. };
            let height = items
                .iter()
                .map(|item| {
                    let label = item.caption.as_ref().map_or(0., |g| g.size().y);
                    label + item.icon_height + padding
                })
                .fold(0., f32::max);
            Measured {
                _atlas: Arc::downgrade(&atlas),
                items,
                height,
            }
        });
        row
    }

    pub(super) fn items(&self) -> &[Item] {
        &self.0.get().expect("row measured").items
    }

    pub(super) fn height(&self) -> f32 {
        self.0.get().expect("row measured").height
    }
}

// Measure the whole line in em units before snapping the column width.
fn mobile_width(ui: &Ui, g: &Galley, size: f32) -> f32 {
    let font = FontId::proportional(size);
    ui.fonts(|fonts| {
        let em = fonts.glyph_width(&font, '\u{3000}');
        if em <= 0. || !fonts.has_glyph(&font, '\u{3000}') {
            return g.size().x;
        }
        g.rows
            .iter()
            .map(|r| r.glyphs.iter().map(|ch| ch.advance_width).sum::<f32>() * size / em)
            .fold(0., f32::max)
    })
}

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
    painter: &Painter,
    g: &Arc<Galley>,
    offset: Vec2,
    bounds: Rect,
    color: Color32,
) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Frame, RawInput, Shape, vec2};

    #[test]
    fn measurement_and_selection_share_one_row_until_the_bar_leaves() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let draw = |mut selected: usize, discard: bool| {
            let mut source = Weak::new();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(380., 140.))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                if discard && ctx.current_pass_index() == 0 {
                    ctx.request_discard("measure parent first");
                    return;
                }
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let bar = GlassNavigationBar::new(&mut selected, &["Home", "Settings"])
                        .icons(&["A", "B"])
                        .selected_color(Color32::RED)
                        .unselected_color(Color32::BLUE);
                    let first = bar.measure(ui).row;
                    let second = bar.measure(ui).row;
                    assert!(Arc::ptr_eq(&first.0, &second.0));
                    source = Arc::downgrade(&first.0);
                    ui.add(bar);
                    assert!(first.items().iter().all(|item| item.glyph.get().is_some()));
                });
            });
            let tint = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::Text(t) if t.galley.text() == "A" => Some(t.fallback_color),
                    _ => None,
                })
                .unwrap();
            (source, tint)
        };
        let (first, selected) = draw(0, false);
        assert_eq!(selected, Color32::RED);
        for _ in 0..3 {
            let (next, unselected) = draw(1, true);
            assert!(first.ptr_eq(&next));
            assert_eq!(unselected, Color32::BLUE);
        }
        let _ = ctx.run(Default::default(), |_| {});
        assert_eq!(first.strong_count(), 0);
    }

    #[test]
    fn row_cache_tracks_text_width_font_size_glyphs_and_atlas_replacement() {
        let ctx = Context::default();
        let draw = |density| {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut source = Weak::new();
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let measure = |label: &str, glyph: &str, width, size| {
                        let mut selected = 0;
                        let labels = [label];
                        let icons = [glyph];
                        let bar = GlassNavigationBar::new(&mut selected, &labels).icons(&icons);
                        Row::measure(ui, &bar, width, 8., size, false)
                    };
                    let base = measure("Destination", "A", 160., 11.);
                    assert!(base.items()[0].glyph.get().is_none());
                    source = Arc::downgrade(&base.0);
                    for changed in [
                        measure("Other", "A", 160., 11.),
                        measure("Destination", "B", 160., 11.),
                        measure("Destination", "A", 80., 11.),
                        measure("Destination", "A", 160., 16.),
                    ] {
                        assert!(!Arc::ptr_eq(&base.0, &changed.0));
                    }
                });
            });
            source
        };
        let first = draw(1.);
        let scaled = draw(1.75);
        assert!(!first.ptr_eq(&scaled));
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            crate::typography::navigation_family(),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        let replaced = draw(1.75);
        assert!(!scaled.ptr_eq(&replaced));
        assert_eq!(scaled.strong_count(), 0);
    }
}
