// SPDX-License-Identifier: GPL-3.0-only

//! Desktop text shares masks by face, physical size, glyph and phase.
//! Each page has one pixel of transparent padding around every allocation.
//! Pages used in this pass cannot be recycled while commands reference them.

use super::{GRACE_PASSES, desktop, plain_run};
use crate::typography::{advances, face_metrics, platform_enabled};
use ab_glyph::{Glyph, GlyphId, Outline, PxScaleFactor, point};
use egui::{
    Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect, TextureHandle, TextureId,
    TextureOptions, Vec2,
    epaint::text::{FontData, Galley},
    pos2, vec2,
};
use rustybuzz::ttf_parser;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};

pub(super) const PAGE: usize = 512;
const LIMIT: usize = 3;
const PAD: usize = 1;

pub(in crate::typography) fn supports(data: &FontData) -> bool {
    use rustybuzz::ttf_parser::name_id;
    cfg!(windows)
        && mask_face(data).is_some_and(|face| {
            face.names().into_iter().any(|name| {
                name.name_id == name_id::FAMILY
                    && name.to_string().is_some_and(|s| s.starts_with("MiSans"))
            })
        })
}

fn mask_face(data: &FontData) -> Option<rustybuzz::ttf_parser::Face<'_>> {
    use rustybuzz::ttf_parser::{Face, Tag};
    // Platform masks use the face's original scale and baseline. Let
    // egui apply any visual or layout adjustments requested by the host.
    if data.tweak != Default::default() {
        return None;
    }
    let face = Face::parse(&data.font, data.index).ok()?;
    let raw = face.raw_face();
    raw.table(Tag::from_bytes(b"glyf"))?;
    raw.table(Tag::from_bytes(b"gasp"))?
        .starts_with(&[0, 1])
        .then_some(face)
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
    cpu: Arc<ColorImage>,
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
const MAX_LINE_GLYPHS: usize = 256;
const LINE_PASSES: u8 = 2;

struct Prepared {
    source: Weak<Galley>,
    face: Weak<FontData>,
    baseline: Pos2,
    // A clipped mesh is only reusable at this exact origin and scissor.
    partial_clip: Option<Rect>,
    mesh: Arc<Mesh>,
    translated: Option<Translated>,
    color: Color32,
    scale: f32,
    pass: u64,
}

// Keep just the latest offset of a prepared line, never a mesh per scroll
// position. Both meshes share the same page and retire with their line.
struct Translated {
    baseline: Pos2,
    mesh: Arc<Mesh>,
    pass: u64,
}

impl Prepared {
    fn mesh_at(&mut self, baseline: Pos2, opacity: f32) -> Arc<Mesh> {
        if self.baseline == baseline {
            return self.mesh.clone();
        }
        let mut shifted = self.translated.take().unwrap_or_else(|| Translated {
            baseline: self.baseline,
            mesh: self.mesh.clone(),
            pass: self.pass,
        });
        if shifted.baseline != baseline {
            let delta = (baseline - self.baseline) / self.scale;
            // Reuse the buffers when the previous frame released them.
            // Recorded meshes stay immutable. Always start at the original
            // vertices to avoid accumulating fractional-point roundoff.
            let moved = Arc::make_mut(&mut shifted.mesh);
            for (dst, src) in moved.vertices.iter_mut().zip(&self.mesh.vertices) {
                dst.pos = src.pos + delta;
            }
            shifted.baseline = baseline;
        }
        if opacity < 1. {
            // Painter mutates vertex colors for fades. Leave it ownership
            // so an animated translation doesn't trigger a second copy.
            return shifted.mesh;
        }
        shifted.pass = self.pass;
        let mesh = shifted.mesh.clone();
        self.translated = Some(shifted);
        mesh
    }
}

impl Atlas {
    fn reuse(
        &mut self,
        line: &Arc<Galley>,
        face: &Weak<FontData>,
        color: Color32,
        at: Placement,
        opacity: f32,
    ) -> Option<Arc<Mesh>> {
        let entry = self.lines.get_mut(&(Arc::as_ptr(line) as usize))?;
        let Placement {
            pen: baseline,
            density,
            clip,
        } = at;
        if !entry.face.ptr_eq(face)
            || entry.face.strong_count() == 0
            || entry.color != color
            || entry.scale != density
            || (baseline.x - entry.baseline.x).fract() != 0.
            || entry
                .partial_clip
                .is_some_and(|old| old != clip || entry.baseline != baseline)
        {
            return None;
        }
        let page = self
            .pages
            .iter_mut()
            .find(|p| p.image.id() == entry.mesh.texture_id)?;
        page.last_use = self.pass;
        entry.pass = self.pass;
        Some(entry.mesh_at(baseline, opacity))
    }

