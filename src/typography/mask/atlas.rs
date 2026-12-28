// SPDX-License-Identifier: GPL-3.0-only

//! Desktop text shares masks by face, physical size, glyph and phase.
//! Each page has one pixel of transparent padding around every allocation.
//! Pages used in this frame cannot be recycled while commands reference them.

use super::{desktop, plain_run};
use crate::typography::{advances, face_metrics, platform_enabled};
use ab_glyph::{Font, FontRef, GlyphId, point};
use egui::{
    Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect, TextureHandle, TextureId,
    TextureOptions, Vec2,
    epaint::text::{FontData, Galley},
    pos2, vec2,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};

const PAGE: usize = 512;
const LIMIT: usize = 3;
const PAD: usize = 1;

pub(in crate::typography) fn supports(data: &FontData) -> bool {
    use rustybuzz::ttf_parser::{Face, Tag, name_id};
    if !cfg!(windows) {
        return false;
    }
    let Ok(face) = Face::parse(&data.font, data.index) else {
        return false;
    };
    let raw = face.raw_face();
    raw.table(Tag::from_bytes(b"glyf")).is_some()
        && raw
            .table(Tag::from_bytes(b"gasp"))
            .is_some_and(|t| t.starts_with(&[0, 1]))
        && face.names().into_iter().any(|name| {
            name.name_id == name_id::FAMILY
                && name.to_string().is_some_and(|s| s.starts_with("MiSans"))
        })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
struct Key {
    face: usize,
    em: u32,
    id: u16,
    phase: u8,
    ink: u8,
}

#[derive(Clone, Copy)]
struct Tile {
    uv: Rect,
    size: Vec2,
    offset: Vec2,
}

#[derive(Default, Clone, Copy)]
struct Shelf {
    x: usize,
    y: usize,
    height: usize,
}

impl Shelf {
    /// Try the next shelf without consuming space on a failed fit.
    fn allocate(&mut self, [width, height]: [usize; 2]) -> Option<[usize; 2]> {
        let w = width.checked_add(2 * PAD)?;
        let h = height.checked_add(2 * PAD)?;
        if w > PAGE || h > PAGE || width == 0 || height == 0 {
            return None;
        }
        let mut next = *self;
        if next.x + w > PAGE {
            next.y += next.height;
            next.x = 0;
            next.height = 0;
        }
        if next.y + h > PAGE {
            return None;
        }
        let pos = [next.x + PAD, next.y + PAD];
        next.x += w;
        next.height = next.height.max(h);
        *self = next;
        Some(pos)
    }
}

struct Page {
    image: TextureHandle,
    shelf: Shelf,
    pending: Vec<Upload>,
    fresh: bool,
    // Hold a weak face reference so its address cannot be reused while a
    // stale key still refers to the allocation.
    entries: HashMap<Key, (Weak<FontData>, Tile)>,
    last_use: u64,
}

#[derive(Default)]
struct Atlas {
    pages: Vec<Page>,
    lines: HashMap<usize, Prepared>,
    pass: u64,
}

const MAX_LINES: usize = 128;

struct Prepared {
    source: Weak<Galley>,
    baseline: Pos2,
    mesh: Arc<Mesh>,
    color: Color32,
    scale: f32,
    pass: u64,
}

impl Atlas {
    fn reuse(
        &mut self,
        line: &Arc<Galley>,
        baseline: Pos2,
        color: Color32,
        density: f32,
        epoch: u64,
    ) -> Option<Arc<Mesh>> {
        let entry = self.lines.get_mut(&(Arc::as_ptr(line) as usize))?;
        if entry.color != color
            || entry.scale != density
            || (baseline.x - entry.baseline.x).fract() != 0.
        {
            return None;
        }
        let page = self
            .pages
            .iter_mut()
            .find(|p| p.image.id() == entry.mesh.texture_id)?;
        page.last_use = epoch;
        entry.pass = self.pass;
        let mut mesh = entry.mesh.clone();
        if entry.baseline != baseline {
            // Keep the cached vertices immutable. Repeated translations of
            // fractional logical units otherwise slowly move a glyph.
            Arc::make_mut(&mut mesh).translate((baseline - entry.baseline) / density);
        }
        Some(mesh)
    }

    fn retain_lines(&mut self) {
        self.lines.retain(|_, line| {
            line.source.strong_count() > 0 && self.pass.wrapping_sub(line.pass) < 2
        });
        self.pass = self.pass.wrapping_add(1);
    }
}

type Shared = Arc<Mutex<Atlas>>;

// egui updates caches before collecting texture deltas. Flush runs of
// adjacent glyphs as a single strip, with no persistent CPU page mirror.
#[derive(Default)]
struct Pool {
    atlas: Shared,
    idle: u8,
}

const GRACE_PASSES: u8 = 120;

impl egui::cache::CacheTrait for Pool {
    fn update(&mut self) {
        if self.idle == 0 {
            let mut atlas = self.atlas.lock().unwrap_or_else(|e| e.into_inner());
            for page in &mut atlas.pages {
                page.flush();
            }
            atlas.retain_lines();
        }
        self.idle = self.idle.saturating_add(1);
    }

    fn len(&self) -> usize {
        // A header leaving the viewport for one scroll step should not
        // force a new full upload when the user changes direction.
        usize::from(self.idle <= GRACE_PASSES)
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn shared(ctx: &Context) -> Shared {
    ctx.memory_mut(|memory| {
        let pool = memory.caches.cache::<Pool>();
        pool.idle = 0;
        pool.atlas.clone()
    })
}

struct Upload {
    pos: [usize; 2],
    bitmap: ColorImage,
}

impl Upload {
    fn copy_into(&self, dst: &mut ColorImage, origin: [usize; 2]) {
        let [x, y] = self.pos;
        let w = self.bitmap.width();
        for (i, src) in self.bitmap.pixels.chunks_exact(w).enumerate() {
            let start = (y - origin[1] + i) * dst.width() + (x - origin[0]);
            dst.pixels[start..start + w].copy_from_slice(src);
        }
    }
}

impl Page {
    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        if self.fresh {
            let mut full = ColorImage::filled([PAGE; 2], Color32::TRANSPARENT);
            for upload in self.pending.drain(..) {
                upload.copy_into(&mut full, [0; 2]);
            }
            self.image.set(full, TextureOptions::LINEAR);
            self.fresh = false;
            return;
        }
        // Each shelf is filled from left to right. No other live glyph
        // can occupy the padding between adjacent newly appended masks.
        let mut uploads = self.pending.drain(..).peekable();
        while let Some(start) = uploads.next() {
            let [x, y] = start.pos;
            if uploads.peek().is_none_or(|a| a.pos[1] != y) {
                self.image
                    .set_partial(start.pos, start.bitmap, TextureOptions::LINEAR);
                continue;
            }
            let mut row = vec![start];
            while uploads.peek().is_some_and(|a| a.pos[1] == y) {
                row.push(uploads.next().unwrap());
            }
            let last = row.last().unwrap();
            let width = last.pos[0] - x + last.bitmap.width();
            let height = row.iter().map(|a| a.bitmap.height()).max().unwrap();
            let mut strip = ColorImage::filled([width, height], Color32::TRANSPARENT);
            for upload in row {
                upload.copy_into(&mut strip, [x, y]);
            }
            self.image
                .set_partial([x, y], strip, TextureOptions::LINEAR);
        }
    }
}

struct Request<'a> {
    manager: Arc<egui::epaint::mutex::RwLock<egui::epaint::TextureManager>>,
    face: &'a Arc<FontData>,
    epoch: u64,
    em: f32,
    ink: u8,
}

impl Request<'_> {
    fn rasterize(&self, key: Key) -> Option<(ColorImage, Vec2)> {
        let font = FontRef::try_from_slice_and_index(&self.face.font, self.face.index).ok()?;
        let size = font.height_unscaled() * self.em / font.units_per_em()?;
        let x = f32::from(key.phase) * 0.25;
        let outline =
            font.outline_glyph(GlyphId(key.id).with_scale_and_position(size, point(x, 0.)))?;
        let bb = outline.px_bounds();
        let bounds = Rect::from_min_max(pos2(bb.min.x, bb.min.y), pos2(bb.max.x, bb.max.y));
        desktop::rasterize(self.face, &[outline], bounds, self.em, key.ink)
    }
}

