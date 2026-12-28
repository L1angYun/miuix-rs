// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of Backdrop.kt, LayerBackdrop.kt and LayerBackdropModifier.kt (Apache-2.0).

//! Record one egui subtree and sample it behind one or more surfaces in the same pass.
//! The source and consumer may be on different layers of the same viewport. Place
//! consumers after the recording. They can use the software renderer below, or
//! give a host renderer the commands and effect parameters via [LayerBackdrop::sample].
//! The software renderer filters a padded crop and uploads a screen-sized
//! texture. For large animated surfaces, a native renderer can consume
//! [BackdropSample::primitives] directly and reuse its own render targets.
//!
//! ```
//! # fn panel(ui: &mut egui::Ui, panel: egui::Rect) {
//! use miuix::{BackdropEffects, GlassEffect, LayerBackdrop, ProgressiveBlur};
//! let source = LayerBackdrop::new(ui.id().with("page"));
//! source.record(ui, ui.clip_rect(), |ui| {
//!     egui::ScrollArea::vertical().show(ui, |ui| {
//!         for row in 0..100 { ui.label(format!("Row {row}")); }
//!     });
//! });
//! let effects = BackdropEffects::new()
//!     .progressive_blur(egui::Vec2::splat(20.0), ProgressiveBlur::TOP);
//! let texture = source.sample(ui, panel, &effects, |sample| sample.texture());
//! let mut glass = GlassEffect::new();
//! if let Some(texture) = &texture {
//!     glass = glass.backdrop_texture(texture.id());
//! }
//! glass.paint(ui, panel);
//! # }
//! ```

mod effects;
mod level;
mod software;
#[cfg(test)]
mod tests;

pub use effects::{BackdropEffect, BackdropEffects, ProgressiveBlur, blur_image};

use egui::{
    Color32, Context, Id, LayerId, Rect, Shape, Ui, ViewportId, emath::TSTransform,
    epaint::ClippedShape,
};
use std::cell::RefCell;

struct Recording {
    ctx: Context,
    viewport: ViewportId,
    pass: u64,
    layer: LayerId,
    bounds: Rect,
    shapes: Vec<ClippedShape>,
}

/// A reusable source, identified by a stable ID for host caches. Use one instance
/// per source. Recordings are replaced on each call to [Self::record], expire
/// at the end of the egui pass and are released when replaced or dropped.
pub struct LayerBackdrop {
    id: Id,
    background: Option<Color32>,
    recording: RefCell<Option<Recording>>,
}

impl LayerBackdrop {
    pub fn new(id: Id) -> Self {
        Self {
            id,
            background: None,
            recording: RefCell::new(None),
        }
    }

    /// Fill the layer before drawing its content. With a custom underlay the
    /// fill and underlay appear only in the recording.
    pub fn background(mut self, color: Color32) -> Self {
        self.background = Some(color);
        self
    }

    /// Draw once and record the commands appended to this UI's layer. The
    /// recording respects both the supplied local bounds and nested clip rects.
    /// Separate windows and popups on other layers are excluded.
    pub fn record<R>(&self, ui: &mut Ui, bounds: Rect, content: impl FnOnce(&mut Ui) -> R) -> R {
        self.capture(ui, bounds, None, content)
    }

    /// As [Self::record], with an additional sampled-only underlay. Shapes are
    /// in the same coordinates as the source painter, behind the real content.
    pub fn record_with_underlay<R>(
        &self,
        ui: &mut Ui,
        bounds: Rect,
        underlay: impl IntoIterator<Item = Shape>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        self.capture(ui, bounds, Some(underlay.into_iter().collect()), content)
    }

