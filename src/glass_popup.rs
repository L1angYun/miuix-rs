// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassPopup.kt, GlassMotion.kt,
// GlassPopupSurface.kt and PopupPointerInput.kt.

//! An anchored menu. Call it every frame, even after dismissal. Once closed,
//! only its last drawing is replayed, with no interactive widgets or focus.
//!
//! ```
//! fn menu(ui: &mut egui::Ui) {
//!     let anchor = ui.button("Options");
//!     miuix::GlassPopup::new(&anchor).show(|ui| {
//!         if ui.button("Close").clicked() { ui.close(); }
//!     });
//! }
//! ```

use crate::{
    GlassSurface, Palette, VerticalScrollBar,
    list_popup::{RecordedRows, fit_recording, replay_rows, store_popup_with_input, viewport_key},
    typography::TextStyles,
};
use egui::{
    Align, Context, Event, Frame, Id, InnerResponse, LayerId, Margin, PointerButton, Popup,
    PopupCloseBehavior, Rect, Response, ScrollArea, Sense, TouchPhase, Ui,
    emath::{GuiRounding, RectAlign, TSTransform},
    pos2,
    scroll_area::ScrollBarVisibility,
    vec2,
};
use std::f32::consts::TAU;

mod back;
pub use back::*;
mod dropdown;
mod indication;
mod item;
pub use item::GlassPopupItem;
#[cfg(test)]
mod lifecycle_tests;
mod stacked;
mod surface;
mod transform;
pub use dropdown::GlassDropdownPopup;
#[cfg(test)]
pub(crate) use dropdown::row as dropdown_row;
pub(crate) use dropdown::{MenuFocus, MenuRows, divider, measure_rows};
pub use surface::{GlassPopupFrame, GlassPopupPlacement, GlassPopupVisuals};
pub(crate) use transform::origin;
pub use transform::{
    GlassPopupAnchor, GlassPopupAnchorContent, GlassPopupFilter, GlassTransformPopup,
};
pub use transform::{origin as anchor_bounds, place_glass_popup};

// boundsInWindow clips in the owner's coordinates before applying the layer
// transform. A wholly scrolled-out trigger still needs a nonempty resting
// rect for a pending keyboard activation or a transform's closing scale.
pub(crate) fn clipped_anchor(rect: Rect, clip: Rect) -> Rect {
    let visible = rect.intersect(clip);
    if visible.is_positive() { visible } else { rect }
}

/// Install the host's isolated layer compositor for animated glass menus.
/// The callback receives an unattenuated group and a blur radius in physical
/// pixels. With no callback, menus still animate their bounds and opacity.
pub fn set_glass_popup_filter(ctx: &Context, filter: GlassPopupFilter) {
    ctx.data_mut(|data| data.insert_temp(Id::new("miuix.glass.popup.filter"), filter));
}

pub(crate) fn paint_layer(
    painter: &egui::Painter,
    filter: Option<GlassPopupFilter>,
    rect: Rect,
    alpha: f32,
    radius_px: f32,
    draw: impl FnOnce(&egui::Painter),
) {
    if alpha <= 0. {
        return;
    }
    let mut layer = painter.clone();
    if (radius_px > 0.5 || alpha < 1.)
        && let Some(filter) = filter.or_else(|| {
            painter
                .ctx()
                .data(|data| data.get_temp(Id::new("miuix.glass.popup.filter")))
        })
    {
        layer.set_opacity(1.);
        let slot = layer.add(egui::Shape::Noop);
        draw(&layer);
        filter(&layer, slot, rect, alpha, radius_px);
    } else {
        layer.set_opacity(alpha);
        draw(&layer);
    }
}

type ItemClick<'a> = Box<dyn FnOnce((usize, usize)) + 'a>;

/// Glass popup size limits in logical points. Both the primary and cascading
/// panels respect the available space inside the host's safe margins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassPopupSizing {
    pub min_width: f32,
    pub max_width: f32,
    pub max_height: f32,
    pub safe_margin: f32,
}

impl Default for GlassPopupSizing {
    fn default() -> Self {
        Self {
            min_width: 200.,
            max_width: 288.,
            max_height: 416.,
            safe_margin: 12.,
        }
    }
}

impl GlassPopupSizing {
    pub(crate) fn sanitized(self) -> Self {
        let valid = |value: f32, fallback| {
            if value.is_finite() {
                value.max(0.)
            } else {
                fallback
            }
        };
        let defaults = Self::default();
        let max_width = valid(self.max_width, defaults.max_width);
        Self {
            min_width: valid(self.min_width, defaults.min_width).min(max_width),
            max_width,
            max_height: valid(self.max_height, defaults.max_height),
            safe_margin: valid(self.safe_margin, defaults.safe_margin),
        }
    }

    /// Limits for a scrollable menu inside the intersection of the host
    /// and safe window. Round dimensions to pixels and truncate remaining
    /// space after both margins. Invalid display scales use one pixel per point.
    pub fn constrained(self, host: Rect, ppp: f32) -> Self {
        let sizing = self.sanitized();
        let ppp = if ppp.is_finite() && ppp > 0. { ppp } else { 1. };
        let limit = |value: f32, extent: f32| {
            let available = ((extent - 2. * sizing.safe_margin) * ppp).floor().max(0.) / ppp;
            value.round_to_pixels(ppp).min(available)
        };
        let max_width = limit(sizing.max_width, host.width());
        Self {
            min_width: sizing.min_width.round_to_pixels(ppp).min(max_width),
            max_width,
            max_height: limit(sizing.max_height, host.height()),
            safe_margin: sizing.safe_margin,
        }
    }

    /// Largest panel in logical points, including its content padding.
    pub fn maximum(self) -> egui::Vec2 {
        vec2(self.max_width, self.max_height)
    }