impl Atlas {
    fn place(&mut self, r: &Request<'_>, size: [usize; 2]) -> Option<(usize, [usize; 2])> {
        for (index, page) in self.pages.iter_mut().enumerate().rev() {
            if let Some(pos) = page.shelf.allocate(size) {
                return Some((index, pos));
            }
        }
        let mut shelf = Shelf::default();
        let pos = shelf.allocate(size)?;
        let replace = if self.pages.len() < LIMIT {
            None
        } else {
            // A new texture ID ensures recorded meshes (for example, a
            // navigation transition) cannot see unrelated replacement glyphs.
            let (index, _) = self
                .pages
                .iter()
                .enumerate()
                .filter(|(_, page)| page.last_use != r.epoch)
                .min_by_key(|(_, page)| page.last_use)?;
            Some(index)
        };
        // Reserve the ID. The first complete page replaces this placeholder
        // before the renderer sees the texture delta. Never re-enter the
        // context under the atlas lock, including when allocating a page.
        let id = r.manager.write().alloc(
            "miuix::text-atlas".into(),
            ColorImage::filled([1; 2], Color32::TRANSPARENT).into(),
            TextureOptions::LINEAR,
        );
        let page = Page {
            image: TextureHandle::new(r.manager.clone(), id),
            pending: Vec::new(),
            fresh: true,
            shelf,
            entries: HashMap::new(),
            last_use: r.epoch,
        };
        if let Some(index) = replace {
            self.pages[index] = page;
            Some((index, pos))
        } else {
            self.pages.push(page);
            Some((self.pages.len() - 1, pos))
        }
    }

