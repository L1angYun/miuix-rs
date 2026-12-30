// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/ScrollBar.kt, originally licensed under Apache-2.0.

//! Shared overlay scrollbars and adapters for both scrolling axes.

use std::{hash::Hash, time::Duration};

use egui::{
    Color32, CursorIcon, Id, Key, Margin, PointerButton, Rect, Response, Sense, Ui, WidgetInfo,
    epaint::MarginF32, pos2, scroll_area::ScrollAreaOutput, vec2,
};

use super::scroll_area;
use crate::{Palette, Squircle, fast_out_slow_in};

mod lazy_list;
pub use lazy_list::LazyListScrollAdapter;

const THUMB_WIDTH: f32 = 3.64;
const DRAG_WIDTH: f32 = 6.;
const END_PADDING: f32 = 3.46;
const MIN_LENGTH: f32 = 36.;
const TOUCH_WIDTH: f32 = 24.;
const ANIMATION_TIME: f32 = 0.15;
const FADE_DELAY: f64 = 1.;
const FADE_DURATION: f64 = 0.5;

/// Scroll metrics and visual offsets in egui points.
pub trait ScrollBarAdapter {
    fn scroll_offset(&self) -> f32;
    fn content_size(&self) -> f32;
    fn viewport_size(&self) -> f32;
    fn scroll_to(&mut self, offset: f32);

    /// Whether the reported size is an estimate based on the current layout.
    /// Changes to such estimates start a thumb tween on the next frame clock.
    fn is_content_size_estimated(&self) -> bool {
        false
    }

    fn max_scroll_offset(&self) -> f32 {
        let content = self.content_size();
        let viewport = self.viewport_size();
        if content.is_finite() && viewport.is_finite() && viewport > 0. {
            (content - viewport).max(0.)
        } else {
            0.
        }
    }
}

/// Adapter for a horizontal offset, content width and viewport width.
pub type HorizontalScrollAdapter<'a> = ScrollOffsetAdapter<'a>;
/// Adapter for a vertical offset, content height and viewport height.
pub type VerticalScrollAdapter<'a> = ScrollOffsetAdapter<'a>;

/// An adapter backed by a borrowed scroll offset in logical points.
#[derive(Debug)]
pub struct ScrollOffsetAdapter<'a> {
    offset: &'a mut f32,
    content: f32,
    viewport: f32,
    reverse: bool,
}

impl<'a> ScrollOffsetAdapter<'a> {
    pub fn new(offset: &'a mut f32, content_size: f32, viewport_size: f32) -> Self {
        Self {
            offset,
            content: content_size,
            viewport: viewport_size,
            reverse: false,
        }
    }

    /// Translate between reversed logical offsets and visual offsets.
    pub fn reverse_layout(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    fn translate(&self, offset: f32) -> f32 {
        let max = self.max_scroll_offset();
        let offset = offset.max(0.).min(max);
        if self.reverse { max - offset } else { offset }
    }
}

impl ScrollBarAdapter for ScrollOffsetAdapter<'_> {
    fn scroll_offset(&self) -> f32 {
        self.translate(*self.offset)
    }

    fn content_size(&self) -> f32 {
        self.content
    }

    fn viewport_size(&self) -> f32 {
        self.viewport
    }

    fn scroll_to(&mut self, offset: f32) {
        if self.max_scroll_offset() > 0. && offset.is_finite() {
            *self.offset = self.translate(offset);
        }
    }
}

/// A floating bottom scrollbar that leaves the content viewport unchanged.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::HorizontalScrollBar;
/// HorizontalScrollBar::new().fade(false).show(ui, |ui| {
///     ui.horizontal(|ui| {
///         for index in 0..50 { ui.label(format!("Photo {index}")); }
///     });
/// });
/// # }
/// ```
pub type HorizontalScrollBar = ScrollBar<true>;
/// A floating scrollbar at the trailing edge of a vertical viewport.
pub type VerticalScrollBar = ScrollBar<false>;

