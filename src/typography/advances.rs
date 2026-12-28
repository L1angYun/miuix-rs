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
}

#[derive(Clone, Copy)]
pub(super) struct Placed {
    pub em: f32,
    /// Zero marks a newline or a run needing the normal fallback painter.
    pub id: u16,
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
    let mut positions = Vec::with_capacity(text.len());
    for (paragraph, part) in text.split('\n').enumerate() {
        if paragraph != 0 {
            // Also keep the pen at a hard break for centering that row.
            positions.push(Placed {
                em: advance as f32 / units as f32,
                id: 0,
            });
        }
        if part.is_empty() {
            continue;
        }
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(part);
        buffer.guess_segment_properties();
        let run = rustybuzz::shape(&face, &[], buffer);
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

fn shaped(ui: &Ui, font: &egui::FontId, text: &str) -> Option<Run> {
    if text.len() > 4096 {
        return None;
    }
    let face = super::face_metrics(ui.ctx(), font)?.data.upgrade()?;
    cached(ui.ctx(), &face, text)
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

pub(super) fn single_line_width(ui: &Ui, font: &egui::FontId, text: &str) -> Option<f32> {
    if !font.size.is_finite()
        || font.size <= 0.
        || text.is_empty()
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

pub(super) fn append(ui: &Ui, text: &str, format: &TextFormat, job: &mut LayoutJob) {
    let font = &format.font_id;
    let Some(Run { positions, .. }) = shaped(ui, font, text) else {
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
    fn elision_keeps_the_source_pair_advance_and_a_separate_ellipsis_run() {
        let run = Run {
            positions: Arc::from([
                Placed { id: 13, em: 0. },
                Placed { id: 16, em: 0.476 },
                Placed { id: 11, em: 0.976 },
            ]),
            advance: 1500,
            units: 1000,
        };
        let mark = Run {
            positions: Arc::from([Placed { id: 40, em: 0. }]),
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