    fn capture<R>(
        &self,
        ui: &mut Ui,
        bounds: Rect,
        underlay: Option<Vec<Shape>>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        // Keep this borrow through user code. Sampling this source (also
        // through nested recordings) fails closed, even on a second recording
        // in the same pass. A panic releases the guard without a stale frame.
        let Ok(mut slot) = self.recording.try_borrow_mut() else {
            return content(ui);
        };
        *slot = None;
        let bounds = bounds.intersect(ui.clip_rect());
        if !ui.is_visible() || !bounds.is_positive() || !bounds.is_finite() {
            return content(ui);
        }

        let layer = ui.layer_id();
        let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
        let mut shapes = Vec::new();
        if let Some(underlay) = underlay {
            let background = self.background.map(|bg| Shape::rect_filled(bounds, 0, bg));
            shapes.extend(
                background
                    .into_iter()
                    .chain(underlay)
                    .map(|shape| ClippedShape {
                        clip_rect: bounds,
                        shape,
                    }),
            );
        } else if let Some(bg) = self.background {
            ui.painter().rect_filled(bounds, 0, bg);
        }
        let result = content(ui);
        let ctx = ui.ctx();
        ctx.graphics(|g| {
            if let Some(list) = g.get(layer) {
                shapes.extend(list.all_entries().skip(start).filter_map(|entry| {
                    let clip_rect = entry.clip_rect.intersect(bounds);
                    (clip_rect.is_positive() && !matches!(entry.shape, Shape::Noop)).then(|| {
                        ClippedShape {
                            clip_rect,
                            shape: entry.shape.clone(),
                        }
                    })
                }));
            }
        });
        *slot = Some(Recording {
            ctx: ctx.clone(),
            viewport: ctx.viewport_id(),
            pass: ctx.cumulative_pass_nr(),
            layer,
            bounds,
            shapes,
        });
        result
    }

    /// Ask a renderer for an image, texture or other host resource. Called only
    /// for a completed, visible, overlapping source in this pass. Returning
    /// `None` leaves glass widgets free to use their ordinary fallback color.
    /// A host producing a texture for Miuix must use [BackdropSample::screen_rect]
    /// for UV mapping and retain its texture through the egui draw.
    pub fn sample<R>(
        &self,
        ui: &Ui,
        rect: Rect,
        effects: &BackdropEffects,
        render: impl FnOnce(BackdropSample<'_>) -> Option<R>,
    ) -> Option<R> {
        let slot = self.recording.try_borrow_mut().ok()?;
        let source = slot.as_ref()?;
        let ctx = ui.ctx();
        if &source.ctx != ctx
            || source.viewport != ctx.viewport_id()
            || source.pass != ctx.cumulative_pass_nr()
            || source.shapes.is_empty()
            || !rect.is_finite()
            || !rect.is_positive()
            || !ui.is_rect_visible(rect)
        {
            return None;
        }
        // Resolve both layers at sample time. Do not snap fractional scrolling
        // offsets to the pixel grid, even if the host downsamples the image.
        let to_consumer = ctx
            .layer_transform_from_global(ui.layer_id())
            .unwrap_or_default()
            * ctx
                .layer_transform_to_global(source.layer)
                .unwrap_or_default();
        let source_rect = to_consumer * source.bounds;
        if !source_rect.is_finite() || !source_rect.intersect(rect).is_positive() {
            return None;
        }
        render(BackdropSample {
            ctx,
            source_id: self.id,
            shapes: &source.shapes,
            to_consumer,
            source_rect,
            rect,
            screen_rect: ctx.screen_rect(),
            pixels_per_point: ui.pixels_per_point(),
            effects,
        })
    }
}

/// Borrowed input for a backdrop renderer. Source commands are independent of
/// all consumers. Transform both the geometry and its clips before rendering.
/// Coordinates other than the original commands are in consumer layer points.
pub struct BackdropSample<'a> {
    pub ctx: &'a Context,
    pub source_id: Id,
    pub shapes: &'a [ClippedShape],
    /// Source layer points to consumer layer points.
    pub to_consumer: TSTransform,
    /// Bounded input for clamping filter taps.
    pub source_rect: Rect,
    /// Full consumer, including any currently clipped parts of a gradient.
    pub rect: Rect,
    /// Extent corresponding to UV (0,0) through (1,1) in glass controls.
    pub screen_rect: Rect,
    pub pixels_per_point: f32,
    pub effects: &'a BackdropEffects,
}

impl BackdropSample<'_> {
    /// Ready-to-render meshes, transformed and clipped in consumer coordinates.
    pub fn primitives(&self) -> Vec<egui::ClippedPrimitive> {
        let mut shapes = self.shapes.to_vec();
        if self.to_consumer != TSTransform::IDENTITY {
            for entry in &mut shapes {
                entry.shape.transform(self.to_consumer);
                entry.clip_rect = self.to_consumer * entry.clip_rect;
            }
        }
        self.ctx.tessellate(shapes, self.pixels_per_point)
    }
}
