// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of Backdrop.kt, LayerBackdrop.kt and LayerBackdropModifier.kt (Apache-2.0).

//! Record one egui subtree and sample it behind one or more surfaces in the same pass.
//! The source and consumer may be on different layers of the same viewport. Place
//! consumers after the recording. They can use the software renderer below, or
//! give a host renderer the commands and effect parameters via [LayerBackdrop::sample].
//! The software renderer can return a tightly clipped [BackdropRegion] or
//! upload a screen-sized texture. For large animated surfaces, a native renderer can consume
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

mod affine;
mod blend;
mod capabilities;
mod chain;
mod clip;
mod colors;
mod effects;
mod level;
mod pipeline;
mod software;
#[cfg(test)]
mod tests;

pub use affine::{BackdropQuad, BackdropTransform};
pub use capabilities::{
    RenderAdapter, RenderCapabilities, RenderDevice, RenderTarget, is_render_effect_supported,
};
pub use chain::{BackdropEffectChain, BackdropPixel};
pub use clip::BackdropClip;
pub use colors::{BlendColorEntry, BlurBlendMode, BlurColors, BlurDefaults};
pub use effects::{BackdropEffect, BackdropEffects, ProgressiveBlur, blur_image};
pub(crate) use effects::{blur_image_with, map_runs};
pub(crate) use level::covered_texels;
pub use pipeline::{BackdropPipeline, BackdropRegion};
pub(crate) use software::PendingBackdrop;

use egui::{
    Color32, Context, Id, LayerId, Rect, Shape, Ui, ViewportId, emath::TSTransform,
    epaint::ClippedShape,
};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError, Weak};

// DrawBackdropModifier.kt uses the consumer extent, excluding its halo, to
// decide whether a full-resolution grain pass fits in one offscreen layer.
pub(crate) const MAX_OFFSCREEN_PX: f32 = 4096.;
pub(crate) const NOISE_GRAIN_THRESHOLD: f32 = 0.005;

/// A viewport provided as pixels / density can land one float either side
/// of the original integer. With a translated viewport, adding the origin
/// can round the endpoint again. Require an exact round trip of the length
/// or the stored endpoint to preserve genuine fractional extents.
pub(crate) fn screen_extent_px(view: Rect, density: f32) -> egui::Vec2 {
    let points = view.size();
    let mut extent = points * density;
    for axis in 0..2 {
        let px = extent[axis].round();
        if px <= 0. || px == extent[axis] {
            continue;
        }
        let length = px / density;
        if length == points[axis] || view.min[axis] + length == view.max[axis] {
            extent[axis] = px;
        }
    }
    extent
}

fn valid_area(rect: Rect) -> bool {
    rect.is_positive() && rect.is_finite() && rect.size().is_finite()
}

fn valid_transform(transform: TSTransform) -> bool {
    transform.scaling.is_finite() && transform.scaling > 0. && transform.translation.is_finite()
}

struct Recording {
    ctx: Context,
    viewport: ViewportId,
    pass: u64,
    layer: LayerId,
    bounds: Rect,
    shapes: Vec<ClippedShape>,
}

impl Recording {
    fn belongs_to(&self, ctx: &Context, viewport: ViewportId, pass: u64) -> bool {
        &self.ctx == ctx && self.viewport == viewport && self.pass == pass
    }
}

// A live source may outlast its viewport. Drop retained meshes, callback
// resources and the Context at the end of the recording pass even when the
// source never draws again. The hook holds only weak references to sources.
type Slot = Mutex<Option<Recording>>;
type Pending = Vec<Weak<Slot>>;

fn enter(slot: &Slot) -> Option<MutexGuard<'_, Option<Recording>>> {
    match slot.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::WouldBlock) => None,
        // A panic in the caller's content closure leaves an empty slot.
        Err(TryLockError::Poisoned(err)) => Some(err.into_inner()),
    }
}

