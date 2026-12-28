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

use crate::{GlassSurface, Palette, VerticalScrollBar, typography::TextStyles};
use egui::{
    Align, Context, Event, Frame, Id, InnerResponse, LayerId, Margin, Order, PointerButton, Popup,
    PopupCloseBehavior, Rect, Response, ScrollArea, Sense, TouchPhase, Ui,
    emath::{RectAlign, TSTransform},
    epaint::ClippedShape,
    pos2,
    scroll_area::ScrollBarVisibility,
    vec2,
};
use std::{f32::consts::TAU, sync::Arc};

mod back;
pub use back::*;
mod dropdown;
#[cfg(test)]
mod lifecycle_tests;
mod transform;
pub use dropdown::GlassDropdownPopup;
pub(crate) use dropdown::{row as dropdown_row, row_width};
pub(crate) use transform::origin;
pub use transform::{GlassPopupAnchor, GlassPopupFilter, GlassTransformPopup};

type ItemClick<'a> = Box<dyn FnOnce((usize, usize)) + 'a>;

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
}

// Keep the same controlled and automatic menu contract on all three builders.
macro_rules! menu_options {
    () => {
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

#[derive(Clone)]
struct Picture {
    area: Rect,
    palette: Palette,
    rows: Arc<[ClippedShape]>,
    _textures: crate::icon::RecordedTextures,
}

#[derive(Clone, Default)]
struct Reveal {
    picture: Option<Picture>,
    frame: Option<Rect>,
    outside: bool,
    last: Option<f64>,
    progress: f32,
    speed: f32,
    position: f32,
    travel: f32,
    dropdown: bool,
    alpha: f32,
    from: f32,
    changed: f64,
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
            self.from = self.alpha;
            self.changed = now;
            self.open = open;
        }
        let goal = f32::from(open);
        if !animate {
            self.progress = goal;
            self.position = goal;
            self.travel = 0.;
            self.alpha = goal;
            self.speed = 0.;
            return;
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
        let t = ((now - self.changed) as f32 / duration).clamp(0., 1.);
        self.alpha = egui::lerp(self.from..=goal, t);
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

// Both surfaces own an outside gesture from the initial down until its
// release. A drag may cross into the panel. Cancelled touches never dismiss.
pub(crate) fn outside_release(
    outside: &mut bool,
    events: &[Event],
    host: Rect,
    frame: Option<Rect>,
) -> bool {
    if events.iter().any(|e| {
        matches!(
            e,
            Event::Touch {
                phase: TouchPhase::Cancel,
                ..
            } | Event::WindowFocused(false)
        )
    }) {
        *outside = false;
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
                *outside = host.contains(pos) && frame.is_some_and(|r| !r.contains(pos));
            }
            Event::PointerButton {
                pressed: false,
                button: PointerButton::Primary,
                ..
            } if std::mem::take(outside) => return true,
            Event::PointerGone => *outside = false,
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
    content: impl FnOnce(&mut Ui) -> R,
) -> (R, Id) {
    ui.set_max_height(height);
    ui.spacing_mut().item_spacing.y = 0.;
    let mut scroll = ScrollArea::vertical()
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        .min_scrolled_height(0.)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            Frame::NONE.inner_margin(padding).show(ui, content).inner
        });
    VerticalScrollBar::new()
        .interactive(false)
        .fade(false)
        .track_padding(Margin::symmetric(0, 16))
        .right_to_left(rtl)
        .attach(ui, &mut scroll);
    (scroll.inner, scroll.id)
}

pub(crate) fn spring(
    value: &mut f32,
    velocity: &mut f32,
    dt: f32,
    goal: f32,
    damping: f32,
    response: f32,
) {
    let w = TAU / response;
    let k = damping * w;
    let freq = (w * w - k * k).sqrt();
    let decay = (-k * dt).exp();
    let (s, c) = (freq * dt).sin_cos();
    let x = *value - goal;
    let b = (*velocity + k * x) / freq;
    *value = goal + decay * (x * c + b * s);
    *velocity = decay * (*velocity * c - (x * freq + k * b) * s);
    if (*value - goal).abs() < 0.001 && velocity.abs() < 0.01 {
        *value = goal;
        *velocity = 0.;
    }
}

// Keep the aligned edge and vertical pivot stationary, including when a
// tall panel has to overlap the anchor. Preserve the spring's overshoot.
fn direction_frame(anchor: Rect, area: Rect, align: Align, t: f32) -> Rect {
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
        f32::from(anchor.center().y > area.center().y)
    };
    Rect::from_min_size(
        pos2(x, area.top() + (area.height() - height) * pivot),
        vec2(width, height),
    )
}