    fn tile(&mut self, r: &Request<'_>, id: u16, phase: u8) -> Option<(TextureId, Tile)> {
        let key = Key {
            face: Arc::as_ptr(r.face) as usize,
            em: r.em.to_bits(),
            id,
            phase,
            ink: r.ink,
        };
        for page in self.pages.iter_mut().rev() {
            if let Some((_, tile)) = page.entries.get(&key) {
                page.last_use = r.epoch;
                return Some((page.image.id(), *tile));
            }
        }
        let (bitmap, offset) = r.rasterize(key)?;
        let (index, pos) = self.place(r, bitmap.size)?;
        let page = &mut self.pages[index];
        let size = vec2(bitmap.width() as f32, bitmap.height() as f32);
        let top_left = pos2(pos[0] as f32, pos[1] as f32);
        let tile = Tile {
            uv: Rect::from_min_size(top_left / PAGE as f32, size / PAGE as f32),
            size,
            offset,
        };
        page.pending.push(Upload { pos, bitmap });
        page.entries.insert(key, (Arc::downgrade(r.face), tile));
        page.last_use = r.epoch;
        Some((page.image.id(), tile))
    }
}

fn quarter(x: f32) -> (f32, u8) {
    let units = (x * 4.).round() as i32;
    (units.div_euclid(4) as f32, units.rem_euclid(4) as u8)
}

// egui rounds the first glyph of a centered row before painting. Preserve
// the alignment point instead: subtract the unrounded advance once, then
// quantize the final position of each glyph, including the ellipsis.
fn anchor_x(origin: f32, first: f32, align: egui::Align) -> f32 {
    match align {
        egui::Align::Min => first.round(),
        egui::Align::Center | egui::Align::Max => (origin * 4.).round() * 0.25,
    }
}

fn displayed_text(line: &Galley) -> Option<std::borrow::Cow<'_, str>> {
    if line.elided {
        let [row] = line.rows.as_slice() else {
            return None;
        };
        Some(row.glyphs.iter().map(|g| g.chr).collect::<String>().into())
    } else {
        Some(line.text().into())
    }
}

// The next row's first glyph or the line break carries the advance at
// the split. Align the ink without reshaping rows or dropping spaces.
fn row_shift(
    align: egui::Align,
    row: &egui::epaint::text::Row,
    positions: &[advances::Placed],
    em: f32,
    shaped: &advances::Run,
) -> Option<f32> {
    if align == egui::Align::Min {
        return Some(0.);
    }
    let Some(left) = row.glyphs.iter().position(|g| !g.chr.is_whitespace()) else {
        return Some(0.);
    };
    let right = row.glyphs.iter().rposition(|g| !g.chr.is_whitespace())? + 1;
    let begin = positions.get(left)?.em * em;
    let end = positions
        .get(right)
        .map_or_else(|| shaped.advance_pixels(em), |p| p.em * em);
    Some((begin - positions.first()?.em * em) + (end - begin) * align.to_factor())
}

