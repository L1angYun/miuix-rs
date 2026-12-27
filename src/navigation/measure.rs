// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use egui::{Galley, Id, Ui};
use std::sync::{Arc, Weak};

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
