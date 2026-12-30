// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Single-line heading and navigation masks. egui's atlas rounds each glyph advance to
//! an integer pixel. At footnote size this can move the last letter of a
//! short word by several pixels. Accumulate advances in font units and
//! rasterize just once at the physical scale of the destination viewport.

use ab_glyph::{Font, FontRef, GlyphId, OutlinedGlyph, point};
use egui::{
    Color32, ColorImage, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions,
    emath::TSTransform,
    epaint::text::{FontData, Galley},
    pos2,
};
use std::sync::{Arc, Weak};

pub(super) mod atlas;
mod desktop;
mod picker_slot;
mod synthetic;
pub use synthetic::{synthetic_bold_mask, synthetic_bold_mask_with_phase};

#[cfg(test)]
mod tests;

pub(crate) const CACHE_SIZE: usize = 32;
pub(crate) const CACHE_BYTES: usize = 2 * 1024 * 1024;
const GRACE_PASSES: u8 = 120;
// MiSans 4.003 OS/2 sCapHeight is 748 units for a 1000-unit em.
pub(crate) const CAP_HEIGHT_EM: f32 = 0.748;

#[derive(Clone)]
pub(crate) struct Mask {
    face: Weak<FontData>,
    pub(crate) label: String,
    em: f32,
    half: bool,
    phase: f32,
    ink: Option<u8>,
    pub(crate) texture: TextureHandle,
    size: [usize; 2],
    offset: egui::Vec2,
    idle: u8,
    slot: Option<picker_slot::Use>,
}

// egui temp data has no expiry. Age the masks independently so a visible
// caption doesn't pin the textures of unrelated routes or previous scales.
#[derive(Clone, Default)]
struct ActiveCaches(Vec<Id>);

fn age_masks(ctx: &egui::Context) {
    if ctx.will_discard() {
        return;
    }
    ctx.data_mut(|d| {
        picker_slot::release_spill(d);
        let mut ids = std::mem::take(&mut d.get_temp_mut_or_default::<ActiveCaches>(Id::NULL).0);
        ids.retain(|&id| {
            let masks = d.get_temp_mut_or_default::<Vec<Mask>>(id);
            masks.retain_mut(|mask| {
                mask.idle += 1;
                mask.idle <= GRACE_PASSES
            });
            if masks.is_empty() {
                d.remove::<Vec<Mask>>(id);
                return false;
            }
            true
        });
        d.get_temp_mut_or_default::<ActiveCaches>(Id::NULL).0 = ids;
    });
}

pub(crate) fn coverage(
    outlines: Vec<OutlinedGlyph>,
    bounds: Rect,
) -> Option<(ColorImage, egui::Vec2)> {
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

pub(crate) struct Run<'a> {
    pub face: Arc<FontData>,
    pub label: &'a str,
    pub em: f32,
    pub half: bool,
    pub ink: Option<u8>,
    pub origin: Pos2,
    pub color: Color32,
    pub cache_id: Id,
}

