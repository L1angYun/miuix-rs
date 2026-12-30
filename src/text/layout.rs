// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/Text.kt.

use super::*;
use egui::{FontId, text::LayoutJob};
use std::ops::Range;

impl Text<'_> {
    /// Measure within a maximum size without allocating, painting or invoking
    /// the layout observer. An infinite dimension means unconstrained.
    pub fn layout(&self, ui: &Ui, available: Vec2) -> TextLayoutResult {
        assert!(
            self.min_lines > 0 && self.min_lines <= self.max_lines,
            "expected 1 <= min_lines <= max_lines"
        );
        let bounds = vec2(
            self.width.unwrap_or(available.x).min(available.x).max(0.),
            available.y.max(0.),
        );
        let color = match &self.foreground {
            Some(Foreground::Color(c)) => *c,
            Some(Foreground::Producer(producer)) => producer(ui),
            None => self.style_color.unwrap_or_else(|| content_color(ui)),
        };
        let base = self.style.unwrap_or_else(|| TextStyles::of(ui).main);
        let measure = |size| {
            let style = TextStyle {
                font_size: size,
                font_weight: self.weight.unwrap_or(base.font_weight),
                line_height_em: match self.line_height {
                    Some(LineHeight::Em(em)) => Some(em),
                    Some(LineHeight::Points(height)) => Some(height / size),
                    None => base.line_height_em,
                },
            };
            self.measure(ui, bounds, color, style)
        };
        let Some((min, max, step)) = self.auto_size else {
            return measure(self.size.unwrap_or(base.font_size));
        };

        // Test whole step counts. Elided text doesn't count as a successful fit.
        let mut low = 0;
        let mut high = ((max - min) / step).floor() as u32;
        while low < high {
            let mid = low + (high - low).div_ceil(2);
            let candidate = measure(min + step * mid as f32);
            if candidate.has_visual_overflow() {
                high = mid - 1;
            } else {
                low = mid;
            }
        }
        measure(min + step * low as f32)
    }

    fn measure(&self, ui: &Ui, bounds: Vec2, color: Color32, style: TextStyle) -> TextLayoutResult {
        let size = style.font_size;
        let line_height = style.line_height_for(ui);
        assert!(size.is_finite() && size > 0. && line_height.is_finite() && line_height > 0.);
        let ellipsis = self.overflow == TextOverflow::Ellipsis;
        let single = self.max_lines == 1 || !self.soft_wrap;
        let edge = single
            && matches!(
                self.overflow,
                TextOverflow::StartEllipsis | TextOverflow::MiddleEllipsis
            );
        let wrap_width = if (self.soft_wrap || ellipsis) && !edge {
            bounds.x
        } else {
            f32::INFINITY
        };
        let max_rows = if single && (ellipsis || edge) {
            1
        } else {
            self.max_lines
        };
        let mut removed = None;
        let plain = self.runs.len() == 1
            && self.runs[0].format.is_none()
            && matches!(self.runs[0].action, Action::None)
            && self.family.is_none()
            && !self.italic
            && self.spacing == 0.
            && !self.underline
            && !self.strikethrough
            && !self.justify;
        let mut galley = if plain && self.align == Align::LEFT && max_rows == usize::MAX {
            // Keep the same MiSans tracking and wrapped stem adjustment as the
            // typography samples on the common, unannotated path.
            style.layout_galley(ui, &self.runs[0].text, color, wrap_width)
        } else {
            let mut job = self.job(ui, style, color);
            job.wrap.max_width = wrap_width;
            job.wrap.max_rows = max_rows;
            job.wrap.break_anywhere = max_rows == 1;
            job.wrap.overflow_character = ellipsis.then_some('…');
            job.halign = self.align;
            job.justify = self.justify;
            ui.painter().layout_job(job)
        };

        let tall = galley.size().y > bounds.y;
        // The last atlas glyph can be off by a pixel, moving every earlier
        // item in a trailing row. Round the shaped advance once instead.
        let intrinsic = if plain && !galley.elided && galley.rows.len() == 1 {
            style.single_line_width(ui, &self.runs[0].text)
        } else {
            None
        };
        let wide = intrinsic.unwrap_or(galley.size().x) > bounds.x;
        let too_many = galley.elided;
        if edge && (wide || too_many) {
            let middle = self.overflow == TextOverflow::MiddleEllipsis;
            let (shortened, hidden) =
                edge_ellipsis(ui, &galley.job, bounds.x, middle, style.font_id(ui), color);
            galley = shortened;
            removed = Some(hidden);
        } else if ellipsis && tall {
            // A short box may fit fewer lines than max_lines allows.
            let count = galley
                .rows
                .iter()
                .take_while(|r| r.rect().bottom() <= bounds.y)
                .count();
            let mut job = (*galley.job).clone();
            job.wrap.max_rows = count.max(1).min(max_rows);
            job.wrap.break_anywhere = job.wrap.max_rows == 1;
            job.wrap.overflow_character = Some('…');
            galley = ui.painter().layout_job(job);
        }

        let width = if self.width.is_some() && bounds.x.is_finite() {
            bounds.x
        } else {
            intrinsic
                .filter(|_| removed.is_none() && !galley.elided)
                .unwrap_or(galley.size().x)
                .min(bounds.x)
        };
        let height = galley.size().y.max(line_height * self.min_lines as f32);
        let mut offset = if self.family.is_some() {
            let glyph = galley.rows.first().and_then(|r| r.glyphs.first());
            vec2(
                0.,
                glyph.map_or(0., |g| (g.line_height - g.font_height) * 0.5),
            )
        } else {
            style.galley_offset(ui, &galley)
        };
        offset.x += self.align.to_factor() * width;
        let baseline = |index: usize| {
            let row = &galley.rows[index];
            let first = row.glyphs.first();
            // A fallback glyph can be vertically centered within the line.
            // Report the same baseline as a regular glyph on that line, even
            // if it starts or ends the paragraph without any glyphs at all.
            if first.is_none_or(|g| {
                g.font_impl_ascent != g.font_ascent || g.font_impl_height != g.font_height
            }) && self.family.is_none()
                && self
                    .runs
                    .iter()
                    .all(|r| r.format.is_none() && !matches!(r.action, Action::Inline(..)))
                && let Some(section) = galley.job.sections.first()
                && let Some(y) = style.platform_baseline(ui, &section.format.font_id)
            {
                return row.pos.y + y;
            }
            offset.y + row.pos.y + first.map_or(row.size.y * 0.8, |g| g.pos.y)
        };
        let first_baseline = baseline(0);
        let last_baseline = if galley.rows.len() == 1 {
            first_baseline
        } else {
            baseline(galley.rows.len() - 1)
        };
        TextLayoutResult {
            first_baseline,
            last_baseline,
            size: vec2(width, height.min(bounds.y)),
            font_size: size,
            offset,
            did_overflow_width: wide || (single && too_many && !galley.job.text.contains('\n')),
            did_overflow_height: tall
                || height > bounds.y
                || (too_many && (!single || galley.job.text.contains('\n'))),
            galley,
            removed,
        }
    }

    fn job(&self, ui: &Ui, style: TextStyle, color: Color32) -> LayoutJob {
        let mut job = LayoutJob::default();
        let mut font = style.font_id(ui);
        if let Some(family) = &self.family
            && ui.fonts(|f| f.families().contains(family))
        {
            font.family = family.clone();
        }
        for run in &self.runs {
            if let Action::Inline(size, _) = &run.action {
                // A single transparent advance wraps atomically. Its width
                // comes from the same font rasterizer as the surrounding text.
                let mut id = font.clone();
                let advance = ui.fonts(|f| f.glyph_width(&id, 'M'));
                id.size = (id.size * size.x / advance.max(1.)).max(1.);
                let mut format = TextFormat::simple(id, Color32::TRANSPARENT);
                format.line_height = Some(size.y.max(style.line_height_for(ui)));
                job.append("M", 0., format);
                continue;
            }
            if let Some(mut format) = run.format.clone() {
                if format.color == Color32::PLACEHOLDER {
                    format.color = color;
                }
                if !ui.fonts(|f| f.families().contains(&format.font_id.family)) {
                    format.font_id.family = font.family.clone();
                }
                job.append(&run.text, 0., format);
                continue;
            }
            let link = matches!(run.action, Action::Link(_));
            let tint = if link { Palette::of(ui).primary } else { color };
            let part = if self.family.is_some() {
                let mut format = TextFormat::simple(font.clone(), tint);
                format.line_height = Some(style.line_height_for(ui));
                LayoutJob::single_section(run.text.to_string(), format)
            } else {
                style.layout_job(ui, &run.text, tint, f32::INFINITY)
            };
            let base = job.text.len();
            job.text.push_str(&part.text);
            job.sections.reserve(part.sections.len());
            for mut section in part.sections {
                section.byte_range.start += base;
                section.byte_range.end += base;
                let format = &mut section.format;
                format.extra_letter_spacing = self.spacing;
                format.italics = self.italic;
                let stroke = Stroke::new((style.font_size / 16.).max(1.), tint);
                if self.underline || link {
                    format.underline = stroke;
                }
                if self.strikethrough {
                    format.strikethrough = stroke;
                }
                // egui tracks pairs within a section. Restore the gap at
                // both MiSans shaping boundaries and appended text runs.
                let Range { start, end } = section.byte_range;
                if self.spacing != 0. && start < end {
                    if start > 0
                        && !job.text[..start].ends_with('\n')
                        && !job.text[start..].starts_with('\n')
                    {
                        section.leading_space += self.spacing;
                    }
                    // epaint 0.32 retains the previous glyph across a hard
                    // break within one section. Start a fresh section so the
                    // first character on the next line has no leading gap.
                    for (i, _) in job.text[start..end].match_indices('\n') {
                        let next = start + i + 1;
                        if next < end {
                            let mut line = section.clone();
                            line.byte_range.end = next;
                            job.sections.push(line);
                            section.byte_range.start = next;
                            section.leading_space = 0.;
                        }
                    }
                }
                job.sections.push(section);
            }
        }
        job
    }
}

