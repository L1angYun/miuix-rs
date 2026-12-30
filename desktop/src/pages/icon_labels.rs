// SPDX-License-Identifier: GPL-3.0-only

//! Preserve a visible icon's job, measured baseline and galley as it scrolls.
//! The vertical origin is deliberately not part of the cache.

use egui::{
    Align, Color32, Ui, Vec2,
    epaint::{Galley, TextureAtlas, mutex::Mutex},
    text::TextWrapping,
};
use miuix::{Symbol, typography::TextStyle};
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{Arc, Weak},
};

#[derive(PartialEq)]
struct Format {
    label: TextStyle,
    color: Color32,
    density: f32,
    native: bool,
}

struct Caption {
    width: f32,
    galley: Arc<Galley>,
    offset: Vec2,
    frame: u64,
}

#[derive(Default)]
pub(super) struct Labels {
    atlas: Weak<Mutex<TextureAtlas>>,
    format: Option<Format>,
    entries: HashMap<Symbol, Caption>,
}

pub(super) struct Visible<'a> {
    format: &'a Format,
    entries: &'a mut HashMap<Symbol, Caption>,
    frame: u64,
}

impl Labels {
    pub(super) fn begin(
        &mut self,
        ui: &Ui,
        label: TextStyle,
        color: Color32,
        native: bool,
    ) -> Visible<'_> {
        let format = Format {
            label,
            color,
            density: ui.pixels_per_point(),
            native,
        };
        // Fonts can be replaced without changing either density or the
        // family name. Do not keep the old font atlas or reuse stale UVs.
        let atlas = ui.fonts(|fonts| fonts.texture_atlas());
        if self.atlas.as_ptr() != Arc::as_ptr(&atlas) || self.format.as_ref() != Some(&format) {
            self.entries.clear();
            self.atlas = Arc::downgrade(&atlas);
            self.format = Some(format);
        }
        let frame = ui.ctx().cumulative_frame_nr();
        self.entries
            .retain(|_, label| frame.wrapping_sub(label.frame) <= 1);
        Visible {
            format: self.format.as_ref().unwrap(),
            entries: &mut self.entries,
            frame,
        }
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }
}

// Compare whole shaped runs in physical pixels. Rounding each glyph or
// adding separately rounded prefix and ellipsis widths changes the split.
fn fit_name<'a>(
    name: &'a str,
    budget: f32,
    mut measure: impl FnMut(&str) -> Option<f32>,
) -> Option<(Cow<'a, str>, f32)> {
    let full = measure(name)?;
    if full <= budget {
        return Some((Cow::Borrowed(name), full));
    }
    // Catalog identifiers are ASCII. Leave any future complex clusters
    // and missing ellipsis glyphs to the normal text layout.
    if !name.is_ascii() || name.is_empty() {
        return None;
    }
    let mut advance = measure("…")?;
    if advance > budget {
        return None;
    }
    let (mut fit, mut end) = (0, name.len());
    let mut trial = String::with_capacity(name.len() + '…'.len_utf8());
    while fit + 1 < end {
        let count = (fit + end) / 2;
        trial.clear();
        trial.push_str(&name[..count]);
        trial.push('…');
        let px = measure(&trial)?;
        if px <= budget {
            fit = count;
            advance = px;
        } else {
            end = count;
        }
    }
    trial.clear();
    trial.push_str(&name[..fit]);
    trial.push('…');
    Some((Cow::Owned(trial), advance))
}

impl Format {
    fn native_line(&self, ui: &Ui, line: &Arc<Galley>, width: f32) -> Option<(Arc<Galley>, f32)> {
        if !self.native {
            return None;
        }
        let scale = self.density;
        let budget = (width * scale).round();
        let (shown, advance) = fit_name(line.text(), budget, |s| {
            // single_line_width already rounds up once in physical pixels.
            self.label
                .single_line_width(ui, s)
                .map(|w| (w * scale).round())
        })?;
        let elided = shown.as_ref() != line.text();
        if line.elided == elided
            && (!elided
                || line
                    .rows
                    .first()?
                    .glyphs
                    .iter()
                    .map(|g| g.chr)
                    .eq(shown.chars()))
        {
            return Some((line.clone(), advance));
        }

        // Layout the chosen prefix without asking egui to truncate it again.
        // Keep the full source job so the desktop atlas can preserve the
        // original pair adjustments and shape the ellipsis independently.
        let mut job = self.label.layout_job(ui, &shown, self.color, f32::INFINITY);
        job.halign = Align::Center;
        job.round_output_to_gui = false;
        let mut result = ui.painter().layout_job(job);
        let adjusted = Arc::make_mut(&mut result);
        adjusted.job = line.job.clone();
        if adjusted.job.wrap.max_width != width {
            Arc::make_mut(&mut adjusted.job).wrap.max_width = width;
        }
        adjusted.elided = elided;
        // The row's last egui glyph advance can exceed the native layout
        // width by a fraction. Center the native line box on the same anchor.
        let row = adjusted.rows.first_mut()?;
        let span = advance / scale;
        Arc::make_mut(&mut row.row).size.x = span;
        row.pos.x = -0.5 * span;
        adjusted.rect = row.rect();
        adjusted.mesh_bounds = row.visuals.mesh_bounds.translate(row.pos.to_vec2());
        Some((result, advance))
    }
}

