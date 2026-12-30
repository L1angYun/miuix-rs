// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop placement for GlassBarItemContent. The row distributes rounding
//! remainders in logical order before it measures the inner centered Column.

use super::{GlassNavigationBar, ICON, INSET, OVERHANG, centered};
use crate::{
    navigation::weighted_slot,
    typography::{FontWeight, TextStyle, TextStyles, mask::platform_label},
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
    weight: FontWeight,
    line_height: Option<u32>,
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
    tracked_caption: bool,
}

impl ComputerMut<Key<'_>, Row> for Rows {
    fn compute(&mut self, _: Key<'_>) -> Row {
        Row::default()
    }
}

pub(super) struct Item {
    // Weighted physical-pixel boundaries belong to the row. Both the
    // interaction and paint passes use them, including for icon-only tabs.
    pub(super) desktop_cell: Option<(f32, f32)>,
    pub(super) icon_height: f32,
    pub(super) caption: Option<Arc<Galley>>,
    pub(super) width: f32,
    pub(super) offset: Vec2,
    glyph: OnceLock<Arc<Galley>>,
}

impl Item {
    // Row centers each heightIn Box before Box centers its Column. With
    // mixed line counts, both alignments can round an odd pixel upward.
    pub(super) fn item_bounds(&self, mut slot: Rect, minimum: f32, density: f32) -> Rect {
        if slot.height() > minimum {
            let label = self.caption.as_ref().map_or(0., |g| g.size().y);
            let height = (self.icon_height + label + padding(density, self.desktop_cell.is_some()))
                .max(minimum);
            if height < slot.height() {
                slot.min.y += centered(slot.height() - height, density);
                slot.max.y = slot.min.y + height;
            }
        }
        slot
    }