// egui supplies end ellipsis. For the other two variants, search by Unicode
// scalar boundaries and preserve all surviving formatting and link ranges.
fn edge_ellipsis(
    ui: &Ui,
    source: &LayoutJob,
    width: f32,
    middle: bool,
    font: FontId,
    color: Color32,
) -> (Arc<Galley>, Range<usize>) {
    let mut boundaries: Vec<_> = source.text.char_indices().map(|(i, _)| i).collect();
    let count = boundaries.len();
    boundaries.push(source.text.len());
    let trial = |keep: usize| {
        let left = if middle { keep.div_ceil(2) } else { 0 };
        let right = count - (keep - left);
        let mut job = LayoutJob {
            halign: source.halign,
            ..Default::default()
        };
        let copy = |job: &mut LayoutJob, range: Range<usize>| {
            for section in &source.sections {
                let start = section.byte_range.start.max(range.start);
                let end = section.byte_range.end.min(range.end);
                if start < end {
                    let leading = if start == 0 || start == range.start {
                        0.
                    } else {
                        section.leading_space
                    };
                    job.append(
                        &source.text[start..end].replace('\n', " "),
                        leading,
                        section.format.clone(),
                    );
                }
            }
        };
        copy(&mut job, 0..boundaries[left]);
        let mut marker = TextFormat::simple(font.clone(), color);
        marker.line_height = source.sections.first().and_then(|s| s.format.line_height);
        job.append("…", 0., marker);
        copy(&mut job, boundaries[right]..source.text.len());
        (ui.painter().layout_job(job), left..right)
    };
    let mut low = 0;
    let mut high = count.saturating_sub(1);
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        if trial(mid).0.size().x <= width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let (mut galley, range) = trial(low);
    Arc::make_mut(&mut galley).elided = true;
    (galley, range)
}

