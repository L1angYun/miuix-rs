// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use egui::{Galley, Id, Ui};
use std::sync::{Arc, Weak};

// GalleyCache rounds limits to whole points and adds half a point of slack.
// At 3x a 107 px slot can therefore admit a 108 px label. Only reflow when
// the centered row (excluding surrounding blanks) overruns a physical pixel.
pub(crate) fn reflow_caption(ui: &Ui, line: &Galley, width: f32) -> Option<Arc<Galley>> {
    let density = ui.pixels_per_point();
    let limit = (width * density).round();
    if limit <= 0.
        || line.job.effective_wrap_width() <= width
        || !line
            .rows
            .iter()
            .any(|row| row.glyphs.len() > 1 && (row.size.x * density).round() > limit)
    {
        return None;
    }
    let mut job = (*line.job).clone();
    job.wrap.max_width = limit / density;
    job.round_output_to_gui = false;
    if job.wrap.max_width.fract() == 0. {
        return Some(ui.painter().layout_job(job));
    }
    // Bypass only the cache's integral-point key for fractional limits.
    Some(ui.fonts(|fonts| {
        Arc::new(egui::epaint::text::layout(
            &mut fonts.lock().fonts,
            Arc::new(job),
        ))
    }))
}

// Compose constrains the Column to ceil(maxIntrinsicWidth). The atlas's
// rounded, per-glyph advances can change the parity of that width and move
// both the text and the centered icon. Keep one measurement per live run.
#[derive(Clone, Default)]
struct Widths(Vec<(Weak<Galley>, f32)>);

pub(crate) fn column_width(ui: &Ui, g: &Arc<Galley>) -> f32 {
    if g.elided || g.rows.len() != 1 || g.text().len() > 96 {
        return g.size().x;
    }
    let cache = Id::new("miuix::navigation::label-width");
    let found = ui.data_mut(|d| {
        let widths = &mut d.get_temp_mut_or_default::<Widths>(cache).0;
        widths.retain(|(ref_, _)| ref_.strong_count() != 0);
        widths
            .iter()
            .find_map(|(ref_, w)| (ref_.as_ptr() == Arc::as_ptr(g)).then_some(*w))
    });
    if let Some(w) = found {
        return w;
    }
    let intrinsic = ui.fonts(|fonts| {
        let first = g.job.sections.first()?;
        let font = &first.format.font_id;
        let lock = fonts.lock();
        let defs = lock.fonts.definitions();
        let name = defs.families.get(&font.family)?.first()?;
        let data = defs.font_data.get(name)?;
        let face = rustybuzz::Face::from_slice(&data.font, data.index)?;
        let mut chars = rustybuzz::UnicodeBuffer::new();
        chars.push_str(g.text());
        chars.guess_segment_properties();
        let run = rustybuzz::shape(&face, &[], chars);
        if run.glyph_infos().iter().any(|info| info.glyph_id == 0) {
            return None;
        }
        let advance = run
            .glyph_positions()
            .iter()
            .map(|p| p.x_advance as f32)
            .sum::<f32>();
        Some(advance * font.size / face.units_per_em() as f32)
    });
    let ppp = ui.pixels_per_point();
    let width = intrinsic.map_or(g.size().x, |w| (w * ppp).ceil() / ppp);
    ui.data_mut(|d| {
        let widths = &mut d.get_temp_mut_or_default::<Widths>(cache).0;
        if widths.len() >= 32 {
            widths.swap_remove(0);
        }
        widths.push((Arc::downgrade(g), width));
    });
    width
}
