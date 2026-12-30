// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from utils/{Overscroll,OverscrollFactory,SpringUtils}.kt (Apache-2.0).

use super::{PullToRefreshState, RefreshState, ScrollBar, scroll_area, viewport};
use egui::{
    Align, Id, Layout, Rect, Response, Sense, Ui, UiBuilder, UiKind, Vec2,
    scroll_area::{ScrollAreaOutput, ScrollSource},
};
use std::hash::Hash;

/// A single-axis list with Miuix edge stretch and spring rebound.
///
/// Drag either edge to stretch the content. Wheel input stays within the
/// logical scroll range. Horizontal offsets start at the right in RTL
/// layouts. For a refresh header at the top, use
/// [`super::PullToRefresh`] instead.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{HorizontalScrollBar, OverscrollArea};
/// OverscrollArea::horizontal()
///     .scroll_bar(HorizontalScrollBar::new())
///     .show(ui, |ui| {
///         ui.horizontal(|ui| {
///             for i in 0..30 { ui.label(format!("Photo {i}")); }
///         });
///     });
/// # }
/// ```
#[derive(Clone, Copy, Debug, Default)]
#[must_use = "call show to display the scrollable content"]
pub struct OverscrollArea<const HORIZONTAL: bool> {
    salt: Option<Id>,
    bar: Option<ScrollBar<HORIZONTAL>>,
    offset: Option<f32>,
    allow_cross_axis_overflow: bool,
}

/// The logical viewport and its separately animated content displacement.
pub struct OverscrollAreaOutput<R> {
    pub scroll: ScrollAreaOutput<R>,
    /// The list owns an axis drag or still has momentum. A spring alone
    /// does not count as logical scrolling.
    pub scrolling: bool,
    /// Wheel distance applied after layout, positive away from the start.
    /// Subtract this from the logical offset to locate the painted content.
    pub wheel_delta: f32,
    /// Damped displacement in points. Positive moves right or down.
    /// Only the painted translation is rounded to physical pixels.
    pub overscroll_offset: f32,
    /// A spring is returning the content to the viewport after release.
    pub rebounding: bool,
}

impl OverscrollArea<true> {
    pub fn horizontal() -> Self {
        Self::default()
    }
}

impl OverscrollArea<false> {
    pub fn vertical() -> Self {
        Self::default()
    }
}

impl<const HORIZONTAL: bool> OverscrollArea<HORIZONTAL> {
    pub fn id_salt(mut self, salt: impl Hash) -> Self {
        self.salt = Some(Id::new(salt));
        self
    }

    /// Set the starting logical offset in points before this frame's drag.
    /// Feed the returned scroll position back when coordinating a collapsing
    /// header. An external jump interrupts a running fling.
    pub fn scroll_offset(mut self, offset: f32) -> Self {
        self.offset = offset.is_finite().then_some(offset.max(0.));
        self
    }

    /// Clip the translated layer to its bounds (the default). Disable this
    /// to let shadows and other decorations extend across the non-scrolling
    /// axis. The scrolling axis and any ancestor clip still apply.
    pub fn clip_to_bounds(mut self, clip: bool) -> Self {
        self.allow_cross_axis_overflow = !clip;
        self
    }

    /// Overlay a matching scrollbar in the stationary viewport.
    pub fn scroll_bar(mut self, bar: ScrollBar<HORIZONTAL>) -> Self {
        self.bar = Some(bar);
        self
    }

