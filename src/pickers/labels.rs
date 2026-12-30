// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the graphics layers in basic/NumberPicker.kt (Apache-2.0).

use crate::typography::{TextStyle, mask, paint_centered_galley, uses_platform_metrics};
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
type Slot<T = Line> = Arc<OnceLock<T>>;

#[derive(Default)]
struct Lines;

impl<T> ComputerMut<Id, Slot<T>> for Lines {
    fn compute(&mut self, _: Id) -> Slot<T> {
        Slot::<T>::default()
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
    fn scaled(&self, ctx: &egui::Context, key: Id, scale: f32, frame: u64) -> Arc<Galley> {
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
        let build = || {
            let mut shape = TextShape::new(Pos2::ZERO, self.original.clone(), Color32::PLACEHOLDER);
            shape.transform(TSTransform::new(Vec2::ZERO, scale));
            shape.galley
        };
        // A short wrapped range can repeat a label at three or more
        // different scales in one frame. Keep both in-use slots and let
        // the presentation cache expire extra scales as rows disappear.
        if last.as_ref().is_some_and(|s| s.frame == frame)
            && other.as_ref().is_some_and(|s| s.frame == frame)
        {
            drop(slots);
            let slot = crate::presented::get::<Slot<Arc<Galley>>, Lines, _>(
                ctx,
                key.with(scale.to_bits()),
            );
            return slot.get_or_init(build).clone();
        }
        let galley = build();
        if last.as_ref().is_some_and(|s| s.frame == frame) {
            *other = last.take();
        }
        *last = Some(Scaled {
            scale,
            frame,
            galley: galley.clone(),
        });
        galley
    }
}

// Painting and optional mouse selection must use the same row boundaries.
// Compose places and measures the wheel in device pixels. Odd dimensions
// retain a half pixel, and the pitch and scroll offset remain fractional.
pub(super) fn wheel_center(rect: egui::Rect, density: Option<f32>) -> Pos2 {
    let mut center = rect.center();
    if let Some(density) = density {
        // A tiny error from egui's UI grid can push a scaled glyph
        // across a quarter-pixel boundary.
        let origin = (rect.min * density).round();
        let size = (rect.size() * density).round();
        center = (origin + size * 0.5) / density;
    }
    center
}

pub(super) struct Rows<'a> {
    ui: &'a Ui,
    key: Id,
    frame: u64,
    atlas: Arc<Atlas>,
    platform: bool,
    style: TextStyle,
    color: Color32,
    width: f32,
}