    pub(super) fn paint_glyph(
        &self,
        painter: &Painter,
        text: &str,
        center: Pos2,
        color: Color32,
        size: f32,
    ) {
        // As in Painter::text, but lay out on first paint only and apply the
        // current tint when drawing. A height query never needs the glyph.
        let glyph = self.glyph.get_or_init(|| {
            painter.layout_no_wrap(
                text.to_owned(),
                FontId::proportional(size),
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
        rtl: bool,
    ) -> Self {
        let density = ui.pixels_per_point();
        let atlas = ui.fonts(|fonts| fonts.texture_atlas());
        // GlassBarItemContent copies the themed footnote2 and replaces
        // only its font size. Icon-only rows have no typography dependency.
        let style = if bar.labels.iter().all(|label| label.is_empty()) {
            TextStyle::new(size)
        } else {
            TextStyle {
                font_size: size,
                ..TextStyles::of(ui).footnote2
            }
        };
        let key = Key {
            atlas: Arc::as_ptr(&atlas) as usize,
            labels: bar.labels,
            glyphs: bar.paint_icon.is_none().then_some(bar.icons),
            density: density.to_bits(),
            width: width.to_bits(),
            // Only mobile cell widths depend on snapped absolute edges.
            start: if platform { 0 } else { start.to_bits() },
            size: size.to_bits(),
            weight: style.font_weight,
            line_height: style.line_height_em.map(f32::to_bits),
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
            // The compact mask has a fixed face and line box. Custom
            // styles use the same measured galley for layout and painting.
            let tracked_caption = !platform && style == TextStyle::new(size);
            let items: Vec<_> = bar
                .labels
                .iter()
                .enumerate()
                .map(|(i, &label)| {
                    let mut item = Item {
                        desktop_cell: platform.then(|| cell(width, i, count, rtl, density)),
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
                    let cell_width = if let Some((_, width)) = item.desktop_cell {
                        width
                    } else {
                        let column = if rtl { count - 1 - i } else { i };
                        edge(column + 1) - edge(column)
                    };
                    let text_width = (cell_width - 2. * pixels(OVERHANG)).max(1.);
                    let mut job = if !tracked_caption {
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
                    // GalleyCache rounds the limit to points and LayoutJob adds
                    // half a point. As in docked captions, keep an odd pixel
                    // at 2x from granting a full extra point before elision.
                    if text_width.fract() == 0.5 {
                        job.wrap.max_width = text_width.floor();
                    }
                    job.halign = Align::Center;
                    job.wrap.max_rows = 2;
                    let galley = ui.painter().layout_job(job);
                    let galley = crate::navigation::reflow_caption(ui, &galley, text_width)
                        .unwrap_or(galley);
                    item.width = if !tracked_caption {
                        item.offset = style.galley_offset(ui, &galley);
                        if platform {
                            crate::navigation::column_width(ui, &galley)
                        } else {
                            pixels(galley.size().x)
                        }
                    } else {
                        pixels(mobile_width(ui, &galley, size))
                    };
                    item.caption = Some(galley);
                    item
                })
                .collect();
            let padding = padding(density, platform);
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
                tracked_caption,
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

    pub(super) fn tracked_caption(&self) -> bool {
        self.0.get().expect("row measured").tracked_caption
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

fn padding(density: f32, platform: bool) -> f32 {
    if platform {
        2. * 6_f32.round_to_pixels(density)
    } else {
        12.
    }
}

// No label can wrap, so the bar's width, font atlas, and per-item horizontal
// slots do not participate in a height-only query.
pub(super) fn icon_only_height(ui: &Ui, bar: &GlassNavigationBar<'_>) -> f32 {
    let density = ui.pixels_per_point();
    let platform = crate::typography::uses_platform_metrics(ui);
    let icon = if bar.paint_icon.is_some()
        || bar
            .icons
            .iter()
            .take(bar.labels.len())
            .any(|glyph| !glyph.trim().is_empty())
    {
        ICON.round_to_pixels(density)
    } else {
        0.
    };
    let minimum = if platform {
        bar.min_height.round_to_pixels(density)
    } else {
        bar.min_height
    };
    minimum.max(icon + padding(density, platform))
}

fn cell(width: f32, index: usize, count: usize, rtl: bool, density: f32) -> (f32, f32) {
    let inset = INSET.round_to_pixels(density);
    let usable = (width - 2. * inset).max(0.);
    let (offset, size) = weighted_slot(usable, count as f32, index, density);
    let start = inset + offset;
    (if rtl { width - start - size } else { start }, size)
}

pub(super) fn icon_top(ui: &Ui, bar: Rect, icon: f32, caption: Option<&Galley>) -> f32 {
    let density = ui.pixels_per_point();
    let label = caption.map_or(0., |g| g.size().y.round_to_pixels(density));
    bar.top() + centered(bar.height() - icon - label, density)
}

// GlassBarItemContent's Column centers its two children independently.
// TextAlign.Center applies inside the already placed text box. When an
// icon is wider, the box's left edge still lands on a whole pixel.
fn caption_center(column: Rect, text_width: f32, density: f32) -> f32 {
    let width = text_width.min(column.width());
    column.left() + centered(column.width() - width, density) + width * 0.5
}

pub(super) fn label(painter: &Painter, g: &Arc<Galley>, item: &Item, bounds: Rect, color: Color32) {
    let platform = item.desktop_cell.is_some();
    let center = if platform {
        caption_center(bounds, item.width, painter.pixels_per_point())
    } else {
        bounds.center().x
    };
    let origin = pos2(center - g.rect.center().x, bounds.top()) + item.offset;
    if !platform {
        crate::typography::paint_galley(painter, origin, g.clone(), color);
        return;
    }
    if let Some(row) = g.rows.first()
        && let Some(first) = row.glyphs.first()
        && platform_label(
            painter,
            g,
            pos2(center, origin.y + row.pos.y + first.pos.y),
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
    fn shorter_labels_center_inside_their_own_measured_pixel_box() {
        let density = 1.75;
        let center = |column_px: f32, text_px: f32| {
            let column =
                Rect::from_min_size(pos2(19., 0.) / density, vec2(column_px, 26.) / density);
            caption_center(column, text_px / density, density) * density - 19.
        };
        // A 25 dp icon is 44 px. "Add" in 11 sp MiSans measures 37 px,
        // leaving 4 px on the left and 3 px on the right.
        assert!((center(44., 37.) - 22.5).abs() < 0.001);
        assert!((center(44., 38.) - 22.).abs() < 0.001);
        assert!((center(53., 53.) - 26.5).abs() < 0.001);
        assert!((center(38., 53.) - 19.).abs() < 0.001);
    }

    #[test]
    fn mixed_line_counts_center_each_box_before_placing_its_content() {
        use std::cell::Cell;

        for platform in [false, true] {
            let ctx = crate::typography::test_metrics_context(platform);
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    assert_eq!(crate::typography::uses_platform_metrics(ui), platform);
                    TextStyles {
                        footnote2: TextStyle::new(11.).line_height(14. / 11.),
                        ..Default::default()
                    }
                    .scope(ui, |ui| {
                        for actions in [false, true] {
                            let tops = [Cell::new(f32::NAN), Cell::new(f32::NAN)];
                            let mut selected = 0;
                            let mut fired = None;
                            let bar = GlassNavigationBar::new(&mut selected, &["A", "B\nC"])
                                .default_window_insets_padding(false)
                                .icon_painter(|_, i, icon, _, _| tops[i].set(icon.top()));
                            let row = bar.render(ui, actions.then_some(&mut fired)).rect;
                            // Tall item = 25 + 2 * 14 + 12. The shorter item has
                            // an 11 px outer gap and 15 px left for centering.
                            assert_eq!(row.height(), 65.);
                            assert_eq!(tops[0].get() - row.top(), 6. + 8.);
                            assert_eq!(tops[1].get() - row.top(), 6.);
                        }
                    });
                });
            });
        }
    }

    #[test]
    fn narrow_glass_labels_keep_the_second_line_ellipsis_at_three_x() {
        let ctx = crate::typography::test_metrics_context(true);
        ctx.set_pixels_per_point(3.);
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut selected = 0;
                for size in [11., 16.] {
                    let probe = Row::measure(
                        ui,
                        &GlassNavigationBar::new(&mut selected, &["推荐图集"]),
                        256.,
                        0.,
                        size,
                        true,
                        false,
                    );
                    let first = probe.items()[0].caption.as_ref().unwrap();
                    let limit = (first.rows[0].size.x * 3.).round() - 1.;
                    for count in 3..=5 {
                        let labels = ["推荐图集推荐图集"; 5];
                        let bar = GlassNavigationBar::new(&mut selected, &labels[..count]);
                        let width = 2. * INSET + count as f32 * (limit / 3. + 2. * OVERHANG);
                        for rtl in [false, true] {
                            let row = Row::measure(ui, &bar, width, 0., size, true, rtl);
                            for item in row.items() {
                                let text = item.caption.as_ref().unwrap();
                                assert!(text.elided);
                                assert_eq!(text.rows.len(), 2);
                                assert_eq!(text.rows[0].glyphs.len(), 3);
                                assert_eq!(text.rows[1].glyphs.last().unwrap().chr, '…');
                            }
                        }
                    }
                }
            });
        });
    }

    #[test]
    fn odd_pixel_glass_columns_rewrap_and_elide_when_destinations_change() {
        for platform in [false, true] {
            let ctx = crate::typography::test_metrics_context(platform);
            ctx.set_pixels_per_point(2.);
            let mut selected = 0;
            for count in [2, 4, 5, 6, 5, 2] {
                let _ = ctx.run(RawInput::default(), |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        assert_eq!(ui.pixels_per_point(), 2.);
                        let mut labels = ["A"; 6];
                        labels[0] = "推荐图集";
                        // Use the test font's own advance, including fallback glyphs.
                        let probe = GlassNavigationBar::new(&mut selected, &labels[..1])
                            .measure(ui)
                            .row;
                        let fourth =
                            probe.items()[0].caption.as_ref().unwrap().rows[0].glyphs[3].max_x();
                        let room = (fourth - 0.5).ceil() - 0.5;
                        let width = 2. * INSET + 6. * (room + 2. * OVERHANG);
                        for long in [false, true] {
                            if long {
                                labels[0] = "推荐图集推荐图集";
                            }
                            let bar = GlassNavigationBar::new(&mut selected, &labels[..count])
                                .capsule_max_width(width)
                                .icon_painter(|_, _, _, _, _| {});
                            let row = bar.measure(ui).row;
                            let text = row.items()[0].caption.as_ref().unwrap();
                            assert_eq!(text.elided, long && count == 6);
                            if count == 6 {
                                assert_eq!(text.job.effective_wrap_width(), room);
                                assert_eq!(text.rows[0].glyphs.len(), 3);
                                assert_eq!(text.rows.len(), 2);
                                if long {
                                    assert_eq!(text.rows[1].glyphs.last().unwrap().chr, '…');
                                }
                            } else if !long {
                                assert_eq!(text.rows.len(), 1);
                            }
                            let height = bar.height(ui);
                            assert_eq!(ui.add(bar).rect.height(), height);
                        }
                    });
                });
            }
        }
    }

    #[test]
    fn icon_only_height_matches_render_with_empty_and_trimmed_glyphs() {
        for platform in [false, true] {
            let ctx = crate::typography::test_metrics_context(platform);
            let mut input = RawInput::default();
            input
                .viewports
                .entry(input.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(1.75);
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut selected = 0;
                    for icons in [[" ", "", "unused"], ["A", " ", ""]] {
                        let bar = GlassNavigationBar::new(&mut selected, &["", ""])
                            .min_height(0.)
                            .icons(&icons);
                        assert_eq!(bar.height(ui), ui.add(bar).rect.height());
                    }
                    let bar = GlassNavigationBar::new(&mut selected, &["", ""])
                        .min_height(0.)
                        .icon_painter(|_, _, _, _, _| {});
                    assert_eq!(bar.height(ui), ui.add(bar).rect.height());
                });
            });
        }
    }

    #[test]
    fn captions_inherit_footnote_weight_and_line_height_but_keep_the_bar_size() {
        for platform in [false, true] {
            let ctx = Context::default();
            crate::typography::set_platform_metrics(&ctx, platform);
            let mut fonts = egui::FontDefinitions::default();
            fonts.families.insert(
                FontWeight::Bold.family(),
                fonts.families[&egui::FontFamily::Proportional].clone(),
            );
            ctx.set_fonts(fonts);
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    for (scale, expected) in [(1., 11.), (1.6, 16.)] {
                        let mut index = 0;
                        let bar = GlassNavigationBar::new(&mut index, &["Home"])
                            .icons(&["H"])
                            .font_scale(scale)
                            .capsule_max_width(240.)
                            .min_height(0.);
                        let measure = |ui: &mut Ui, footnote2| {
                            TextStyles {
                                footnote2,
                                ..Default::default()
                            }
                            .scope(ui, |ui| bar.measure(ui).row)
                            .inner
                        };
                        let style = TextStyle::new(36.);
                        let regular = measure(ui, style);
                        let bold = measure(ui, style.bold());
                        let tall = measure(ui, style.bold().line_height(2.));
                        assert!(!Arc::ptr_eq(&regular.0, &bold.0));
                        assert!(!Arc::ptr_eq(&bold.0, &tall.0));
                        let caption = tall.items()[0].caption.as_ref().unwrap();
                        let format = &caption.job.sections[0].format;
                        assert_eq!(
                            format.font_id,
                            FontId::new(expected, FontWeight::Bold.family())
                        );
                        assert_eq!(format.line_height, Some(2. * expected));
                        assert_eq!(tall.height(), 25. + 12. + 2. * expected);
                        assert!(!tall.tracked_caption());
                        let restored = measure(ui, TextStyle::new(9.));
                        assert!(Arc::ptr_eq(&regular.0, &restored.0));
                    }
                });
            });
        }
    }

    #[test]
    fn clipped_slots_leave_glyph_layout_lazy_until_visible() {
        let ctx = Context::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 180.))),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut index = 0;
                let first = GlassNavigationBar::new(&mut index, &["", ""]).icons(&["A", "B"]);
                let row = first.measure(ui).row;
                let clip = ui.clip_rect();
                ui.set_clip_rect(Rect::from_min_size(clip.min, clip.size() * 0.4));
                ui.add(first);
                assert!(row.items()[0].glyph.get().is_some());
                assert!(row.items()[1].glyph.get().is_none());
                ui.set_clip_rect(clip);
                ui.add(GlassNavigationBar::new(&mut index, &["", ""]).icons(&["A", "B"]));
                assert!(row.items()[1].glyph.get().is_some());
            });
        });
    }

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
                        Row::measure(ui, &bar, width, 8., size, false, false)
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