/// Common implementation of [VerticalScrollBar] and [HorizontalScrollBar].
#[derive(Clone, Copy, Debug)]
#[must_use = "call show, attach or show_adapter to display a scrollbar"]
pub struct ScrollBar<const HORIZONTAL: bool> {
    fade: bool,
    pub(super) interactive: bool,
    padding: [f32; 2],
    color: Option<Color32>,
    track: Option<Color32>,
    width: f32,
    min_length: f32,
    end_padding: f32,
    radius: Option<f32>,
    rtl: Option<bool>,
    reverse: bool,
    salt: Option<Id>,
}

impl<const HORIZONTAL: bool> Default for ScrollBar<HORIZONTAL> {
    fn default() -> Self {
        Self {
            fade: true,
            interactive: true,
            padding: [0.; 2],
            color: None,
            track: None,
            width: THUMB_WIDTH,
            min_length: MIN_LENGTH,
            end_padding: END_PADDING,
            radius: None,
            rtl: None,
            reverse: false,
            salt: None,
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    span: f32,
    previous: f32,
    unscrolled: f64,
}

impl Drag {
    fn target(&mut self, x: f32, track: Track, offset: f32) -> f32 {
        let dx = x - std::mem::replace(&mut self.previous, x);
        // ScrollBar.kt freezes only dragTrackLengthPx at pointer down.
        // The animated thumb length, scroll range and offset remain live.
        let travel = f64::from(self.span - track.length);
        if dx == 0. || travel <= 0. || track.max <= 0. {
            return offset;
        }
        let delta = f64::from(if track.rtl { -dx } else { dx });
        let scale = travel / f64::from(track.max);
        let current = scale * f64::from(offset);
        let target = (current + delta + self.unscrolled).clamp(0., travel);
        self.unscrolled += delta - (target - current);
        (target / scale) as f32
    }
}

#[derive(Clone, Copy)]
enum TweenStart {
    Idle,
    Pending(u64),
    Running(f64),
}

#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: TweenStart,
}

impl Tween {
    fn at(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            start: TweenStart::Idle,
        }
    }

    fn sample(
        &mut self,
        ui: &Ui,
        now: f64,
        target: f32,
        threshold: f32,
        defer_from_frame: Option<u64>,
    ) -> f32 {
        if ui.style().animation_time <= 0. {
            *self = Self::at(target);
            return target;
        }
        let t = match self.start {
            TweenStart::Idle => 1.,
            TweenStart::Running(start) => (now - start) as f32 / ANIMATION_TIME,
            // ScrollBar.kt launches animate from draw. Its first frame-clock
            // sample sets time zero. A repeat layout pass is still that draw.
            TweenStart::Pending(frame) => {
                if defer_from_frame != Some(frame) {
                    self.start = TweenStart::Running(now);
                }
                0.
            }
        };
        let value = egui::lerp(self.from..=self.to, fast_out_slow_in(t.clamp(0., 1.)));
        if target != self.to && (target - self.to).abs() >= threshold {
            *self = Self {
                from: value,
                to: target,
                start: defer_from_frame.map_or(TweenStart::Running(now), TweenStart::Pending),
            };
        } else if t >= 1. {
            // Subpixel length changes settle directly once idle.
            *self = Self::at(target);
            return target;
        }
        ui.ctx().request_repaint();
        value
    }
}

#[derive(Clone, Copy)]
struct BarState {
    offset: f32,
    activity: f64,
    fade: bool,
    active: bool,
    length: Tween,
    highlight: Tween,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
struct Track {
    start: f32,
    span: f32,
    length: f32,
    max: f32,
    rtl: bool,
}

impl Track {
    fn travel(self) -> f32 {
        self.span - self.length
    }

    fn thumb_start(self, offset: f32) -> f32 {
        let fraction = (offset / self.max).clamp(0., 1.);
        let fraction = if self.rtl { 1. - fraction } else { fraction };
        self.start + fraction * self.travel()
    }

