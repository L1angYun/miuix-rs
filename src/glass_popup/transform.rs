// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassTransformPopup.kt and GlassMotion.kt.

use super::{GlassPopup, MenuOptions, Picture, spring};
use crate::GlassSurface;
use egui::{
    Context, InnerResponse, LayerId, Margin, Rect, Response, Ui,
    emath::{RectAlign, TSTransform},
    layers::ShapeIdx,
};
use std::ops::Range;

mod rebound;

/// A button and the drawing commands painted by that button in the current frame.
/// Capture only the anchor, so adjacent content stays visible while it expands.
pub struct GlassPopupAnchor {
    pub response: Response,
    pub(crate) rtl: bool,
    layer: LayerId,
    shapes: Range<usize>,
    content: Option<MarkedContent>,
    flat_backdrop: bool,
}

struct MarkedContent {
    shapes: Range<usize>,
    bounds: Rect,
}

/// Selects the part of a button that moves over the popup surface.
/// Created by [GlassPopupAnchor::show_with_content] for this frame only.
pub struct GlassPopupAnchorContent {
    ctx: Context,
    viewport: egui::ViewportId,
    layer: LayerId,
    mark: Option<MarkedContent>,
}

impl GlassPopupAnchorContent {
    /// Record only the commands appended by `paint`, using `bounds` in the
    /// anchor layer as the scale pivot. The last valid mark wins. Nested UIs
    /// on this layer work too. Other layers draw normally and cannot select
    /// unrelated commands at the same indices in the button's layer.
    pub fn mark<R>(&mut self, ui: &mut Ui, bounds: Rect, paint: impl FnOnce(&mut Ui) -> R) -> R {
        if ui.layer_id() != self.layer
            || ui.ctx() != &self.ctx
            || ui.ctx().viewport_id() != self.viewport
            || !bounds.is_finite()
            || !bounds.is_positive()
        {
            return paint(ui);
        }
        let bounds = super::clipped_anchor(bounds, ui.clip_rect());
        let next = || self.ctx.graphics_mut(|g| g.entry(self.layer).next_idx().0);
        let start = next();
        let result = paint(ui);
        self.mark = Some(MarkedContent {
            shapes: start..next(),
            bounds,
        });
        result
    }
}

impl GlassPopupAnchor {
    /// Window-space trigger bounds after clipping and the owner's transform.
    pub fn bounds(&self) -> Rect {
        origin(&self.response)
    }

    /// Hide the whole button during the transition but copy only its
    /// [marked content](GlassPopupAnchorContent::mark). Without a mark this
    /// behaves like [Self::show]. The whole button rebounds after dismissal.
    ///
    /// ```
    /// # fn menu(ui: &mut egui::Ui) {
    /// let anchor = miuix::GlassPopupAnchor::show_with_content(ui, |ui, content| {
    ///     let (rect, button) = ui.allocate_exact_size(egui::vec2(64., 40.), egui::Sense::click());
    ///     ui.painter().rect_filled(rect, 20., ui.visuals().faint_bg_color);
    ///     let dot = egui::Rect::from_center_size(rect.center(), egui::vec2(10., 10.));
    ///     content.mark(ui, dot, |ui| {
    ///         ui.painter().circle_filled(dot.center(), 5., ui.visuals().text_color());
    ///     });
    ///     button
    /// });
    /// miuix::GlassTransformPopup::anchored(&anchor).show(|ui| ui.label("Options"));
    /// # }
    /// ```
    pub fn show_with_content(
        ui: &mut Ui,
        button: impl FnOnce(&mut Ui, &mut GlassPopupAnchorContent) -> Response,
    ) -> Self {
        let mut content = GlassPopupAnchorContent {
            ctx: ui.ctx().clone(),
            viewport: ui.ctx().viewport_id(),
            layer: ui.layer_id(),
            mark: None,
        };
        let mut anchor = Self::show(ui, |ui| button(ui, &mut content));
        anchor.content = content.mark;
        anchor
    }

    pub fn show(ui: &mut Ui, button: impl FnOnce(&mut Ui) -> Response) -> Self {
        let layer = ui.layer_id();
        let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
        let response = button(ui);
        let end = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
        Self {
            response,
            rtl: crate::controls::reading_rtl(ui),
            layer,
            shapes: start..end,
            content: None,
            flat_backdrop: crate::sheets::header_material(ui)
                .is_some_and(|h| h.alpha == 0. && h.backdrop.is_some()),
        }
    }
}

/// A glass menu that expands from its trigger. Call every frame, including
/// after dismissal so the captured button can finish its closing rebound.
///
/// ```
/// fn menu(ui: &mut egui::Ui) {
///     let anchor = miuix::GlassPopupAnchor::show(ui, |ui| ui.button("More"));
///     miuix::GlassTransformPopup::anchored(&anchor).show(|ui| {
///         if ui.button("Done").clicked() { ui.close(); }
///     });
/// }
/// ```
#[must_use]
pub struct GlassTransformPopup<'a> {
    menu: GlassPopup<'a>,
    options: Options<'a>,
}

pub(super) struct Options<'a> {
    anchor: Option<&'a GlassPopupAnchor>,
    button_event: bool,
    simplified: bool,
    radius: f32,
    floating: bool,
    transparent_anchor: bool,
    alpha: f32,
    back: f32,
    secondary_back: f32,
    pub(super) stacked: bool,
    pub(super) content_version: Option<egui::Id>,
    pub(super) gap: f32,
    filter: Option<GlassPopupFilter>,
}

