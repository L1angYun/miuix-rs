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
    let pos =
        align.align_size_within_rect(label.size(), rect).min + style.galley_offset(ui, &label);
    let layer = ui.layer_id();
    let next = || ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
    let first = next();
    paint_galley(ui.painter(), pos, label, color);
    first..next()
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