impl Run<'_> {
    pub fn paint(
        self,
        painter: &Painter,
        fits: impl Fn([usize; 2], egui::Vec2) -> bool,
        build: impl FnOnce(&FontData) -> Option<(ColorImage, egui::Vec2)>,
    ) -> bool {
        self.paint_at_phase(painter, 0., None, None, fits, build)
    }

    fn paint_at_phase(
        self,
        painter: &Painter,
        phase: f32,
        layer: Option<TSTransform>,
        slot: Option<picker_slot::Use>,
        fits: impl Fn([usize; 2], egui::Vec2) -> bool,
        build: impl FnOnce(&FontData) -> Option<(ColorImage, egui::Vec2)>,
    ) -> bool {
        if painter.opacity() == 0. || !painter.clip_rect().is_positive() || !painter.is_visible() {
            return true;
        }
        let Self {
            face,
            label,
            em,
            half,
            ink,
            origin,
            color,
            cache_id: id,
        } = self;
        let ctx = painter.ctx();
        let density = painter.pixels_per_point();
        let cached = ctx.data_mut(|d| {
            let cache = d.get_temp_mut_or_default::<Vec<Mask>>(id);
            let index = cache.iter().position(|m| {
                m.em == em
                    && m.slot.map(|s| (s.owner, s.outline_em))
                        == slot.map(|s| (s.owner, s.outline_em))
                    && m.half == half
                    && m.phase == phase
                    && m.ink == ink
                    && m.label == label
                    && std::ptr::eq(m.face.as_ptr(), Arc::as_ptr(&face))
            })?;
            cache[..=index].rotate_right(1);
            // Pin even a hit before another row can request a replacement.
            let mask = &mut cache[0];
            mask.idle = 0;
            mask.slot = slot;
            Some((mask.texture.id(), mask.size, mask.offset))
        });
        let (texture, [w, h], offset) = if let Some((texture, size, offset)) = cached {
            if !fits(size, offset) {
                return false;
            }
            (texture, size, offset)
        } else {
            let Some((pixels, offset)) = build(&face) else {
                return false;
            };
            if !fits(pixels.size, offset) {
                return false;
            }
            let size = pixels.size;
            let texture = if let Some(stamp) = slot {
                stamp.upload(ctx, id, pixels)
            } else {
                ctx.load_texture("miuix::glyph-mask", pixels, TextureOptions::LINEAR)
            };
            let texture_id = texture.id();
            let mut install = false;
            ctx.data_mut(|d| {
                let active = d.get_temp_mut_or_insert_with(Id::NULL, || {
                    install = true;
                    ActiveCaches::default()
                });
                if !active.0.contains(&id) {
                    active.0.push(id);
                }
                let cache = d.get_temp_mut_or_default::<Vec<Mask>>(id);
                cache.insert(
                    0,
                    Mask {
                        face: Arc::downgrade(&face),
                        label: label.into(),
                        em,
                        half,
                        phase,
                        ink,
                        texture,
                        size,
                        offset,
                        idle: 0,
                        slot,
                    },
                );
                let mut remaining = CACHE_BYTES;
                let keep = cache
                    .iter()
                    .take(CACHE_SIZE)
                    .take_while(|m| {
                        let [w, h] = picker_slot::extent(m.size, m.slot);
                        let Some(rest) = remaining.checked_sub(w * h * size_of::<Color32>()) else {
                            return false;
                        };
                        remaining = rest;
                        true
                    })
                    .count();
                if slot.is_some() && cache.len() > keep {
                    let spill = picker_slot::evict(cache, keep);
                    picker_slot::retain_spill(d, spill);
                } else {
                    cache.truncate(keep);
                }
            });
            if install {
                ctx.on_end_pass("miuix::glyph-masks", Arc::new(age_masks));
            }
            (texture_id, size, offset)
        };
        let size = egui::vec2(w as f32, h as f32);
        let rect = Rect::from_min_size((origin + offset) / density, size / density);
        let rect = layer.map_or(rect, |layer| layer.inverse() * rect);
        let uv = picker_slot::uv([w, h], slot);
        painter.image(texture, rect, uv, color);
        true
    }
}

// MiSans large titles. Shape before tracking, so kerning and ligatures adjust
// both the current glyph and the start of every following glyph.
const TRACKING: f32 = -0.022;
const TITLE_INK: f32 = 31. / 32.;