fn release_after_pass(ctx: &Context, viewport: ViewportId, slot: &Arc<Slot>) {
    let key = Id::new("miuix.backdrop.release");
    let install = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Pending>(key.with(viewport))
            .push(Arc::downgrade(slot));
        !std::mem::replace(d.get_temp_mut_or_default::<bool>(key), true)
    });
    if install {
        ctx.on_end_pass(
            "miuix.backdrop",
            Arc::new(move |ctx| {
                let viewport = ctx.viewport_id();
                let Some(pending) = ctx.data_mut(|d| d.remove_temp::<Pending>(key.with(viewport)))
                else {
                    return;
                };
                let pass = ctx.cumulative_pass_nr();
                // Release user-owned paint callbacks outside egui's data lock.
                for weak in pending {
                    if let Some(slot) = weak.upgrade()
                        && let Some(mut guard) = enter(&slot)
                        && guard
                            .as_ref()
                            .is_some_and(|s| s.belongs_to(ctx, viewport, pass))
                    {
                        *guard = None;
                    }
                }
            }),
        );
    }
}

/// A reusable source, identified by a stable ID for host caches. Use one instance
/// per source. A recording is released on replacement, when its source is
/// dropped or at the end of the egui pass, whichever comes first.
pub struct LayerBackdrop {
    id: Id,
    background: Option<Color32>,
    recording: Arc<Slot>,
}

impl LayerBackdrop {
    pub fn new(id: Id) -> Self {
        Self {
            id,
            background: None,
            recording: Arc::default(),
        }
    }

    /// Stable source identity retained across recordings. This is the same
    /// key exposed as [BackdropSample::source_id], independent of the pass.
    pub fn id(&self) -> Id {
        self.id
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
        self.capture(ui, bounds, None::<std::iter::Empty<Shape>>, content)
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
        self.capture(ui, bounds, Some(underlay), content)
    }

