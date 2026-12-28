// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Rows shared by list and glass popups, including non-interactive frames.

use crate::{icon::RecordedTextures, recorded_text::RecordedText};
use egui::{
    Context, LayerId, Painter, Rect, Shape, Vec2, emath::TSTransform, epaint::ClippedShape,
    layers::ShapeIdx,
};
use std::sync::Arc;

/// Preserve aspect ratio when a frozen panel no longer fits its host.
pub(crate) fn fit_recording(size: Vec2, available: Vec2) -> f32 {
    (available / size.max(Vec2::splat(f32::EPSILON)))
        .min_elem()
        .clamp(0., 1.)
}

#[derive(Clone)]
pub(crate) struct RecordedRows {
    pub host: Rect,
    pub shapes: Arc<[ClippedShape]>,
    textures: RecordedTextures,
    text: Option<RecordedText>,
}

impl RecordedRows {
    /// Move the commands out of the hit-test layer. Keep placeholder slots
    /// so a settled popup can reuse its command buffer and texture handles.
    pub fn capture(
        ctx: &Context,
        layer: LayerId,
        start: usize,
        host: Rect,
        previous: Option<Self>,
    ) -> Self {
        let (previous, mut textures) = previous
            .map(|p| (Some(p.shapes), p.textures))
            .unwrap_or_default();
        let mut has_text = false;
        let shapes = ctx.graphics_mut(|graphics| {
            let list = graphics.entry(layer);
            let range = start..list.next_idx().0;
            let mut shapes = previous
                .filter(|old| old.len() == range.len())
                .unwrap_or_else(|| {
                    vec![
                        ClippedShape {
                            clip_rect: Rect::NOTHING,
                            shape: Shape::Noop,
                        };
                        range.len()
                    ]
                    .into()
                });
            for (index, slot) in range.zip(Arc::make_mut(&mut shapes)) {
                list.mutate_shape(ShapeIdx(index), |entry| {
                    has_text |= matches!(entry.shape, Shape::Text(_) | Shape::Vec(_));
                    slot.clip_rect = entry.clip_rect;
                    slot.shape = std::mem::replace(&mut entry.shape, Shape::Noop);
                });
            }
            shapes
        });
        textures.recapture(ctx, &shapes);
        Self {
            host,
            shapes,
            textures,
            text: has_text.then(|| RecordedText::capture(ctx)),
        }
    }

    pub fn refresh(&mut self, ctx: &Context) {
        if let Some(text) = &mut self.text {
            text.refresh(ctx, &mut self.shapes);
        }
    }
}

pub(crate) fn replay_rows(
    painter: &Painter,
    rows: &[ClippedShape],
    panel: Rect,
    transform: TSTransform,
) {
    let panel = panel.intersect(painter.clip_rect());
    if !panel.is_positive() || painter.opacity() <= 0. || !painter.is_visible() {
        return;
    }
    for row in rows {
        if matches!(row.shape, Shape::Noop) {
            continue;
        }
        let clip = panel.intersect(transform * row.clip_rect);
        if clip.is_positive() {
            let mut shape = row.shape.clone();
            // Even an identity transform detaches a shared glyph mesh.
            if transform != TSTransform::IDENTITY {
                shape.transform(transform);
            }
            painter.with_clip_rect(clip).add(shape);
        }
    }
}

#[test]
fn recapturing_rows_reuses_commands_and_releases_a_removed_texture() {
    use egui::{Color32, ColorImage, Pos2, RawInput, TextureOptions};

    let ctx = Context::default();
    let page = ctx.load_texture(
        "menu page",
        ColorImage::filled([2; 2], Color32::WHITE),
        TextureOptions::LINEAR,
    );
    let id = page.id();
    let mut previous = None;
    let mut frame = |visible: bool| {
        let _ = ctx.run(RawInput::default(), |ctx| {
            let layer = LayerId::background();
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(2.));
            let shape = if visible {
                Shape::image(id, rect, rect, Color32::WHITE)
            } else {
                Shape::Noop
            };
            let start = ctx.layer_painter(layer).add(shape);
            previous = Some(RecordedRows::capture(
                ctx,
                layer,
                start.0,
                rect,
                previous.take(),
            ));
        });
        previous.as_ref().unwrap().shapes.as_ptr()
    };
    let original = frame(true);
    drop(page);
    assert_eq!(frame(true), original);
    assert_eq!(ctx.tex_manager().read().meta(id).unwrap().retain_count, 1);
    assert_eq!(frame(false), original);
    assert!(ctx.tex_manager().read().meta(id).is_none());
}