    /// Clamp intrinsic content plus padding to the panel limits. Apply
    /// [Self::constrained] first when the host can shrink or move.
    pub fn measure(self, intrinsic: egui::Vec2) -> egui::Vec2 {
        let limits = self.sanitized();
        vec2(
            intrinsic.x.max(limits.min_width).min(limits.max_width),
            intrinsic.y.max(0.).min(limits.max_height),
        )
    }
}

/// Only the current frame owns callbacks. The stored animation never captures
/// application state or an earlier frame's completion handler.
#[derive(Default)]
pub(crate) struct MenuOptions<'a> {
    pub open: Option<bool>,
    pub item: Option<ItemClick<'a>>,
    pub request: Option<Box<dyn FnOnce() + 'a>>,
    pub finished: Option<Box<dyn FnOnce() + 'a>>,
    pub back: f32,
    pub text_styles: Option<TextStyles>,
    pub sizing: Option<GlassPopupSizing>,
    pub preference: bool,
}

// Keep the same controlled and automatic menu contract on all three builders.
macro_rules! menu_options {
    () => {
        /// Set the intrinsic width limits, scrolling height and safe margin.
        pub fn sizing(mut self, sizing: $crate::glass_popup::GlassPopupSizing) -> Self {
            self.options.sizing = Some(sizing.sanitized());
            self
        }

        /// Let the caller own visibility. Ignoring a dismissal request keeps
        /// the menu interactive. Without this option the trigger toggles it.
        pub fn open(mut self, open: bool) -> Self {
            self.options.open = Some(open);
            self
        }

        /// Called before dismissal with the original (group, item) indices,
        /// including when the current selection is activated again.
        pub fn on_item_click(mut self, callback: impl FnOnce((usize, usize)) + 'a) -> Self {
            self.options.item = Some(Box::new(callback));
            self
        }

        /// Called for an outside click, Back or a collapsing selection.
        /// Setting `open(false)` programmatically does not request dismissal.
        pub fn on_dismiss_request(mut self, callback: impl FnOnce() + 'a) -> Self {
            self.options.request = Some(Box::new(callback));
            self
        }

        /// Invoked once after an opened menu finishes closing. Keep calling
        /// the builder through exit. Reopening cancels pending completion.
        pub fn on_dismiss_finished(mut self, callback: impl FnOnce() + 'a) -> Self {
            self.options.finished = Some(Box::new(callback));
            self
        }

        /// Preview predictive back without changing visibility. Reset to zero
        /// to cancel, or close the menu to commit from its current fraction.
        pub fn back_progress(mut self, progress: f32) -> Self {
            if progress.is_finite() {
                self.options.back = progress.clamp(0., 1.);
            }
            self
        }
    };
}
pub(crate) use menu_options;

fn reveal_key(ctx: &Context, id: Id) -> Id {
    viewport_key(ctx, id.with("miuix.glass.reveal"))
}

#[derive(Clone)]
struct Picture {
    area: Rect,
    // Resting bounds in the current host, before push and reveal animations.
    replay: Rect,
    palette: Palette,
    mask: egui::Color32,
    scroll: Id,
    rows: RecordedRows,
}

#[derive(Clone, Default)]
struct Reveal {
    picture: Option<Picture>,
    content_version: Option<Id>,
    custom_probe: egui::Vec2,
    frame: Option<Rect>,
    outside: OutsidePress,
    last: Option<f64>,
    progress: f32,
    speed: f32,
    position: f32,
    travel: f32,
    dropdown: bool,
    alpha: f32,
    from: f32,
    sharpness: f32,
    from_sharpness: f32,
    changed: f64,
    preference_clock: Option<transform::ButtonClock>,
    transform: Option<transform::TransformMotion>,
    open: bool,
    has_opened: bool,
    request_frame: Option<u64>,
    restore_focus: bool,
    back: GlassPopupBackProgress,
}

// A callback can change the caller-owned visibility after it was sampled.
// If egui has already used this frame's passes, wake the otherwise idle host.
fn refresh_visibility(ctx: &Context) {
    ctx.request_discard("Read the caller's updated glass menu visibility");
    if !ctx.will_discard() {
        ctx.request_repaint();
    }
}

impl Reveal {
    // Solve the response 0.33, damping 0.82 spring analytically. A reversal
    // inherits the current velocity. Opacity uses its own linear clock.
    fn update(&mut self, now: f64, open: bool, animate: bool) {
        let mut dt = (now - self.last.replace(now).unwrap_or(now)).clamp(0., 1.) as f32;
        self.has_opened |= open;
        if self.open != open {
            // Idle time before a toggle does not belong to the new target.
            dt = 0.;
        }
        self.back.advance(dt);
        if let Some(motion) = &mut self.transform {
            motion.advance(now, dt, self.open != open, open, animate);
            self.open = open;
            return;
        }
        if self.open != open {
            // PopupLayout publishes the preference's new content to its
            // mounted Scaffold in a SideEffect. Let the host compose that
            // target before sampling transition time zero. A moving arc
            // still reverses immediately with its current velocity.
            if let Some(clock) = &mut self.preference_clock
                && self.speed == 0.
                && self.travel == 0.
            {
                if !open {
                    *clock = transform::ButtonClock::Input;
                } else if *clock != transform::ButtonClock::Mount {
                    // A cancelled exit keeps the mounted host. Its value
                    // must stay hidden even before the first closing sample.
                    *clock = transform::ButtonClock::Running;
                }
            }
            self.from = self.alpha;
            self.from_sharpness = self.sharpness;
            self.changed = now;
            self.open = open;
        }
        let goal = f32::from(open);
        if !animate {
            self.preference_clock = None;
            self.progress = goal;
            self.position = goal;
            self.travel = 0.;
            self.alpha = goal;
            self.sharpness = goal;
            self.speed = 0.;
            return;
        }
        if let Some(clock) = &mut self.preference_clock {
            dt = clock.sample(now, dt, &mut self.changed);
        }
        let duration = if self.dropdown {
            let (size, center) = if open { (0.35, 0.22) } else { (0.22, 0.35) };
            spring(&mut self.progress, &mut self.speed, dt, goal, 0.8, size);
            spring(&mut self.position, &mut self.travel, dt, goal, 0.8, center);
            if open { 0.05 } else { 0.2 }
        } else {
            spring(&mut self.progress, &mut self.speed, dt, goal, 0.82, 0.33);
            if open { 0.2 } else { 0.15 }
        };
        let elapsed = (now - self.changed) as f32;
        let t = (elapsed / duration).clamp(0., 1.);
        self.alpha = egui::lerp(self.from..=goal, t);
        // GlassMotion.arcBlur snaps on entry. A direction reveal runs a
        // separate 200 ms linear blur clock even during the 150 ms fade-out.
        self.sharpness = if self.dropdown && open {
            1.
        } else {
            egui::lerp(self.from_sharpness..=goal, (elapsed / 0.2).clamp(0., 1.))
        };
    }