impl Visible<'_> {
    pub(super) fn get(&mut self, ui: &Ui, icon: Symbol, width: f32) -> (Arc<Galley>, Vec2) {
        let format = self.format;
        let make = || {
            let mut job = format
                .label
                .layout_job(ui, icon.name(), format.color, width);
            job.wrap = TextWrapping::truncate_at_width(width);
            // The desktop cell already has physical-pixel insets. egui's
            // half-point allowance can put a glyph into the 4dp padding.
            if format.native {
                job.round_output_to_gui = false;
            }
            job.halign = Align::Center;
            let original = ui.painter().layout_job(job);
            let (galley, advance) = format.native_line(ui, &original, width).unwrap_or_else(|| {
                let px = (original.size().x * format.density).round();
                (original, px)
            });
            let mut offset = format.label.galley_offset(ui, &galley);
            if format.native && !galley.elided {
                // Center the paragraph's integer layout box, then apply its
                // subpixel glyph offsets within that box. This only affects
                // spare space with an odd number of physical pixels.
                let scale = format.density;
                let cell = (width * scale).round();
                let margin = 0.5 * (cell - advance.min(cell));
                offset.x += (margin.round() - margin) / scale;
            }
            Caption {
                width,
                galley,
                offset,
                frame: self.frame,
            }
        };
        let entry = self.entries.entry(icon).or_insert_with(make);
        if entry.width != width {
            *entry = make();
        }
        entry.frame = self.frame;
        (entry.galley.clone(), entry.offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, RawInput, ViewportId};

    #[test]
    fn fit_compares_fractional_advances_and_keeps_pair_spacing() {
        // The AV pair advances 7.75, the marker 2.25. Rounding the parts
        // separately would miss the exact fit. The full name is 12.25.
        let measure = |s: &str| {
            Some(
                s.chars()
                    .map(|c| if c == '…' { 2.25 } else { 4.5 })
                    .sum::<f32>()
                    - if s.starts_with("AV") { 1.25 } else { 0. },
            )
        };
        for (budget, expected) in [(9.99, "A…"), (10., "AV…"), (12., "AV…"), (12.25, "AVA")] {
            assert_eq!(fit_name("AVA", budget, measure).unwrap().0, expected);
        }
        assert!(fit_name("AVA", 2., measure).is_none());
        assert!(fit_name("AVA", 10., |_| None).is_none());
    }

    #[test]
    fn native_captions_can_shorten_or_extend_the_rounded_galley() {
        let ctx = Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts
            .families
            .insert(miuix::typography::FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        miuix::typography::set_platform_metrics(&ctx, true);
        let mut labels = Labels::default();
        for (density, symbol, shown) in [
            (1.25, Symbol::AddDescription, "AddDescripti…"),
            (1., Symbol::AppPermissionManagement, "AppPermissionMana…"),
        ] {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let style = TextStyle::new(11.);
                    let width = style.single_line_width(ui, shown).unwrap();
                    let full = style.single_line_width(ui, symbol.name()).unwrap();
                    let mut visible = labels.begin(ui, style, Color32::BLACK, true);
                    let (narrow, _) = visible.get(ui, symbol, width);
                    assert!(narrow.elided);
                    assert_eq!(narrow.text(), symbol.name());
                    assert!(
                        narrow.rows[0]
                            .glyphs
                            .iter()
                            .map(|g| g.chr)
                            .eq(shown.chars())
                    );
                    let (wide, _) = visible.get(ui, symbol, full);
                    assert!(!wide.elided);
                    assert_eq!(wide.text(), symbol.name());
                    // Force both kinds of stale decisions independently of
                    // the default font's rasterizer and platform rounding.
                    let (shorter, _) = visible.format.native_line(ui, &wide, width).unwrap();
                    let (longer, _) = visible.format.native_line(ui, &narrow, full).unwrap();
                    assert!(shorter.elided);
                    assert!(
                        shorter.rows[0]
                            .glyphs
                            .iter()
                            .map(|g| g.chr)
                            .eq(shown.chars())
                    );
                    assert_eq!(shorter.job.wrap.max_width, width);
                    assert!(shorter.rows[0].size.x <= width + 0.001);
                    assert!(!longer.elided);
                    assert!(
                        longer.rows[0]
                            .glyphs
                            .iter()
                            .map(|g| g.chr)
                            .eq(symbol.name().chars())
                    );
                });
            });
        }
    }

    #[test]
    fn captions_are_shared_on_scroll_and_retire_after_leaving_the_grid() {
        let ctx = Context::default();
        let mut labels = Labels::default();
        let mut draw = |width, color, scale, symbol| {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut result = None;
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut visible = labels.begin(ui, TextStyle::new(11.), color, true);
                    result = Some(visible.get(ui, symbol, width));
                });
            });
            result.unwrap()
        };
        let a = draw(64., Color32::WHITE, 1., Symbol::Settings);
        let b = draw(64., Color32::WHITE, 1., Symbol::Settings);
        assert!(Arc::ptr_eq(&a.0, &b.0));
        let narrow = draw(15., Color32::WHITE, 1., Symbol::Settings);
        assert!(narrow.0.elided);
        assert!(!Arc::ptr_eq(&a.0, &narrow.0));
        let dark = draw(15., Color32::BLACK, 1., Symbol::Settings);
        assert_eq!(dark.0.job.sections[0].format.color, Color32::BLACK);
        let zoom = draw(15., Color32::BLACK, 2., Symbol::Settings);
        assert!(!Arc::ptr_eq(&dark.0, &zoom.0));
        for _ in 0..2 {
            draw(15., Color32::BLACK, 2., Symbol::Custom);
        }
        assert_eq!(labels.entries.len(), 1);
        assert!(labels.entries.contains_key(&Symbol::Custom));
        labels.clear();
        assert!(labels.entries.is_empty());
    }
}