    fn finish_pass(&mut self) {
        // A fallback-only run may open this pool without touching a tile.
        // Also let a page from an old density expire while another stays hot.
        self.pages.retain_mut(|page| {
            if self.pass.wrapping_sub(page.last_use) >= u64::from(GRACE_PASSES) {
                return false;
            }
            page.flush();
            true
        });
        self.lines.retain(|_, line| {
            if line
                .translated
                .as_ref()
                .is_some_and(|m| m.pass != self.pass)
            {
                line.translated = None;
            }
            line.source.strong_count() > 0
                && line.face.strong_count() > 0
                && self.pass.wrapping_sub(line.pass) < u64::from(LINE_PASSES)
        });
        self.pass = self.pass.wrapping_add(1);
    }
}

type Shared = Arc<Mutex<Atlas>>;

// egui updates caches before collecting texture deltas. Flush runs of
// adjacent glyphs as a single strip and update the software renderer's page.
#[derive(Default)]
struct Pool {
    atlas: Shared,
    idle: u8,
}

impl egui::cache::CacheTrait for Pool {
    fn update(&mut self) {
        // Advance the same clock even across passes with no text. Dropping
        // a page here queues its free before egui collects texture deltas.
        let mut atlas = self.atlas.lock().unwrap_or_else(|e| e.into_inner());
        atlas.finish_pass();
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
            // Share the first full upload. A still-pending renderer or an
            // earlier CPU snapshot will trigger copy-on-write on the next edit.
            self.cpu = Arc::new(full);
            self.image.set(self.cpu.clone(), TextureOptions::LINEAR);
            self.fresh = false;
        } else {
            crate::generated_textures::take(self.image.id());
            // Each shelf is filled from left to right. No other live glyph
            // can occupy the padding between adjacent newly appended masks.
            let cpu = Arc::make_mut(&mut self.cpu);
            let mut uploads = self.pending.drain(..);
            while let Some(start) = uploads.next() {
                let [x, y] = start.pos;
                // Measure the remaining shelf in place. The drain already
                // owns every bitmap, so a temporary row vector is redundant.
                let [mut width, mut height] = start.bitmap.size;
                let mut extra = 0;
                for upload in uploads.as_slice() {
                    if upload.pos[1] != y {
                        break;
                    }
                    width = upload.pos[0] - x + upload.bitmap.width();
                    height = height.max(upload.bitmap.height());
                    extra += 1;
                }
                if extra == 0 {
                    start.copy_into(cpu, [0; 2]);
                    self.image
                        .set_partial(start.pos, start.bitmap, TextureOptions::LINEAR);
                    continue;
                }
                let mut strip = ColorImage::filled([width, height], Color32::TRANSPARENT);
                for upload in std::iter::once(start).chain(uploads.by_ref().take(extra)) {
                    upload.copy_into(&mut strip, [x, y]);
                    upload.copy_into(cpu, [0; 2]);
                }
                self.image
                    .set_partial([x, y], strip, TextureOptions::LINEAR);
            }
        }
        crate::generated_textures::remember_arc(self.image.id(), self.cpu.clone());
    }
}

struct Request<'a> {
    manager: Arc<egui::epaint::mutex::RwLock<egui::epaint::TextureManager>>,
    face: &'a Arc<FontData>,
    font: Option<ttf_parser::Face<'a>>,
    rasterizer: Option<desktop::Rasterizer<'a>>,
    em: f32,
    ink: u8,
}

impl<'a> Request<'a> {
    fn new(ctx: &Context, face: &'a Arc<FontData>, em: f32, ink: u8) -> Self {
        Self {
            manager: ctx.tex_manager(),
            face,
            font: None,
            rasterizer: None,
            em,
            ink,
        }
    }

    fn measure(&mut self, key: Key) -> Option<(Glyph, ab_glyph::Rect)> {
        // The first visible miss moves the parsed face into the scanner.
        // Clipped misses only need bounds and never allocate a scan buffer.
        let font = if let Some(rasterizer) = &self.rasterizer {
            &rasterizer.font
        } else {
            if self.font.is_none() {
                let face: &'a FontData = self.face;
                self.font = ttf_parser::Face::parse(&face.font, face.index).ok();
            }
            self.font.as_ref()?
        };
        measure_glyph(font, self.em, key.id, key.phase)
    }
}