impl<'a> Rows<'a> {
    pub(super) fn new(ui: &'a Ui, style: TextStyle, color: Color32, width: f32) -> Self {
        let atlas = ui.fonts(|fonts| fonts.texture_atlas());
        let platform = uses_platform_metrics(ui);
        let key = Id::new((
            Arc::as_ptr(&atlas) as usize,
            platform,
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
            platform,
            style,
            color,
            width,
        }
    }

    pub(super) fn wheel_center(&self, rect: egui::Rect) -> Pos2 {
        wheel_center(rect, self.platform.then(|| self.ui.pixels_per_point()))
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
        // Box aligns the measured, unscaled Text to whole pixels. The
        // graphics layer then scales about that same center, even if an
        // odd pixel of slack places it half a pixel off the wheel axis.
        let scale = 1. - distance * 0.2;
        let mut anchor = center;
        if self.platform
            && let Some(offset) = *line.centered_x.get_or_init(|| {
                // Truncated Text occupies the full column. The atlas centers
                // the visible prefix and ellipsis within that same box.
                if line.original.elided {
                    return Some(0.);
                }
                let advance = self
                    .style
                    .single_line_width(self.ui, line.original.text())?;
                let density = self.ui.pixels_per_point();
                let spare = (self.width * density).round() - (advance * density).round();
                let inset = spare.max(0.) * 0.5;
                Some((inset.round() - inset) / density)
            })
        {
            anchor.x += offset;
            if distance == 0. && !line.original.elided {
                // An atlas uses the shaped anchor. In egui's fallback the
                // rounded row origin can put the galley center off zero.
                // Resolve both paths about the same pivot as moving rows.
                paint_centered_galley(painter, anchor, line.original.clone(), color);
                return;
            }
            // Rasterize after scaling when the desktop face supports it.
            // The original layout owns the pivot, clipping and label text.
            if mask::paint_scaled_line(painter, anchor, &line.original, scale, color)
                || mask::scaled_label(painter, anchor, &line.original, scale, color)
            {
                return;
            }
        }
        // Preserve egui layout and the row tint when a mask is unavailable.
        let galley = line.scaled(self.ui.ctx(), key, scale, self.frame);
        let origin = anchor - galley.rect.center().to_vec2();
        painter.add(egui::Shape::galley_with_override_text_color(
            origin, galley, color,
        ));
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
    fn wheel_center_preserves_device_pixel_parity_before_scroll() {
        use egui::emath::GuiRounding;
        let density = 1.75;
        for platform in [false, true] {
            let ctx = crate::typography::test_metrics_context(platform);
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let rows = Rows::new(ui, TextStyle::new(32.), Color32::WHITE, 128.);
                    for (left, width, height) in [(42., 300., 368.), (377., 301., 367.)] {
                        let origin = egui::pos2(left, 228.);
                        let size = egui::vec2(width, height);
                        let rect =
                            egui::Rect::from_min_size(origin / density, size / density).round_ui();
                        let center = rows.wheel_center(rect);
                        if platform {
                            let expected = origin + size * 0.5;
                            assert!(center.distance(expected / density) * density < 0.001);
                        } else {
                            assert_eq!(center, rect.center());
                        }
                    }
                });
            });
        }
    }

    #[test]
    fn neighboring_rows_scale_about_the_original_measured_box() {
        use crate::typography::test_metrics_context;
        let ctx = test_metrics_context(true);
        let style = TextStyle::new(32.).semibold();
        for (density, spare) in [(1., 101.), (1.75, 101.), (1.75, 100.)] {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut expected_x = 0.;
            let mut height = 0.;
            let ink = Color32::from_rgba_unmultiplied(51, 72, 94, 122);
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let width = style.single_line_width(ui, "15").unwrap();
                    let column = width + spare / density;
                    let axis = 24. + column * 0.5;
                    expected_x = 24. + (spare * 0.5).round() / density + width * 0.5;
                    let rows = Rows::new(ui, style, Color32::WHITE, column);
                    let mut job = style.layout_job(ui, "15", Color32::WHITE, column);
                    job.halign = Align::Center;
                    height = ui.painter().layout_job(job).rect.height();
                    for (y, distance) in [(48.25, 0.4), (137.75, 0.8)] {
                        rows.paint(ui.painter(), 15, None, egui::pos2(axis, y), distance, ink);
                    }
                });
            });
            // The registered fallback face exposes the galley without a GPU.
            let labels = out
                .shapes
                .iter()
                .filter_map(|entry| {
                    if let Shape::Text(t) = &entry.shape {
                        Some(t)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(labels.len(), 2);
            for (label, (y, scale)) in labels.iter().zip([(48.25, 0.92), (137.75, 0.84)]) {
                let pivot = label.pos + label.galley.rect.center().to_vec2();
                assert!((pivot.x - expected_x).abs() * density < 0.01);
                assert!((pivot.y - y).abs() * density < 0.01);
                assert!((label.galley.rect.height() - height * scale).abs() < 0.01);
                assert_eq!(label.override_text_color, Some(ink));
            }
        }
    }

    #[test]
    fn fallback_digits_keep_the_same_pivot_when_the_row_reaches_the_center() {
        // Only the normal family is registered. Both requested weights use
        // this fallback, which supplies advances but no MiSans glyph mask.
        let ctx = crate::typography::test_metrics_context(true);
        let density = 1.75;
        let column = 252. / density;
        let mut nonzero_center = false;
        for (caption, style) in [
            ("1", TextStyle::new(32.).semibold()),
            ("16", TextStyle::new(32.).semibold()),
            ("108", TextStyle::new(28.).bold()),
            ("١٦", TextStyle::new(28.).bold()),
        ] {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut expected = 0.;
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let axis = 24. + column * 0.5;
                    expected = style.single_line_width(ui, caption).map_or(axis, |width| {
                        let slack = ((column - width) * density).round();
                        24. + (slack * 0.5).round() / density + width * 0.5
                    });
                    let rows = Rows::new(ui, style, Color32::WHITE, column);
                    for (y, distance) in [(48., 0.4), (96., 0.)] {
                        rows.paint(
                            ui.painter(),
                            16,
                            Some(caption),
                            egui::pos2(axis, y),
                            distance,
                            Color32::WHITE,
                        );
                    }
                });
            });
            let mut count = 0;
            for item in out.shapes {
                if let Shape::Text(text) = item.shape {
                    assert_eq!(text.galley.text(), caption);
                    let local = text.galley.rect.center().x;
                    nonzero_center |= local.abs() * density > 0.01;
                    assert!((text.pos.x + local - expected).abs() * density < 0.01);
                    count += 1;
                }
            }
            assert_eq!(count, 2);
        }
        assert!(nonzero_center, "test needs a pixel-rounded fallback row");
    }

    #[test]
    fn clipped_fallback_labels_keep_their_row_center_and_tint() {
        let ink = Color32::from_rgb(106, 118, 130);
        for platform in [false, true] {
            let ctx = crate::typography::test_metrics_context(platform);
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let rows = Rows::new(ui, TextStyle::new(32.), Color32::WHITE, 84.);
                    for (y, distance) in [(48., 0.), (96., 0.6)] {
                        rows.paint(
                            ui.painter(),
                            9,
                            Some("September"),
                            egui::pos2(100., y),
                            distance,
                            ink,
                        );
                    }
                });
            });
            let mut seen = 0;
            for entry in &out.shapes {
                if let Shape::Text(t) = &entry.shape {
                    assert!(t.galley.elided);
                    assert_eq!(t.galley.text(), "September");
                    assert_eq!(t.override_text_color, Some(ink));
                    let center = t.pos + t.galley.rect.center().to_vec2();
                    assert!((center - egui::pos2(100., [48., 96.][seen])).length() < 0.01);
                    seen += 1;
                }
            }
            assert_eq!(seen, 2);
        }
    }

    #[cfg(windows)]
    fn misans_context() -> Option<Context> {
        use crate::typography::{FontWeight, set_platform_metrics};
        let bytes = std::fs::read("C:/Windows/Fonts/MiSans-Semibold.ttf").ok()?;
        let ctx = Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("test".into(), egui::FontData::from_owned(bytes).into());
        for weight in [FontWeight::Normal, FontWeight::Semibold] {
            fonts.families.insert(weight.family(), vec!["test".into()]);
        }
        ctx.set_fonts(fonts);
        set_platform_metrics(&ctx, true);
        Some(ctx)
    }

    #[cfg(windows)]
    #[test]
    fn moving_digits_use_native_masks_at_the_scaled_size_and_original_pivot() {
        use crate::typography::MeshLabels;

        // Compare nonempty texels at their device coordinates. A whole
        // label texture and a set of atlas tiles can represent the same ink.
        fn pixels(out: &egui::FullOutput, mesh: &egui::Mesh, density: f32) -> Vec<(i32, i32, u8)> {
            let egui::ImageData::Color(image) = out
                .textures_delta
                .set
                .iter()
                .rev()
                .find_map(|(id, delta)| {
                    (*id == mesh.texture_id && delta.pos.is_none()).then_some(&delta.image)
                })
                .expect("initial mask upload");
            let integer = |v: f32| {
                assert!(
                    (v - v.round()).abs() < 0.001,
                    "fractional mask coordinate {v}"
                );
                v.round() as i32
            };
            let mut ink = Vec::new();
            for quad in mesh.vertices.as_chunks::<4>().0 {
                let start = quad[0];
                let end = quad[3];
                let size = (end.pos - start.pos) * density;
                let x = integer(start.pos.x * density);
                let y = integer(start.pos.y * density);
                let u = integer(start.uv.x * image.width() as f32);
                let v = integer(start.uv.y * image.height() as f32);
                let w = integer(end.uv.x * image.width() as f32) - u;
                let h = integer(end.uv.y * image.height() as f32) - v;
                assert_eq!((integer(size.x), integer(size.y)), (w, h));
                for row in 0..h {
                    for col in 0..w {
                        let alpha = image[((u + col) as usize, (v + row) as usize)].a();
                        if alpha != 0 {
                            ink.push((x + col, y + row, alpha));
                        }
                    }
                }
            }
            assert!(!ink.is_empty());
            ink.sort_unstable();
            ink
        }

        let Some(ctx) = misans_context() else { return };
        let density = 1.75;
        let tint = Color32::from_black_alpha(173);
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(density);
        let (out, labels) = MeshLabels::capture(|| {
            ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let style = TextStyle::new(32.).semibold();
                    let width = style.single_line_width(ui, "15").unwrap() + 101. / density;
                    let rows = Rows::new(ui, style, Color32::WHITE, width);
                    let layout = |size, color| {
                        let mut job = TextStyle::new(size)
                            .semibold()
                            .layout_job(ui, "15", color, width);
                        job.halign = Align::Center;
                        ui.painter().layout_job(job)
                    };
                    let baseline = |g: &Galley| g.rows[0].pos.y + g.rows[0].glyphs[0].pos.y;
                    let original = layout(32., Color32::WHITE);
                    let ascent = (baseline(&original) * density).round();
                    let half = (original.rect.height() * density).round() * 0.5;
                    // Use integer and half-pixel centers, including a
                    // near-center scale where the first digit changes phase.
                    for (x, y, size) in [
                        (191.5, 100.25, 28.),
                        (192., 200.75, 30.),
                        (191.5, 300.25, 31.5),
                    ] {
                        let scale = size / 32.;
                        let distance = (1. - scale) / 0.2;
                        let center = egui::pos2(x / density, y / density);
                        rows.paint(ui.painter(), 15, None, center, distance, tint);

                        // Native text on the scaled source baseline, centered
                        // after giving the left inset the odd spare pixel.
                        let target = layout(size, tint);
                        let target_y = (y + (ascent - half) * scale).round();
                        let at = egui::pos2(
                            (x + 0.5) / density,
                            target_y / density - baseline(&target) + target.rect.center().y,
                        );
                        paint_centered_galley(ui.painter(), at, target, tint);
                    }
                });
            })
        });
        let mut lines = Vec::new();
        for entry in &out.shapes {
            if let Shape::Mesh(mesh) = &entry.shape
                && let Some(line) = labels.get(mesh)
            {
                assert_eq!(line.text(), "15");
                assert!(mesh.vertices.iter().all(|v| v.color == tint));
                lines.push((
                    line.job.sections[0].format.font_id.size,
                    pixels(&out, mesh, density),
                ));
            }
        }
        assert_eq!(lines.len(), 6);
        for pair in lines.as_chunks::<2>().0 {
            assert_eq!(pair[0].0, 32.);
            let (moving, native) = (&pair[0].1, &pair[1].1);
            assert_eq!(moving.len(), native.len());
            for (actual, expected) in moving.iter().zip(native) {
                assert_eq!(actual, expected);
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn moving_labels_keep_fallback_runs_intact_when_the_primary_face_changes() {
        use crate::typography::{FontWeight, MeshLabels, font_has_glyph, set_platform_metrics};
        let load = || {
            std::fs::read("C:/Windows/Fonts/MiSans-Semibold.ttf")
                .ok()
                .map(egui::FontData::from_owned)
        };
        let Some(primary) = load() else { return };
        let ctx = Context::default();
        set_platform_metrics(&ctx, true);
        let install = |first: Arc<egui::FontData>| {
            // Keep the family and registered name fixed across replacements.
            let mut defs = egui::FontDefinitions::default();
            defs.font_data.insert("picker".into(), first);
            let mut stack = vec!["picker".into()];
            if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/arial.ttf") {
                defs.font_data
                    .insert("secondary".into(), egui::FontData::from_owned(bytes).into());
                stack.push("secondary".into());
            }
            defs.families
                .insert(FontWeight::Normal.family(), stack.clone());
            defs.families.insert(FontWeight::Semibold.family(), stack);
            ctx.set_fonts(defs);
        };
        let draw = |caption: &str| {
            let (out, labels) = MeshLabels::capture(|| {
                ctx.run(Default::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let rows =
                            Rows::new(ui, TextStyle::new(32.).semibold(), Color32::WHITE, 240.);
                        rows.paint(
                            ui.painter(),
                            12,
                            Some(caption),
                            egui::pos2(160., 80.),
                            0.4,
                            Color32::WHITE,
                        );
                    });
                })
            });
            let mut rendered = out.shapes.iter().filter_map(|entry| match &entry.shape {
                Shape::Mesh(mesh) => {
                    assert_eq!(labels.get(mesh)?.text(), caption);
                    assert_eq!(mesh.vertices.len(), 4);
                    Some(Some(mesh.texture_id))
                }
                Shape::Text(t) => {
                    assert_eq!(t.galley.text(), caption);
                    Some(None)
                }
                _ => None,
            });
            let result = rendered.next().expect("one complete picker label");
            assert!(
                rendered.next().is_none(),
                "a fallback row must not paint a prefix"
            );
            result
        };

        let missing = ["١٢", "۱۲", "אב", "1ع2", "1\u{10ffff}2"]
            .map(|text| (text, text.chars().any(|ch| !font_has_glyph(&primary, ch))));
        install(Arc::new(primary));
        let latin = draw("12").unwrap();
        let first = draw("１２").expect("fullwidth digits supported by MiSans");
        assert_eq!(draw("１２"), Some(first));
        for (text, absent) in missing {
            if absent {
                assert_eq!(draw(text), None, "{text:?}");
            }
        }
        assert_eq!(draw("１２"), Some(first));

        // Same caption and em. Neither an incompatible replacement nor a
        // fresh allocation of the old face may use its cached texture.
        install(egui::FontDefinitions::default().font_data["Hack"].clone());
        assert_eq!(draw("12"), None);
        assert_eq!(draw("１２"), None);
        install(Arc::new(load().unwrap()));
        assert_ne!(draw("12").unwrap(), latin);
        let next = draw("１２").unwrap();
        assert_ne!(next, first);
        assert_eq!(draw("１２"), Some(next));
    }

    #[cfg(windows)]
    #[test]
    fn clipped_misans_labels_use_the_same_mask_before_and_during_motion() {
        use crate::typography::MeshLabels;
        let Some(ctx) = misans_context() else { return };
        let (out, labels) = MeshLabels::capture(|| {
            ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let rows = Rows::new(ui, TextStyle::new(32.).semibold(), Color32::WHITE, 84.);
                    for (y, distance) in [(48., 0.), (96., 0.6)] {
                        rows.paint(
                            ui.painter(),
                            11,
                            Some("闰十一月"),
                            egui::pos2(100., y),
                            distance,
                            Color32::WHITE,
                        );
                    }
                });
            })
        });
        let mut widths = Vec::new();
        for entry in &out.shapes {
            if let Shape::Mesh(mesh) = &entry.shape
                && let Some(line) = labels.get(mesh)
            {
                assert!(line.elided);
                assert_eq!(line.text(), "闰十一月");
                assert_eq!(line.rows.len(), 1);
                assert_eq!(line.rows[0].glyphs.last().unwrap().chr, '…');
                widths.push(mesh.calc_bounds().width());
            }
        }
        assert_eq!(widths.len(), 2);
        assert!((widths[1] - widths[0] * 0.88).abs() < 0.01);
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
    fn a_short_wrapped_range_reuses_every_visible_scale_without_a_gpu() {
        let ctx = Context::default();
        let draw = || {
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut value = 7;
                    ui.add(
                        NumberPicker::new(&mut value, 7..=7)
                            .visible_item_count(9)
                            .wrap_around(true),
                    );
                });
            });
            out.shapes
                .into_iter()
                .filter_map(|item| match item.shape {
                    Shape::Text(t) => Some(t.galley),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let first = draw();
        let again = draw();
        assert_eq!(first.len(), 9);
        assert_eq!(again.len(), first.len());
        for i in 0..4 {
            assert!(Arc::ptr_eq(&first[i], &first[8 - i]));
            assert!(Arc::ptr_eq(&first[i], &again[i]));
        }
        let extra = Arc::downgrade(&first[2]);
        drop((first, again));
        let _ = ctx.run(Default::default(), |_| {});
        assert!(extra.upgrade().is_none());
    }

    #[test]
    fn two_inline_scales_survive_extra_rows_and_motion_retains_only_one() {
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
                let scaled = |scale, frame| line.scaled(ctx, Id::new("test"), scale, frame);
                assert!(Arc::ptr_eq(&line.original, &scaled(1., 0)));
                let a = Arc::downgrade(&scaled(0.84, 0));
                let b = Arc::downgrade(&scaled(0.92, 0));
                assert!(Arc::ptr_eq(&a.upgrade().unwrap(), &scaled(0.84, 0)));
                let near = f32::from_bits(0.84f32.to_bits() + 1);
                let extra = scaled(near, 0);
                assert!(Arc::ptr_eq(&extra, &scaled(near, 0)));
                assert!(b.upgrade().is_some());
                assert!(Arc::ptr_eq(&a.upgrade().unwrap(), &scaled(0.84, 1)));
                let c = Arc::downgrade(&scaled(near, 1));
                assert!(b.upgrade().is_none());
                let moving = Arc::downgrade(&scaled(0.87, 2));
                let next = scaled(0.88, 3);
                assert!(moving.upgrade().is_none());
                assert!(a.upgrade().is_none() && c.upgrade().is_none());
                assert!(Arc::ptr_eq(&next, &scaled(0.88, 4)));
            });
        });
    }
}