    pub fn show<R>(
        self,
        ui: &mut Ui,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> OverscrollAreaOutput<R> {
        let (rect, response) = viewport(ui);
        let id = self
            .salt
            .map_or(response.id, |key| ui.make_persistent_id(key))
            .with(("overscroll", HORIZONTAL));
        let (mut state, _) = PullToRefreshState::load(ui, id);
        if let Some(offset) = self.offset
            && offset != state.offset
        {
            state.offset = offset;
            state.velocity = 0.;
            state.haptic.begin_fling(0.);
            if state.gesture.is_none() {
                state.edge = Default::default();
            }
        }
        let mut input = ScrollInput::new::<HORIZONTAL>(ui, id, rect, false);
        input.allow_cross_axis_overflow = self.allow_cross_axis_overflow;
        let range = ui.ctx().screen_rect().size()[usize::from(!HORIZONTAL)].max(1.);
        let scroll_to = state
            .update_scroll::<HORIZONTAL>(ui, &input, range, None)
            .or(self.offset);
        state.show_scroll(ui, &input, rect, scroll_to, self.bar, |ui, _| content(ui))
    }
}

// egui selects a single drag widget before layout. Only our own nested
// scroll surfaces may share that contact with the nearest opposite axis.
// A slider, text field or thumb never registers here and keeps its drag.
#[derive(Clone, Copy, Default)]
struct ScrollScope {
    owners: [Option<Id>; 2],
    locked: bool,
    frame: u64,
}

pub(super) struct ScrollInput {
    pub(super) id: Id,
    pub(super) rect: Rect,
    pub(super) drag: Response,
    pub(super) direction: f32,
    scope: ScrollScope,
    allow_cross_axis_overflow: bool,
}

impl ScrollInput {
    pub(super) fn new<const HORIZONTAL: bool>(ui: &Ui, id: Id, rect: Rect, busy: bool) -> Self {
        let axis = usize::from(!HORIZONTAL);
        let owner = id.with("drag");
        let frame = ui.ctx().cumulative_frame_nr();
        let mut scope = if ui.stack().contained_in(UiKind::ScrollArea) {
            ui.data(|d| d.get_temp::<ScrollScope>(ui.layer_id().id))
                .filter(|parent| parent.frame == frame)
                .unwrap_or_default()
        } else {
            ScrollScope::default()
        };
        scope.frame = frame;
        scope.locked |= busy;
        scope.owners[axis] = Some(owner);
        if scope.owners[1 - axis].is_some() {
            ui.data_mut(|d| *d.get_temp_mut_or_default(owner) = scope);
        }
        let sense = if scope.locked {
            Sense::hover()
        } else {
            Sense::drag()
        };
        let mut drag = ui.interact(rect, owner, sense);
        if !scope.locked
            && let Some(source) = ui
                .ctx()
                .interaction_snapshot(|s| s.dragged.or(s.drag_stopped))
            && source != owner
            && (scope.owners[1 - axis] == Some(source)
                || ui.data(|d| d.get_temp::<ScrollScope>(source)).is_some_and(|nested| {
                    !nested.locked && frame.wrapping_sub(nested.frame) <= 1
                        && nested.owners[axis] == Some(owner)
                }))
            && let Some(response) = ui.ctx().read_response(source)
            && response.layer_id == drag.layer_id
            // Equal-sized nested surfaces can hit the outer drag in egui.
            && (scope.owners[1 - axis] != Some(source) || response.interact_rect == drag.interact_rect)
        {
            drag = response;
        }
        let direction = if HORIZONTAL && ui.layout().prefer_right_to_left() {
            -1.
        } else {
            1.
        };
        Self {
            id,
            rect,
            drag,
            direction,
            scope,
            allow_cross_axis_overflow: false,
        }
    }

    pub(super) fn locked(&self) -> bool {
        self.scope.locked
    }
}

impl PullToRefreshState {
    pub(super) fn load(ui: &Ui, id: Id) -> (Self, f64) {
        let mut state = ui.data(|d| d.get_temp::<Self>(id)).unwrap_or_default();
        let frame = ui.ctx().cumulative_frame_nr();
        if let Some((sample, time)) = state.animation_sample {
            // Without an explicit host timestamp egui advances its clock
            // per pass. The refresh header uses one sample per frame.
            if sample == frame {
                return (state, time);
            }
            if frame.wrapping_sub(sample) > 1 {
                // A detached list cannot observe release or cancellation.
                // Preserve the logical position but drop transient motion.
                state.cancel_gesture(ui, id.with("drag"));
                state.edge = Default::default();
                state.velocity = 0.;
                if !matches!(
                    state.phase,
                    RefreshState::Refreshing | RefreshState::RefreshComplete
                ) {
                    state.phase = RefreshState::Idle;
                    state.drag_offset = 0.;
                    state.spring_time = None;
                    state.spring_velocity = 0.;
                }
            }
        }
        let time = ui.input(|i| i.time);
        state.animation_sample = Some((frame, time));
        (state, time)
    }