fn measure_glyph(
    font: &ttf_parser::Face<'_>,
    em: f32,
    id: u16,
    phase: u8,
) -> Option<(Glyph, ab_glyph::Rect)> {
    let bb = font.glyph_bounding_box(ttf_parser::GlyphId(id))?;
    if bb.x_min >= bb.x_max || bb.y_min >= bb.y_max {
        return None;
    }
    // Preserve ab_glyph's scale order and signed subpixel rounding.
    // Its bounds conversion needs no copy of the glyph's curves.
    let height = f32::from(font.ascender()) - f32::from(font.descender());
    let size = height * em / f32::from(font.units_per_em());
    let scale = PxScaleFactor {
        horizontal: size / height,
        vertical: size / height,
    };
    let origin = point(f32::from(phase) * 0.25, 0.);
    let bounds = Outline {
        bounds: ab_glyph::Rect {
            min: point(bb.x_min.into(), bb.y_max.into()),
            max: point(bb.x_max.into(), bb.y_min.into()),
        },
        curves: Vec::new(),
    }
    .px_bounds(scale, origin);
    Some((GlyphId(id).with_scale_and_position(size, origin), bounds))
}

enum Lookup {
    Outside,
    Ready {
        texture: TextureId,
        uv: Rect,
        rect: Rect,
    },
}

struct Placement {
    pen: Pos2,
    density: f32,
    clip: Rect,
}

impl Placement {
    fn rect(&self, offset: Vec2, size: Vec2) -> Rect {
        // Keep signed bearings and use the mesh's exact f32 operations.
        Rect::from_min_size((self.pen + offset) / self.density, size / self.density)
    }
}

