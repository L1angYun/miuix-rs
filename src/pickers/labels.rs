// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the graphics layers in basic/NumberPicker.kt (Apache-2.0).

use crate::typography::{TextStyle, paint_galley, uses_platform_metrics};
use egui::{
    Align, Color32, Galley, Id, Painter, Pos2, Ui, Vec2,
    cache::ComputerMut,
    emath::TSTransform,
    epaint::{TextShape, TextureAtlas, mutex::Mutex},
    text::TextWrapping,
};
use std::{
    borrow::Cow,
    sync::{Arc, OnceLock, Weak},
};

// Keep only labels used by mounted wheels. The unscaled layout follows
// the number as it moves between slots, independently of opacity and offset.
type Atlas = Mutex<TextureAtlas>;
type Slot = Arc<OnceLock<Line>>;

#[derive(Default)]
struct Lines;

impl ComputerMut<Id, Slot> for Lines {
    fn compute(&mut self, _: Id) -> Slot {
        Slot::default()
    }
}

struct Line {
    // UV coordinates refer to this particular atlas. Retain its identity
    // without keeping the texture alive after fonts or density change.
    _atlas: Weak<Atlas>,
    original: Arc<Galley>,
    centered_x: OnceLock<Option<f32>>,
    scaled: Mutex<Option<(f32, Arc<Galley>)>>,
}

impl Line {
    fn scaled(&self, scale: f32) -> Arc<Galley> {
        if scale == 1. {
            return self.original.clone();
        }
        // TextShape::transform clones shared glyphs and meshes, even for
        // a pure translation. Reuse the last scale and position separately.
        let mut cached = self.scaled.lock();
        if let Some((previous, galley)) = &*cached
            && *previous == scale
        {
            return galley.clone();
        }
        let mut shape = TextShape::new(Pos2::ZERO, self.original.clone(), Color32::PLACEHOLDER);
        shape.transform(TSTransform::new(Vec2::ZERO, scale));
        *cached = Some((scale, shape.galley.clone()));
        shape.galley
    }
}

pub(super) struct Rows<'a> {
    ui: &'a Ui,
    key: Id,
    atlas: Arc<Atlas>,
    style: TextStyle,
    color: Color32,
    width: f32,
}

impl<'a> Rows<'a> {
    pub(super) fn new(ui: &'a Ui, style: TextStyle, color: Color32, width: f32) -> Self {
        let atlas = ui.fonts(|fonts| fonts.texture_atlas());
        let key = Id::new((
            Arc::as_ptr(&atlas) as usize,
            uses_platform_metrics(ui),
            width.to_bits(),
            color,
            style.font_size.to_bits(),
            style.font_weight,
            style.line_height_em.map(f32::to_bits),
        ));
        Self {
            ui,
            key,
            atlas,
            style,
            color,
            width,
        }
    }

    pub(super) fn paint(
        &self,
        painter: &Painter,
        number: i32,
        caption: Option<&str>,
        center: Pos2,
        distance: f32,
        color: Color32,
    ) {
        // Caller formatters can depend on live application data. Key by
        // their actual output, never a callback address or the number alone.
        let key = self.key.with((number, caption));
        let slot = crate::presented::get::<Slot, Lines, _>(self.ui.ctx(), key);
        // Text layout needs the context, so initialize outside the cache lock.
        let line = slot.get_or_init(|| {
            let text = caption.map_or_else(|| Cow::Owned(number.to_string()), Cow::Borrowed);
            let mut job = self
                .style
                .layout_job(self.ui, &text, self.color, self.width);
            job.halign = Align::Center;
            job.wrap = TextWrapping::truncate_at_width(self.width);
            Line {
                _atlas: Arc::downgrade(&self.atlas),
                original: self.ui.painter().layout_job(job),
                centered_x: OnceLock::new(),
                scaled: Mutex::new(None),
            }
        });
        let galley = line.scaled(1. - distance * 0.2);
        let mut origin = center - galley.rect.center().to_vec2();
        // Box(Alignment.Center) places the measured Text at a whole pixel.
        // TextAlign.Center then uses the center of that box, which can be
        // half a pixel from the wheel center. Keep the existing baseline.
        if distance == 0.
            && !galley.elided
            && let Some(offset) = *line.centered_x.get_or_init(|| {
                let advance = self.style.single_line_width(self.ui, galley.text())?;
                let density = self.ui.pixels_per_point();
                let spare = (self.width * density).round() - (advance * density).round();
                let inset = spare.max(0.) * 0.5;
                Some((inset.round() - inset) / density)
            })
        {
            origin.x = center.x + offset;
            paint_galley(painter, origin, galley, color);
        } else {
            // A moving row still uses the graphics layer's scaled mesh
            // and continuously interpolated color, not a new font size.
            painter.add(egui::Shape::galley_with_override_text_color(
                origin, galley, color,
            ));
        }
    }
}
