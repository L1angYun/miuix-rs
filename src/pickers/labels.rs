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
    io::Write,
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

// Each full signed i32 fits in 10 ASCII digits and a sign. The layout
// job owns its text, so default labels need no intermediate String.
fn decimal(value: i32, buffer: &mut [u8; 11]) -> &str {
    let mut tail = &mut buffer[..];
    write!(tail, "{value}").expect("i32 fits in 11 bytes");
    let left = tail.len();
    std::str::from_utf8(&buffer[..buffer.len() - left]).expect("decimal ASCII")
}

struct Scaled {
    scale: f32,
    frame: u64,
    galley: Arc<Galley>,
}

struct Line {
    // UV coordinates refer to this particular atlas. Retain its identity
    // without keeping the texture alive after fonts or density change.
    _atlas: Weak<Atlas>,
    original: Arc<Galley>,
    centered_x: OnceLock<Option<f32>>,
    scaled: Mutex<[Option<Scaled>; 2]>,
}

impl Line {
    fn scaled(&self, scale: f32, frame: u64) -> Arc<Galley> {
        if scale == 1. {
            return self.original.clone();
        }
        // Short wrapping ranges and adjacent columns can draw one label at
        // two scales in a single frame. A moving row alone only needs one.
        let mut slots = self.scaled.lock();
        let [last, other] = &mut *slots;
        if other
            .as_ref()
            .is_some_and(|s| frame.wrapping_sub(s.frame) > 1)
        {
            *other = None;
        }
        if other.as_ref().is_some_and(|s| s.scale == scale) {
            std::mem::swap(last, other);
        }
        if let Some(s) = last
            && s.scale == scale
        {
            s.frame = frame;
            return s.galley.clone();
        }

        // TextShape::transform deep-copies shared glyphs and meshes.
        let mut shape = TextShape::new(Pos2::ZERO, self.original.clone(), Color32::PLACEHOLDER);
        shape.transform(TSTransform::new(Vec2::ZERO, scale));
        if last.as_ref().is_some_and(|s| s.frame == frame) {
            *other = last.take();
        }
        *last = Some(Scaled {
            scale,
            frame,
            galley: shape.galley.clone(),
        });
        shape.galley
    }
}

pub(super) struct Rows<'a> {
    ui: &'a Ui,
    key: Id,
    frame: u64,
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
            frame: ui.ctx().cumulative_frame_nr(),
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
            let mut digits = [0; 11];
            let text = match caption {
                Some(text) => text,
                None => decimal(number, &mut digits),
            };
            let mut job = self.style.layout_job(self.ui, text, self.color, self.width);
            job.halign = Align::Center;
            job.wrap = TextWrapping::truncate_at_width(self.width);
            Line {
                _atlas: Arc::downgrade(&self.atlas),
                original: self.ui.painter().layout_job(job),
                centered_x: OnceLock::new(),
                scaled: Mutex::new([None, None]),
            }
        });
        let galley = line.scaled(1. - distance * 0.2, self.frame);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NumberPicker;
    use egui::{CentralPanel, Context, Shape};
    use std::cell::Cell;

    #[test]
    fn decimal_borrows_the_stack_buffer_for_the_entire_picker_range() {
        let mut buffer = [0; 11];
        for n in [i32::MIN, -100, -1, 0, 7, 10, 123456789, i32::MAX] {
            let start = buffer.as_ptr();
            let label = decimal(n, &mut buffer);
            assert_eq!(label.as_ptr(), start);
            assert_eq!(label, n.to_string());
        }
    }

    #[test]
    fn repeated_rows_keep_both_scales_but_always_invoke_live_formatters() {
        let ctx = Context::default();
        let calls = Cell::new(0);
        let draw = |prefix: &str| {
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    calls.set(0);
                    let mut value = 1;
                    ui.add(
                        NumberPicker::new(&mut value, 1..=3)
                            .width(128.)
                            .wrap_around(true)
                            .label(|n| {
                                calls.set(calls.get() + 1);
                                format!("{prefix}{n}")
                            }),
                    );
                });
            });
            assert_eq!(calls.get(), 5);
            out.shapes
                .into_iter()
                .filter_map(|item| match item.shape {
                    Shape::Text(text) => Some(text.galley),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let first = draw("");
        let again = draw("");
        assert_eq!(first.len(), 5);
        assert_eq!(again.len(), 5);
        assert_eq!(first[0].text(), first[3].text());
        assert_ne!(first[0].rect, first[3].rect);
        assert!(first.iter().zip(&again).all(|(a, b)| Arc::ptr_eq(a, b)));
        let old = Arc::downgrade(&first[0]);
        drop((first, again));
        let changed = draw("Day ");
        assert_eq!(changed[0].text(), "Day 2");
        assert!(old.upgrade().is_none());
    }

    #[test]
    fn a_third_scale_replaces_the_older_one_and_motion_retains_only_one() {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let line = Line {
                    _atlas: Weak::new(),
                    original: ui.painter().layout_no_wrap(
                        "9".into(),
                        egui::FontId::default(),
                        Color32::WHITE,
                    ),
                    centered_x: OnceLock::new(),
                    scaled: Mutex::new([None, None]),
                };
                assert!(Arc::ptr_eq(&line.original, &line.scaled(1., 0)));
                let a = Arc::downgrade(&line.scaled(0.84, 0));
                let b = Arc::downgrade(&line.scaled(0.92, 0));
                assert!(Arc::ptr_eq(&a.upgrade().unwrap(), &line.scaled(0.84, 0)));
                let near = f32::from_bits(0.84f32.to_bits() + 1);
                let c = Arc::downgrade(&line.scaled(near, 0));
                assert!(b.upgrade().is_none());
                assert!(Arc::ptr_eq(&a.upgrade().unwrap(), &line.scaled(0.84, 1)));
                assert!(Arc::ptr_eq(&c.upgrade().unwrap(), &line.scaled(near, 1)));
                let moving = Arc::downgrade(&line.scaled(0.87, 2));
                let next = line.scaled(0.88, 3);
                assert!(moving.upgrade().is_none());
                assert!(a.upgrade().is_none() && c.upgrade().is_none());
                assert!(Arc::ptr_eq(&next, &line.scaled(0.88, 4)));
            });
        });
    }
}