fn shaped_ink(
    face: &FontData,
    label: &str,
    em: f32,
    desktop: bool,
    center: Option<bool>,
    coverage_key: Option<u8>,
    phase: u8,
) -> Option<(ColorImage, egui::Vec2)> {
    let font = FontRef::try_from_slice_and_index(&face.font, face.index).ok()?;
    let units = font.units_per_em()?;
    let shaper = rustybuzz::Face::from_slice(&face.font, face.index)?;
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(label);
    buffer.guess_segment_properties();
    let glyphs = rustybuzz::shape(&shaper, &[], buffer);
    let ink = if desktop { em } else { em * TITLE_INK };
    let scale = font.height_unscaled() * ink / units;
    let tracking = if desktop { 0. } else { TRACKING * em };
    let mut pen = match center {
        Some(half) => {
            let width = glyphs
                .glyph_positions()
                .iter()
                .map(|p| p.x_advance as f32)
                .sum::<f32>()
                * em
                / units;
            (if half { 0.5 } else { 0. }) - 0.5 * width
        }
        // Apply the layer origin before rounding each shaped advance to
        // the quarter-pixel grid. Filtering an integer mask blurs stems.
        None => f32::from(phase) / 8. - 0.5 * tracking,
    };
    let mut outlines = Vec::with_capacity(glyphs.len());
    let mut bounds = Rect::NOTHING;
    let space = font.glyph_id(' ');
    for (info, pos) in glyphs.glyph_infos().iter().zip(glyphs.glyph_positions()) {
        let id = GlyphId(info.glyph_id.try_into().ok()?);
        if id.0 == 0 {
            return None;
        }
        let x = ((pen + pos.x_offset as f32 * em / units) * 4.).round() * 0.25;
        let y = (if desktop { 0. } else { 0.25 }) - pos.y_offset as f32 * em / units;
        pen += pos.x_advance as f32 * em / units + tracking;
        if id == space {
            continue;
        }
        let outline = font.outline_glyph(id.with_scale_and_position(scale, point(x, y)))?;
        let bb = outline.px_bounds();
        bounds = bounds.union(Rect::from_min_max(
            pos2(bb.min.x, bb.min.y),
            pos2(bb.max.x, bb.max.y),
        ));
        outlines.push(outline);
    }
    if let Some(ink) = coverage_key
        && let Some(bitmap) = desktop::rasterize(face, &outlines, bounds, em, ink)
    {
        return Some(bitmap);
    }
    coverage(outlines, bounds)
}

// TextEdit lays out a left-aligned galley even when it positions the box
// against the right edge. Rasterize at the original alignment point, like
// the placeholder. Do not replace selection meshes, scrolling runs, or
// meaningful edge spaces that a static label would trim when aligning.
pub(crate) fn editor_line(
    ui: &egui::Ui,
    first: usize,
    out: &egui::text_edit::TextEditOutput,
    style: super::TextStyle,
    ink: Color32,
    align: egui::Align,
) {
    let text = out.galley.text();
    let rect = out.text_clip_rect;
    if text.is_empty()
        || text.len() > 4096
        || out.cursor_range.is_some_and(|range| !range.is_empty())
        || out.galley.size().x > rect.width()
        || text.trim() != text
        || !super::uses_platform_metrics(ui)
        || super::face_metrics(ui.ctx(), &style.font_id(ui)).is_none_or(|face| !face.subpixel_masks)
    {
        return;
    }
    let command = ui.ctx().graphics(|g| {
        g.get(ui.layer_id())?
            .all_entries()
            .enumerate()
            .skip(first)
            .find_map(|(index, entry)| {
                let egui::Shape::Text(t) = &entry.shape else {
                    return None;
                };
                Arc::ptr_eq(&t.galley, &out.galley)
                    .then_some((egui::layers::ShapeIdx(index), entry.clip_rect))
            })
    });
    let Some((index, clip)) = command else { return };
    let line = super::aligned_label(ui, text, style, ink, rect.width(), false, align);
    if !line.elided {
        let x = if align == egui::Align::Max {
            rect.right()
        } else {
            rect.left()
        };
        let origin = pos2(x, out.galley_pos.y) + style.galley_offset(ui, &line);
        let _ = atlas::paint_at(&ui.painter_at(clip), origin, &line, ink, Some(index), None);
    }
}

fn plain_run(g: &Galley) -> bool {
    let Some(first) = g.job.sections.first() else {
        return false;
    };
    let f = &first.format;
    f.background == Color32::TRANSPARENT
        && f.extra_letter_spacing == 0.
        && !f.italics
        && f.underline.is_empty()
        && f.strikethrough.is_empty()
        && g.job.sections.iter().all(|s| s.format == *f)
}

// The original layout determines the pivot and the baseline for both
// picker paths, even when the wheel has moved a fraction of a pixel.
fn scaled_baseline(center: Pos2, line: &Galley, scale: f32) -> Option<(f32, f32)> {
    let [row] = line.rows.as_slice() else {
        return None;
    };
    let first = row.glyphs.first()?;
    let density = line.pixels_per_point;
    let source = ((row.pos.y + first.pos.y) * density).round();
    // Galley bounds are rounded to egui points. Recover the measured
    // pixel height before scaling around the center of the text box.
    let pivot = (line.rect.height() * density).round() * 0.5;
    Some((
        source,
        (center.y * density + (source - pivot) * scale).round(),
    ))
}