impl Atlas {
    fn place(&mut self, r: &Request<'_>, size: [usize; 2]) -> Option<(usize, [usize; 2])> {
        for (index, page) in self.pages.iter_mut().enumerate().rev() {
            if let Some(pos) = page.shelf.allocate(size) {
                page.last_use = self.pass;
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
                // The pool is shared by viewports, whose frame counters
                // advance independently. Use its own end-of-pass clock.
                .filter(|(_, page)| page.last_use != self.pass)
                .min_by_key(|(_, page)| page.last_use)?;
            Some(index)
        };
        // Reserve the ID. The first complete page replaces this placeholder
        // before the renderer sees the texture delta. Never re-enter the
        // context under the atlas lock, including when allocating a page.
        let placeholder = Arc::new(ColorImage::filled([1; 2], Color32::TRANSPARENT));
        let id = r.manager.write().alloc(
            "miuix::text-atlas".into(),
            placeholder.clone().into(),
            TextureOptions::LINEAR,
        );
        let page = Page {
            image: TextureHandle::new(r.manager.clone(), id),
            pending: Vec::new(),
            fresh: true,
            cpu: placeholder,
            shelf,
            entries: HashMap::new(),
            last_use: self.pass,
        };
        if let Some(index) = replace {
            let evicted = self.pages[index].image.id();
            self.lines.retain(|_, line| line.mesh.texture_id != evicted);
            self.pages[index] = page;
            Some((index, pos))
        } else {
            self.pages.push(page);
            Some((self.pages.len() - 1, pos))
        }
    }

    fn tile(&mut self, r: &mut Request<'_>, id: u16, phase: u8, at: Placement) -> Option<Lookup> {
        let key = Key {
            face: Arc::as_ptr(r.face) as usize,
            em: r.em.to_bits(),
            id,
            phase,
            ink: r.ink,
        };
        for page in self.pages.iter_mut().rev() {
            if let Some((_, tile)) = page.entries.get(&key) {
                let rect = at.rect(tile.offset, tile.size);
                if !at.clip.intersects(rect) {
                    return Some(Lookup::Outside);
                }
                page.last_use = self.pass;
                return Some(Lookup::Ready {
                    texture: page.image.id(),
                    uv: tile.uv,
                    rect,
                });
            }
        }
        // Only a known outline outside the clip is safe to omit. A missing
        // outline still requests the original whole-galley fallback.
        let (glyph, bb) = r.measure(key)?;
        let bounds = Rect::from_min_max(pos2(bb.min.x, bb.min.y), pos2(bb.max.x, bb.max.y));
        let rect = at.rect(bounds.min.to_vec2(), bounds.size());
        if !at.clip.intersects(rect) {
            return Some(Lookup::Outside);
        }
        // draw uses these exact pixel bounds. Probe copies so a failed scan
        // never consumes shelf space, and retry normally on the next pass.
        if self.pages.len() == LIMIT {
            let size = [bounds.width() as usize, bounds.height() as usize];
            if self.pages.iter().rev().all(|page| {
                let mut shelf = page.shelf;
                page.last_use == self.pass && shelf.allocate(size).is_none()
            }) {
                return None;
            }
        }
        if r.rasterizer.is_none() {
            r.rasterizer = desktop::Rasterizer::from_face(r.font.take()?, r.em);
        }
        let (bitmap, offset) =
            r.rasterizer
                .as_mut()?
                .draw(std::iter::once((&glyph, bb)), bounds, key.ink)?;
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
        debug_assert_eq!(at.rect(tile.offset, tile.size), rect);
        Some(Lookup::Ready {
            texture: page.image.id(),
            uv: tile.uv,
            rect,
        })
    }
}

fn quarter(x: f32) -> (f32, u8) {
    let units = (x * 4. + 0.5).floor() as i32;
    (units.div_euclid(4) as f32, units.rem_euclid(4) as u8)
}

// egui rounds the first glyph of a centered row before painting. Preserve
// the alignment point instead: subtract the unrounded advance once, then
// quantize the final position of each glyph, including the ellipsis.
fn anchor_x(origin: f32, first: f32, align: egui::Align) -> f32 {
    match align {
        egui::Align::Min => first.round(),
        egui::Align::Center | egui::Align::Max => (origin * 4. + 0.5).floor() * 0.25,
    }
}

// Use sequential placement for short, complete left-aligned runs.
// Keep absolute positions for long runs (avoid cumulative f32 drift), row
// splits, ellipses and alignment relative to the unrounded end of the run.
fn ink_pen(line: &Galley, shaped: &advances::Run, em: f32) -> Option<advances::InkPen> {
    if line.job.halign != egui::Align::Min
        || line.elided
        || line.rows.len() != 1
        || shaped.positions.len() > MAX_LINE_GLYPHS
    {
        return None;
    }
    shaped.ink_pen(em)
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
pub(super) fn row_shift(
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

// The longest signed i32 takes 11 glyphs. Leave room for formatted
// units without allocating a glyph vector for every animation frame.
pub(super) const MAX_SCALED_GLYPHS: usize = 16;

pub(super) fn scaled_bitmap(
    ctx: &Context,
    face: &Arc<FontData>,
    line: &Galley,
    em: f32,
    outline_em: f32,
    phase: f32,
    ink: u8,
) -> Option<(ColorImage, Vec2)> {
    let [row] = line.rows.as_slice() else {
        return None;
    };
    let shaped = advances::cached(ctx, face, line.text())?;
    if shaped.positions.len() != row.glyphs.len() {
        return None;
    }
    let start = shaped.positions.first()?.em;
    let shift = row_shift(line.job.halign, row, &shaped.positions, em, &shaped)?;
    let offset = phase - shift;
    let mut raster = desktop::Rasterizer::new(face, outline_em)?;
    let mut glyphs: [_; MAX_SCALED_GLYPHS] =
        std::array::from_fn(|_| (GlyphId(0).with_scale(0.), ab_glyph::Rect::default()));
    let mut len = 0;
    let mut bounds = Rect::NOTHING;
    for (g, pos) in row.glyphs.iter().zip(shaped.positions.iter()) {
        if g.chr == ' ' || g.chr == '\u{3000}' {
            continue;
        }
        if pos.id == 0 {
            return None;
        }
        // Resolve each phase at the scaled pen. Translate the integer
        // bounds afterwards, just as for a separately painted atlas tile.
        let (x, phase) = quarter((pos.em - start) * em + offset);
        let (mut glyph, mut bb) = measure_glyph(&raster.font, outline_em, pos.id, phase)?;
        glyph.position.x += x;
        bb.min.x += x;
        bb.max.x += x;
        bounds = bounds.union(Rect::from_min_max(
            pos2(bb.min.x, bb.min.y),
            pos2(bb.max.x, bb.max.y),
        ));
        *glyphs.get_mut(len)? = (glyph, bb);
        len += 1;
    }
    raster.draw(glyphs[..len].iter().map(|(g, bb)| (g, *bb)), bounds, ink)
}

/// Build all meshes before painting any of them. If a glyph is missing,
/// the caller can still draw the original text with its fallback fonts.
pub(in crate::typography) fn paint(
    painter: &Painter,
    origin: Pos2,
    line: &Arc<Galley>,
    fallback: Color32,
) -> Option<()> {
    paint_at(painter, origin, line, fallback, None, None)
}

// A native editor has already painted its caret over a text command.
// Replace that command in place only after the complete mask is available.
pub(super) fn paint_at(
    painter: &Painter,
    origin: Pos2,
    line: &Arc<Galley>,
    fallback: Color32,
    replace: Option<egui::layers::ShapeIdx>,
    tinted_layer: Option<egui::emath::TSTransform>,
) -> Option<()> {
    let emit = |mut mesh: Arc<Mesh>, first: bool| {
        // Keep reusable atlas geometry in source coordinates. Apply the
        // layer only to the submitted mesh, before recording its identity.
        if let Some(layer) = tinted_layer {
            for vertex in &mut Arc::make_mut(&mut mesh).vertices {
                vertex.pos = layer * vertex.pos;
            }
        }
        if first {
            crate::typography::labels::record(&mesh, line);
        }
        let shape = egui::Shape::Mesh(mesh);
        if let Some(index) = replace {
            painter.set(index, shape);
        } else {
            painter.add(shape);
        }
    };
    let clip = painter.clip_rect();
    let clip = tinted_layer.map_or(clip, |layer| layer.inverse() * clip);
    if painter.opacity() == 0. || !clip.is_positive() || !painter.is_visible() {
        return Some(());
    }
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
    let color = if tinted_layer.is_some() || fmt.color == Color32::PLACEHOLDER {
        fallback
    } else {
        fmt.color
    };
    if color.a() == 0 || !clip.intersects(line.mesh_bounds.translate(origin.to_vec2())) {
        return Some(());
    }

    let metrics = face_metrics(ctx, &fmt.font_id)?;
    if !metrics.subpixel_masks {
        return None;
    }
    let atlas = shared(ctx);
    let anchor = if line.rows.len() == 1 && line.rows[0].glyphs.len() <= MAX_LINE_GLYPHS {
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
        let at = Placement {
            pen: base,
            density,
            clip,
        };
        let prepared = atlas
            .lock()
            .ok()?
            .reuse(line, &metrics.data, color, at, painter.opacity());
        if let Some(mesh) = prepared {
            emit(mesh, true);
            return Some(());
        }
    }
    let face = metrics.data.upgrade()?;
    let text = displayed_text(line)?;
    let shaped = if line.elided {
        advances::elided(ctx, &face, line.text(), &text)
            .or_else(|| advances::cached(ctx, &face, &text))?
    } else {
        advances::cached(ctx, &face, &text)?
    };
    let mut glyphs = shaped.positions.iter();
    let mut pen = ink_pen(line, &shaped, em);
    let mut r = Request::new(ctx, &face, em, desktop::ink(color));
    let mut meshes: Vec<Mesh> = Vec::new();
    let mut partial_clip = None;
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
                if !visible {
                    continue;
                }
                // Spaces advance the pen even though they need no atlas tile.
                let local_x = match &mut pen {
                    Some(pen) => pen.place(pos),
                    None => (pos.em - start) * em,
                };
                if glyph.chr == ' ' || glyph.chr == '\u{3000}' {
                    continue;
                }
                if pos.id == 0 {
                    return None;
                }
                let (x, phase) = quarter(local_x + phase_offset);
                let at = Placement {
                    pen: base + vec2(x, 0.),
                    density,
                    clip,
                };
                let Lookup::Ready { texture, uv, rect } = cache.tile(&mut r, pos.id, phase, at)?
                else {
                    partial_clip = Some(clip);
                    continue;
                };
                if meshes.last().is_none_or(|m| m.texture_id != texture) {
                    let mut mesh = Mesh::with_texture(texture);
                    let n = placed.glyphs.len().min(128);
                    mesh.reserve_vertices(4 * n);
                    mesh.reserve_triangles(2 * n);
                    meshes.push(mesh);
                }
                meshes.last_mut()?.add_rect_with_uv(rect, uv, color);
            }
        }
        if placed.ends_with_newline {
            glyphs.next()?;
        }
    }
    if glyphs.next().is_some() || (replace.is_some() && meshes.len() != 1) {
        return None;
    }
    if let Some(baseline) = anchor
        && meshes.len() == 1
        && (cache.lines.len() < MAX_LINES
            || cache.lines.contains_key(&(Arc::as_ptr(line) as usize)))
    {
        let mesh = Arc::new(meshes.pop()?);
        let pass = cache.pass;
        cache.lines.insert(
            Arc::as_ptr(line) as usize,
            Prepared {
                source: Arc::downgrade(line),
                face: metrics.data,
                mesh: mesh.clone(),
                translated: None,
                baseline,
                partial_clip,
                scale: density,
                color,
                pass,
            },
        );
        drop(cache);
        emit(mesh, true);
        return Some(());
    }
    drop(cache);
    for (index, mesh) in meshes.into_iter().enumerate() {
        emit(Arc::new(mesh), index == 0);
    }
    Some(())
}

#[cfg(test)]
mod tests;