    fn grab(self, x: f32, offset: f32, touch: bool) -> Option<(Drag, f32)> {
        let left = self.thumb_start(offset);
        let start = if (left..=left + self.length).contains(&x) {
            offset
        } else if touch {
            return None;
        } else {
            let fraction = ((x - self.start - self.length / 2.) / self.travel()).clamp(0., 1.);
            self.max * if self.rtl { 1. - fraction } else { fraction }
        };
        Some((
            Drag {
                span: self.span,
                previous: x,
                unscrolled: 0.,
            },
            start,
        ))
    }
}

impl ScrollBar<false> {
    /// Like [Self::show], with title motion on thumb drags and track jumps.
    /// The viewport holds the **body only**. Call [crate::TopAppBarState::advance]
    /// before painting the title, and pass other gestures through its nested
    /// scroll methods. Do not feed the combined title + body position back
    /// into this adapter. Pinned titles are ignored.
    ///
    /// ```
    /// # fn page(ui: &mut egui::Ui, title: &mut miuix::TopAppBarState) {
    /// let bar = miuix::TopAppBar::new("Account");
    /// title.set_travel(bar.title_travel(ui));
    /// title.advance(ui);
    /// bar.scroll_state(title).show(ui, |_| {}, |_| {});
    /// miuix::VerticalScrollBar::new().show_with_top_app_bar(ui, title, |list| {
    ///     for i in 0..100 { list.label(format!("Item {i}")); }
    /// });
    /// # }
    /// ```
    pub fn show_with_top_app_bar<R>(
        self,
        ui: &mut Ui,
        title: &mut crate::TopAppBarState,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> ScrollAreaOutput<R> {
        self.show_impl(ui, Some(title), content)
    }

    /// Like [Self::attach], coordinating an independent title as in [Self::show_with_top_app_bar].
    pub fn attach_with_top_app_bar<R>(
        self,
        ui: &mut Ui,
        out: &mut ScrollAreaOutput<R>,
        title: &mut crate::TopAppBarState,
    ) -> Option<Response> {
        self.attach_impl(ui, out, Some(title))
    }

    /// Standalone adapter strip with the title behavior of [Self::show_with_top_app_bar].
    pub fn show_adapter_with_top_app_bar(
        self,
        ui: &mut Ui,
        adapter: &mut dyn ScrollBarAdapter,
        title: &mut crate::TopAppBarState,
    ) -> Option<Response> {
        self.show_adapter_impl(ui, adapter, Some(title))
    }

    /// Overlay a custom viewport. The title follows the adapter's actual
    /// visual position after each seek, including lazy or reversed layouts.
    pub fn attach_adapter_with_top_app_bar(
        self,
        ui: &mut Ui,
        id: Id,
        view: Rect,
        adapter: &mut dyn ScrollBarAdapter,
        title: &mut crate::TopAppBarState,
    ) -> Option<Response> {
        self.attach_adapter_impl(ui, id, view, adapter, Some(title))
    }
}

impl<const HORIZONTAL: bool> ScrollBar<HORIZONTAL> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fade(mut self, enabled: bool) -> Self {
        self.fade = enabled;
        self
    }

    pub fn interactive(mut self, enabled: bool) -> Self {
        self.interactive = enabled;
        self
    }

    /// Trim the track along the scrolling axis. Use `end_padding` for the
    /// distance from the viewport's outer edge.
    pub fn track_padding(self, padding: Margin) -> Self {
        self.track_padding_f32(padding.into())
    }

    /// Keep fractional track insets and offsets larger than 127 points,
    /// for example below a pinned toolbar and several rows of tabs.
    pub fn track_padding_f32(mut self, padding: MarginF32) -> Self {
        self.padding = if HORIZONTAL {
            [padding.left, padding.right]
        } else {
            [padding.top, padding.bottom]
        };
        self
    }

    pub fn thumb_color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    pub fn track_color(mut self, color: Color32) -> Self {
        self.track = Some(color);
        self
    }