impl<'a> GlassTransformPopup<'a> {
    /// Transform from a response without taking ownership of its drawing.
    pub fn new(anchor: &'a Response) -> Self {
        Self {
            menu: GlassPopup::new(anchor),
            options: Options {
                anchor: None,
                button_event: false,
                simplified: false,
                radius: anchor.rect.width().min(anchor.rect.height()) * 0.5,
                floating: false,
                transparent_anchor: false,
                alpha: 1.,
                back: 0.,
                secondary_back: 0.,
                stacked: false,
                content_version: None,
                gap: 0.,
                filter: None,
            },
        }
    }
    /// Transfer the anchor drawing to the transition and restore it on collapse.
    pub fn anchored(anchor: &'a GlassPopupAnchor) -> Self {
        let mut popup = Self::new(&anchor.response).right_to_left(anchor.rtl);
        popup.options.anchor = Some(anchor);
        popup
    }
    /// Omit the copy of the captured anchor while opening. Predictive back
    /// and dismissal still show the copy as the panel returns to the button.
    /// Defaults to false. Only applies to an [anchored](Self::anchored) popup.
    pub fn simplified(mut self, simplified: bool) -> Self {
        self.options.simplified = simplified;
        self
    }
    pub(crate) fn button_event(mut self, enabled: bool) -> Self {
        self.options.button_event = enabled;
        self
    }
    pub fn surface(mut self, surface: GlassSurface) -> Self {
        self.menu = self.menu.surface(surface);
        self
    }
    /// Resolve the animated material before the anchor and rows are composited.
    pub fn surface_with(
        mut self,
        resolve: impl FnOnce(super::GlassPopupFrame) -> GlassSurface + 'a,
    ) -> Self {
        self.menu = self.menu.surface_with(resolve);
        self
    }
    pub fn align(mut self, align: RectAlign) -> Self {
        self.menu = self.menu.align(align);
        self
    }
    pub fn padding(mut self, padding: Margin) -> Self {
        self.menu = self.menu.padding(padding);
        self
    }
    pub fn width(mut self, width: f32) -> Self {
        self.menu = self.menu.width(width);
        self
    }
    pub fn sizing(mut self, sizing: super::GlassPopupSizing) -> Self {
        self.menu = self.menu.sizing(sizing);
        self
    }
    /// Resolve horizontal start/end against the current language direction.
    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.menu = self.menu.right_to_left(rtl);
        self
    }
    pub fn window_bounds(mut self, bounds: Rect) -> Self {
        self.menu = self.menu.window_bounds(bounds);
        self
    }
    /// Composite the icon and rows in separate layers. Radius is in physical pixels.
    pub fn foreground_filter(mut self, filter: GlassPopupFilter) -> Self {
        self.options.filter = Some(filter);
        self
    }
    pub fn gap(mut self, gap: f32) -> Self {
        if gap.is_finite() {
            self.options.gap = gap;
        }
        self
    }
    pub fn corner_radius(mut self, anchor: f32, expanded: f32) -> Self {
        self.menu = self.menu.corner_radius(expanded);
        self.options.radius = anchor.max(0.);
        self
    }
    pub fn floating(mut self, alpha: f32) -> Self {
        self.options.floating = true;
        self.options.alpha = alpha.clamp(0., 1.);
        self
    }
    /// Transform from a fully visible icon button with no fill, backdrop,
    /// stroke or shadow. Fade the popup surface and shadow with its bounds
    /// while the icon and rows keep their independent timelines.
    pub fn transparent_anchor(mut self) -> Self {
        self.options.transparent_anchor = true;
        self.floating(1.)
    }
    /// Track dynamic row content while a submenu covers this panel.
    ///
    /// Pass the same revision on live and stacked frames. A changed revision
    /// records the closure once in a disabled UI at the retained size and
    /// scroll position. The recording returns no response. Use the closure
    /// for drawing and handle actions through enabled widget responses.
    /// Without a revision the panel reuses its last drawing until uncovered.
    pub fn content_version(mut self, version: impl std::hash::Hash) -> Self {
        self.options.content_version = Some(egui::Id::new(version));
        self
    }

    pub fn stacked(mut self, stacked: bool) -> Self {
        self.options.stacked = stacked;
        self
    }
    pub fn back_progress(mut self, progress: f32) -> Self {
        if progress.is_finite() {
            self.options.back = progress.clamp(0., 1.);
        }
        self
    }
    pub fn secondary_back_progress(mut self, progress: f32) -> Self {
        if progress.is_finite() {
            self.options.secondary_back = progress.clamp(0., 1.);
        }
        self
    }
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        let aligned = self.options.transparent_anchor;
        self.show_with(
            MenuOptions::default(),
            |_, _| egui::Vec2::ZERO,
            |ui| {
                // Keep the aligned menu's layout and hit targets in local points.
                // Only its live labels need the destination pixel grid.
                if aligned
                    && let Some(layer) = ui.ctx().layer_transform_to_global(ui.layer_id())
                    && layer != TSTransform::IDENTITY
                    && let Some(probe) = super::item::RowProbe::get(ui)
                {
                    let _ = probe.label_layer.set(layer);
                }
                content(ui)
            },
        )
    }

    pub(crate) fn show_with<R>(
        mut self,
        mut options: MenuOptions<'_>,
        measure: impl FnOnce(&Ui, bool) -> egui::Vec2,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        options.back = options.back.max(self.options.back);
        self.menu.transform = Some(self.options);
        self.menu.show_with(options, measure, content)
    }

    pub(crate) fn secondary_visuals(trigger: &Response, source: Rect) -> (f32, f32, Rect) {
        let id = super::reveal_key(&trigger.ctx, egui::Popup::default_response_id(trigger));
        trigger
            .ctx
            .data(|d| d.get_temp::<super::Reveal>(id))
            .and_then(|state| state.transform.zip(state.picture))
            .map_or((0., 0., source), |(motion, picture)| {
                (
                    motion.size.clamp(0., 1.),
                    motion.secondary.popup_fraction(motion.arrow),
                    super::row_transform(picture.area, picture.replay) * source,
                )
            })
    }
}

// A direct transform already receives its target on the input frame.
// GlassIconDropdownMenu publishes it through LaunchedEffect, and opening
// a preference first installs the Scaffold's PopupLayout. The transition's
// first distinct frame-clock sample sets play time zero in every case.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ButtonClock {
    Mount,
    Input,
    Composed,
    Running,
}

