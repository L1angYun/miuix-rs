// SPDX-License-Identifier: GPL-3.0-only
//! Preserve fractional horizontal advances with egui's integer glyph atlas.

use egui::{
    Ui,
    cache::{ComputerMut, FrameCache},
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
struct Run {
    positions: Arc<[f32]>,
    advance: i64,
    units: i32,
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
            positions.push(0.);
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
            positions.push((x + i64::from(pos.x_offset)) as f32 / units as f32);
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
    ui.memory_mut(|memory| {
        let cache = memory.caches.cache::<FrameCache<Layout, Shaper>>();
        cache.get(Key { font: &face, text }).run
    })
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

pub(super) fn append(ui: &Ui, text: &str, format: &TextFormat, job: &mut LayoutJob) {
    let font = &format.font_id;
    let Some(Run { positions, .. }) = shaped(ui, font, text) else {
        job.append(text, 0., format.clone());
        return;
    };
    let density = ui.pixels_per_point();
    ui.fonts(|fonts| {
        let mut pen = 0.;
        let mut start = 0;
        let mut leading = 0.;
        for ((index, ch), em) in text.char_indices().zip(positions.iter()) {
            if ch == '\n' {
                pen = 0.;
                continue;
            }
            let ideal = (em * font.size * density).round();
            let delta = ideal - pen;
            if delta != 0. {
                job.append(&text[start..index], leading, format.clone());
                start = index;
                leading = delta / density;
            }
            pen = ideal + (fonts.glyph_width(font, ch) * density).round();
        }
        job.append(&text[start..], leading, format.clone());
    });
}
