// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Reuse visible desktop lines as the rail scrolls or changes selection.
//! Clipping, row placement and animated ink are applied on each paint.

use crate::typography::TextStyle;
use egui::{
    Color32, FontId, Galley, Ui, Vec2,
    cache::ComputerMut,
    epaint::{TextureAtlas, mutex::Mutex},
    text::{LayoutJob, TextWrapping},
};
use std::sync::{Arc, OnceLock, Weak};

type Atlas = Mutex<TextureAtlas>;
type Slot = Arc<OnceLock<Entry>>;
type Key<'a> = (usize, &'a str, &'a FontId, Option<u32>, u32, u32);

#[derive(Default)]
struct Lines;

impl ComputerMut<Key<'_>, Slot> for Lines {
    fn compute(&mut self, _: Key<'_>) -> Slot {
        Slot::default()
    }
}

fn slot(
    ui: &Ui,
    label: &str,
    width: f32,
    font: &FontId,
    style: TextStyle,
    atlas: &Arc<Atlas>,
) -> Slot {
    let key = (
        Arc::as_ptr(atlas) as usize,
        label,
        font,
        style.line_height_em.map(f32::to_bits),
        width.to_bits(),
        ui.pixels_per_point().to_bits(),
    );
    crate::presented::get::<Slot, Lines, _>(ui.ctx(), key)
}

struct Entry {
    // Prevent address reuse without retaining a discarded font texture.
    _atlas: Weak<Atlas>,
    line: Label,
}

#[derive(Clone)]
pub(super) struct Label {
    pub(super) galley: Arc<Galley>,
    pub(super) baseline: Option<(f32, Vec2)>,
}

impl Label {
    pub(super) fn layout(
        ui: &Ui,
        label: &str,
        width: f32,
        font: &FontId,
        style: TextStyle,
        color: Color32,
        atlas: Option<&Arc<Atlas>>,
    ) -> Self {
        let Some(atlas) = atlas else {
            let mut job = LayoutJob::simple_singleline(label.into(), font.clone(), color);
            if let Some(height) = style.line_height_em {
                job.sections[0].format.line_height = Some(style.font_size * height);
            }
            job.wrap = TextWrapping::truncate_at_width(width);
            return Self {
                galley: ui.painter().layout_job(job),
                baseline: None,
            };
        };
        // Layout accesses the font and shaping caches, outside the lock.
        slot(ui, label, width, font, style, atlas)
            .get_or_init(|| {
                let mut job = style.layout_job(ui, label, Color32::PLACEHOLDER, width);
                job.round_output_to_gui = false;
                job.break_on_newline = false;
                job.wrap = TextWrapping::truncate_at_width(width);
                let galley = ui.painter().layout_job(job);
                let height = galley
                    .job
                    .sections
                    .first()
                    .and_then(|s| s.format.line_height)
                    .unwrap_or_else(|| style.line_height_for(ui));
                let offset = style.galley_offset(ui, &galley);
                Entry {
                    _atlas: Arc::downgrade(atlas),
                    line: Self {
                        galley,
                        baseline: Some((height, offset)),
                    },
                }
            })
            .line
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context};

    #[test]
    fn only_presented_lines_keep_their_measurements_and_atlas_identity() {
        let ctx = Context::default();
        crate::typography::set_platform_metrics(&ctx, true);
        let render = |color| {
            let mut used = Weak::new();
            let _ = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let atlas = ui.fonts(|f| f.texture_atlas());
                    let measure = |label: &str, width, style: TextStyle| {
                        let font = style.font_id(ui);
                        let line =
                            Label::layout(ui, label, width, &font, style, color, Some(&atlas));
                        let entry = slot(ui, label, width, &font, style, &atlas);
                        assert!(Arc::ptr_eq(&entry.get().unwrap().line.galley, &line.galley));
                        Arc::downgrade(&entry)
                    };
                    let body = TextStyle::new(16.);
                    used = measure("Library", 144., body);
                    assert!(!used.ptr_eq(&measure("Other", 144., body)));
                    assert!(!used.ptr_eq(&measure("Library", 80., body)));
                    assert!(!used.ptr_eq(&measure("Library", 144., body.line_height(2.))));
                });
            });
            used
        };
        let original = render(Color32::RED);
        assert!(original.ptr_eq(&render(Color32::BLUE)));
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            crate::typography::navigation_family(),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        let replaced = render(Color32::BLUE);
        assert!(!original.ptr_eq(&replaced));
        assert_eq!(original.strong_count(), 0);
        let _ = ctx.run(Default::default(), |_| {});
        assert_eq!(replaced.strong_count(), 0);
    }
}