fn scaled_label_layer(center: Pos2, line: &Galley, scale: f32) -> TSTransform {
    let pivot = pos2(center.x, line.rect.center().y);
    let mut layer = TSTransform::new(center.to_vec2() - pivot.to_vec2() * scale, scale);
    if let Some((source, target)) = scaled_baseline(center, line, scale) {
        layer.translation.y = (target - source * scale) / line.pixels_per_point;
    }
    layer
}

/// Rasterize a moving, centered picker row at its final device size. Return
/// false without painting if the caller should keep the original layer.
pub(crate) fn paint_scaled_line(
    painter: &Painter,
    center: Pos2,
    line: &Arc<Galley>,
    scale: f32,
    color: Color32,
) -> bool {
    let ctx = painter.ctx();
    if !cfg!(windows)
        || !(0. < scale && scale < 1.)
        || !center.is_finite()
        || line.job.halign != egui::Align::Center
        || line.job.justify
        || line.elided
        || line.text().len() > 4 * atlas::MAX_SCALED_GLYPHS
        || line.rows.len() != 1
        || line.rows[0].glyphs.len() > atlas::MAX_SCALED_GLYPHS
        || line.pixels_per_point != painter.pixels_per_point()
        || !plain_run(line)
        || !super::platform_enabled(ctx)
    {
        return false;
    }
    let font = &line.job.sections[0].format.font_id;
    let em = font.size * line.pixels_per_point;
    if !(8.0..=96.).contains(&em) || !(8.0..=96.).contains(&(em * scale)) {
        return false;
    }
    let Some(face) = super::face_metrics(ctx, font)
        .filter(|m| m.subpixel_masks)
        .and_then(|m| m.data.upgrade())
    else {
        return false;
    };
    paint_scaled_mask(painter, center, line, scale, color, face)
}

fn paint_scaled_mask(
    painter: &Painter,
    center: Pos2,
    line: &Arc<Galley>,
    scale: f32,
    color: Color32,
    face: Arc<FontData>,
) -> bool {
    let Some((_, baseline)) = scaled_baseline(center, line, scale) else {
        return false;
    };
    let ctx = painter.ctx();
    let max = ctx.input(|i| i.max_texture_side);
    if max < atlas::PAGE {
        return false;
    }
    if color.a() == 0 {
        return true;
    }
    let density = line.pixels_per_point;
    let source_em = line.job.sections[0].format.font_id.size * density;
    // Keep advances and the anchors at the original scale. The desktop
    // reference rasterizes these outlines on a 1/1024 scale grid.
    let em = source_em * scale;
    let outline_em = source_em * ((scale * 1024.).round() / 1024.);
    if !outline_em.is_finite() || outline_em <= 0. {
        return false;
    }
    // Keep the fractional anchor until the final glyph positions are known.
    let center_x = center.x * density;
    if !center_x.is_finite() || !baseline.is_finite() {
        return false;
    }
    let x = center_x.round();
    let phase = center_x - x;
    let ink = desktop::ink(color);
    // One bounded cache of complete masks, independent of the atlas pages
    // holding static text. Translation by whole pixels needs no new texture.
    let run = Run {
        face: face.clone(),
        label: line.text(),
        em,
        half: false,
        ink: Some(ink),
        origin: pos2(x, baseline),
        color,
        cache_id: Id::new("miuix::picker::scaled-lines"),
    };
    let mut painted = false;
    super::MeshLabels::paint_title(painter, line, || {
        painted = run.paint_at_phase(
            painter,
            phase,
            None,
            Some(picker_slot::Use::new(ctx, outline_em)),
            |[w, h], _| w.max(h) <= max,
            |_| atlas::scaled_bitmap(ctx, &face, line, em, outline_em, phase, ink),
        );
    });
    painted
}