impl TextLayoutResult {
    // Map a source character range to individual pieces. Never include an
    // ellipsis in a link or bridge the gap where a middle ellipsis was drawn.
    pub(super) fn run_rects(&self, range: Range<usize>, origin: Pos2) -> Vec<Rect> {
        let mut rects = vec![];
        let mut index = 0;
        for (row_index, row) in self.galley.rows.iter().enumerate() {
            let mut piece = Rect::NOTHING;
            for (i, glyph) in row.glyphs.iter().enumerate() {
                let source = match &self.removed {
                    Some(removed) if index == removed.start => None,
                    Some(removed) if index > removed.start => Some(index - 1 + removed.len()),
                    None if self.galley.elided
                        && self.galley.job.wrap.overflow_character.is_some()
                        && row_index + 1 == self.line_count()
                        && i + 1 == row.glyphs.len() =>
                    {
                        None
                    }
                    _ => Some(index),
                };
                if source.is_some_and(|c| range.contains(&c)) {
                    let pos = origin + row.pos.to_vec2() + vec2(glyph.pos.x, 0.);
                    piece |= Rect::from_min_size(pos, vec2(glyph.advance_width, row.size.y));
                } else if piece.is_positive() {
                    rects.push(piece);
                    piece = Rect::NOTHING;
                }
                index += 1;
            }
            if piece.is_positive() {
                rects.push(piece);
            }
            index += usize::from(row.ends_with_newline);
        }
        rects
    }
}