    fn collapsed(&self) -> bool {
        if self.dropdown {
            // GlassDropdownPopup's lifetime is tied to raw arc bounds,
            // independent of the position, opacity and predictive back.
            self.progress <= 0.0001
        } else {
            self.transform
                .as_ref()
                .map_or(self.progress <= 0.001, |m| m.collapsed())
        }
    }
}

// A drag may cross into the panel. The native host also emits Touch events
// for other contacts; only cancellation of the original down ends this grab.
#[derive(Default, Clone, Copy)]
pub(crate) struct OutsidePress {
    down: bool,
    touch: Option<(egui::TouchDeviceId, egui::TouchId)>,
}

impl OutsidePress {
    fn cancelled_by(self, event: &Event) -> bool {
        matches!(*event,
            Event::Touch { device_id, id, phase: TouchPhase::Cancel, .. }
                if self.touch.is_none_or(|t| t == (device_id, id))
        )
    }
}

pub(crate) fn outside_release(
    outside: &mut OutsidePress,
    events: &[Event],
    host: Rect,
    frame: Option<Rect>,
) -> bool {
    if events
        .iter()
        .any(|e| matches!(e, Event::WindowFocused(false)))
    {
        *outside = OutsidePress::default();
        return false;
    }
    for event in events {
        match *event {
            Event::PointerButton {
                pos,
                pressed: true,
                button: PointerButton::Primary,
                ..
            } => {
                outside.down = host.contains(pos) && frame.is_some_and(|r| !r.contains(pos));
                outside.touch = events.iter().find_map(|event| match *event {
                    Event::Touch {
                        device_id,
                        id,
                        phase: TouchPhase::Start,
                        pos: start,
                        ..
                    } if start == pos => Some((device_id, id)),
                    _ => None,
                });
            }
            Event::PointerButton {
                pressed: false,
                button: PointerButton::Primary,
                ..
            } if outside.down => {
                let press = std::mem::take(outside);
                // A cancelled contact may have produced a synthetic pointer up
                // before the native cancel in the same batch.
                return !events.iter().any(|e| press.cancelled_by(e));
            }
            Event::PointerGone => *outside = OutsidePress::default(),
            _ if outside.cancelled_by(event) => *outside = OutsidePress::default(),
            _ => {}
        }
    }
    false
}

pub(crate) fn dismiss_layer(ui: &Ui, id: Id, host: Rect) {
    ui.interact(host, id.with("dismiss"), Sense::CLICK | Sense::DRAG);
}

// Compose applies verticalScroll *outside* the padding. The padding scrolls
// with the rows and the overlay thumb never takes width from the menu.
pub(crate) fn popup_rows<R>(
    ui: &mut Ui,
    height: f32,
    padding: Margin,
    rtl: bool,
    custom: Option<bool>,
    content: impl FnOnce(&mut Ui) -> R,
) -> (R, Id, egui::Vec2) {
    ui.set_max_height(height);
    ui.spacing_mut().item_spacing.y = 0.;
    let mut area = ScrollArea::vertical();
    if let Some(offset) = stacked::recording_offset(ui) {
        area = area
            .scroll_source(egui::scroll_area::ScrollSource::NONE)
            .scroll_offset(offset);
    }
    let mut scroll = area
        .id_salt(viewport_key(ui.ctx(), Id::new("miuix.glass.scroll")))
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        // With animation enabled egui applies even a zero-duration target
        // after it has positioned the next frame's content. Reduced motion
        // must commit the scroll offset before the next row hit map is built.
        .animated(ui.style().animation_time > 0.)
        .min_scrolled_height(0.)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            Frame::NONE
                .inner_margin(padding)
                .show(ui, |ui| {
                    if let Some(measure_width) = custom {
                        item::RowProbe::scope(ui, rtl, measure_width, content)
                    } else {
                        (content(ui), egui::Vec2::ZERO)
                    }
                })
                .inner
        });
    VerticalScrollBar::new()
        .interactive(false)
        .fade(false)
        .track_padding(Margin::symmetric(0, 16))
        .right_to_left(rtl)
        .attach(ui, &mut scroll);
    (scroll.inner.0, scroll.id, scroll.inner.1)
}

// GlassPopupDefaults keys both the pressed ink and the stack mask to the
// actual background luminance, including custom and dynamic schemes.
fn dark_background(background: egui::Color32) -> bool {
    let [r, g, b, _] = egui::Rgba::from(background).to_rgba_unmultiplied();
    0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5
}

pub(crate) fn spring(
    value: &mut f32,
    velocity: &mut f32,
    dt: f32,
    goal: f32,
    damping: f32,
    response: f32,
) {
    if dt <= 0. || (*value == goal && *velocity == 0.) {
        return;
    }
    let w = TAU / response;
    let k = damping * w;
    let freq = (w * w - k * k).sqrt();
    let decay = (-k * dt).exp();
    let (s, c) = (freq * dt).sin_cos();
    let x = *value - goal;
    // Hover entry is critically damped. sin(wt) / w tends to t at w = 0.
    let step = if freq == 0. { dt } else { s / freq };
    let v = *velocity;
    *value = goal + decay * (x * c + (v + k * x) * step);
    *velocity = decay * (v * c - (w * w * x + k * v) * step);
    if (*value - goal).abs() < 0.001 && velocity.abs() < 0.01 {
        *value = goal;
        *velocity = 0.;
    }
}

