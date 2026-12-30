// SPDX-License-Identifier: GPL-3.0-only

use super::{BackdropInput, Source, Stamp, Target, valid_image};
use crate::ShaderError;
use egui::{ColorImage, Painter, Rect, emath::TSTransform, vec2};
use miuix::BackdropRegion;
use std::sync::Arc;

impl<'p> BackdropInput<'p> {
    /// Stream a tiled recording into **one** native texture. WGSL can sample
    /// anywhere within that region, including across tile edges. The combined
    /// extent must fit the live device's 2D texture limit.
    ///
    /// Emit non-overlapping rows of pixel-aligned tiles from left to right,
    /// then top to bottom. Their union must cover `surface` intersected with
    /// the painter's clip and screen. Keep the renderer and layer transform
    /// fixed during delivery. Each tile is uploaded once on receipt. Returning
    /// `None` discards the whole input. No draw occurs until the brush is painted.
    pub fn from_tiles(
        painter: &'p Painter,
        surface: Rect,
        render: impl FnOnce(&mut dyn FnMut(BackdropRegion)) -> Option<()>,
    ) -> Result<Option<Self>, ShaderError> {
        let Some(grid) = Grid::new(painter, surface) else {
            return Ok(None);
        };
        let host = Target::current(painter.ctx()).ok_or(ShaderError::Unavailable)?;
        let mut dest = None;
        let complete = grid.stream(render, |origin, image| {
            if dest.is_none() {
                dest = Some(host.tile_target(grid.size())?);
            }
            host.write_tile(&dest.as_ref().unwrap().0, origin, image)
        })?;
        if !complete {
            return Ok(None);
        }
        // The producer can run arbitrary application code between uploads.
        if Grid::new(painter, surface) != Some(grid)
            || !Target::current(painter.ctx()).is_some_and(|t| Arc::ptr_eq(&t, &host))
        {
            return Err(ShaderError::Unavailable);
        }
        let (_, view) = dest.ok_or(ShaderError::Unavailable)?;
        let rect = grid.stamp.layer.inverse() * (grid.pixels.inverse() * grid.bounds);
        let source = Source::Uploaded(Arc::downgrade(&host), view);
        Ok(Self::new(painter, surface, rect, grid.size(), source))
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Grid {
    stamp: Stamp,
    pixels: TSTransform,
    bounds: Rect,
}

impl Grid {
    fn new(painter: &Painter, surface: Rect) -> Option<Self> {
        let screen = painter.ctx().screen_rect();
        let density = painter.pixels_per_point();
        let stamp = Stamp::new(painter);
        let layer = stamp.layer;
        if !painter.is_visible()
            || painter.opacity() <= 0.
            || !painter.clip_rect().is_positive()
            || !surface.is_finite()
            || !surface.is_positive()
            || !density.is_finite()
            || density <= 0.
            || !layer.scaling.is_finite()
            || layer.scaling <= 0.
            || !layer.translation.is_finite()
        {
            return None;
        }
        // Match the region renderer and egui's absolute scissor coordinates.
        let pixels = TSTransform::from_scaling(density);
        let viewport = pixels * screen;
        let visible = (pixels * (layer * surface))
            .intersect(pixels * (layer * painter.clip_rect()))
            .intersect(viewport);
        let bounds = Rect::from_min_max(visible.min.round(), visible.max.round());
        let limit_px = (1 << 23) as f32;
        if !bounds.is_positive()
            || !bounds.is_finite()
            || bounds.min.to_vec2().min_elem() < -limit_px
            || bounds.max.to_vec2().max_elem() > limit_px
        {
            return None;
        }
        Some(Self {
            stamp,
            pixels,
            bounds,
        })
    }

    fn size(self) -> [u32; 2] {
        [self.bounds.width() as u32, self.bounds.height() as u32]
    }

    // Verify complete rows in constant space. Reject a hole or duplicate
    // before a malformed stream can be bound to a shader.
    fn stream(
        self,
        render: impl FnOnce(&mut dyn FnMut(BackdropRegion)) -> Option<()>,
        mut write: impl FnMut([u32; 2], &ColorImage) -> Result<(), ShaderError>,
    ) -> Result<bool, ShaderError> {
        let mut next = self.bounds.min;
        let mut row_end = next.y;
        let mut status = Ok(());
        let invalid = || ShaderError::Input("invalid backdrop tile coverage".into());
        let result = render(&mut |BackdropRegion { rect, image }| {
            if status.is_err() {
                return;
            }
            let tile = self.pixels * (self.stamp.layer * rect);
            let end = tile.max.round();
            let size = vec2(image.width() as f32, image.height() as f32);
            if !valid_image(&image)
                || tile.min.round() != next
                || end - next != size
                || end.x > self.bounds.max.x
                || end.y > self.bounds.max.y
                || (next.x != self.bounds.min.x && end.y != row_end)
            {
                status = Err(invalid());
                return;
            }
            let at = next - self.bounds.min;
            status = write([at.x as u32, at.y as u32], &image);
            row_end = end.y;
            next.x = end.x;
            if end.x == self.bounds.max.x {
                next.x = self.bounds.min.x;
                next.y = end.y;
            }
        });
        status?;
        if result.is_none() {
            return Ok(false);
        }
        if next != self.bounds.left_bottom() {
            return Err(invalid());
        }
        Ok(true)
    }
}

#[cfg(test)]
#[test]
fn runtime_shader_backdrop_tiles_accept_only_complete_rows_and_propagate_failure() {
    use egui::{Color32, ViewportId, pos2};
    let grid = Grid {
        stamp: Stamp {
            viewport: ViewportId::ROOT,
            pass: 10,
            layer: TSTransform::new(vec2(4., 3.), 1.5),
        },
        pixels: TSTransform::new(vec2(-20., -40.), 2.),
        bounds: Rect::from_min_size(pos2(7., 13.), vec2(5., 4.)),
    };
    let tile = |x: usize, y: usize, w: usize, h: usize| {
        let area = Rect::from_min_size(
            grid.bounds.min + vec2(x as f32, y as f32),
            vec2(w as f32, h as f32),
        );
        BackdropRegion {
            rect: grid.stamp.layer.inverse() * (grid.pixels.inverse() * area),
            image: ColorImage::filled([w, h], Color32::RED),
        }
    };
    let mut writes = vec![];
    let complete = grid.stream(
        |emit| {
            emit(tile(0, 0, 3, 3));
            emit(tile(3, 0, 2, 3));
            emit(tile(0, 3, 5, 1));
            Some(())
        },
        |at, _| {
            writes.push(at);
            Ok(())
        },
    );
    assert_eq!(complete, Ok(true));
    assert_eq!(writes, [[0, 0], [3, 0], [0, 3]]);
    for invalid in [
        tile(0, 0, 3, 3),
        tile(4, 0, 1, 3),
        tile(3, 0, 2, 2),
        tile(3, 0, 3, 3),
    ] {
        let failure = grid.stream(
            |emit| {
                emit(tile(0, 0, 3, 3));
                emit(invalid);
                Some(())
            },
            |_, _| Ok(()),
        );
        assert!(matches!(failure, Err(ShaderError::Input(_))));
    }
    let abort = |emit: &mut dyn FnMut(BackdropRegion)| {
        emit(tile(0, 0, 3, 3));
        None
    };
    assert_eq!(grid.stream(abort, |_, _| Ok(())), Ok(false));
    assert_eq!(
        grid.stream(abort, |_, _| Err(ShaderError::Unavailable)),
        Err(ShaderError::Unavailable)
    );
    assert!(grid.stream(|_| Some(()), |_, _| Ok(())).is_err());
}