impl ButtonClock {
    pub(super) fn sample(&mut self, now: f64, dt: f32, start: &mut f64) -> f32 {
        if *self == Self::Running {
            return dt;
        }
        *start = now;
        // Discarded sizing passes carry the same input timestamp.
        if dt > 0. {
            *self = match self {
                Self::Mount => Self::Input,
                Self::Input => Self::Composed,
                Self::Composed | Self::Running => Self::Running,
            };
        }
        0.
    }
}

#[derive(Default, Clone)]
pub(super) struct TransformMotion {
    clock: Option<ButtonClock>,
    direct: bool,
    pub(super) stacked: bool,
    size: f32,
    velocity: f32,
    center: f32,
    travel: f32,
    close_velocity: egui::Vec2,
    push: f32,
    push_speed: f32,
    push_target: bool,
    arrow: f32,
    arrow_speed: f32,
    secondary: super::GlassPopupBackProgress,
    icon: f32,
    content: f32,
    start: (f32, f32),
    changed: f64,
    bounds_ms: u64,
}

impl TransformMotion {
    pub(super) fn set_stack(&mut self, options: &Options<'_>, animate: bool, clicked: bool) {
        self.direct |= clicked && options.anchor.is_some() && !options.button_event;
        if animate && (options.button_event || self.direct) {
            self.clock.get_or_insert(ButtonClock::Running);
        } else {
            self.clock = None;
        }
        self.stacked = options.stacked;
        self.secondary.sync(self.stacked, true, self.stacked, false);
        if self.stacked && options.secondary_back > 0. {
            self.secondary.start(options.secondary_back);
        } else if !animate {
            self.secondary.reset();
        } else if self.stacked {
            self.secondary = self.secondary.with_reset_spring(0.95, 0.35);
            self.secondary.cancel();
        }
    }

    pub(super) fn advance(&mut self, now: f64, dt: f32, changed: bool, open: bool, animate: bool) {
        let goal = f32::from(open);
        let stack = f32::from(self.stacked);
        let stack_changed = self.push_target != self.stacked;
        self.push_target = self.stacked;
        if changed {
            self.close_velocity = egui::Vec2::ZERO;
            self.start = (self.icon, self.content);
            self.changed = now;
        }
        if !animate {
            self.size = goal;
            self.center = goal;
            self.icon = goal;
            self.content = goal;
            self.push = stack;
            self.arrow = stack;
            self.arrow_speed = 0.;
            self.velocity = 0.;
            self.travel = 0.;
            self.push_speed = 0.;
            return;
        }
        let mut visibility_dt = dt;
        if let Some(clock) = &mut self.clock {
            // A moving transition already has a frame clock. Retarget it
            // with its current velocity without pausing on reversal.
            if changed && self.velocity == 0. && self.travel == 0. {
                *clock = if self.direct {
                    ButtonClock::Composed
                } else {
                    ButtonClock::Input
                };
            }
            visibility_dt = clock.sample(now, dt, &mut self.changed);
        }
        let previous = egui::vec2(self.size, self.center);
        let (size, position) = if open { (0.4, 0.25) } else { (0.28, 0.4) };
        // FloatSpringSpec samples the total play time in whole milliseconds.
        // Keep frame time for velocity tracking and the independent fades.
        let elapsed_ms = ((now - self.changed).max(0.) * 1e9).round() as u64 / 1_000_000;
        let spring_dt = if visibility_dt > 0. {
            elapsed_ms.saturating_sub(self.bounds_ms).min(1000) as f32 * 0.001
        } else {
            0.
        };
        self.bounds_ms = elapsed_ms;
        spring(
            &mut self.size,
            &mut self.velocity,
            spring_dt,
            goal,
            0.8,
            size,
        );
        spring(
            &mut self.center,
            &mut self.travel,
            spring_dt,
            goal,
            0.8,
            position,
        );
        // CloseVelocityTracker uses the last two distinct frame samples.
        if !open && visibility_dt > 0. {
            self.close_velocity = (egui::vec2(self.size, self.center) - previous) / visibility_dt;
        }
        self.secondary.advance(dt);
        let stack_dt = if stack_changed { 0. } else { dt };
        spring(
            &mut self.arrow,
            &mut self.arrow_speed,
            stack_dt,
            stack,
            0.95,
            if self.stacked { 0.2 } else { 0.3 },
        );
        spring(
            &mut self.push,
            &mut self.push_speed,
            stack_dt,
            stack,
            0.95,
            if self.stacked { 0.35 } else { 0.2 },
        );
        let fade = |from: f32, delayed: bool| {
            let elapsed = (now - self.changed) as f32 - 0.05 * f32::from(delayed);
            egui::lerp(from..=goal, (elapsed / 0.08).clamp(0., 1.))
        };
        self.icon = fade(self.start.0, !open);
        self.content = fade(self.start.1, open);
    }
    pub(super) fn collapsed(&self) -> bool {
        self.size <= 0.0015 && self.center <= 0.0015
    }
    pub(super) fn settled(&self) -> bool {
        self.size == 1.
            && self.velocity == 0.
            && self.center == 1.
            && self.travel == 0.
            && self.icon == 1.
            && self.content == 1.
            && self.push == f32::from(self.stacked)
            && self.push_speed == 0.
            && self.arrow == f32::from(self.stacked)
            && self.arrow_speed == 0.
            && !self.secondary.is_recovering()
    }

    pub(super) fn frame(&self, start: Rect, end: Rect, preview: f32) -> Rect {
        let progress = 1. - preview.clamp(0., 1.);
        let push = self.secondary.popup_fraction(self.push).clamp(0., 1.);
        if self.size == 1. && self.center == 1. && progress == 1. && push == 0. {
            return end;
        }
        let rect = transform_frame(start, end, self.size * progress, self.center * progress);
        stacked_frame(rect, start, end, push)
    }
}