    pub(super) fn show_scroll<const HORIZONTAL: bool, R>(
        &mut self,
        ui: &mut Ui,
        input: &ScrollInput,
        view: Rect,
        scroll_to: Option<f32>,
        bar: Option<ScrollBar<HORIZONTAL>>,
        content: impl FnOnce(&mut Ui, Self) -> R,
    ) -> OverscrollAreaOutput<R> {
        // Overscroll.kt translates only the child. The viewport, scroll range
        // and thumb stay in place, including while rows are being appended.
        let axis = usize::from(!HORIZONTAL);
        let id = input.id;
        let density = ui.pixels_per_point();
        let mut shift = Vec2::ZERO;
        shift[axis] = (self.edge.offset * density).round_ties_even() / density * input.direction;
        let locked = input.locked() || self.phase != RefreshState::Idle;
        let layout = Layout::top_down(if ui.layout().prefer_right_to_left() {
            Align::Max
        } else {
            Align::Min
        });
        let mut slot = ui.new_child(
            UiBuilder::new()
                .id_salt(id.with("list"))
                .max_rect(view.translate(shift))
                .layout(layout),
        );
        // The scrollable itself still clips the leading and trailing edges
        // when the overscroll layer permits cross-axis decorations.
        let mut clip = view.intersect(view.translate(shift));
        if input.allow_cross_axis_overflow {
            let cross = 1 - axis;
            clip.min[cross] = ui.clip_rect().min[cross];
            clip.max[cross] = ui.clip_rect().max[cross];
        }
        slot.shrink_clip_rect(clip);
        let mut area = scroll_area(id, HORIZONTAL)
            .scroll_source(ScrollSource::NONE)
            .animated(ui.style().animation_time > 0.);
        if let Some(offset) = scroll_to {
            area = if HORIZONTAL {
                area.horizontal_scroll_offset(offset)
            } else {
                area.vertical_scroll_offset(offset)
            };
        }
        // Reuse one entry per layer. Restore the enclosing scope before
        // returning so an adjacent list cannot inherit this list's drag.
        let layer = ui.layer_id().id;
        let parent =
            ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default(layer), input.scope));
        let mut scroll = area.show_viewport(&mut slot, |list, viewport| {
            if input.direction > 0. {
                return content(list, *self);
            }
            // egui positions content at left - offset. Anchor RTL rows at
            // right + offset instead, retaining the logical thumb position.
            let bounds = list
                .max_rect()
                .translate(Vec2::new(2. * viewport.min.x, 0.));
            let mut row = list.new_child(UiBuilder::new().max_rect(bounds));
            let inner = content(&mut row, *self);
            list.set_min_size(row.min_size());
            inner
        });
        scroll.inner_rect = scroll.inner_rect.translate(-shift);
        let mut wheel_delta = 0.;
        if !locked && ui.is_enabled() && !self.is_dragging() {
            // Let children consume first, then pass only the unused wheel
            // distance to an ancestor. Never reinterpret the other axis.
            let delta = ui.input(|i| i.smooth_scroll_delta[axis]) * input.direction;
            if delta != 0. && ui.rect_contains_pointer(view) {
                self.velocity = 0.;
                self.haptic.begin_fling(0.);
                if !HORIZONTAL {
                    self.haptic.on_pre_scroll(delta * density);
                }
                let offset = scroll.state.offset[axis];
                let max = (scroll.content_size[axis] - view.size()[axis]).max(0.);
                let used = delta.clamp(offset - max, offset);
                if used != 0. {
                    wheel_delta = -used;
                    scroll.state.offset[axis] = offset - used;
                    scroll.state.store(ui.ctx(), scroll.id);
                    ui.input_mut(|i| {
                        i.smooth_scroll_delta[axis] = (delta - used) * input.direction
                    });
                    ui.ctx().request_repaint();
                }
            }
        }
        if let Some(bar) = bar {
            bar.interactive(bar.interactive && !locked)
                .attach(ui, &mut scroll);
        }
        if scroll_to.is_some_and(|target| (scroll.state.offset[axis] - target).abs() > 0.5) {
            self.velocity = 0.;
        }
        self.offset = scroll.state.offset[axis];
        self.content_extent = scroll.content_size[axis];
        ui.data_mut(|d| {
            *d.get_temp_mut_or_default(layer) = parent;
            *d.get_temp_mut_or_default(id) = *self;
        });
        OverscrollAreaOutput {
            scroll,
            scrolling: self.is_dragging() || self.velocity != 0.,
            wheel_delta,
            overscroll_offset: self.edge.offset * input.direction,
            rebounding: !self.is_dragging() && self.edge.active(),
        }
    }
}

#[cfg(test)]
mod tests;