impl Picture {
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
        let rect = if popup.dropdown {
            dropdown::arc_frame(
                popup.origin(),
                self.area,
                popup.edge() == Align::Min,
                t,
                motion.back.popup_fraction(motion.position),
            )
        } else {
            direction_frame(popup.origin(), self.area, popup.edge(), t)
        };
        if popup.dropdown && (alpha <= 0. || (motion.open && t <= 0.1)) {
            return rect;
        }
        let mut paint = ctx.layer_painter(layer);
        // Only the dropdown fades the entire panel. The directional menu
        // reveals a solid surface and fades its contents independently.
        if popup.dropdown {
            paint.set_opacity(alpha);
        }
        let glass = popup
            .surface
            .corner_radius(egui::lerp(4.0..=popup.radius, t));
        paint.add(glass.popup_face(&paint, self.palette, rect));
        paint.set_opacity(alpha);
        let scale = if popup.dropdown {
            0.69 + 0.31 * t
        } else {
            0.15 + 0.85 * t
        };
        let offset = rect.min.to_vec2() - self.area.min.to_vec2() * scale;
        let transform = TSTransform::new(offset, scale);
        // Sample the texture again at the current panel bounds. Scale
        // only the row display list, including the scroll thumb.
        for row in self.rows.iter() {
            let clip = rect.intersect(transform.mul_rect(row.clip_rect));
            if !clip.is_positive() {
                continue;
            }
            let mut shape = row.shape.clone();
            shape.transform(transform);
            paint.with_clip_rect(clip).add(shape);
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
    width: Option<f32>,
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
            width: None,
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
    pub fn surface(mut self, surface: GlassSurface) -> Self {
        self.surface = surface;
        self
    }
    pub fn width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.width = Some(width.clamp(200., 288.))
        }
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
        self.show_with(MenuOptions::default(), |_| 0., content)
    }

    pub(crate) fn show_with<R>(
        self,
        mut options: MenuOptions<'_>,
        measure: impl FnOnce(&Ui) -> f32,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        let ctx = &self.anchor.ctx;
        let id = Popup::default_response_id(self.anchor);
        let layer = LayerId::new(Order::Foreground, id);
        let memory = id.with("miuix.glass.reveal");
        let mut state = ctx
            .data_mut(|d| d.remove_temp::<Reveal>(memory))
            .unwrap_or_default();
        let stacked = self.transform.as_ref().is_some_and(|t| t.stacked);
        let was_open = Popup::is_id_open(ctx, id);
        let host = self.host();
        let interactive = options.open.unwrap_or(was_open) && !stacked;
        let back = interactive
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::BrowserBack)
            });
        let dismiss = back
            || (interactive
                && was_open
                && (self.anchor.clicked()
                    || ctx.input(|i| {
                        outside_release(&mut state.outside, &i.events, host, state.frame)
                    })));
        if !interactive || dismiss {
            state.outside = false;
        }
        if let Some(open) = options.open {
            if open {
                Popup::open_id(ctx, id);
            } else {
                Popup::close_id(ctx, id);
            }
        } else if stacked && was_open {
            // Only the secondary layer owns dismissal and input targets.
            Popup::open_id(ctx, id);
        } else if dismiss {
            Popup::close_id(ctx, id);
        } else if self.anchor.clicked() && !was_open {
            Popup::open_id(ctx, id);
        }
        let open = Popup::is_id_open(ctx, id);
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
        if let Some(options) = &self.transform {
            state
                .transform
                .get_or_insert_default()
                .set_stack(options, animate);
        } else {
            state.transform = None;
        }
        state.update(now, open, animate);
        let mut response = None;
        if open && host.is_positive() && (!stacked || state.picture.is_none()) {
            let available = (host.size() - vec2(24., 24.)).max(egui::Vec2::splat(1.));
            let height = available.y.min(416.);
            let start = ctx.graphics_mut(|g| g.entry(layer).next_idx().0);
            let mut colors = None;
            let mut panel = Popup::from_response(self.anchor);
            let expected = panel.get_expected_size().unwrap_or_default();
            let width = self
                .width
                .unwrap_or(expected.x.clamp(200., 288.))
                .min(available.x);
            let gap = self.transform.as_ref().map_or(0., |t| t.gap);
            let origin = self.origin().translate(vec2(0., gap));
            let placement = |size| transform::place(origin, host, size, self.edge(), false);
            let bounds = placement(vec2(width, expected.y.min(height)));
            // All glass menus overlap the anchor at the chosen edge. egui's
            // default alternatives would instead move the panel beside it.
            panel = panel
                .anchor(bounds.min)
                .align(RectAlign::BOTTOM_START)
                .align_alternatives(&[])
                .gap(0.);
            panel = if options.open.is_some() {
                // The response still reports ui.close(), but egui
                // must not change the caller's chosen visibility.
                panel.open(true)
            } else {
                panel.open_memory(None)
            };
            response = panel
                .frame(Frame::NONE)
                .width(width)
                .close_behavior(PopupCloseBehavior::IgnoreClicks)
                .show(|ui| {
                    ui.set_clip_rect(host);
                    dismiss_layer(ui, id, host);
                    ui.set_opacity(1.);
                    colors = Some(Palette::of(ui));
                    let layout = |ui: &mut Ui| {
                        let width = self.width.unwrap_or_else(|| measure(ui).clamp(200., 288.));
                        ui.set_width(width.min(available.x));
                        popup_rows(ui, height, self.padding, self.rtl, content).0
                    };
                    if let Some(styles) = options.text_styles {
                        styles.scope(ui, layout).inner
                    } else {
                        layout(ui)
                    }
                });
            if let (Some(r), Some(palette)) = (&response, colors) {
                // egui registers the expected Area before measuring the rows.
                // Rebuild even when only its bottom or trailing edge moved,
                // so the old hit map cannot cover a newly exposed control.
                let settled = placement(r.response.rect.size());
                let tolerance = 0.5 / ctx.pixels_per_point();
                if bounds.min.distance(settled.min) > tolerance
                    || (expected - settled.size()).abs().max_elem() > tolerance
                {
                    ctx.request_discard("Align measured glass popup to its anchor");
                }
                let rows = ctx.graphics_mut(|g| {
                    let list = g.entry(layer);
                    let shapes: Arc<[ClippedShape]> =
                        list.all_entries().skip(start).cloned().collect();
                    for idx in start..list.next_idx().0 {
                        list.reset_shape(egui::layers::ShapeIdx(idx));
                    }
                    shapes
                });
                state.picture = Some(Picture {
                    area: r.response.rect,
                    palette,
                    _textures: crate::icon::RecordedTextures::capture(ctx, &rows),
                    rows,
                });
            }
        }
        let requested = dismiss || response.as_ref().is_some_and(|r| r.response.should_close());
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
                // A custom row can dismiss during layout, after its entire
                // subtree joined egui's hit map. Rebuild this frame with
                // only the picture, before the next pointer-down is tested.
                ctx.request_discard("Remove dismissed glass popup targets");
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
            return response;
        }
        if let Some(picture) = &state.picture {
            state.frame = Some(picture.paint(ctx, layer, &self, &state));
        }
        if let Some(motion) = &state.transform {
            if !live || !motion.settled() || state.back.is_recovering() {
                ctx.request_repaint();
            }
        } else if !live
            || state.back.is_recovering()
            || state.alpha < 1.
            || state.progress != 1.
            || state.speed != 0.
            || (self.dropdown && state.position != 1.)
        {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(memory, state));
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Event, Modifiers, PointerButton, Pos2, RawInput, Sense};

    #[test]
    fn reveal_keeps_the_aligned_edge_and_the_overlapping_anchor_pivot() {
        let full = Rect::from_min_size(pos2(10., 80.), vec2(200., 100.));
        let above = Rect::from_min_size(pos2(190., 40.), vec2(20., 20.));
        let tiny = direction_frame(above, full, Align::Max, 0.);
        assert_eq!(tiny.right_top(), full.right_top());
        assert!((tiny.height() - 6.).abs() < 0.01);
        let overlap = Rect::from_center_size(full.center(), vec2(20., 20.));
        assert_eq!(
            direction_frame(overlap, full, Align::Center, 0.5).center(),
            full.center()
        );
        assert!(direction_frame(above, full, Align::Min, 1.02).width() > full.width());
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
        anim.update(0.25, false, true);
        assert_eq!(anim.alpha, 0.);
        anim.update(0.25, true, false);
        assert_eq!((anim.alpha, anim.progress, anim.speed), (1., 1., 0.));
    }

    #[test]
    fn outside_exit_replays_rows_without_stealing_the_next_press() {
        assert_exit(false);
    }

    #[test]
    fn selected_exit_releases_the_whole_menu_including_its_scroll_target() {
        assert_exit(true);
    }

    fn assert_exit(select: bool) {
        let ctx = Context::default();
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