/// Reuse the original glyph masks at every scroll position and scale.
pub(crate) fn scaled_label(
    painter: &Painter,
    center: Pos2,
    line: &Arc<Galley>,
    scale: f32,
    color: Color32,
) -> bool {
    debug_assert_eq!(line.job.halign, egui::Align::Center);
    let origin = pos2(center.x, 0.);
    let transform = scaled_label_layer(center, line, scale);
    atlas::paint_at(painter, origin, line, color, None, Some(transform)).is_some()
}

/// Center one unelided desktop label on its measured baseline. Shaping
/// advances stay fractional until the final glyph is rasterized.
pub(crate) fn platform_label(
    painter: &Painter,
    galley: &Galley,
    center_baseline: Pos2,
    color: Color32,
) -> bool {
    platform_line(painter, galley, center_baseline, color, true, 0, None)
}

/// Place a left-aligned run at the edge of its measured layout box. Rounding
/// the box width must not move the glyphs by half of the rounding remainder.
pub(crate) fn platform_title(
    painter: &Painter,
    galley: &Galley,
    left_baseline: Pos2,
    color: Color32,
) -> bool {
    platform_line(painter, galley, left_baseline, color, false, 0, None)
}

/// A 16sp layer scaled to 12sp has an origin on the eighth-pixel grid.
/// Keep the integer part on the quad and share the existing title cache
/// budget across all phases. The offset is physical, even in RTL layouts.
pub(crate) fn platform_layer_title(
    painter: &Painter,
    galley: &Galley,
    mut left_baseline: Pos2,
    color: Color32,
    offset_px: f32,
) -> bool {
    if offset_px == 0. {
        return platform_title(painter, galley, left_baseline, color);
    }
    let eighths = (offset_px * 8.).round() as i32;
    left_baseline.x += eighths.div_euclid(8) as f32 / painter.pixels_per_point();
    platform_line(
        painter,
        galley,
        left_baseline,
        color,
        false,
        eighths.rem_euclid(8) as u8,
        None,
    )
}

/// GlassTransformPopup scales its row layer after layout. Rasterize at
/// the destination size, then record the quad back in local coordinates
/// so replay scales it exactly once, including on a half-pixel anchor.
pub(crate) fn popup_title(
    painter: &Painter,
    galley: &Galley,
    origin: Pos2,
    color: Color32,
    layer: TSTransform,
) -> bool {
    let ctx = painter.ctx();
    if !cfg!(windows) || !super::platform_enabled(ctx) {
        return false;
    }
    let Some(section) = galley.job.sections.first() else {
        return false;
    };
    if !super::face_metrics(ctx, &section.format.font_id).is_some_and(|f| f.subpixel_masks) {
        return false;
    }
    let [row] = galley.rows.as_slice() else {
        return false;
    };
    let Some(first) = row.glyphs.first() else {
        return false;
    };
    let baseline = origin + row.pos.to_vec2() + first.pos.to_vec2();
    platform_line(painter, galley, baseline, color, false, 0, Some(layer))
}