// Keep the aligned edge and vertical pivot stationary, including when a
// tall panel has to overlap the anchor. Preserve the spring's overshoot.
fn direction_frame(anchor: Rect, area: Rect, align: Align, align_top: bool, t: f32) -> Rect {
    let t = t.max(0.);
    let width = area.width() * (0.15 + 0.85 * t);
    let height = width * egui::lerp(0.2..=area.height() / area.width().max(0.01), t);
    let x = match align {
        Align::Min => area.left(),
        Align::Center => area.center().x - width * 0.5,
        Align::Max => area.right() - width,
    };
    let pivot = if anchor.top() > area.top() && anchor.bottom() < area.bottom() {
        (anchor.center().y - area.top()) / area.height()
    } else {
        f32::from(!align_top)
    };
    Rect::from_min_size(
        pos2(x, area.top() + (area.height() - height) * pivot),
        vec2(width, height),
    )
}

// Compose scales the row layer around its top-left corner and clips it to
// the panel. Hit testing must follow that same transform during a reveal.
fn row_transform(area: Rect, frame: Rect) -> TSTransform {
    if area == frame || !area.is_positive() || !frame.is_positive() {
        return TSTransform::IDENTITY;
    }
    let scale = frame.width() / area.width();
    TSTransform::new(frame.min.to_vec2() - area.min.to_vec2() * scale, scale)
}

// Both panels draw here, in host coordinates and primary-then-secondary
// order, independently of the transforms on their interactive layers.
pub(crate) fn replay_layer(ctx: &Context, parent: LayerId) -> LayerId {
    let replay = LayerId::new(parent.order, parent.id.with("glass.replay"));
    ctx.set_sublayer(parent, replay);
    replay
}

// ui.close() can arrive after the whole area has registered its widgets.
// On a single-pass host move just that hit map away for the next pointer
// down. The exit picture stays in window coordinates.
pub(crate) fn release_targets(ctx: &Context, layer: LayerId) {
    ctx.request_discard("Release dismissed glass popup targets");
    if !ctx.will_discard() {
        let shift = TSTransform::from_translation(vec2(ctx.screen_rect().width() * 2., 0.));
        let transform = ctx.layer_transform_to_global(layer).unwrap_or_default();
        ctx.set_transform_layer(layer, shift * transform);
        ctx.request_repaint();
    }
}

pub(crate) fn clear_transform(ctx: &Context, layer: LayerId) {
    if ctx.layer_transform_to_global(layer).is_some() {
        ctx.set_transform_layer(layer, TSTransform::IDENTITY);
    }
}

impl Picture {
    fn replay_area(&self, popup: &GlassPopup<'_>) -> Rect {
        let host = popup.host();
        // A transform popup keeps its row recording during stacking and
        // dismissal, but its button may move within an unchanged viewport.
        if !host.is_positive() || (self.rows.host == host && popup.transform.is_none()) {
            return self.area;
        }
        let limits = popup
            .sizing
            .constrained(host, popup.anchor.ctx.pixels_per_point());
        let fit = fit_recording(self.area.size(), limits.maximum());
        popup.placement(host)(self.area.size() * fit)
    }

    fn paint(
        &self,
        ctx: &Context,
        layer: LayerId,
        popup: &GlassPopup<'_>,
        motion: &Reveal,
    ) -> Rect {
        if let (Some(options), Some(m)) = (&popup.transform, &motion.transform) {
            return options.paint(self, ctx, layer, popup, m, motion.back.progress());
        }
        let alpha = motion.back.popup_fraction(motion.alpha);
        let t = motion.back.popup_fraction(motion.progress).max(0.);
        let rect = popup.frame(self.replay, motion);
        if ctx.will_discard() || (popup.dropdown && (alpha <= 0. || (motion.open && t <= 0.1))) {
            return rect;
        }
        let paint = ctx.layer_painter(layer).with_clip_rect(popup.host());
        let glass = popup.face(rect, egui::lerp(4.0..=popup.radius, t));
        let transform = row_transform(self.area, rect);
        let face = |p: &egui::Painter| {
            p.add(glass.popup_face(p, self.palette, rect));
        };
        let rows = |p: &egui::Painter| replay_rows(p, &self.rows.shapes, rect, transform);
        if popup.dropdown {
            // GlassDropdownPopup fades and blurs the entire panel in dp.
            let blur = (1. - motion.back.popup_fraction(motion.sharpness))
                * 30.
                * paint.pixels_per_point();
            paint_layer(&paint, None, rect, alpha, blur, |p| {
                face(p);
                rows(p);
            });
        } else {
            // The directional menu keeps its face sharp. Its row blur is
            // specified in physical pixels, independent of display density.
            face(&paint);
            let blur = (1. - motion.sharpness) * 40.;
            paint_layer(&paint.with_clip_rect(rect), None, rect, alpha, blur, rows);
        }
        rect
    }
}

/// Miuix menu with automatic anchor toggling and an inert exit animation.
#[must_use = "Call show every frame to render the popup"]
pub struct GlassPopup<'a> {
    anchor: &'a Response,
    align: RectAlign,
    surface: GlassSurface,
    resolve_surface: std::cell::Cell<Option<surface::Resolve<'a>>>,
    width: Option<f32>,
    sizing: GlassPopupSizing,
    rtl: bool,
    bounds: Option<Rect>,
    radius: f32,
    padding: Margin,
    dropdown: bool,
    value_anchor: Option<Rect>,
    transform: Option<transform::Options<'a>>,
}

