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
            let galley = ui.painter().layout_job(job);
            let mut offset = format.label.galley_offset(ui, &galley);
            if format.native && !galley.elided {
                // Center the paragraph's integer layout box, then apply its
                // subpixel glyph offsets within that box. This only affects
                // spare space with an odd number of physical pixels.
                let scale = format.density;
                let cell = (width * scale).round();
                let advance = format
                    .label
                    .single_line_width(ui, icon.name())
                    .unwrap_or(galley.size().x);
                let margin = 0.5 * (cell - (advance * scale).round().min(cell));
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