fn transform_frame(start: Rect, end: Rect, size: f32, position: f32) -> Rect {
    let center = start.center() + (end.center() - start.center()) * position;
    let dimensions = start.size() + (end.size() - start.size()) * size;
    Rect::from_center_size(center, dimensions.max(egui::Vec2::splat(0.01)))
}

/// Clip the trigger in its owner layer and map it to window points.
/// A fully clipped trigger retains its resting bounds for the closing animation.
pub fn origin(anchor: &Response) -> Rect {
    let local = super::clipped_anchor(anchor.rect, anchor.interact_rect);
    anchor
        .ctx
        .layer_transform_to_global(anchor.layer_id)
        .map_or(local, |transform| transform * local)
}

// The corner facing the trigger stays fixed as the primary is pushed back.
fn stacked_frame(rect: Rect, start: Rect, end: Rect, push: f32) -> Rect {
    let inset = rect.size() * (0.05 * push);
    let x = if start.center().x < end.center().x {
        0.
    } else {
        inset.x
    };
    let y = if start.center().y < end.center().y {
        0.
    } else {
        inset.y
    };
    Rect::from_min_size(rect.min + egui::vec2(x, y), rect.size() - inset)
}

pub(super) fn align_top(anchor: Rect, window: Rect, height: f32, margin: f32) -> bool {
    let top = (window.top() + margin).min(anchor.top()).max(window.top());
    let below = window.bottom() - margin - anchor.top();
    let above = anchor.bottom() - top;
    height <= below || below >= above
}

/// Place a measured panel in the host's safe window, in logical points.
/// `Align::Min` means start, `Align::Max` means end. The panel can use
/// the top margin to follow its trigger, up to the safe area's top edge.
/// Use [super::GlassPopupSizing::constrained] before measuring the panel.
/// Nonfinite geometry or an empty host produces `Rect::NOTHING`.
pub fn place_glass_popup(
    anchor: Rect,
    window: Rect,
    size: egui::Vec2,
    align: egui::Align,
    rtl: bool,
    margin: f32,
) -> super::GlassPopupPlacement {
    if !window.is_finite() || !window.is_positive() || !anchor.is_finite() || !size.is_finite() {
        return super::GlassPopupPlacement {
            rect: Rect::NOTHING,
            align_top: false,
        };
    }
    let size = size.max(egui::Vec2::ZERO);
    let margin = if margin.is_finite() {
        margin.max(0.)
    } else {
        0.
    };
    let x = match align {
        egui::Align::Center => anchor.center().x - size.x * 0.5,
        edge if (edge == egui::Align::Min) != rtl => anchor.left(),
        _ => anchor.right() - size.x,
    };
    let left = window.left() + margin;
    let x = x.clamp(left, (window.right() - size.x - margin).max(left));
    let top = (window.top() + margin).min(anchor.top()).max(window.top());
    let align_top = align_top(anchor, window, size.y, margin);
    let y = if align_top {
        anchor.top()
    } else {
        anchor.bottom() - size.y
    };
    let y = y.clamp(top, (window.bottom() - size.y - margin).max(top));
    super::GlassPopupPlacement {
        rect: Rect::from_min_size(egui::pos2(x, y), size),
        align_top,
    }
}

pub type GlassPopupFilter = fn(&egui::Painter, ShapeIdx, Rect, f32, f32);

impl Options<'_> {
    pub(super) fn paint(
        &self,
        picture: &Picture,
        ctx: &Context,
        layer: LayerId,
        popup: &GlassPopup<'_>,
        motion: &TransformMotion,
        preview: f32,
    ) -> Rect {
        let start = origin(popup.anchor);
        let end = picture.replay;
        if !start.is_positive() || !end.is_positive() {
            return end;
        }
        let progress = 1. - preview.clamp(0., 1.);
        let push = motion.secondary.popup_fraction(motion.push).clamp(0., 1.);
        let size = motion.size * progress;
        let radius = egui::lerp(self.radius..=popup.radius, size) * (1. - 0.05 * push);
        let rect = motion.frame(start, end, preview);
        if ctx.will_discard() {
            return rect;
        }
        let icon = motion.icon * progress;
        let panel = if self.floating {
            egui::lerp(self.alpha..=1., size.clamp(0., 1.))
        } else {
            icon
        };
        let mut painter = ctx.layer_painter(layer).with_clip_rect(popup.host());
        if panel > 0. {
            let bounds = panel_bounds(rect, popup.host().min, painter.pixels_per_point());
            let mut face = popup.face(bounds, radius);
            if self.transparent_anchor {
                face = face.fade_from_transparent_anchor(size.clamp(0., 1.));
            }
            painter.set_opacity(panel);
            // A flat header contributes no button material under the menu.
            // Its replacement fades with the bounds, independently of the
            // icon and the opacity of the entire panel.
            let material = if !self.floating && self.anchor.is_some_and(|a| a.flat_backdrop) {
                size.clamp(0., 1.)
            } else {
                1.
            };
            painter.add(face.transform_popup_face(&painter, picture.palette, bounds, material));
        }
        let at_center = |from: Rect| {
            let scale = rect.width() / from.width();
            TSTransform::new(
                rect.center().to_vec2() - from.center().to_vec2() * scale,
                scale,
            )
        };
        if let Some(anchor) = self.anchor {
            // Always hide the source while the panel owns its anchor.
            let copy = icon < 0.999
                && !(self.simplified
                    && preview == 0.
                    && egui::Popup::is_id_open(
                        ctx,
                        egui::Popup::default_response_id(popup.anchor),
                    ));
            let mark = anchor.content.as_ref();
            let commands: Vec<_> = ctx.graphics_mut(|graphics| {
                let list = graphics.entry(anchor.layer);
                let mut shapes = Vec::new();
                for i in anchor.shapes.start..anchor.shapes.end.min(list.next_idx().0) {
                    list.mutate_shape(ShapeIdx(i), |item| {
                        let shape = std::mem::replace(&mut item.shape, egui::Shape::Noop);
                        if copy
                            && mark.is_none_or(|c| c.shapes.contains(&i))
                            && !matches!(shape, egui::Shape::Noop)
                        {
                            shapes.push((shape, item.clip_rect));
                        }
                    });
                }
                shapes
            });
            if !commands.is_empty() {
                // GlassTransformPopup blurs the icon before growing its layer.
                // The host sees commands already scaled to the panel width.
                let growth = rect.width() / start.width();
                let blur = 50. * icon;
                let radius = if blur > 0.5 { blur * growth } else { 0. };
                super::paint_layer(&painter, self.filter, rect, 1. - icon, radius, |painter| {
                    // Translate by the panel's travel, but grow the marked
                    // icon around its own center, not the button's center.
                    let transform = if let Some(content) = mark {
                        let owner = ctx
                            .layer_transform_to_global(anchor.layer)
                            .unwrap_or_default();
                        let pivot = content.bounds.center();
                        let target = owner * pivot + (rect.center() - start.center());
                        let scale = owner.scaling * growth;
                        TSTransform::new(target.to_vec2() - pivot.to_vec2() * scale, scale)
                    } else {
                        at_center(anchor.response.rect)
                    };
                    for (mut shape, clip) in commands {
                        shape.transform(transform);
                        let clip = if mark.is_some() {
                            rect.intersect(transform * clip)
                        } else {
                            rect
                        };
                        painter.with_clip_rect(clip).add(shape);
                    }
                });
            }
        }
        let content = motion.content * progress;
        let transform = super::row_transform(picture.area, rect);
        // Compose blurs the rows before scaling their layer. The host
        // filter receives already transformed shapes in physical pixels.
        super::paint_layer(
            &painter,
            self.filter,
            rect,
            content * panel,
            50. * (1. - content) * transform.scaling,
            |painter| super::replay_rows(painter, &picture.rows.shapes, rect, transform),
        );
        if panel > 0. && push > 1. / 256. {
            painter.set_opacity(push * 0.4 * panel);
            crate::geometry::fill_squircle(&painter, rect, radius, picture.mask);
        }
        rect
    }
}