impl<'a> GlassPopup<'a> {
    pub fn new(anchor: &'a Response) -> Self {
        Self {
            anchor,
            align: RectAlign::BOTTOM_END,
            surface: GlassSurface::new(),
            resolve_surface: std::cell::Cell::default(),
            width: None,
            sizing: GlassPopupSizing::default(),
            rtl: false,
            bounds: None,
            radius: 24.,
            padding: Margin::symmetric(0, 8),
            dropdown: false,
            value_anchor: None,
            transform: None,
        }
    }
    pub fn align(mut self, align: RectAlign) -> Self {
        self.align = align;
        self
    }
    /// Mirror the logical horizontal anchor and the scroll indicator.
    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }
    /// Constrain placement and outside gestures to the popup host in global coordinates.
    pub fn window_bounds(mut self, bounds: Rect) -> Self {
        self.bounds = Some(bounds);
        self
    }
    fn edge(&self) -> Align {
        if let Some(value) = self.value_anchor {
            return if value.center().x <= self.host().center().x {
                Align::Min
            } else {
                Align::Max
            };
        }
        match (self.align.child.x(), self.rtl) {
            (Align::Max, true) => Align::Min,
            (Align::Min, true) => Align::Max,
            (edge, _) => edge,
        }
    }
    fn host(&self) -> Rect {
        let screen = self.anchor.ctx.screen_rect();
        self.bounds
            .map_or(screen, |bounds| screen.intersect(bounds))
    }
    fn origin(&self) -> Rect {
        self.value_anchor
            .unwrap_or_else(|| transform::origin(self.anchor))
    }
    fn placement(&self, host: Rect) -> impl Fn(egui::Vec2) -> Rect {
        let gap = self.transform.as_ref().map_or(0., |t| t.gap);
        let origin = self.origin().translate(vec2(0., gap));
        let edge = self.edge();
        let margin = self.sizing.safe_margin;
        move |size| place_glass_popup(origin, host, size, edge, false, margin).rect
    }
    // GlassPopupSurface records the foreground in pixel-aligned coordinates,
    // then translates the whole layer by the fractional part of its position.
    // Otherwise text and icons snap independently before the row is scaled.
    fn row_layout(&self, host: Rect, bounds: Rect) -> Rect {
        if self.transform.is_none() {
            return bounds;
        }
        let ppp = self.anchor.ctx.pixels_per_point();
        let snapped = host.min + (bounds.min - host.min).round_to_pixels(ppp);
        // Area rounds its origin to egui's layout grid. Use that same grid
        // for the shift so aligned rows still replay their shared meshes.
        bounds.translate(snapped.round_ui() - bounds.min.round_ui())
    }

    fn frame(&self, area: Rect, motion: &Reveal) -> Rect {
        if !area.is_positive() {
            return area;
        }
        let anchor = self.origin();
        if let Some(transform) = &motion.transform {
            return transform.frame(anchor, area, motion.back.progress());
        }
        let t = motion.back.popup_fraction(motion.progress).max(0.);
        let position = motion.back.popup_fraction(motion.position);
        if t == 1. && (!self.dropdown || position == 1.) {
            return area;
        }
        let align_top =
            transform::align_top(anchor, self.host(), area.height(), self.sizing.safe_margin);
        if self.dropdown {
            dropdown::arc_frame(
                anchor,
                area,
                self.edge() == Align::Min,
                align_top,
                t,
                position,
            )
        } else {
            direction_frame(anchor, area, self.edge(), align_top, t)
        }
    }
    pub fn surface(mut self, surface: GlassSurface) -> Self {
        self.surface = surface;
        self.resolve_surface = std::cell::Cell::default();
        self
    }

    /// Resolve the surface from the animated panel geometry at paint time,
    /// including during exit. The callback belongs only to this layout pass.
    /// See [GlassPopupVisuals] for a software backdrop example.
    pub fn surface_with(self, resolve: impl FnOnce(GlassPopupFrame) -> GlassSurface + 'a) -> Self {
        self.resolve_surface.set(Some(Box::new(resolve)));
        self
    }

    fn face(&self, rect: Rect, corner_radius: f32) -> GlassSurface {
        let frame = GlassPopupFrame {
            rect,
            corner_radius: corner_radius.max(0.),
        };
        self.resolve_surface
            .take()
            .map_or(self.surface, |resolve| resolve(frame))
            .corner_radius(frame.corner_radius)
    }
    pub fn width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.width = Some(width)
        }
        self
    }
    /// Limit width, height and window margins. A fixed width is still clamped
    /// to these limits, regardless of builder order.
    pub fn sizing(mut self, sizing: GlassPopupSizing) -> Self {
        self.sizing = sizing.sanitized();
        self
    }
    pub fn corner_radius(mut self, radius: f32) -> Self {
        if radius.is_finite() {
            self.radius = radius.max(0.)
        }
        self
    }
    pub fn padding(mut self, padding: Margin) -> Self {
        self.padding = padding;
        self
    }

    /// Returns live row output only while the popup is accepting events.
    /// Call `ui.close()` in a row to dismiss. During exit we retain the
    /// clipped drawing and skip the content closure, including scrollbars.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        self.show_with(MenuOptions::default(), |_, _| egui::Vec2::ZERO, content)
    }

    pub(crate) fn show_with<R>(
        mut self,
        mut options: MenuOptions<'_>,
        measure: impl FnOnce(&Ui, bool) -> egui::Vec2,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        self.sizing = options.sizing.unwrap_or(self.sizing);
        let ctx = &self.anchor.ctx;
        let id = Popup::default_response_id(self.anchor);
        let memory = reveal_key(ctx, id);
        let (mut state, rebound) = ctx.data_mut(|d| {
            let state = d.remove_temp::<Reveal>(memory).unwrap_or_default();
            let rebound = self
                .transform
                .as_ref()
                .and_then(|t| t.take_rebound(d, memory));
            (state, rebound)
        });
        let stacked = self.transform.as_ref().is_some_and(|t| t.stacked);
        let was_open = Popup::is_id_open(ctx, id);
        if !was_open && !state.has_opened && !options.open.unwrap_or_else(|| self.anchor.clicked())
        {
            // Reopening cancels the rebound before the popup captures the button.
            if let Some((anchor, rebound)) = rebound {
                rebound.paint(anchor, memory);
            }
            return None;
        }
        let host = self.host();
        // Host scopes the Area to this viewport while preserving the public popup id.
        let input_host = crate::menus::host::Host::new(ctx, id, host, self.bounds.is_none());
        let layer = input_host.layer;
        let limits = self.sizing.constrained(host, ctx.pixels_per_point());
        let fits = host.is_positive() && limits.maximum().min_elem() > 0.;
        let interactive = options.open.unwrap_or(was_open) && !stacked;
        let back = interactive && ctx.input_mut(crate::nav::take_discrete_back);
        let dismiss = back
            || (interactive
                && was_open
                && (self.anchor.clicked()
                    || ctx.input(|i| {
                        outside_release(&mut state.outside, &i.events, host, state.frame)
                    })));
        if !interactive || dismiss {
            state.outside = OutsidePress::default();
        }
        if let Some(open) = options.open {
            if open {
                Popup::open_id(ctx, id);
            } else {
                Popup::close_id(ctx, id);
            }
        } else if dismiss {
            Popup::close_id(ctx, id);
        } else if was_open || self.anchor.clicked() {
            // Keep the logical popup open even when the stacked primary is inert.
            Popup::open_id(ctx, id);
        }
        let open = Popup::is_id_open(ctx, id);
        if !open || stacked || !fits {
            clear_transform(ctx, layer);
        }
        if !open && !state.has_opened {
            return None;
        }
        let now = ctx.input(|i| i.time);
        let animate = ctx.style().animation_time > 0.;
        state.dropdown = self.dropdown;
        state.back.sync(open, true, open && !stacked, self.dropdown);
        if open && !stacked && options.back > 0. {
            state.back.start(options.back);
        } else if open && animate {
            let response = if self.dropdown { 0.35 } else { 0.4 };
            state.back = state.back.with_reset_spring(0.8, response);
            state.back.cancel();
        } else if !animate {
            state.back.reset();
        }
        let clicked = !state.has_opened && options.open.is_none() && self.anchor.clicked();
        if clicked && options.preference && animate {
            state.preference_clock = Some(transform::ButtonClock::Mount);
        }
        if let Some(options) = &self.transform {
            state
                .transform
                .get_or_insert_default()
                .set_stack(options, animate, clicked);
        } else {
            state.transform = None;
        }
        state.update(now, open, animate);
        let mut response = None;
        let version = self.transform.as_ref().and_then(|t| t.content_version);
        if open && fits && stacked {
            if state.picture.is_none() || (version.is_some() && state.content_version != version) {
                self.record_stacked(&mut state, layer, host, options.text_styles, content);
                state.content_version = version;
            }
        } else if open && fits {
            let height = limits.max_height;
            let start = ctx.graphics_mut(|g| g.entry(layer).next_idx().0);
            let mut captured = None;
            let mut panel = Popup::from_response(self.anchor).id(layer.id);
            let mut expected = panel.get_expected_size().unwrap_or_default();
            if state.custom_probe != egui::Vec2::ZERO {
                let intrinsic = state.custom_probe + self.padding.sum();
                expected.x = self
                    .width
                    .unwrap_or(intrinsic.x)
                    .clamp(limits.min_width, limits.max_width);
                if state.custom_probe.y > 0. {
                    expected.y = intrinsic.y.min(height);
                }
            }
            let width = self
                .width
                .unwrap_or(expected.x)
                .clamp(limits.min_width, limits.max_width);
            let placement = self.placement(host);
            let bounds = placement(vec2(width, expected.y.min(height)));
            let visible = self.frame(bounds, &state);
            let layout_bounds = self.row_layout(host, bounds);
            let transform = row_transform(layout_bounds, visible);
            ctx.set_transform_layer(layer, transform);
            // All glass menus overlap the anchor at the chosen edge. egui's
            // default alternatives would instead move the panel beside it.
            panel = panel
                .anchor(layout_bounds.min)
                .align(RectAlign::BOTTOM_START)
                .align_alternatives(&[])
                .gap(0.);
            response = panel
                // Visibility belongs to the logical id, not this Area id.
                .open(true)
                .frame(Frame::NONE)
                .width(width)
                .close_behavior(PopupCloseBehavior::IgnoreClicks)
                .show(|ui| {
                    let local = transform.inverse();
                    let local_host = local * host;
                    ui.set_clip_rect(local_host);
                    dismiss_layer(ui, id, local_host);
                    if visible.is_positive() {
                        ui.shrink_clip_rect(local * visible);
                    }
                    ui.set_opacity(1.);
                    let palette = Palette::of(ui);
                    let mask = if self.transform.is_some()
                        && dark_background(crate::Colors::of(ui).background)
                    {
                        egui::Color32::BLACK
                    } else {
                        egui::Color32::WHITE
                    };
                    let layout = |ui: &mut Ui| {
                        let flexible = self.width.is_none() && limits.min_width < limits.max_width;
                        let probe = measure(ui, flexible);
                        let custom = (probe == egui::Vec2::ZERO).then_some(flexible);
                        let probe = if custom.is_some() {
                            state.custom_probe
                        } else {
                            probe
                        };
                        let intrinsic = probe + self.padding.sum();
                        let panel = limits.measure(vec2(
                            self.width.unwrap_or(intrinsic.x),
                            if probe.y > 0. { intrinsic.y } else { height },
                        ));
                        ui.set_width(panel.x);
                        popup_rows(ui, panel.y, self.padding, self.rtl, custom, content)
                    };
                    let (inner, scroll, probe) = if let Some(styles) = options.text_styles {
                        styles.scope(ui, layout).inner
                    } else {
                        layout(ui)
                    };
                    if (state.custom_probe - probe).abs().max_elem() > 0.5 / ui.pixels_per_point() {
                        state.custom_probe = probe;
                        ctx.request_discard("Measure custom glass popup rows");
                        if !ctx.will_discard() {
                            ctx.request_repaint();
                        }
                    }
                    captured = Some((palette, mask, scroll, ui.is_sizing_pass()));
                    inner
                });
            // The full-host dismiss target handles presses, but egui scroll
            // areas read wheel deltas separately. Let live rows go first.
            input_host.consume_scroll(ctx);
            if let (Some(r), Some((palette, mask, scroll, sizing_pass))) = (&response, captured) {
                // egui registers the expected Area before measuring the rows.
                // Rebuild even when only its bottom or trailing edge moved,
                // so the old hit map cannot cover a newly exposed control.
                let settled = placement(r.response.rect.size());
                let mut replay = r.response.rect.translate(bounds.min - layout_bounds.min);
                let tolerance = 0.5 / ctx.pixels_per_point();
                if bounds.min.distance(settled.min) > tolerance
                    || (expected - settled.size()).abs().max_elem() > tolerance
                {
                    ctx.request_discard("Align measured glass popup to its anchor");
                    if !ctx.will_discard() {
                        // A single-pass host may already have consumed the
                        // sizing pass. Keep visible rows and targets together.
                        replay = settled;
                        let painted = row_transform(r.response.rect, self.frame(settled, &state));
                        crate::input::transform::replay_ime(ctx, layer, transform, painted);
                        ctx.set_transform_layer(layer, painted);
                        ctx.request_repaint();
                    }
                }
                // egui's first Area pass is invisible and disabled. Never
                // replace the trigger with an empty panel on a single-pass host.
                if !sizing_pass {
                    state.content_version = version;
                    let previous = state.picture.take().map(|p| p.rows);
                    state.picture = Some(Picture {
                        area: r.response.rect,
                        replay,
                        palette,
                        mask,
                        scroll,
                        rows: RecordedRows::capture(ctx, layer, start, host, previous),
                    });
                }
            }
        }
        let row_close = response.as_ref().is_some_and(|r| r.response.should_close());
        if row_close && options.open.is_none() {
            Popup::close_id(ctx, id);
        }
        let requested = dismiss || row_close;
        if requested
            && let Some(request) = options.request.take()
            && state.request_frame != Some(ctx.cumulative_frame_nr())
        {
            // Custom content can still call ui.close() when a controlled
            // owner declines dismissal and egui repeats this layout pass.
            state.request_frame = Some(ctx.cumulative_frame_nr());
            request();
            if options.open.is_some() {
                refresh_visibility(ctx);
            }
        }
        let live = options.open.unwrap_or_else(|| Popup::is_id_open(ctx, id));
        if !live {
            if open {
                release_targets(ctx, layer);
            }
            state.update(now, false, animate);
            if let Some(focused) = ctx.memory(|m| m.focused())
                && ctx
                    .read_response(focused)
                    .is_some_and(|r| r.layer_id == layer)
            {
                ctx.memory_mut(|m| m.surrender_focus(focused));
            }
            if (back || state.restore_focus) && self.anchor.enabled() && !Popup::is_any_open(ctx) {
                self.anchor.request_focus();
            }
        }
        // Controlled dismissal may only become visible on the next pass.
        state.restore_focus = live && back;
        if !live && state.collapsed() {
            let pending = self
                .transform
                .as_ref()
                .filter(|_| animate)
                .and_then(|transform| transform.prepare_rebound(&state));
            if let Some(picture) = state.picture.take() {
                ctx.data_mut(|d| d.remove::<egui::scroll_area::State>(picture.scroll));
            }
            if open {
                // A single-pass immediate dismissal can leave the hit map
                // shifted offscreen. Watch it without retaining the drawing.
                store_popup_with_input(ctx, memory, None::<Reveal>, [None; 2], Some(layer));
            }
            // State was removed before layout. Do not reinsert the latch,
            // even if the completion callback requests another layout pass.
            if state.has_opened
                && let Some(finished) = options.finished
            {
                finished();
                if options.open.is_some() && !Popup::is_id_open(ctx, id) {
                    refresh_visibility(ctx);
                }
            }
            // A completion handler may open a replacement on the same
            // anchor in this pass. Let it capture the untouched button.
            if let Some((anchor, rebound)) = pending
                && !Popup::is_id_open(ctx, id)
            {
                rebound.paint(anchor, memory);
            }
            return response;
        }
        // Stacked and exiting panels share the same visual replay path.
        if response.is_none()
            && let Some(picture) = &mut state.picture
        {
            picture.rows.refresh(ctx);
            picture.replay = picture.replay_area(&self);
        }
        if !fits {
            state.frame = None;
        } else if let Some(picture) = &state.picture {
            state.frame = Some(picture.paint(ctx, replay_layer(ctx, layer), &self, &state));
        }
        if let Some(motion) = &state.transform {
            if !live || !motion.settled() || state.back.is_recovering() {
                ctx.request_repaint();
            }
        } else if !live
            || state.back.is_recovering()
            || state.alpha < 1.
            || state.sharpness < 1.
            || state.progress != 1.
            || state.speed != 0.
            || (self.dropdown && (state.position != 1. || state.travel != 0.))
        {
            ctx.request_repaint();
        }
        let scroll = state.picture.as_ref().map(|picture| picture.scroll);
        let input = ctx.layer_transform_to_global(layer).map(|_| layer);
        store_popup_with_input(ctx, memory, Some(state), [scroll, None], input);
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Event, Modifiers, PointerButton, Pos2, RawInput, Sense, epaint::ClippedShape,
    };
    use std::sync::Arc;

    #[test]
    fn settled_replay_keeps_the_shared_mesh_and_zero_opacity_emits_nothing() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(pos2(24., 30.), vec2(80., 22.));
        let mut mesh = egui::Mesh::default();
        mesh.add_colored_rect(rect, egui::Color32::WHITE);
        let mesh = Arc::new(mesh);
        let rows = [ClippedShape {
            clip_rect: rect,
            shape: egui::Shape::Mesh(mesh.clone()),
        }];
        let output = ctx.run(RawInput::default(), |ctx| {
            let mut painter = ctx.layer_painter(LayerId::background());
            replay_rows(&painter, &rows, rect, TSTransform::IDENTITY);
            let count = || ctx.graphics_mut(|g| g.entry(LayerId::background()).next_idx().0);
            let before = count();
            painter.set_opacity(0.);
            replay_rows(&painter, &rows, rect, TSTransform::IDENTITY);
            assert_eq!(count(), before);
        });
        assert!(output.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Mesh(other) if Arc::ptr_eq(&mesh, other))
        }));
    }

    #[test]
    fn reveal_keeps_the_aligned_edge_and_the_overlapping_anchor_pivot() {
        let full = Rect::from_min_size(pos2(10., 80.), vec2(200., 100.));
        let above = Rect::from_min_size(pos2(190., 40.), vec2(20., 20.));
        let tiny = direction_frame(above, full, Align::Max, true, 0.);
        assert_eq!(tiny.right_top(), full.right_top());
        assert!((tiny.height() - 6.).abs() < 0.01);
        let overlap = Rect::from_center_size(full.center(), vec2(20., 20.));
        assert_eq!(
            direction_frame(overlap, full, Align::Center, true, 0.5).center(),
            full.center()
        );
        assert!(direction_frame(above, full, Align::Min, true, 1.02).width() > full.width());
    }

    #[test]
    fn a_short_panel_keeps_the_chosen_edge_even_inside_a_taller_trigger() {
        let host = Rect::from_min_size(Pos2::ZERO, vec2(400., 600.));
        let anchor = Rect::from_min_size(pos2(40., 140.), vec2(180., 92.));
        let placement = place_glass_popup(anchor, host, vec2(200., 64.), Align::Min, false, 12.);
        let full = placement.rect;
        let top = placement.align_top;
        assert!(anchor.center().y > full.center().y);
        assert_eq!(
            direction_frame(anchor, full, Align::Min, top, 0.).top(),
            anchor.top()
        );
        assert_eq!(
            dropdown::arc_frame(anchor, full, true, top, 0., 0.).top(),
            anchor.top()
        );
    }

    #[test]
    fn interrupted_motion_retains_progress_and_fades_with_separate_durations() {
        let mut anim = Reveal::default();
        anim.update(0., true, true);
        anim.update(0.1, true, true);
        assert_eq!(anim.alpha, 0.5);
        let before = (anim.progress, anim.speed);
        anim.update(0.1, false, true);
        assert_eq!((anim.progress, anim.speed), before);
        anim.update(0.175, false, true);
        assert!((anim.alpha - 0.25).abs() < 1e-5);
        assert!((anim.sharpness - 0.3125).abs() < 1e-5);
        anim.update(0.25, false, true);
        assert_eq!(anim.alpha, 0.);
        assert!((anim.sharpness - 0.125).abs() < 1e-5);
        anim.update(0.25, true, false);
        assert_eq!((anim.alpha, anim.progress, anim.speed), (1., 1., 0.));
    }

    #[test]
    fn outside_exit_replays_rows_without_stealing_the_next_press() {
        assert_exit(false, false);
    }

    #[test]
    fn selected_exit_releases_the_whole_menu_including_its_scroll_target() {
        assert_exit(true, false);
        assert_exit(true, true);
    }

    fn assert_exit(select: bool, single_pass: bool) {
        let ctx = Context::default();
        if single_pass {
            ctx.options_mut(|options| options.max_passes = 1.try_into().unwrap());
        }
        let mut time = 0.;
        let mut under_clicks = 0;
        let mut calls = 0;
        let mut inside = Pos2::ZERO;
        let mut anchor = Pos2::ZERO;
        let mut frame = |pointer: Option<(Pos2, bool)>| {
            time += 1. / 60.;
            let events = pointer.map_or_else(Vec::new, |(pos, pressed)| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ]
            });
            let out = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let trigger = ui.button("Menu");
                        anchor = trigger.rect.center();
                        let (_, under) =
                            ui.allocate_exact_size(ui.available_size(), Sense::click());
                        under_clicks += usize::from(under.clicked());
                        GlassPopup::new(&trigger)
                            .align(RectAlign::BOTTOM_START)
                            .show(|ui| {
                                calls += 1;
                                let (r, row) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 48.),
                                    Sense::click(),
                                );
                                inside = r.center();
                                if row.clicked() {
                                    ui.close();
                                }
                                ui.painter().rect_filled(r, 0., egui::Color32::RED);
                            });
                    });
                },
            );
            let red = out.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Rect(r) if r.fill.r()>0 && r.fill.g()==0 && r.fill.b()==0)
            });
            (anchor, inside, under_clicks, calls, red)
        };
        let trigger = frame(None).0;
        frame(Some((trigger, true)));
        frame(Some((trigger, false)));
        for _ in 0..34 {
            frame(None);
        }
        let (_, inside, _, calls, red) = frame(None);
        assert!(calls > 0 && red, "menu contents should be visible");
        let outside = if select { inside } else { pos2(320., 420.) };
        frame(Some((outside, true)));
        let (_, _, clicked, closed, red) = frame(Some((outside, false)));
        assert_eq!(clicked, 0, "the first outside release only dismisses");
        assert!(red);
        frame(Some((inside, true)));
        let (_, _, clicked, after, red) = frame(Some((inside, false)));
        assert_eq!(closed, after, "closing rows must not run their content");
        assert!(red, "row remains visible during the exit");
        assert_eq!(clicked, 1, "the next press must reach the page");
        for _ in 0..12 {
            frame(None);
        }
        assert!(!frame(None).4);
    }
}