fn platform_line(
    painter: &Painter,
    galley: &Galley,
    baseline: Pos2,
    color: Color32,
    centered: bool,
    phase: u8,
    layer: Option<TSTransform>,
) -> bool {
    let Some(first) = galley.job.sections.first() else {
        return false;
    };
    let font = &first.format.font_id;
    let label = galley.text();
    if galley.elided
        || galley.rows.len() != 1
        || label.is_empty()
        || label.len() > 96
        || !label.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
        || !plain_run(galley)
        || ![
            super::FontWeight::Normal,
            super::FontWeight::Medium,
            super::FontWeight::Semibold,
            super::FontWeight::Bold,
        ]
        .iter()
        .any(|weight| weight.family() == font.family)
            && font.family != super::navigation_family()
    {
        return false;
    }
    let density = painter.pixels_per_point();
    let scale = layer.map_or(1., |layer| layer.scaling);
    let em = font.size * density * scale;
    if !(8.0..=192.0).contains(&em) {
        return false;
    }
    let (baseline, phase) = if let Some(layer) = layer {
        use egui::emath::GuiRounding;
        let at = layer * baseline.round_to_pixels(density);
        let eighths = (at.x * density * 8.).round() as i32;
        (
            pos2(eighths.div_euclid(8) as f32 / density, at.y),
            eighths.rem_euclid(8) as u8,
        )
    } else {
        (baseline, phase)
    };
    let ctx = painter.ctx();
    let Some(face) = ctx.fonts(|fonts| {
        let lock = fonts.lock();
        let defs = lock.fonts.definitions();
        let name = defs.families.get(&font.family)?.first()?;
        defs.font_data.get(name).cloned()
    }) else {
        return false;
    };
    let max = ctx.input(|i| i.max_texture_side);
    let cx = if centered {
        (baseline.x * density * 2.).round() * 0.5
    } else {
        (baseline.x * density).round()
    };
    let half = cx.fract() != 0.;
    let origin = pos2(cx.floor(), (baseline.y * density).round());
    let fits = |[w, h]: [usize; 2], offset: egui::Vec2| {
        let width = galley.job.wrap.max_width * density * scale;
        let (lo, hi) = if centered {
            (-0.5 * width, 0.5 * width)
        } else {
            (-1., width)
        };
        let left = cx.floor() + offset.x - baseline.x * density;
        w.max(h) <= max && left >= lo.floor() && left + w as f32 <= hi.ceil()
    };
    let ink = cfg!(windows).then(|| desktop::ink(color));
    Run {
        face,
        label,
        em,
        half,
        ink,
        origin,
        color,
        cache_id: if layer.is_some() {
            Id::new("miuix::popup::labels")
        } else {
            Id::new(("miuix::platform::labels", centered))
        },
    }
    .paint_at_phase(
        painter,
        f32::from(phase) * 0.125,
        layer,
        None,
        fits,
        |face| shaped_ink(face, label, em, true, centered.then_some(half), ink, phase),
    )
}

/// Unelided one-line display text in the host's opt-in MiSans family.
/// Keep the original galley for accessibility, layout and fallback rendering.
pub(crate) fn heading(painter: &Painter, line: &Galley, left_top: Pos2) -> bool {
    let Some(first) = line.job.sections.first() else {
        return false;
    };
    let format = &first.format;
    let label = line.text();
    if format.font_id.size < 28.
        || format.font_id.family != super::FontWeight::Normal.family()
        || line.elided
        || line.rows.len() != 1
        || label.is_empty()
        || label.len() > 96
        || line.job.halign != egui::Align::Min
        || !plain_run(line)
        || !label.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
    {
        return false;
    }
    let density = painter.pixels_per_point();
    let em = format.font_id.size * density;
    if !(16.0..=192.0).contains(&em) {
        return false;
    }
    let ctx = painter.ctx();
    let Some(face) = ctx.fonts(|fonts| {
        let lock = fonts.lock();
        let defs = lock.fonts.definitions();
        let name = defs.families.get(&format.font_id.family)?.first()?;
        defs.font_data.get(name).cloned()
    }) else {
        return false;
    };
    let max = ctx.input(|i| i.max_texture_side);
    let cap = CAP_HEIGHT_EM * TITLE_INK * em;
    let center = (left_top.y + 0.5 * line.size().y) * density;
    let desktop = super::platform_enabled(ctx);
    let baseline = if desktop {
        let Some(info) = super::face_metrics(ctx, &format.font_id) else {
            return false;
        };
        (center + (info.ascent - info.height * 0.5) * em).round()
    } else {
        (center + cap * 0.5 - 0.25).round()
    };
    let origin = pos2((left_top.x * density).round(), baseline);
    let fits = |[w, h]: [usize; 2], offset: egui::Vec2| {
        let left = origin.x + offset.x - left_top.x * density;
        // Permit one pixel of antialiasing across the unrounded edge.
        w.max(h) <= max
            && left >= -1.
            && left + w as f32 <= (line.job.wrap.max_width * density).ceil()
    };
    let ink = (cfg!(windows) && desktop).then(|| desktop::ink(format.color));
    Run {
        face,
        label,
        em,
        half: false,
        ink,
        origin,
        color: format.color,
        cache_id: Id::new(("miuix::heading::masks", desktop)),
    }
    .paint(painter, fits, |face| {
        shaped_ink(face, label, em, desktop, None, ink, 0)
    })
}
