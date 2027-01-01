// SPDX-License-Identifier: GPL-3.0-only

use super::{BACKDROP, ClippedPrimitive, Primitive, Rect, TextureId};
use egui::epaint::Vertex;

// Bound both the sweep and the number of scissors it may emit per pass.
// Busier catalogs retain the original sorted row intervals.
const LIMIT: usize = 8;

#[derive(Clone, Copy, Default)]
struct Band {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Band {
    fn sampled(vertices: &[Vertex], [w, h]: [u32; 2]) -> Option<Self> {
        // prepare has already corrected odd texture extents. Refraction and
        // the transparent fringe can address texels beyond the screen quad.
        let mut lo = egui::pos2(1., 1.);
        let mut hi = egui::Pos2::ZERO;
        for v in vertices {
            if !v.uv.is_finite() {
                return None;
            }
            lo = lo.min(v.uv);
            hi = hi.max(v.uv);
        }
        // Leave a texel for linear interpolation and another for rounding.
        Some(Self {
            left: ((lo.x * w as f32).floor() as u32).saturating_sub(2),
            top: ((lo.y * h as f32).floor() as u32).saturating_sub(2),
            right: ((hi.x * w as f32).ceil() as u32).saturating_add(2),
            bottom: ((hi.y * h as f32).ceil() as u32).saturating_add(2),
        })
    }

    fn scissor(self) -> [u32; 4] {
        [
            self.left,
            self.top,
            self.right - self.left,
            self.bottom - self.top,
        ]
    }
}

#[derive(Default)]
struct Tiles {
    regions: [Band; LIMIT],
    count: usize,
}

impl Tiles {
    fn add(&mut self, tile: Band) -> Option<()> {
        // Adjacent slabs with the same x span are one draw, even if other
        // spans on those rows differ (e.g. a full-height rail beside actions).
        if let Some(prev) = self.regions[..self.count]
            .iter_mut()
            .rev()
            .find(|r| r.bottom == tile.top && r.left == tile.left && r.right == tile.right)
        {
            prev.bottom = tile.bottom;
        } else {
            *self.regions.get_mut(self.count)? = tile;
            self.count += 1;
        }
        Some(())
    }

    fn sweep(&self, height: u32, padding: u32) -> Option<Self> {
        let mut areas = self.regions;
        let areas = &mut areas[..self.count];
        for area in areas.iter_mut() {
            area.top = area.top.saturating_sub(padding);
            area.bottom = area.bottom.saturating_add(padding).min(height);
        }
        if areas.len() == 1 {
            let mut single = Self::default();
            single.add(areas[0])?;
            return Some(single);
        }
        let mut edges = [0; LIMIT * 2];
        let edges = &mut edges[..areas.len() * 2];
        for (pair, area) in edges.as_chunks_mut::<2>().0.iter_mut().zip(areas.iter()) {
            pair.copy_from_slice(&[area.top, area.bottom]);
        }
        edges.sort_unstable();
        areas.sort_unstable_by_key(|b| b.left);
        let mut output = Self::default();
        for edge in edges.windows(2) {
            let (top, bottom) = (edge[0], edge[1]);
            if top == bottom {
                continue;
            }
            let mut spans = areas.iter().filter(|a| a.top <= top && bottom <= a.bottom);
            let Some(first) = spans.next() else {
                continue;
            };
            let mut band = Band {
                top,
                bottom,
                ..*first
            };
            for a in spans {
                if a.left > band.right {
                    output.add(band)?;
                    band.left = a.left;
                }
                band.right = band.right.max(a.right);
            }
            output.add(band)?;
        }
        Some(output)
    }
}

#[derive(Default)]
pub(super) struct GlassBands {
    outer: Band,
    height: u32,
    // Same linear storage as the original band list. Only retain UV boxes for
    // small sets. The fallback never needs a second list of rectangles.
    rows: Vec<[u32; 2]>,
    tiles: Option<Tiles>,
}

// A mesh can batch several unrelated contours. Split only at vertex offsets
// that no triangle crosses. Later triangles can invalidate earlier cuts.
fn visit_mesh(mesh: &egui::Mesh, mut include: impl FnMut(&[Vertex])) {
    let (triangles, tail) = mesh.indices.as_chunks::<3>();
    if !tail.is_empty() || triangles.len() <= 2 {
        include(&mesh.vertices);
        return;
    }
    // A long run of simple images should keep its original row splitting
    // even when there are too many consumers for the two-dimensional sweep.
    let (quads, extra) = mesh.vertices.as_chunks::<4>();
    if quads.len() > LIMIT
        && extra.is_empty()
        && quads.len() * 2 == triangles.len()
        && triangles
            .iter()
            .enumerate()
            .all(|(i, t)| t.iter().all(|&v| v as usize / 4 == i / 2))
    {
        for quad in quads {
            include(quad);
        }
        return;
    }

    let mut cuts = [0; LIMIT];
    let mut count = 0;
    let mut end = 0;
    for &[a, b, c] in triangles {
        let start = a.min(b).min(c) as usize;
        let last = a.max(b).max(c) as usize;
        if last >= mesh.vertices.len() {
            include(&mesh.vertices);
            return;
        }
        while count != 0 && start < cuts[count - 1] {
            count -= 1;
        }
        if start >= end && end != 0 && count < cuts.len() {
            cuts[count] = end;
            count += 1;
        }
        end = end.max(last + 1);
    }
    let mut start = 0;
    for &cut in &cuts[..count] {
        include(&mesh.vertices[start..cut]);
        start = cut;
    }
    include(&mesh.vertices[start..]);
}

impl GlassBands {
    #[cfg(test)]
    pub(super) fn collect(
        jobs: &mut [ClippedPrimitive],
        id: TextureId,
        size: [u32; 2],
        scale: f32,
    ) -> Option<Self> {
        Self::for_frame(jobs, id, size, scale, false)
    }

