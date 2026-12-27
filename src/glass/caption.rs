// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Single-line navigation masks. egui's atlas rounds each glyph advance to
//! an integer pixel. At footnote size this can move the last letter of a
//! short word by several pixels. Accumulate advances in font units and
//! rasterize just once at the physical scale of the destination viewport.

use ab_glyph::{Font, FontRef, point};
use egui::{
    Color32, ColorImage, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions,
    epaint::text::{FontData, Galley},
    pos2,
};
use std::sync::{Arc, Weak};

const CACHE_SIZE: usize = 32;
const CACHE_BYTES: usize = 2 * 1024 * 1024;
// MiSans 4.003 OS/2 sCapHeight is 748 units for a 1000-unit em.
const CAP_HEIGHT_EM: f32 = 0.748;
const INK_INSET_PX: f32 = 0.5;

#[derive(Clone)]
struct Mask {
    face: Weak<FontData>,
    label: String,
    em: f32,
    half: bool,
    texture: TextureHandle,
    offset: egui::Vec2,
}

fn rasterize(
    face: &FontData,
    label: &str,
    em: f32,
    half: bool,
) -> Option<(ColorImage, egui::Vec2)> {
    let font = FontRef::try_from_slice_and_index(&face.font, face.index).ok()?;
    let units = font.units_per_em()?;
    // Optical compensation for static MiSans Medium at small sizes. Keep
    // advance measurement independent from the ink's antialiased boundary.
    let tracking = -0.03 * em;
    let ink = em - INK_INSET_PX;
    let scale = font.height_unscaled() * ink / units;
    let mut glyphs = Vec::with_capacity(label.len());
    let mut width = 0.;
    for ch in label.chars() {
        let id = font.glyph_id(ch);
        if id.0 == 0 {
            return None;
        }
        glyphs.push((id, ch, width));
        // Center the run of tracked cells, including the terminal bearing.
        width += font.h_advance_unscaled(id) * em / units + tracking;
    }

    let mut outlines = Vec::with_capacity(glyphs.len());
    let mut bounds = Rect::NOTHING;
    let origin = if half { 0.5 } else { 0. } - width * 0.5;
    for (id, ch, advance) in glyphs {
        if ch == ' ' {
            continue;
        }
        let x = ((origin + advance) * 4.).round() * 0.25;
        let outline = font.outline_glyph(id.with_scale_and_position(scale, point(x, 0.5)))?;
        let bb = outline.px_bounds();
        bounds = bounds.union(Rect::from_min_max(
            pos2(bb.min.x, bb.min.y),
            pos2(bb.max.x, bb.max.y),
        ));
        outlines.push(outline);
    }

    if !bounds.is_positive() || bounds.width() > 2048. || bounds.height() > 256. {
        return None;
    }
    let size = [bounds.width() as usize, bounds.height() as usize];
    let mut image = ColorImage::filled(size, Color32::TRANSPARENT);
    for outline in outlines {
        let bb = outline.px_bounds();
        let left = (bb.min.x - bounds.left()) as usize;
        let top = (bb.min.y - bounds.top()) as usize;
        outline.draw(|x, y, coverage| {
            let pixel = &mut image[(left + x as usize, top + y as usize)];
            let a = pixel.a() as f32;
            *pixel =
                Color32::from_white_alpha((a + (255. - a) * coverage.clamp(0., 1.)).round() as u8);
        });
    }
    Some((image, bounds.min.to_vec2()))
}

