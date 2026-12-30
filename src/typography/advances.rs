// SPDX-License-Identifier: GPL-3.0-only
//! Preserve fractional horizontal advances with egui's integer glyph atlas.

use egui::{
    Ui,
    cache::ComputerMut,
    epaint::text::FontData,
    text::{LayoutJob, TextFormat},
};
use std::{
    hash::{Hash, Hasher},
    sync::{Arc, Weak},
};

#[derive(Clone, Copy)]
struct Key<'a> {
    font: &'a Arc<FontData>,
    text: &'a str,
}

impl Hash for Key<'_> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        Arc::as_ptr(self.font).hash(h);
        self.text.hash(h);
    }
}

#[derive(Default)]
struct Shaper;

#[derive(Clone)]
struct Layout {
    // Prevent the address from being reused while its advances are cached.
    _source: Weak<FontData>,
    run: Option<Run>,
}

#[derive(Clone)]
pub(super) struct Run {
    pub positions: Arc<[Placed]>,
    advance: i64,
    units: i32,
}

impl Run {
    /// Advance of the last shaped paragraph, without per-glyph rounding.
    pub(super) fn advance_pixels(&self, em: f32) -> f32 {
        (self.advance as f64 * f64::from(em) / f64::from(self.units)) as f32
    }

    /// The horizontal paint pen is independent of layout and cursor stops.
    /// An offset, a hard break or an unrepresentable step keeps the entire
    /// line on its original absolute positions.
    pub(super) fn ink_pen(&self, em: f32) -> Option<InkPen> {
        if self.positions.iter().any(|p| p.step == 0) {
            return None;
        }
        Some(InkPen {
            fixed_per_unit: f64::from(em) * 65536. / f64::from(self.units),
            x: 0.,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Placed {
    pub em: f32,
    /// Zero marks a newline or a run needing the normal fallback painter.
    pub id: u16,
    // Positive, unshifted shaped advance in font units. Fits the two
    // otherwise unused bytes next to the glyph ID.
    step: u16,
}

pub(super) struct InkPen {
    fixed_per_unit: f64,
    x: f32,
}

impl InkPen {
    // SkShaper_harfbuzz.cpp uses 16.16 positions and advances an SkVector
    // one glyph at a time. rustybuzz gives us the already kerned step in
    // font units. Quantize each step before accumulating the pen.
    pub(super) fn place(&mut self, glyph: &Placed) -> f32 {
        let x = self.x;
        let fixed = (f64::from(glyph.step) * self.fixed_per_unit).round();
        self.x += fixed as f32 / 65536.;
        x
    }
}

impl ComputerMut<Key<'_>, Layout> for Shaper {
    fn compute(&mut self, key: Key<'_>) -> Layout {
        Layout {
            _source: Arc::downgrade(key.font),
            run: shape(key.font, key.text),
        }
    }
}

fn shape(font: &FontData, text: &str) -> Option<Run> {
    let face = rustybuzz::Face::from_slice(&font.font, font.index)?;
    let units = face.units_per_em();
    let mut advance = 0;
    let mut positions = Vec::new();
    for (paragraph, part) in text.split('\n').enumerate() {
        if paragraph == 0 && part.len() != text.len() {
            // Keep a single reservation for multiple paragraphs, even all breaks.
            positions.reserve_exact(text.len());
        }
        if paragraph != 0 {
            // Also keep the pen at a hard break for centering that row.
            positions.push(Placed {
                em: advance as f32 / units as f32,
                id: 0,
                step: 0,
            });
        }
        if part.is_empty() {
            advance = 0;
            continue;
        }
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(part);
        let count = buffer.len();
        buffer.guess_segment_properties();
        let run = rustybuzz::shape(&face, &[], buffer);
        if run.len() != count {
            return None;
        }
        if part.len() == text.len() {
            // The buffer already counted scalars, so a single run can
            // reserve exactly one position per ideograph.
            positions.reserve_exact(count);
        }
        let mut x = 0;
        let mut chars = part.char_indices();
        for (glyph, pos) in run.glyph_infos().iter().zip(run.glyph_positions()) {
            let (index, _) = chars.next()?;
            // A missing glyph, reordering or a many-to-one cluster requires
            // fallback to the entire original galley, preserving cursor stops.
            if glyph.glyph_id == 0 || glyph.cluster as usize != index {
                return None;
            }
            positions.push(Placed {
                em: (x + i64::from(pos.x_offset)) as f32 / units as f32,
                step: if pos.x_offset == 0 && pos.y_offset == 0 && pos.y_advance == 0 {
                    u16::try_from(pos.x_advance).unwrap_or_default()
                } else {
                    0
                },
                id: if pos.y_offset == 0 {
                    u16::try_from(glyph.glyph_id).ok()?
                } else {
                    0
                },
            });
            x += i64::from(pos.x_advance);
        }
        if chars.next().is_some() {
            return None;
        }
        advance = x;
    }
    Some(Run {
        positions: positions.into(),
        advance,
        units,
    })
}

const MAX_SHAPED_BYTES: usize = 4096;

fn shaped(ui: &Ui, font: &egui::FontId, text: &str) -> Option<Run> {
    if text.len() > MAX_SHAPED_BYTES {
        return None;
    }
    let face = super::face_metrics(ui.ctx(), font)?.data.upgrade()?;
    cached(ui.ctx(), &face, text)
}

// The final cursor stop needs the exact pen, not the ceiled intrinsic width.
pub(crate) fn editor_advance(ui: &Ui, font: &egui::FontId, text: &str) -> Option<f32> {
    let run = shaped(ui, font, text)?;
    (run.positions.last()?.step != 0).then(|| run.advance_pixels(font.size))
}

pub(super) fn cached(ctx: &egui::Context, face: &Arc<FontData>, text: &str) -> Option<Run> {
    crate::presented::get::<Layout, Shaper, _>(ctx, Key { font: face, text }).run
}

// SkParagraph breaks the original shaped run, then appends the ellipsis.
// Shaping "prefix…" together loses pair positioning with the first omitted
// glyph. Keep the exact prefix of one-to-one runs, and treat the suffix as
// a separate cluster. Other forms of elision keep the normal fallback.
pub(super) fn elided(
    ctx: &egui::Context,
    face: &Arc<FontData>,
    source: &str,
    shown: &str,
) -> Option<Run> {
    let prefix = shown.strip_suffix('…')?;
    if !source.starts_with(prefix) || source.contains('\n') {
        return None;
    }
    let original = cached(ctx, face, source)?;
    let suffix = cached(ctx, face, "…")?;
    original.append_ellipsis(prefix.chars().count(), &suffix)
}

impl Run {
    fn append_ellipsis(&self, count: usize, suffix: &Self) -> Option<Self> {
        let next = self.positions.get(count)?;
        let [mut dot] = *suffix.positions.as_ref() else {
            return None;
        };
        if next.id == 0 || dot.id == 0 || self.units != suffix.units {
            return None;
        }
        let mut visible = Vec::with_capacity(count + 1);
        visible.extend_from_slice(&self.positions[..count]);
        dot.em += next.em;
        visible.push(dot);
        let advance = (f64::from(next.em) * f64::from(self.units)).round() as i64;
        Some(Self {
            positions: visible.into(),
            advance: advance + suffix.advance,
            units: self.units,
        })
    }
}

// Use the source's shaped advances, including pair positioning with the
// first omitted glyph. SkParagraph shapes the ellipsis separately.
pub(super) fn title_prefix(ui: &Ui, font: &egui::FontId, text: &str, width: f32) -> Option<usize> {
    let source = shaped(ui, font, text)?;
    let dots = shaped(ui, font, "…")?;
    let scale = ui.pixels_per_point();
    let em = f64::from(font.size) * f64::from(scale);
    let budget = f64::from((width * scale).round()) * f64::from(source.units);
    let mut advance = dots.advance;
    for (i, glyph) in source.positions.iter().enumerate() {
        if glyph.step == 0 {
            return None;
        }
        advance += i64::from(glyph.step);
        if advance as f64 * em > budget {
            return Some(i);
        }
    }
    None
}

pub(super) fn single_line_width(ui: &Ui, font: &egui::FontId, text: &str) -> Option<f32> {
    if !font.size.is_finite()
        || font.size <= 0.
        || text.is_empty()
        || text.len() > MAX_SHAPED_BYTES
        || text
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return None;
    }
    let run = shaped(ui, font, text)?;
    let scale = ui.pixels_per_point();
    // Keep integer font units through the final advance. Rounding per
    // glyph (or rounding a ratio near a whole pixel) overstates some slots.
    let px = run.advance as f64 * f64::from(font.size) * f64::from(scale) / f64::from(run.units);
    let width = px.ceil() as f32 / scale;
    (width.is_finite() && width > 0.).then_some(width)
}

struct Tracking {
    _source: Weak<[Placed]>,
    shifts: Vec<(usize, f32)>,
}

type Breaks = Arc<std::sync::OnceLock<Tracking>>;

#[derive(Default)]
struct TrackingCache;
impl ComputerMut<(usize, &egui::FontId, u32), Breaks> for TrackingCache {
    fn compute(&mut self, _: (usize, &egui::FontId, u32)) -> Breaks {
        Breaks::default()
    }
}

// TextStyle pages repeat the same shaped run at several font sizes.
// Cache where the rounded atlas pen needs correction, independently of the
// paint color or wrap width. The weak reference protects the pointer key.
fn tracking(ui: &Ui, font: &egui::FontId, text: &str, positions: &Arc<[Placed]>) -> Breaks {
    let density = ui.pixels_per_point();
    let key = (positions.as_ptr() as usize, font, density.to_bits());
    let slot = crate::presented::get::<Breaks, TrackingCache, _>(ui.ctx(), key);
    slot.get_or_init(|| {
        let mut shifts = Vec::new();
        ui.fonts(|fonts| {
            let mut pen = 0.;
            for ((index, ch), glyph) in text.char_indices().zip(positions.iter()) {
                if ch == '\n' {
                    pen = 0.;
                    continue;
                }
                let ideal = (glyph.em * font.size * density).round();
                let delta = ideal - pen;
                if delta != 0. {
                    shifts.push((index, delta / density));
                }
                pen = ideal + (fonts.glyph_width(font, ch) * density).round();
            }
        });
        Tracking {
            _source: Arc::downgrade(positions),
            shifts,
        }
    });
    slot
}

pub(super) fn append(
    ui: &Ui,
    face: Option<&Arc<FontData>>,
    text: &str,
    format: &TextFormat,
    job: &mut LayoutJob,
) {
    let font = &format.font_id;
    let run = face
        .filter(|_| text.len() <= MAX_SHAPED_BYTES)
        .and_then(|face| cached(ui.ctx(), face, text));
    let Some(Run { positions, .. }) = run else {
        job.append(text, 0., format.clone());
        return;
    };
    let tracking = tracking(ui, font, text, &positions);
    let shifts = &tracking.get().expect("tracking initialized").shifts;
    job.sections.reserve(shifts.len() + 1);
    job.text.reserve(text.len());
    let mut start = 0;
    let mut leading = 0.;
    for &(index, delta) in shifts {
        job.append(&text[start..index], leading, format.clone());
        start = index;
        leading = delta;
    }
    job.append(&text[start..], leading, format.clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_paragraphs_do_not_inherit_the_previous_advance() {
        let fonts = egui::FontDefinitions::default();
        let face = &fonts.font_data["Hack"];
        let run = shape(face, "m\n\nm\n").unwrap();
        assert_eq!(run.positions.len(), 5);
        assert!(run.positions[1].em > 0.);
        assert_eq!(run.positions[2].em, 0.);
        assert_eq!(run.positions[3].em, 0.);
        assert_eq!(run.positions[4].em, run.positions[1].em);
        assert_eq!(run.advance_pixels(17.), 0.);
    }

    #[test]
    fn editor_keeps_fractional_advances_and_declines_unsupported_runs() {
        let ctx = egui::Context::default();
        let font = egui::FontId::monospace(17.);
        let long = "m".repeat(MAX_SHAPED_BYTES);
        let over = format!("{long}m");
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let one = editor_advance(ui, &font, "m").unwrap();
                assert_eq!(
                    editor_advance(ui, &font, &long),
                    Some(one * MAX_SHAPED_BYTES as f32)
                );
                assert!(single_line_width(ui, &font, &over).is_none());
                for text in [over.as_str(), "1\u{fe0f}", "سلام", "m\n"] {
                    assert!(editor_advance(ui, &font, text).is_none());
                }
            });
        });
        let fonts = egui::FontDefinitions::default();
        assert!(shape(&fonts.font_data["NotoEmoji-Regular"], "❤\u{fe0f}").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn reordered_arabic_declines_per_character_advances_even_with_glyph_coverage() {
        let Ok(bytes) = std::fs::read("C:/Windows/Fonts/arial.ttf") else {
            return;
        };
        let data = FontData::from_owned(bytes);
        let face = rustybuzz::ttf_parser::Face::parse(&data.font, data.index).unwrap();
        let text = "عرب";
        if text.chars().all(|ch| face.glyph_index(ch).is_some()) {
            assert!(shape(&data, text).is_none());
        }
    }

    #[cfg(windows)]
    #[test]
    fn repeated_misans_ideographs_match_the_fonts_horizontal_metrics() {
        let Ok(bytes) = std::fs::read("C:/Windows/Fonts/MiSans-Medium.ttf") else {
            return;
        };
        let data = FontData::from_owned(bytes);
        let face = rustybuzz::ttf_parser::Face::parse(&data.font, data.index).unwrap();
        let step = face
            .glyph_hor_advance(face.glyph_index('米').unwrap())
            .unwrap();
        let count = MAX_SHAPED_BYTES / '米'.len_utf8();
        let run = shape(&data, &"米".repeat(count)).unwrap();
        assert_eq!(run.positions.len(), count);
        assert!(run.positions.iter().all(|p| p.step == step));
        let expected = count as f64 * f64::from(step) * 17. / f64::from(face.units_per_em());
        assert_eq!(run.advance_pixels(17.), expected as f32);
    }

    fn steps(widths: &[u16]) -> Run {
        let mut advance = 0;
        let mut glyphs = Vec::new();
        for &step in widths {
            glyphs.push(Placed {
                em: advance as f32 / 1000.,
                id: 1,
                step,
            });
            advance += i64::from(step);
        }
        Run {
            positions: glyphs.into(),
            advance,
            units: 1000,
        }
    }

    #[test]
    fn equal_measured_widths_can_land_on_opposite_sides_of_a_subpixel_tie() {
        // Both prefixes are 1505 units. Only the order of quantization
        // distinguishes their final ink positions. Measurement stays exact.
        for (prefix, direction) in [([501, 501, 503], -1.), ([492, 499, 514], 1.)] {
            let run = steps(&prefix);
            let mut pen = run.ink_pen(25.).unwrap();
            for glyph in run.positions.iter() {
                pen.place(glyph);
            }
            assert_eq!(run.advance_pixels(25.), 37.625);
            assert_eq!(pen.x, 37.625 + direction / 65536.);
        }
    }

    #[test]
    fn full_em_steps_preserve_exact_grid_positions_at_multiple_sizes() {
        let run = steps(&[1000; 256]);
        for em in [19.25, 25., 29.75, 56.] {
            let mut pen = run.ink_pen(em).unwrap();
            for (i, glyph) in run.positions.iter().enumerate() {
                assert_eq!(pen.place(glyph), i as f32 * em);
            }
        }
        assert!(steps(&[500, 0, 500]).ink_pen(25.).is_none());
    }

    #[test]
    fn elision_keeps_the_source_pair_advance_and_a_separate_ellipsis_run() {
        let run = Run {
            positions: Arc::from([
                Placed {
                    id: 13,
                    em: 0.,
                    step: 476,
                },
                Placed {
                    id: 16,
                    em: 0.476,
                    step: 500,
                },
                Placed {
                    id: 11,
                    em: 0.976,
                    step: 524,
                },
            ]),
            advance: 1500,
            units: 1000,
        };
        let mark = Run {
            positions: Arc::from([Placed {
                id: 40,
                em: 0.,
                step: 1000,
            }]),
            advance: 1000,
            units: 1000,
        };
        let visible = run.append_ellipsis(1, &mark).unwrap();
        assert_eq!(visible.positions.len(), 2);
        assert_eq!(visible.positions[0].id, 13);
        assert_eq!(visible.positions[1].id, 40);
        assert_eq!(visible.positions[1].em, run.positions[1].em);
        assert_eq!(visible.advance, 1476);
        assert!(run.append_ellipsis(3, &mark).is_none());
        assert!(run.append_ellipsis(1, &run).is_none());
    }
}