    #[cfg(test)]
    pub(super) fn for_frame(
        jobs: &mut [ClippedPrimitive],
        id: TextureId,
        size: [u32; 2],
        scale: f32,
        full_region: bool,
    ) -> Option<Self> {
        let mut bands = Self::default();
        bands.prepare(jobs, id, size, scale, full_region);
        bands.active()?;
        Some(bands)
    }

    pub(super) fn prepare(
        &mut self,
        jobs: &mut [ClippedPrimitive],
        id: TextureId,
        size: [u32; 2],
        scale: f32,
        full_region: bool,
    ) {
        let mut bounds = Rect::NOTHING;
        let mut fallback = full_region;
        // Reuse only the allocation. Rebuild regions from this frame's UVs
        // even when the number of consumers and the target size are stable.
        let rows = &mut self.rows;
        rows.clear();
        let mut tiles = Tiles::default();
        for job in jobs {
            let Primitive::Mesh(mesh) = &mut job.primitive else {
                fallback = true;
                continue;
            };
            if mesh.texture_id != BACKDROP {
                continue;
            }
            mesh.texture_id = id;
            bounds = bounds.union(mesh.calc_bounds().intersect(job.clip_rect));
            if !fallback {
                visit_mesh(mesh, |vertices| {
                    if let Some(area) = Band::sampled(vertices, size) {
                        if let Some(slot) = tiles.regions.get_mut(rows.len()) {
                            *slot = area;
                        }
                        rows.push([area.top, area.bottom]);
                    } else {
                        fallback = true;
                    }
                });
            }
        }
        // Preserve the original screen outer scissor, including its edge
        // handling. The full reference does not consult UVs or mesh indices.
        let [w, h] = size;
        let min = bounds.min.to_vec2() * scale;
        let max = bounds.max.to_vec2() * scale;
        let outer = Band {
            left: (min.x.floor() as u32).saturating_sub(1),
            top: (min.y.floor() as u32).saturating_sub(1),
            right: (max.x.ceil() as u32).saturating_add(1).min(w),
            bottom: (max.y.ceil() as u32).saturating_add(1).min(h),
        };
        if outer.left >= outer.right || outer.top >= outer.bottom {
            rows.clear();
            return;
        }
        let compact = !fallback && rows.len() <= LIMIT;
        if compact {
            for i in 0..rows.len() {
                let mut band = tiles.regions[i];
                band.left = band.left.max(outer.left);
                band.right = band.right.min(outer.right);
                band.top = band.top.max(outer.top);
                band.bottom = band.bottom.min(outer.bottom);
                if band.left < band.right && band.top < band.bottom {
                    tiles.regions[tiles.count] = band;
                    tiles.count += 1;
                }
            }
        }
        if fallback {
            rows.clear();
        }
        rows.retain_mut(|[a, b]| {
            *a = (*a).max(outer.top);
            *b = (*b).min(outer.bottom);
            *a < *b
        });
        if rows.is_empty() {
            rows.push([outer.top, outer.bottom]);
        }
        rows.sort_unstable();
        self.outer = outer;
        self.height = h;
        self.tiles = (tiles.count > 0).then_some(tiles);
    }