/// Fall back to the ordinary galley whenever the label needs line breaking,
/// ellipsis, a different face or script-specific shaping.
pub(super) fn paint(
    painter: &Painter,
    galley: &Galley,
    column_center: Pos2,
    size: f32,
    color: Color32,
) -> bool {
    let label = galley.text();
    if galley.elided
        || galley.rows.len() != 1
        || label.is_empty()
        || label.len() > 64
        || !label.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
    {
        return false;
    }
    let ctx = painter.ctx();
    let density = painter.pixels_per_point();
    let em = size * density;
    if !(10.0..=128.0).contains(&em) {
        return false;
    }
    let Some(face) = ctx.fonts(|fonts| {
        let locked = fonts.lock();
        let defs = locked.fonts.definitions();
        let name = defs
            .families
            .get(&crate::typography::navigation_family())?
            .first()?;
        defs.font_data.get(name).cloned()
    }) else {
        return false;
    };
    // Half-pixel columns and whole-pixel columns use different glyph phases.
    // Integer translations, tint animation and theme changes reuse the mask.
    let cx = (column_center.x * density * 2.).round() * 0.5;
    let half = cx.fract() != 0.;
    let id = Id::new("miuix::glass::navigation_masks");
    let max_side = ctx.input(|i| i.max_texture_side);
    let fits = |[w, h]: [usize; 2], offset: egui::Vec2| {
        // Allow the outermost pixel touched by anti-aliasing on each side.
        let left = cx.floor() + offset.x - column_center.x * density;
        let radius = 0.5 * galley.job.wrap.max_width * density;
        w.max(h) <= max_side && left >= (-radius).floor() && left + w as f32 <= radius.ceil()
    };
    let cached = ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<Vec<Mask>>(id);
        let index = cache.iter().position(|m| {
            m.em == em
                && m.half == half
                && m.label == label
                && std::ptr::eq(m.face.as_ptr(), Arc::as_ptr(&face))
        })?;
        cache[..=index].rotate_right(1);
        Some((cache[0].texture.clone(), cache[0].offset))
    });
    let (texture, offset) = if let Some((texture, offset)) = cached {
        if !fits(texture.size(), offset) {
            return false;
        }
        (texture, offset)
    } else {
        let Some((pixels, offset)) = rasterize(&face, label, em, half) else {
            return false;
        };
        if !fits(pixels.size, offset) {
            return false;
        }
        let texture = ctx.load_texture("miuix::glass::caption", pixels, TextureOptions::LINEAR);
        ctx.data_mut(|d| {
            let cache = d.get_temp_mut_or_default::<Vec<Mask>>(id);
            cache.insert(
                0,
                Mask {
                    face: Arc::downgrade(&face),
                    label: label.into(),
                    em,
                    half,
                    texture: texture.clone(),
                    offset,
                },
            );
            let mut remaining = CACHE_BYTES;
            let keep = cache
                .iter()
                .take(CACHE_SIZE)
                .take_while(|m| {
                    let Some(rest) = remaining.checked_sub(m.texture.byte_size()) else {
                        return false;
                    };
                    remaining = rest;
                    true
                })
                .count();
            cache.truncate(keep);
        });
        (texture, offset)
    };
    let cap_height = (em - INK_INSET_PX) * CAP_HEIGHT_EM;
    let baseline = (column_center.y * density + cap_height * 0.5).floor();
    let rect = Rect::from_min_size(
        (pos2(cx.floor(), baseline) + offset) / density,
        texture.size_vec2() / density,
    );
    painter.image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        color,
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, FontDefinitions, FontFamily, FontId, RawInput, Shape, TextureId};

    fn context() -> Context {
        let ctx = Context::default();
        let mut fonts = FontDefinitions::default();
        // Exercise the renderer without installing or distributing MiSans.
        fonts.families.insert(
            crate::typography::navigation_family(),
            fonts.families[&FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        ctx
    }

    fn frame(ctx: &Context, labels: &[&str], center_x: f32, density: f32) -> Vec<TextureId> {
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(density);
        let output = ctx.run(input, |ctx| {
            let painter = ctx.debug_painter();
            for (i, &label) in labels.iter().enumerate() {
                let galley =
                    painter.layout_no_wrap(label.into(), FontId::proportional(11.), Color32::WHITE);
                let tint = if i % 2 == 0 {
                    Color32::WHITE
                } else {
                    Color32::BLACK
                };
                paint(&painter, &galley, pos2(center_x, 30.), 11., tint);
            }
        });
        output
            .shapes
            .into_iter()
            .filter_map(|shape| {
                let Shape::Mesh(mesh) = shape.shape else {
                    return None;
                };
                for vertex in &mesh.vertices {
                    let px = vertex.pos * density;
                    assert!((px.x - px.x.round()).abs() < 0.001);
                    assert!((px.y - px.y.round()).abs() < 0.001);
                }
                Some(mesh.texture_id)
            })
            .collect()
    }

    #[test]
    fn cached_ink_respects_current_slot_and_texture_limits() {
        let ctx = context();
        let _ = ctx.run(Default::default(), |ctx| {
            let painter = ctx.debug_painter();
            for label in ["TextStyle", "AVAV"] {
                let mut galley =
                    painter.layout_no_wrap(label.into(), FontId::proportional(11.), Color32::WHITE);
                let center = pos2(47.5, 35.);
                let draw = |g: &Galley| paint(&painter, g, center, 11., Color32::WHITE);
                assert!(draw(&galley));
                let limit = ctx.input(|i| i.max_texture_side);
                ctx.input_mut(|i| i.max_texture_side = 8);
                assert!(!draw(&galley), "smaller texture limit: {label}");
                ctx.input_mut(|i| i.max_texture_side = limit);
                Arc::make_mut(&mut Arc::make_mut(&mut galley).job)
                    .wrap
                    .max_width = 12.;
                assert!(!draw(&galley), "narrow slot: {label}");
            }
        });
    }

    #[test]
    fn half_pixel_phase_moves_coverage_without_changing_stem_weight() {
        let fonts = FontDefinitions::default();
        let face = &fonts.font_data[&fonts.families[&FontFamily::Proportional][0]];
        let coverage = |half| {
            let (image, offset) = rasterize(face, "Home", 19.25, half).unwrap();
            let mut total = 0.;
            let mut centroid = 0.;
            for (i, pixel) in image.pixels.iter().enumerate() {
                let x = offset.x + (i % image.width()) as f32 + 0.5;
                let alpha = pixel.a() as f32;
                total += alpha;
                centroid += alpha * x;
            }
            (total, centroid / total)
        };
        let (a, x) = coverage(false);
        let (b, y) = coverage(true);
        assert!(a > 255. * 50.);
        assert!((a / b - 1.).abs() < 0.01, "{a} {b}");
        assert!((y - x - 0.5).abs() < 0.05, "{x} {y}");
    }

    #[test]
    fn mask_keeps_fractional_positions_and_reuses_a_tint_independent_texture() {
        let ctx = context();
        let ids = frame(&ctx, &["TextStyle", "TextStyle"], 140. / 1.75, 1.75);
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], ids[1]);
        assert_eq!(frame(&ctx, &["TextStyle"], 90. / 1.75, 1.75), [ids[0]]);
        assert_ne!(frame(&ctx, &["TextStyle"], 90.5 / 1.75, 1.75), [ids[0]]);
        assert_ne!(frame(&ctx, &["TextStyle"], 90., 2.), [ids[0]]);
    }

    #[test]
    fn multiline_mixed_script_and_unregistered_faces_keep_the_galley() {
        assert!(frame(&Context::default(), &["Home"], 40., 1.).is_empty());
        let ctx = context();
        assert!(
            frame(
                &ctx,
                &["two\nlines", "颜色", "A\tB", "  ", "a\u{301}"],
                40.,
                1.
            )
            .is_empty()
        );
        assert_eq!(frame(&ctx, &["One line"], 40., 1.).len(), 1);
    }

    #[test]
    fn large_labels_evict_by_bytes_before_reaching_the_entry_limit() {
        let ctx = context();
        let _ = ctx.run(Default::default(), |ctx| {
            let painter = ctx.debug_painter();
            for i in 0..10 {
                let label = format!("A long large label {i}");
                let galley =
                    painter.layout_no_wrap(label, FontId::proportional(11.), Color32::WHITE);
                assert!(paint(
                    &painter,
                    &galley,
                    pos2(700., 120.),
                    120.,
                    Color32::WHITE
                ));
            }
        });
        ctx.data_mut(|d| {
            let cache =
                d.get_temp_mut_or_default::<Vec<Mask>>(Id::new("miuix::glass::navigation_masks"));
            assert!(cache.len() < 10);
            assert_eq!(cache[0].label, "A long large label 9");
            assert!(cache.iter().map(|m| m.texture.byte_size()).sum::<usize>() <= CACHE_BYTES);
        });
    }

    #[test]
    fn resizing_and_replacing_labels_cannot_grow_the_cache_unboundedly() {
        let ctx = context();
        let first = frame(&ctx, &["original"], 64., 1.);
        for index in 0..CACHE_SIZE {
            frame(
                &ctx,
                &[&format!("tab {index}")],
                64.,
                1. + index as f32 / 64.,
            );
        }
        assert_ne!(frame(&ctx, &["original"], 64., 1.), first);
        let size = ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Vec<Mask>>(Id::new("miuix::glass::navigation_masks"))
                .len()
        });
        assert_eq!(size, CACHE_SIZE);
    }
}
