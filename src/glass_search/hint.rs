// SPDX-License-Identifier: GPL-3.0-only
//! A search hint is a separate Text behind the native editor in both
//! decorators. Never replace the editor's galley, cursor or selection.

use crate::typography::{TextStyle, paint_galley};
use egui::{Align2, Color32, Galley, Rect, Ui, WidgetText, layers::ShapeIdx, text::LayoutJob};
use std::{ops::Range, sync::Arc};

#[derive(Default)]
struct Metadata;

type HintCache = egui::cache::FrameCache<Arc<LayoutJob>, Metadata>;

impl egui::cache::ComputerMut<&str, Arc<LayoutJob>> for Metadata {
    fn compute(&mut self, text: &str) -> Arc<LayoutJob> {
        Arc::new(LayoutJob {
            text: text.into(),
            ..Default::default()
        })
    }
}

/// TextEdit copies the source text into WidgetInfo. A job with no styled
/// sections carries that label without laying out or drawing it again.
pub(crate) fn semantics(ui: &Ui, text: &str) -> WidgetText {
    if text.is_empty() {
        WidgetText::default()
    } else {
        ui.memory_mut(|m| m.caches.cache::<HintCache>().get(text))
            .into()
    }
}

pub(crate) fn next(ui: &Ui) -> usize {
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0)
}

/// Paint before TextEdit so a focused, empty editor keeps its caret above
/// the hint. Remember only the commands belonging to this decoration.
pub(crate) fn paint(
    ui: &Ui,
    rect: Rect,
    rtl: bool,
    style: TextStyle,
    color: Color32,
    label: Arc<Galley>,
) -> Range<usize> {
    if !rect.is_positive() || !ui.is_rect_visible(rect) {
        return 0..0;
    }
    let align = if rtl {
        Align2::RIGHT_CENTER
    } else {
        Align2::LEFT_CENTER
    };
    // Glass has a fixed-height capsule. Clip long paragraphs at the bottom
    // instead of centering their overflow and losing the opening words.
    let size = egui::vec2(label.size().x, label.size().y.min(rect.height()));
    // A trailing-aligned galley uses a negative local x for its rows.
    let anchor = egui::vec2(label.job.halign.to_factor() * size.x, 0.);
    let pos =
        align.align_size_within_rect(size, rect).min + anchor + style.galley_offset(ui, &label);
    let first = next(ui);
    paint_galley(&ui.painter_at(rect), pos, label, color);
    first..next(ui)
}

// On deletion of the last character, TextEdit has already painted the
// caret. Move its commands over the restored hint without cloning meshes.
pub(super) fn raise_editor(ui: &Ui, commands: Range<usize>) {
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| {
        let shapes = g.entry(layer);
        for index in commands {
            let mut moved = None;
            shapes.mutate_shape(ShapeIdx(index), |entry| {
                if !matches!(entry.shape, egui::Shape::Noop) {
                    moved = Some((
                        entry.clip_rect,
                        std::mem::replace(&mut entry.shape, egui::Shape::Noop),
                    ));
                }
            });
            if let Some((clip, shape)) = moved {
                shapes.add(clip, shape);
            }
        }
    });
}

/// The first typed character or IME mark can arrive during TextEdit::show.
/// Remove the old hint in this same pass, without scheduling another frame.
pub(crate) fn hide(ui: &Ui, commands: Range<usize>) {
    if !commands.is_empty() {
        let layer = ui.layer_id();
        ui.ctx().graphics_mut(|g| {
            let shapes = g.entry(layer);
            for index in commands {
                shapes.reset_shape(ShapeIdx(index));
            }
        });
    }
}