    pub(super) fn active(&self) -> Option<&Self> {
        (!self.rows.is_empty()).then_some(self)
    }

    // Both the swept tiles and fallback rows lie inside outer. Horizontal
    // draws extend it vertically by the kernel radius, then read that far
    // along X. Each reduced texel samples a 2x2 block of the original scene.
    pub(super) fn scene_clip(&self, screen: [u32; 2], density: f32, padding: u32) -> Option<Rect> {
        let outer = self.outer;
        let side = egui::vec2(screen[0] as f32, screen[1] as f32);
        // One extra block for rounding the shader radius, one physical pixel
        // for bilinear filtering. Odd extents repeat the final complete block.
        let guard = egui::Vec2::splat(2. * padding as f32 + 3.);
        let lo = egui::vec2(outer.left as f32, outer.top as f32) * 2. - guard;
        let hi = egui::vec2(outer.right as f32, outer.bottom as f32) * 2. + guard;
        let lo = lo.max(egui::Vec2::ZERO);
        let hi = hi.min(side);
        (lo != egui::Vec2::ZERO || hi != side)
            .then(|| Rect::from_min_max((lo / density).to_pos2(), (hi / density).to_pos2()))
    }

    pub(super) fn scissors(&self, padding: u32) -> impl Iterator<Item = [u32; 4]> + '_ {
        // Expand only after clipping, so the horizontal pass supplies all
        // vertical neighbors, including those outside the visible bounds.
        let tiles = self
            .tiles
            .as_ref()
            .and_then(|t| t.sweep(self.height, padding));
        let mut index = 0;
        let mut rows = self
            .rows
            .iter()
            .map(move |[start, end]| {
                [
                    start.saturating_sub(padding),
                    end.saturating_add(padding).min(self.height),
                ]
            })
            .peekable();
        std::iter::from_fn(move || {
            if let Some(tiles) = &tiles {
                let band = tiles.regions[..tiles.count].get(index)?;
                index += 1;
                return Some(band.scissor());
            }
            let [start, mut end] = rows.next()?;
            while let Some([_, next]) = rows.next_if(|[y, _]| *y <= end) {
                end = end.max(next);
            }
            Some(
                Band {
                    top: start,
                    bottom: end,
                    ..self.outer
                }
                .scissor(),
            )
        })
    }
}

#[test]
fn retained_rows_match_fresh_scissors_through_empty_and_fallback_frames() {
    use egui::{Color32, Mesh, Pos2, pos2, vec2};
    let mut bands = GlassBands::default();
    let mut allocation = None;
    let id = TextureId::User(51);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(128., 256.));
    for (count, offset, full) in [
        (12, 0., false),
        (2, 42., false),
        (0, 0., false),
        (1, 8., true),
        (2, 21., false),
        (2, 81., false),
        (12, 1., false),
    ] {
        let mut jobs = Vec::new();
        for i in 0..count {
            let mut mesh = Mesh::with_texture(BACKDROP);
            let area = Rect::from_min_size(pos2(12., offset + 20. * i as f32), vec2(24., 7.));
            let uv = Rect::from_min_max(
                (area.min.to_vec2() / screen.size()).to_pos2(),
                (area.max.to_vec2() / screen.size()).to_pos2(),
            );
            mesh.add_rect_with_uv(area, uv, Color32::WHITE);
            jobs.push(ClippedPrimitive {
                clip_rect: screen,
                primitive: Primitive::Mesh(mesh),
            });
        }
        let expected = GlassBands::for_frame(&mut jobs.clone(), id, [128, 256], 1., full);
        bands.prepare(&mut jobs, id, [128, 256], 1., full);
        let actual = bands.active();
        assert_eq!(actual.is_some(), count > 0);
        for pad in [0, 5, 24] {
            let scissors = |s: &GlassBands| s.scissors(pad).collect::<Vec<_>>();
            assert_eq!(actual.map(scissors), expected.as_ref().map(scissors));
        }
        let storage = (bands.rows.as_ptr(), bands.rows.capacity());
        assert_eq!(*allocation.get_or_insert(storage), storage);
    }
}