    fn capture<R>(
        &self,
        ui: &mut Ui,
        bounds: Rect,
        underlay: Option<impl IntoIterator<Item = Shape>>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        // Keep this borrow through user code. Sampling this source (also
        // through nested recordings) fails closed, even on a second recording
        // in the same pass. A panic releases the guard without a stale frame.
        let Some(mut slot) = enter(&self.recording) else {
            return content(ui);
        };
        let previous = slot.take();
        // Rect::intersect can discard a NaN endpoint via min/max. Validate
        // before clipping, and run content even for a detached capture.
        if !bounds.is_positive() || !ui.clip_rect().is_positive() {
            return content(ui);
        }
        let bounds = bounds.intersect(ui.clip_rect());
        if !ui.is_visible() || ui.opacity() <= 0. || !valid_area(bounds) {
            return content(ui);
        }

        let viewport = ui.ctx().viewport_id();
        let pass = ui.ctx().cumulative_pass_nr();
        let mut shapes =
            if let Some(mut prior) = previous.filter(|s| s.belongs_to(ui.ctx(), viewport, pass)) {
                prior.shapes.clear();
                prior.shapes
            } else {
                release_after_pass(ui.ctx(), viewport, &self.recording);
                Vec::new()
            };
        let layer = ui.layer_id();
        let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
        if let Some(underlay) = underlay {
            let background = self.background.map(|bg| Shape::rect_filled(bounds, 0, bg));
            shapes.extend(
                background
                    .into_iter()
                    .chain(underlay)
                    .filter(|shape| !matches!(shape, Shape::Noop))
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
                    if !entry.clip_rect.is_positive() {
                        return None;
                    }
                    let clip_rect = entry.clip_rect.intersect(bounds);
                    // A clipped shape paints nothing when its visible bounds
                    // miss the captured area, yet a layer's clip rect usually
                    // spans the whole page. Keeping such shapes (notably a
                    // paint callback above the backdrop) would block software
                    // backdrop caching even though sampling never draws it.
                    let intersects = entry
                        .shape
                        .visual_bounding_rect()
                        .expand(1.0)
                        .intersect(bounds)
                        .is_positive();
                    // Paint callbacks are GPU-only: the software rasterizer
                    // cannot draw them and would fail the whole sample. Leave
                    // them out of the recording so glass that overlaps an
                    // animated GPU visual can still blur the rest of the page.
                    let callback = matches!(entry.shape, Shape::Callback(_));
                    (clip_rect.is_positive()
                        && intersects
                        && !callback
                        && !matches!(entry.shape, Shape::Noop))
                    .then(|| ClippedShape {
                        clip_rect,
                        shape: entry.shape.clone(),
                    })
                }));
            }
        });
        *slot = Some(Recording {
            ctx: ctx.clone(),
            viewport,
            pass,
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
        self.sample_with_transform(ui, rect, effects, |sample, _| render(sample))
    }

    fn sample_with_transform<R>(
        &self,
        ui: &Ui,
        rect: Rect,
        effects: &BackdropEffects,
        render: impl FnOnce(BackdropSample<'_>, TSTransform) -> Option<R>,
    ) -> Option<R> {
        let slot = enter(&self.recording)?;
        let source = slot.as_ref()?;
        let ctx = ui.ctx();
        if !source.belongs_to(ctx, ctx.viewport_id(), ctx.cumulative_pass_nr())
            || source.shapes.is_empty()
            || !valid_area(rect)
            || !ui.clip_rect().is_positive()
            || !ui.is_visible()
            || ui.opacity() <= 0.
        {
            return None;
        }
        // Resolve both layers at sample time. Do not snap fractional scrolling
        // offsets to the pixel grid, even if the host downsamples the image.
        let consumer = ctx
            .layer_transform_to_global(ui.layer_id())
            .unwrap_or_default();
        if !valid_transform(consumer) {
            return None;
        }
        let to_consumer = if source.layer == ui.layer_id() {
            TSTransform::IDENTITY
        } else {
            consumer.inverse()
                * ctx
                    .layer_transform_to_global(source.layer)
                    .unwrap_or_default()
        };
        if !valid_transform(to_consumer) {
            return None;
        }
        let source_rect = to_consumer * source.bounds;
        // All three local regions must overlap at once. Checking the panel
        // against the clip and source separately can admit a hidden source.
        let visible = source_rect.intersect(rect).intersect(ui.clip_rect());
        // Rasterize in the same unrounded physical viewport used for material UVs.
        let screen_rect = ctx.input(|input| input.screen_rect());
        let global = consumer * visible;
        if !valid_area(source_rect)
            || !valid_area(global)
            || !valid_area(screen_rect)
            || !global.intersect(screen_rect).is_positive()
        {
            return None;
        }
        render(
            BackdropSample {
                ctx,
                source_id: self.id,
                shapes: &source.shapes,
                to_consumer,
                source_rect,
                rect,
                screen_rect,
                pixels_per_point: ui.pixels_per_point(),
                effects,
            },
            consumer,
        )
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
        self.primitives_in(None)
    }

    fn primitives_in(&self, crop: Option<Rect>) -> Vec<egui::ClippedPrimitive> {
        if !valid_transform(self.to_consumer)
            || !self.pixels_per_point.is_finite()
            || self.pixels_per_point <= 0.
        {
            return Vec::new();
        }
        // Avoid copying or tessellating an entire scrolling page per panel.
        // Include the feather around paths, but keep exact clips for callbacks.
        let shapes = self
            .shapes
            .iter()
            .filter_map(|entry| {
                let clip_rect = self.to_consumer * entry.clip_rect;
                if !clip_rect.is_positive() || matches!(entry.shape, Shape::Noop) {
                    return None;
                }
                if let Some(crop) = crop {
                    let visible = clip_rect.intersect(crop);
                    if !visible.is_positive() {
                        return None;
                    }
                    let bounds = self.to_consumer * entry.shape.visual_bounding_rect();
                    if !bounds
                        .expand(self.pixels_per_point.recip())
                        .intersect(visible)
                        .is_positive()
                    {
                        return None;
                    }
                }
                let mut shape = entry.shape.clone();
                if self.to_consumer != TSTransform::IDENTITY {
                    shape.transform(self.to_consumer);
                }
                Some(ClippedShape { shape, clip_rect })
            })
            .collect::<Vec<_>>();
        if shapes.is_empty() {
            return Vec::new();
        }
        self.ctx.tessellate(shapes, self.pixels_per_point)
    }
}