    pub fn thumb_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.width = width.max(0.);
        }
        self
    }

    pub fn thumb_min_length(mut self, length: f32) -> Self {
        if length.is_finite() {
            self.min_length = length.max(0.);
        }
        self
    }

    pub fn end_padding(mut self, padding: f32) -> Self {
        if padding.is_finite() {
            self.end_padding = padding.max(0.);
        }
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.radius = radius.is_finite().then_some(radius.max(0.));
        self
    }

    /// Mirror horizontal scrolling, or move the vertical thumb to the left.
    /// Defaults to the surrounding reading direction, including popup and action slots.
    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.rtl = Some(rtl);
        self
    }

    /// Reverse the backing egui offset for `show` and `attach`.
    pub fn reverse_layout(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    pub fn id_salt(mut self, salt: impl Hash) -> Self {
        self.salt = Some(Id::new(salt));
        self
    }

    fn strip_width(self) -> f32 {
        self.width.max(DRAG_WIDTH) + 2. * self.end_padding
    }

    const AXIS: usize = if HORIZONTAL { 0 } else { 1 };
    const CROSS: usize = 1 - Self::AXIS;

    fn bounds(start: f32, edge: f32, length: f32, width: f32) -> Rect {
        if HORIZONTAL {
            Rect::from_min_size(pos2(start, edge), vec2(length, width))
        } else {
            Rect::from_min_size(pos2(edge, start), vec2(width, length))
        }
    }

    /// Create a native scroll area with wheel, touch and kinetic scrolling.
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> ScrollAreaOutput<R> {
        self.show_impl(ui, None, content)
    }

    fn show_impl<R>(
        self,
        ui: &mut Ui,
        title: Option<&mut crate::TopAppBarState>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> ScrollAreaOutput<R> {
        let name = if HORIZONTAL {
            "miuix-horizontal-scroll"
        } else {
            "miuix-scroll"
        };
        let salt = self.salt.unwrap_or_else(|| ui.auto_id_with(name));
        let mut out = scroll_area(salt, HORIZONTAL).show(ui, content);
        self.attach_impl(ui, &mut out, title);
        out
    }

    /// Overlay an existing scroll area configured with `AlwaysHidden`.
    pub fn attach<R>(self, ui: &mut Ui, out: &mut ScrollAreaOutput<R>) -> Option<Response> {
        self.attach_impl(ui, out, None)
    }

    fn attach_impl<R>(
        self,
        ui: &mut Ui,
        out: &mut ScrollAreaOutput<R>,
        title: Option<&mut crate::TopAppBarState>,
    ) -> Option<Response> {
        let view = out.inner_rect;
        let mut adapter = ScrollOffsetAdapter::new(
            &mut out.state.offset[Self::AXIS],
            out.content_size[Self::AXIS],
            view.size()[Self::AXIS],
        )
        .reverse_layout(self.reverse);
        let response = self.attach_adapter_impl(ui, out.id, view, &mut adapter, title)?;
        if response.changed() {
            out.state.store(ui.ctx(), out.id);
        }
        Some(response)
    }

    /// Allocate a standalone strip for a custom scrollable component.
    pub fn show_adapter(self, ui: &mut Ui, adapter: &mut dyn ScrollBarAdapter) -> Option<Response> {
        self.show_adapter_impl(ui, adapter, None)
    }

    fn show_adapter_impl(
        self,
        ui: &mut Ui,
        adapter: &mut dyn ScrollBarAdapter,
        title: Option<&mut crate::TopAppBarState>,
    ) -> Option<Response> {
        let available = ui.available_size();
        let thickness = self
            .strip_width()
            .max(TOUCH_WIDTH)
            .min(available[Self::CROSS].max(0.));
        let span = if available[Self::AXIS].is_finite() {
            available[Self::AXIS].max(0.)
        } else {
            ui.clip_rect().size()[Self::AXIS]
        };
        let size = if HORIZONTAL {
            vec2(span, thickness)
        } else {
            vec2(thickness, span)
        };
        let (view, response) = ui.allocate_exact_size(size, Sense::hover());
        let id = self
            .salt
            .map_or(response.id, |salt| ui.make_persistent_id(salt));
        self.attach_adapter_impl(ui, id, view, adapter, title)
    }

    /// Overlay a custom viewport. The adapter supplies visual scroll offsets.
    pub fn attach_adapter(
        self,
        ui: &mut Ui,
        id: Id,
        view: Rect,
        adapter: &mut dyn ScrollBarAdapter,
    ) -> Option<Response> {
        self.attach_adapter_impl(ui, id, view, adapter, None)
    }

    fn attach_adapter_impl(
        self,
        ui: &mut Ui,
        id: Id,
        view: Rect,
        adapter: &mut dyn ScrollBarAdapter,
        mut title: Option<&mut crate::TopAppBarState>,
    ) -> Option<Response> {
        let id = id.with(if HORIZONTAL {
            "miuix-horizontal-thumb"
        } else {
            "miuix-thumb"
        });
        let max = adapter.max_scroll_offset();
        let viewport = adapter.viewport_size();
        let content = adapter.content_size();
        let rtl = self.rtl.unwrap_or_else(|| crate::controls::reading_rtl(ui));
        let low_edge = !HORIZONTAL && rtl;
        let [before, after] = self.padding;
        let start = view.min[Self::AXIS] + before.max(0.);
        let span = view.max[Self::AXIS] - after.max(0.) - start;
        let edge = if low_edge {
            view.min[Self::CROSS]
        } else {
            view.max[Self::CROSS]
        };
        let available = view.size()[Self::CROSS];
        // A wheel impulse can request a second pass. Keyboard and pointer
        // events still belong to the first pass even though its painter is hidden.
        let active_layout = ui.ctx().will_discard()
            && ui.is_enabled()
            && !ui.is_sizing_pass()
            && ui.clip_rect().intersects(view);
        if !view.is_finite()
            || !view.is_positive()
            || !(active_layout || ui.is_rect_visible(view) || ui.ctx().is_being_dragged(id))
            || !max.is_finite()
            || max <= 0.
            || !viewport.is_finite()
            || viewport <= 0.
            || !content.is_finite()
            || content <= viewport
            || span <= self.min_length
            || available <= self.end_padding
        {
            ui.data_mut(|d| d.remove::<BarState>(id));
            return None;
        }

        let animate = ui.style().animation_time > 0.;
        let target = (span * (viewport / content)).clamp(self.min_length, span);
        if target >= span || target <= 0. {
            ui.data_mut(|d| d.remove::<BarState>(id));
            return None;
        }
        let (now, predicted_dt, touch, cancelled) = ui.input(|i| {
            (
                i.time,
                i.predicted_dt,
                i.any_touches()
                    || i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::Touch { .. })),
                !i.focused
                    || i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::WindowFocused(false)
                                | egui::Event::Touch {
                                    phase: egui::TouchPhase::Cancel,
                                    ..
                                }
                        )
                    }),
            )
        });
        let mut offset = adapter.scroll_offset().max(0.).min(max);
        let mut state = ui.data(|d| d.get_temp::<BarState>(id)).unwrap_or(BarState {
            offset,
            activity: f64::NEG_INFINITY,
            fade: self.fade,
            active: false,
            length: Tween::at(target),
            highlight: Tween::at(0.),
            drag: None,
        });
        let deferred = adapter
            .is_content_size_estimated()
            .then(|| ui.ctx().cumulative_frame_nr());
        let length = state
            .length
            .sample(ui, now, target, 1. / ui.pixels_per_point(), deferred)
            .clamp(self.min_length, span);
        let mut track = Track {
            start,
            span,
            length,
            max,
            rtl: HORIZONTAL && rtl,
        };
        if state.fade != self.fade {
            state.fade = self.fade;
            state.activity = now;
        }
        let visible = !self.fade
            || state.offset != offset
            || state.active
            || now - state.activity < FADE_DELAY + if animate { FADE_DURATION } else { 0. };
        let enabled = self.interactive && ui.is_enabled() && !cancelled && (!touch || visible);
        let strip_width = if touch {
            self.strip_width().max(TOUCH_WIDTH)
        } else {
            self.strip_width()
        }
        .min(available);
        let strip_origin = if low_edge { edge } else { edge - strip_width };
        let hit = if touch {
            Self::bounds(track.thumb_start(offset), strip_origin, length, strip_width)
        } else {
            Self::bounds(start, strip_origin, span, strip_width)
        };
        let sense = if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let mut response = ui.interact(hit, id, sense);
        // egui can hover a nearby widget using last pass's rectangle and
        // interaction radius. Miuix only highlights the current clipped strip.
        let in_strip = response
            .hover_pos()
            .is_some_and(|pos| response.interact_rect.contains(pos));
        if !in_strip {
            response.flags.remove(egui::response::Flags::HOVERED);
        }
        if enabled {
            let primary = PointerButton::Primary;
            // The last pass usually registered the narrow mouse strip. A
            // first touch can land inside the 24-point thumb target but
            // outside that strip. Never take another widget's contact.
            let touch_start = touch
                && ui.input(|i| {
                    i.pointer.button_pressed(primary)
                        && i.pointer.primary_down()
                        && i.events.iter().any(|event| {
                            matches!(
                                event,
                                egui::Event::Touch {
                                    phase: egui::TouchPhase::Start,
                                    ..
                                }
                            )
                        })
                })
                && !ui.ctx().is_using_pointer()
                && ui.rect_contains_pointer(response.interact_rect);
            let held = touch_start
                || (response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()));
            let dragging = response.dragged_by(primary);
            // A press on the thumb is already owned before crossing egui's
            // click slop. If the first Move and Up share a frame, egui emits
            // neither clicked nor drag_stopped. Still consume that last Move.
            let released = response.drag_stopped_by(primary)
                || response.clicked_by(primary)
                || (state.drag.is_some()
                    && ui.input(|i| i.pointer.button_released(primary))
                    && ui.ctx().drag_stopped_id().is_none()
                    && ui.ctx().dragged_id().is_none());
            let mut next = offset;
            let mut scrubbed = false;
            let mut finished = false;
            if held || dragging || released {
                let transform = ui.ctx().layer_transform_from_global(response.layer_id);
                let local = |p: egui::Pos2| transform.map_or(p, |t| t * p);
                // A release can share a pass with the last drag move. Its
                // coordinates finish the gesture, but introduce no new delta.
                let mut can_grab = visible;
                ui.input(|input| {
                    for event in &input.events {
                        match *event {
                            egui::Event::PointerButton {
                                button: PointerButton::Primary,
                                pos,
                                pressed,
                                ..
                            } => {
                                finished = !pressed && state.drag.is_some();
                                state.drag = None;
                                let at = local(pos);
                                if pressed
                                    && can_grab
                                    && response.interact_rect.contains(at)
                                    && let Some((drag, initial)) =
                                        track.grab(at[Self::AXIS], next, touch)
                                {
                                    if let Some(title) = title.as_deref_mut() {
                                        title.scrollbar_pressed();
                                    }
                                    state.drag = Some(drag);
                                    next = initial;
                                }
                            }
                            egui::Event::PointerMoved(pos) => {
                                if let Some(drag) = &mut state.drag {
                                    let position = local(pos)[Self::AXIS];
                                    scrubbed |= position != drag.previous;
                                    next = drag.target(position, track, next);
                                } else if !touch && response.interact_rect.contains(local(pos)) {
                                    // A mouse enter can precede the press in this batch.
                                    can_grab = true;
                                }
                            }
                            _ => {}
                        }
                    }
                });
                if touch_start && state.drag.is_some() {
                    ui.ctx().set_dragged_id(id);
                    response = ui.ctx().read_response(id).unwrap_or(response);
                }
            }
            if !held && !dragging {
                state.drag = None;
            }
            if response.has_focus() {
                next = ui
                    .input(|i| {
                        let step = viewport * if track.rtl { -0.1 } else { 0.1 };
                        if i.key_pressed(Key::Home) {
                            0.
                        } else if i.key_pressed(Key::End) {
                            max
                        } else if i.key_pressed(Key::PageDown) {
                            next + viewport
                        } else if i.key_pressed(Key::PageUp) {
                            next - viewport
                        } else if i.key_pressed(if HORIZONTAL {
                            Key::ArrowRight
                        } else {
                            Key::ArrowDown
                        }) {
                            next + step
                        } else if i.key_pressed(if HORIZONTAL {
                            Key::ArrowLeft
                        } else {
                            Key::ArrowUp
                        }) {
                            next - step
                        } else {
                            next
                        }
                    })
                    .clamp(0., max);
            }
            let sought = next != offset;
            if sought {
                adapter.scroll_to(next);
                // A lazy list can expose a different set of rows on this
                // very move. Its new offset belongs to the new range.
                track.max = adapter.max_scroll_offset();
                let actual = adapter.scroll_offset().max(0.).min(track.max);
                if actual != offset || track.max != max {
                    offset = actual;
                    response.mark_changed();
                    ui.ctx().request_repaint();
                }
            }
            if let Some(title) = title {
                // One update per input batch, after the adapter has clamped
                // or quantized the requested position.
                if sought || scrubbed {
                    title.scrollbar_moved(ui, offset);
                }
                if finished {
                    title.scrollbar_released(ui, offset);
                }
            }
            if !track.max.is_finite() || track.max <= 0. {
                ui.data_mut(|d| d.remove::<BarState>(id));
                return Some(response);
            }
            response = if state.drag.is_some() {
                response.on_hover_and_drag_cursor(CursorIcon::Grabbing)
            } else {
                response.on_hover_cursor(CursorIcon::Grab)
            };
        } else {
            state.drag = None;
        }

        response.widget_info(|| {
            WidgetInfo::slider(
                enabled,
                f64::from(offset),
                if HORIZONTAL {
                    "Horizontal scroll position"
                } else {
                    "Vertical scroll position"
                },
            )
        });
        // On PointerGone egui may retain the previous hit for this pass.
        // Begin the fade delay at the actual exit, even if focus stays here.
        let hovered = !touch && in_strip && (visible || !ui.input(|i| i.pointer.any_down()));
        let active = enabled && (hovered || state.drag.is_some());
        if active || state.active || state.offset != offset || !self.fade {
            state.activity = now;
        }
        state.active = active;
        state.offset = offset;
        let highlight = state.highlight.sample(ui, now, f32::from(active), 0., None);
        ui.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || state) = state);

        let elapsed = (now - state.activity).max(0.);
        let opacity = if !self.fade || active {
            1.
        } else if elapsed < FADE_DELAY {
            // egui subtracts one predicted frame. Keep the thumb asleep
            // until the fade can actually advance.
            let prediction = Duration::try_from_secs_f32(predicted_dt).unwrap_or_default();
            ui.ctx().request_repaint_after(
                Duration::from_secs_f64(FADE_DELAY - elapsed).saturating_add(prediction),
            );
            1.
        } else if animate && elapsed < FADE_DELAY + FADE_DURATION {
            ui.ctx().request_repaint();
            1. - fast_out_slow_in(((elapsed - FADE_DELAY) / FADE_DURATION) as f32)
        } else {
            0.
        };

        if opacity > 0. {
            let width = egui::lerp(self.width..=DRAG_WIDTH, highlight);
            let radius = self.radius.unwrap_or(width / 2.).min(width / 2.);
            let cross = if low_edge {
                edge + self.end_padding
            } else {
                edge - self.end_padding - width
            };
            let painter = ui.painter().with_clip_rect(view);
            let corners = Squircle::of(ui);
            if let Some(color) = self.track {
                let rect = Self::bounds(start, cross, span, width);
                corners.fill(&painter, rect, radius, color.gamma_multiply(opacity));
            }
            let thumb = Self::bounds(track.thumb_start(offset), cross, length, width);
            let color = self.color.unwrap_or_else(|| {
                Palette::of(ui)
                    .on_surface
                    .to_opaque()
                    .gamma_multiply(0.1 + 0.2 * highlight)
            });
            corners.fill(
                &painter,
                thumb,
                radius.min(length / 2.),
                color.gamma_multiply(opacity),
            );
        }
        Some(response)
    }
}

#[cfg(test)]
mod tests;