/// Build all meshes before painting any of them. If a glyph is missing,
/// the caller can still draw the original text with its fallback fonts.
pub(in crate::typography) fn paint(
    painter: &Painter,
    origin: Pos2,
    line: &Arc<Galley>,
    fallback: Color32,
) -> Option<()> {
    let ctx = painter.ctx();
    let text = line.text();
    if !cfg!(windows)
        || text.is_empty()
        || text.len() > 4096
        || line.job.justify
        || (line.elided && line.rows.len() != 1)
        || !plain_run(line)
        || !platform_enabled(ctx)
        || ctx.input(|i| i.max_texture_side) < PAGE
    {
        return None;
    }
    let fmt = &line.job.sections.first()?.format;
    let density = painter.pixels_per_point();
    let em = fmt.font_id.size * density;
    if !(8.0..=96.).contains(&em) || !origin.is_finite() {
        return None;
    }
    let color = if fmt.color == Color32::PLACEHOLDER {
        fallback
    } else {
        fmt.color
    };
    let clip = painter.clip_rect();
    if color.a() == 0 || !clip.intersects(line.mesh_bounds.translate(origin.to_vec2())) {
        return Some(());
    }

    let metrics = face_metrics(ctx, &fmt.font_id)?;
    if !metrics.subpixel_masks {
        return None;
    }
    let atlas = shared(ctx);
    let epoch = ctx.cumulative_frame_nr();
    let anchor = if line.rows.len() == 1 && line.rows[0].glyphs.len() <= 256 {
        let row = &line.rows[0];
        row.glyphs.first().map(|first| {
            let at = (origin + row.pos.to_vec2() + first.pos.to_vec2()) * density;
            pos2(
                anchor_x(origin.x * density, at.x, line.job.halign),
                at.y.round(),
            )
        })
    } else {
        None
    };
    if let Some(base) = anchor {
        let prepared = atlas.lock().ok()?.reuse(line, base, color, density, epoch);
        if let Some(mesh) = prepared {
            crate::typography::labels::record(&mesh, line);
            painter.add(egui::Shape::Mesh(mesh));
            return Some(());
        }
    }
    let face = metrics.data.upgrade()?;
    let text = displayed_text(line)?;
    let shaped = advances::cached(ctx, &face, &text)?;
    let mut glyphs = shaped.positions.iter();
    let r = Request {
        manager: ctx.tex_manager(),
        face: &face,
        epoch,
        em,
        ink: desktop::ink(color),
    };
    let mut meshes: Vec<Mesh> = Vec::new();
    let mut cache = atlas.lock().ok()?;
    for placed in &line.rows {
        let at = origin + placed.pos.to_vec2();
        if let Some(first) = placed.glyphs.first() {
            let visible = clip.intersects(placed.visuals.mesh_bounds.translate(at.to_vec2()));
            let start = glyphs.as_slice().first()?.em;
            let shift = row_shift(line.job.halign, placed, glyphs.as_slice(), em, &shaped)?;
            let baseline = (at + first.pos.to_vec2()) * density;
            let x0 = anchor_x(origin.x * density, baseline.x, line.job.halign);
            let base = pos2(x0.round(), baseline.y.round());
            let phase_offset = (x0 - base.x) - shift;
            for glyph in &placed.glyphs {
                let pos = glyphs.next()?;
                if !visible || glyph.chr == ' ' || glyph.chr == '\u{3000}' {
                    continue;
                }
                if pos.id == 0 {
                    return None;
                }
                let (x, phase) = quarter((pos.em - start) * em + phase_offset);
                let (texture, tile) = cache.tile(&r, pos.id, phase)?;
                let rect = Rect::from_min_size(
                    (base + vec2(x, 0.) + tile.offset) / density,
                    tile.size / density,
                );
                if anchor.is_none() && !clip.intersects(rect) {
                    continue;
                }
                if meshes.last().is_none_or(|m| m.texture_id != texture) {
                    let mut mesh = Mesh::with_texture(texture);
                    let n = placed.glyphs.len().min(128);
                    mesh.reserve_vertices(4 * n);
                    mesh.reserve_triangles(2 * n);
                    meshes.push(mesh);
                }
                meshes.last_mut()?.add_rect_with_uv(rect, tile.uv, color);
            }
        }
        if placed.ends_with_newline {
            glyphs.next()?;
        }
    }
    if glyphs.next().is_some() {
        return None;
    }
    if let Some(baseline) = anchor
        && meshes.len() == 1
        && cache.lines.len() < MAX_LINES
    {
        let mesh = Arc::new(meshes.pop()?);
        let pass = cache.pass;
        cache.lines.insert(
            Arc::as_ptr(line) as usize,
            Prepared {
                source: Arc::downgrade(line),
                mesh: mesh.clone(),
                baseline,
                scale: density,
                color,
                pass,
            },
        );
        drop(cache);
        crate::typography::labels::record(&mesh, line);
        painter.add(egui::Shape::Mesh(mesh));
        return Some(());
    }
    drop(cache);
    for (index, mesh) in meshes.into_iter().enumerate() {
        let mesh = Arc::new(mesh);
        if index == 0 {
            crate::typography::labels::record(&mesh, line);
        }
        painter.add(egui::Shape::Mesh(mesh));
    }
    Some(())
}

#[cfg(test)]
mod tests;