// GlassPopupSurface measures the background at an integer size and then
// places it at an integer host offset. Foreground translation retains the
// fractional part, so keep the unrounded frame for rows and input.
fn panel_bounds(rect: Rect, origin: egui::Pos2, ppp: f32) -> Rect {
    use egui::emath::GuiRounding;
    Rect::from_min_size(
        origin + (rect.min - origin).round_to_pixels(ppp),
        rect.size().round_to_pixels(ppp),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Color32, Popup, RawInput, pos2, vec2};

    #[test]
    fn background_snaps_size_separately_from_the_host_offset() {
        let ppp = 1.75;
        let host = pos2(4., 8.);
        let rect = Rect::from_min_size(host + vec2(10.5, 14.4) / ppp, vec2(31.75, 25.25) / ppp);
        let snapped = panel_bounds(rect, host, ppp);
        assert!(((snapped.min - host) * ppp - vec2(11., 14.)).length() < 1e-4);
        assert!((snapped.size() * ppp - vec2(32., 25.)).length() < 1e-4);
    }

    #[test]
    fn transformed_anchor_clips_before_rtl_alignment_and_safe_edge_clamping() {
        let ctx = Context::default();
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let mut owner = ui.new_child(
                    egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(true)),
                );
                let trigger = Rect::from_min_max(pos2(110., 50.), pos2(190., 100.));
                let visible = Rect::from_min_max(pos2(130., 60.), pos2(175., 100.));
                let host = Rect::from_min_max(pos2(30., 40.), pos2(460., 500.));
                let size = vec2(200., 100.);
                owner.set_clip_rect(visible);
                let transform = TSTransform::new(vec2(20., 30.), 2.);
                ctx.set_transform_layer(owner.layer_id(), transform);
                let mut anchor = GlassPopupAnchor::show(&mut owner, |ui| {
                    ui.interact(trigger, egui::Id::new("clipped"), egui::Sense::click())
                });
                {
                    let popup = GlassTransformPopup::anchored(&anchor).window_bounds(host);
                    assert_eq!(anchor.bounds(), transform * visible);
                    assert_eq!(popup.menu.origin(), transform * visible);
                    assert_eq!(popup.menu.placement(host)(size).min, pos2(248., 150.));
                    let popup = popup.right_to_left(false);
                    assert_eq!(popup.menu.placement(host)(size).min, pos2(170., 150.));
                }
                // A completely clipped anchor must keep a finite scale for exit.
                anchor.response.interact_rect = Rect::NOTHING;
                assert_eq!(origin(&anchor.response), transform * trigger);
            });
        });
    }

    #[test]
    fn placement_shares_the_anchor_edge_and_respects_safe_bounds() {
        use egui::Align;
        let window = Rect::from_min_size(pos2(10., 20.), vec2(420., 840.));
        let size = vec2(220., 180.);
        let top = Rect::from_min_size(pos2(360., 25.), vec2(44., 44.));
        let below = place_glass_popup(top, window, size, Align::Max, false, 12.);
        assert!(below.align_top);
        assert_eq!(below.rect.right_top(), top.right_top());
        assert_eq!(
            place_glass_popup(top, window, size, Align::Min, true, 12.),
            below
        );
        let bottom = Rect::from_min_size(pos2(26., 800.), vec2(44., 44.));
        let above = place_glass_popup(bottom, window, size, Align::Min, false, 12.);
        assert!(!above.align_top);
        assert_eq!(above.rect.left_bottom(), bottom.left_bottom());
        assert_eq!(
            place_glass_popup(bottom, window, size, Align::Center, false, 12.)
                .rect
                .left(),
            22.
        );
        let center = Rect::from_center_size(window.center(), vec2(44., 44.));
        assert_eq!(
            place_glass_popup(center, window, size, Align::Center, false, 12.)
                .rect
                .center_top(),
            center.center_top()
        );
    }

    #[test]
    fn a_settled_primary_waits_for_the_secondary_arrow_and_then_sleeps() {
        let mut motion = TransformMotion::default();
        motion.advance(0., 0., true, true, false);
        assert!(motion.settled());
        motion.stacked = true;
        motion.advance(0.1, 0., false, true, true);
        assert!(!motion.settled());
        motion.advance(1.1, 1., false, true, true);
        assert!(motion.settled());
        motion.stacked = false;
        motion.advance(1.2, 0., false, true, true);
        motion.advance(1.55, 0.35, false, true, true);
        assert_eq!(motion.push, 0.);
        assert!(motion.arrow > 0.);
        assert!(!motion.settled());
        motion.advance(2.55, 1., false, true, true);
        assert!(motion.settled());
    }

    #[test]
    fn center_travels_independently_and_overshoot_is_preserved() {
        let source = Rect::from_center_size(pos2(10., 20.), vec2(44., 44.));
        let target = Rect::from_center_size(pos2(110., 220.), vec2(244., 144.));
        assert_eq!(transform_frame(source, target, 0., 0.), source);
        assert_eq!(transform_frame(source, target, 1., 1.), target);
        let mid = transform_frame(source, target, 0.25, 0.75);
        assert_eq!(mid.center(), pos2(85., 170.));
        assert_eq!(mid.size(), vec2(94., 69.));
        assert!(transform_frame(source, target, 1.02, 1.).width() > target.width());
    }

    #[test]
    fn icon_button_visibility_waits_for_composition_and_a_distinct_clock_sample() {
        for open in [true, false] {
            let mut m = TransformMotion {
                clock: Some(ButtonClock::Running),
                ..Default::default()
            };
            m.advance(0., 0., true, !open, false);
            let rest = (m.size, m.center, m.icon, m.content);
            m.advance(0.1, 0., true, open, true);
            for (now, dt) in [(0.1, 0.), (0.12, 0.02), (0.12, 0.), (0.15, 0.03)] {
                m.advance(now, dt, false, open, true);
                assert_eq!((m.size, m.center, m.icon, m.content), rest);
            }
            m.advance(0.19, 0.04, false, open, true);
            assert_ne!(m.size, rest.0);
            assert_ne!(m.center, rest.1);
            assert_eq!(
                (m.icon, m.content),
                if open { (0.5, 0.) } else { (1., 0.5) }
            );
            let before = m.size;
            m.advance(0.19, 0., true, !open, true);
            m.advance(0.21, 0.02, false, !open, true);
            assert_ne!(m.size, before);
        }
    }

    #[test]
    fn anchor_material_and_scaled_row_blur_follow_separate_tracks() {
        use egui::{Id, Order, TextureId, UiBuilder, epaint::Primitive};
        let texture = TextureId::User(17);
        let ctx = Context::default();
        let sample = Id::new("transformed rows");
        let end = Rect::from_min_size(pos2(100., 90.), vec2(200., 160.));
        for (flat, transparent, panel, material) in [
            (true, false, 0.75, 0.5),
            (false, false, 0.75, 1.),
            (false, true, 1., 0.5),
        ] {
            let mut width = 0.;
            let mut anchor_width = 0.;
            let output = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut bar = ui.new_child(UiBuilder::new().ui_stack_info(
                        crate::sheets::material_info(f32::from(!flat), Some(TextureId::User(18))),
                    ));
                    let anchor = GlassPopupAnchor::show(&mut bar, |ui| {
                        ui.add(crate::GlassIconButton::new(crate::Symbol::Tune, "Options"))
                    });
                    anchor_width = anchor.response.rect.width();
                    let layer = LayerId::new(Order::Foreground, sample);
                    let picture = Picture {
                        area: end,
                        replay: end,
                        palette: crate::Palette::of(ui),
                        mask: Color32::TRANSPARENT,
                        scroll: Id::NULL,
                        rows: crate::list_popup::RecordedRows::capture(
                            ctx,
                            layer,
                            0,
                            ctx.screen_rect(),
                            None,
                        ),
                    };
                    let popup = GlassTransformPopup::anchored(&anchor)
                        .surface(GlassSurface::new().backdrop_texture(texture))
                        .foreground_filter(|p, _, _, alpha, radius| {
                            p.ctx().data_mut(|d| {
                                d.get_temp_mut_or_default::<Vec<(f32, f32)>>(Id::new(
                                    "transformed rows",
                                ))
                                .push((alpha, radius));
                            });
                        });
                    let popup = if transparent {
                        popup.transparent_anchor()
                    } else {
                        popup
                    };
                    let motion = TransformMotion {
                        size: 0.5,
                        center: 0.8,
                        icon: 0.75,
                        content: 0.4,
                        ..Default::default()
                    };
                    width = popup
                        .options
                        .paint(&picture, ctx, layer, &popup.menu, &motion, 0.)
                        .width();
                });
            });
            let layers = ctx
                .data_mut(|d| d.remove_temp::<Vec<(f32, f32)>>(sample))
                .unwrap();
            assert_eq!(layers.len(), 2);
            let (icon_alpha, icon_radius) = layers[0];
            assert_eq!(icon_alpha, 0.25);
            assert!((icon_radius - 50. * 0.75 * width / anchor_width).abs() < 1e-4);
            let (alpha, radius) = layers[1];
            assert!((alpha - 0.4 * panel).abs() < 1e-6);
            assert!((radius - 50. * 0.6 * width / end.width()).abs() < 1e-4);
            let peak = ctx
                .tessellate(output.shapes, output.pixels_per_point)
                .into_iter()
                .find_map(|job| match job.primitive {
                    Primitive::Mesh(mesh) if mesh.texture_id == texture => {
                        mesh.vertices.iter().map(|v| v.color.a()).max()
                    }
                    _ => None,
                })
                .unwrap();
            let expected = material * panel;
            assert!(peak.abs_diff((expected * 255_f32).round() as u8) <= 1);
        }
    }

    #[test]
    fn bounds_sample_cumulative_milliseconds_without_rounding_the_fade() {
        let mut m = TransformMotion::default();
        m.advance(0., 0., true, true, false);
        m.advance(1., 0., true, false, true);
        for (frame, ms) in [16., 33., 50., 66., 83.].into_iter().enumerate() {
            let elapsed = (frame + 1) as f64 / 60.;
            m.advance(1. + elapsed, 1. / 60., false, false, true);
            m.advance(1. + elapsed, 0., false, false, true);
            let expected = |response| {
                let (mut x, mut v) = (1., 0.);
                spring(&mut x, &mut v, ms * 0.001, 0., 0.8, response);
                x
            };
            assert!((m.size - expected(0.28)).abs() < 1e-5);
            assert!((m.center - expected(0.4)).abs() < 1e-5);
            let alpha = (1. - elapsed as f32 / 0.08).max(0.);
            assert!((m.content - alpha).abs() < 1e-5);
        }
    }

    #[test]
    fn material_delay_reverses_without_an_opacity_jump() {
        let mut m = TransformMotion::default();
        m.advance(0., 0., true, true, true);
        m.advance(0.04, 0.04, false, true, true);
        assert!(m.center > m.size && m.size > 0.);
        assert_eq!((m.icon, m.content), (0.5, 0.));
        m.advance(0.09, 0.05, false, true, true);
        assert!((m.content - 0.5).abs() < 1e-5);
        let before = (m.icon, m.content, m.size, m.center);
        m.advance(0.09, 0., true, false, true);
        assert_eq!((m.icon, m.content, m.size, m.center), before);
        m.advance(0.13, 0.04, false, false, true);
        assert!(m.content < before.1 && m.icon == 1.);
        m.advance(0.2, 0.07, false, false, false);
        assert!(m.collapsed());
    }

    #[test]
    fn marked_content_uses_its_own_pivot_clip_and_layer() {
        use egui::{Id, Order, Sense, UiBuilder};
        let ctx = Context::default();
        let button = Rect::from_center_size(pos2(80., 60.), vec2(60., 40.));
        let icon = Rect::from_center_size(pos2(94., 55.), vec2(8., 6.));
        let owner = TSTransform::new(vec2(30., 20.), 2.);
        let output = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ctx.set_transform_layer(ui.layer_id(), owner);
                let anchor = GlassPopupAnchor::show_with_content(ui, |ui, content| {
                    ui.painter().rect_filled(button, 0., Color32::RED);
                    let mut child = ui.new_child(UiBuilder::new());
                    content.mark(&mut child, icon, |ui| {
                        let mut clip = icon;
                        clip.max.x -= 1.;
                        ui.painter()
                            .with_clip_rect(clip)
                            .rect_filled(icon, 0., Color32::GREEN);
                    });

                    // Neither a nested marker nor a foreign layer may replace
                    // this button's mark. The other layer stays visible.
                    let inner = GlassPopupAnchor::show_with_content(ui, |ui, inner| {
                        inner.mark(ui, button, |ui| {
                            ui.painter().rect_filled(button, 0., Color32::BLUE);
                        });
                        ui.interact(button, Id::new("child"), Sense::hover())
                    });
                    assert_ne!(
                        inner.content.unwrap().shapes,
                        content.mark.as_ref().unwrap().shapes
                    );
                    let other = LayerId::new(Order::Middle, Id::new("other"));
                    let mut foreign = ui.new_child(UiBuilder::new().layer_id(other));
                    content.mark(&mut foreign, button, |ui| {
                        ui.painter().rect_filled(button, 0., Color32::YELLOW);
                    });
                    ui.interact(button, Id::new("button"), Sense::click())
                });
                let layer = LayerId::new(Order::Foreground, Id::new("replay"));
                let start = owner * button;
                assert_eq!(anchor.bounds(), start);
                let end =
                    Rect::from_center_size(start.center() + vec2(120., 68.), start.size() * 3.);
                let picture = Picture {
                    area: end,
                    replay: end,
                    palette: crate::Palette::of(ui),
                    mask: Color32::TRANSPARENT,
                    scroll: Id::NULL,
                    rows: crate::list_popup::RecordedRows::capture(
                        ctx,
                        layer,
                        0,
                        ctx.screen_rect(),
                        None,
                    ),
                };
                let popup = GlassTransformPopup::anchored(&anchor);
                let motion = TransformMotion {
                    size: 0.5,
                    center: 0.25,
                    ..Default::default()
                };
                popup
                    .options
                    .paint(&picture, ctx, layer, &popup.menu, &motion, 0.);
            });
        });
        let mut copies = vec![];
        let mut foreign = vec![];
        for item in output.shapes {
            if let egui::Shape::Rect(r) = item.shape {
                assert_ne!(r.fill, Color32::RED);
                assert_ne!(r.fill, Color32::BLUE);
                if r.fill == Color32::GREEN {
                    copies.push((r.rect, item.clip_rect));
                } else if r.fill == Color32::YELLOW {
                    foreign.push(r.rect);
                }
            }
        }
        // Parent scale 2, panel growth 2, center travels one quarter
        // of the distance. The off-center offset must not double again.
        let expected =
            Rect::from_center_size(owner * icon.center() + vec2(30., 17.), icon.size() * 4.);
        let mut clip = expected;
        clip.max.x -= 4.;
        assert_eq!(copies, [(expected, clip)]);
        assert_eq!(foreign, [button]);
    }

    #[test]
    fn marked_anchor_hides_the_button_until_the_transition_finishes() {
        let ctx = Context::default();
        let frame = |time, open, back, mark: bool| {
            let output = ctx.run(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let anchor = GlassPopupAnchor::show_with_content(ui, |ui, content| {
                            let (rect, response) =
                                ui.allocate_exact_size(vec2(96., 44.), egui::Sense::click());
                            let paint = |ui: &Ui, text: &str| {
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    text,
                                    egui::FontId::proportional(12.),
                                    Color32::WHITE,
                                );
                            };
                            paint(ui, "before");
                            if mark {
                                content.mark(ui, rect, |ui| paint(ui, "marked"));
                            } else {
                                paint(ui, "marked");
                            }
                            paint(ui, "after");
                            response
                        });
                        let id = Popup::default_response_id(&anchor.response);
                        if open {
                            Popup::open_id(ctx, id);
                        } else {
                            Popup::close_id(ctx, id);
                        }
                        GlassTransformPopup::anchored(&anchor)
                            .back_progress(back)
                            .show(|ui| ui.label("row"));
                    });
                },
            );
            ["before", "marked", "after"].map(|name| {
                output
                    .shapes
                    .iter()
                    .filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == name))
                    .count()
            })
        };
        assert_eq!(frame(0., false, 0., true), [1, 1, 1]);
        frame(0.1, true, 0., true);
        assert_eq!(frame(0.14, true, 0., true), [0, 1, 0]);
        // Removing the marker for a frame restores the whole-button copy.
        assert_eq!(frame(0.15, true, 0., false), [1, 1, 1]);
        assert_eq!(frame(0.9, true, 0., true), [0, 0, 0]);
        assert_eq!(frame(1., true, 0.5, true), [0, 1, 0]);
        assert_eq!(frame(2., true, 0., true), [0, 0, 0]);
        frame(2.1, false, 0., true);
        assert_eq!(frame(2.2, false, 0., true), [0, 1, 0]);
        assert_eq!(frame(3., false, 0., true), [1, 1, 1]);
    }

    #[test]
    fn only_transparent_anchors_supply_the_custom_row_label_transform() {
        for transparent in [false, true] {
            let ctx = Context::default();
            let frame = |time| {
                let mut result = None;
                let _ = ctx.run(
                    RawInput {
                        time: Some(time),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            let anchor = GlassPopupAnchor::show(ui, |ui| ui.button("Trigger"));
                            Popup::open_id(ctx, Popup::default_response_id(&anchor.response));
                            let mut popup = GlassTransformPopup::anchored(&anchor);
                            if transparent {
                                popup = popup.transparent_anchor();
                            }
                            popup.show(|ui| {
                                let probe = super::super::item::RowProbe::get(ui).unwrap();
                                result = Some((
                                    probe.label_layer.get().copied(),
                                    ctx.layer_transform_to_global(ui.layer_id()),
                                ));
                                ui.add(super::super::GlassPopupItem::new("Updated").selected(true));
                                ui.add(super::super::GlassPopupItem::new("Created"));
                            });
                        });
                    },
                );
                result.unwrap()
            };
            frame(0.);
            frame(0.02);
            let (labels, layer) = frame(0.15);
            assert!(layer.is_some_and(|t| t.scaling > 0. && t.scaling < 1.));
            assert_eq!(labels, layer.filter(|_| transparent));
        }
    }

    #[test]
    fn simplified_anchor_skips_only_the_opening_copy() {
        for simplified in [false, true] {
            let ctx = Context::default();
            let frame = |time, open, preview| {
                let output = ctx.run(
                    RawInput {
                        time: Some(time),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            let anchor = GlassPopupAnchor::show(ui, |ui| ui.button("Trigger"));
                            let id = Popup::default_response_id(&anchor.response);
                            if open {
                                Popup::open_id(ctx, id);
                            } else {
                                Popup::close_id(ctx, id);
                            }
                            GlassTransformPopup::anchored(&anchor)
                                .simplified(simplified)
                                .back_progress(preview)
                                .show(|ui| {
                                    ui.label("Menu row");
                                });
                        });
                    },
                );
                output.shapes.iter().filter(|s| {
                    matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Trigger")
                }).count()
            };
            assert_eq!(frame(0., false, 0.), 1);
            frame(0.1, true, 0.);
            assert_eq!(frame(0.14, true, 0.), usize::from(!simplified));
            assert_eq!(frame(0.9, true, 0.), 0);
            assert_eq!(frame(1., true, 0.5), 1);
            assert_eq!(frame(2., true, 0.), 0);
            frame(2.1, false, 0.);
            assert_eq!(frame(2.2, false, 0.), 1);
            assert_eq!(frame(3., false, 0.), 1);
        }
    }

    #[test]
    fn stacked_parent_keeps_its_picture_and_skips_all_live_widgets() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let frame = |activate: bool, stacked: bool, close: bool| {
            let mut calls = 0;
            let mut open = false;
            let output = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = GlassPopupAnchor::show(ui, |ui| ui.button("Menu"));
                    let id = Popup::default_response_id(&anchor.response);
                    if activate {
                        Popup::open_id(ctx, id);
                    }
                    if close {
                        Popup::close_id(ctx, id);
                    }
                    GlassTransformPopup::anchored(&anchor)
                        .stacked(stacked)
                        .show(|ui| {
                            calls += 1;
                            let rect = ui.allocate_space(vec2(120., 48.)).1;
                            ui.painter().rect_filled(rect, 0., Color32::RED);
                        });
                    open = Popup::is_id_open(ctx, id);
                });
            });
            let red = output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill==Color32::RED));
            (calls, open, red)
        };
        assert!(frame(true, false, false).0 > 0);
        assert!(frame(false, false, false).0 > 0);
        for _ in 0..3 {
            assert_eq!(frame(false, true, false), (0, true, true));
        }
        assert!(frame(false, false, false).0 > 0);
        assert_eq!(frame(false, false, true), (0, false, false));
    }
}
