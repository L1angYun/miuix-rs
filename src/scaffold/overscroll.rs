// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from utils/{Overscroll,OverscrollFactory,SpringUtils}.kt (Apache-2.0).

use super::{LineWheel, PullToRefreshState, RefreshState, ScrollBar, scroll_area, viewport};
use egui::{
    Align, Id, Layout, Rect, Response, Sense, Ui, UiBuilder, UiKind, Vec2,
    scroll_area::{ScrollAreaOutput, ScrollSource},
};
use std::hash::Hash;

mod observer;
pub use observer::OverscrollObserver;

const STATE_TAG: &str = "miuix.overscroll.state";

/// Shared edge activity within a viewport, corresponding to LocalOverScrollState.
///
/// [OverscrollArea], [super::PullToRefresh] and [OverscrollEffect] report their
/// own damped displacement automatically. Read after laying out the relevant
/// widget or inside its content. A nested [Self::scope] can isolate a pane.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{OverscrollArea, OverscrollState};
/// let pane = OverscrollState::new("pictures");
/// pane.scope(ui, |ui| {
///     OverscrollArea::vertical().show(ui, |rows| {
///         let active = OverscrollState::of(rows).is_active(rows);
///         rows.label(if active { "Stretched" } else { "Pictures" });
///     });
/// });
/// let active = pane.is_active(ui);
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverscrollState(Id);

#[derive(Clone, Copy, Default)]
struct ActivePass(u64);

impl Default for OverscrollState {
    fn default() -> Self {
        Self(Id::new(STATE_TAG))
    }
}

impl OverscrollState {
    /// Use the same key to share activity across separate subtrees.
    pub fn new(key: impl Hash) -> Self {
        Self(Id::new(STATE_TAG).with(key))
    }

    /// The nearest explicitly provided state, or the viewport default.
    pub fn of(ui: &Ui) -> Self {
        ui.stack()
            .iter()
            .find_map(|node| node.tags().get_downcast::<Self>(STATE_TAG))
            .copied()
            .unwrap_or_default()
    }

    /// Provide this state without changing layout, layer or existing tags.
    pub fn attach(self, mut builder: UiBuilder) -> UiBuilder {
        builder.ui_stack_info = builder.ui_stack_info.with_tag_value(STATE_TAG, self);
        builder
    }

    /// Provide this state to a subtree. Its gesture owners remain independent.
    pub fn scope<R>(
        self,
        ui: &mut Ui,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> egui::InnerResponse<R> {
        ui.scope_builder(self.attach(UiBuilder::new()), content)
    }

    /// Has any member stretched by more than one physical pixel in this
    /// layout pass? A removed member leaves no stale activity on the next pass.
    pub fn is_active(self, ui: &Ui) -> bool {
        let key = crate::list_popup::viewport_key(ui.ctx(), self.0);
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data(|d| d.get_temp::<ActivePass>(key))
            .is_some_and(|sample| sample.0 == pass)
    }

    /// Report a custom widget's unrounded edge displacement in points and
    /// return whether this widget alone is active. Logical scroll distance
    /// and refresh header travel do not count. Call once per layout pass.
    pub fn report(ui: &Ui, offset: Vec2) -> bool {
        Self::publish(
            ui,
            offset.x.abs().max(offset.y.abs()),
            ui.pixels_per_point(),
        )
    }

    fn publish(ui: &Ui, magnitude: f32, density: f32) -> bool {
        // Aggregate positive reports. An idle sibling cannot clear a live
        // spring and no state or ancestor lookup is needed for resting lists.
        let active = magnitude * density > 1.;
        if active {
            let key = crate::list_popup::viewport_key(ui.ctx(), Self::of(ui).0);
            let pass = ui.ctx().cumulative_pass_nr();
            ui.data_mut(|d| d.get_temp_mut_or_default::<ActivePass>(key).0 = pass);
        }
        active
    }
}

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
    touch_slop: Option<f32>,
    header: f32,
    line_wheel: bool,
    overscroll_disabled: bool,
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

    /// Use Compose Desktop's Windows wheel motion on a plain vertical list.
    /// One line moves 1/20 of this list's viewport, including fractional lines.
    /// Other platforms, point events and mixed input batches keep egui's units.
    /// For a coordinated title, use [LineWheel] directly instead of this option.
    ///
    /// ```
    /// # fn example(ui: &mut egui::Ui) {
    /// miuix::OverscrollArea::vertical().line_wheel().show(ui, |list| {
    ///     for i in 0..100 { list.label(format!("Row {i}")); }
    /// });
    /// # }
    /// ```
    pub fn line_wheel(mut self) -> Self {
        self.line_wheel = cfg!(target_os = "windows");
        self
    }

    /// Reserve the leading `travel` points of scroll for a collapsing
    /// app bar. A touch move that finishes the collapse belongs entirely
    /// to the bar. The next move scrolls the body. Its measured padding
    /// follows the header on the next frame, as in Miuix Scaffold.
    /// Combine this with [Self::scroll_offset] and
    /// [crate::TopAppBarState::record_overscroll].
    pub fn collapsing_header(mut self, travel: f32) -> Self {
        self.header = if travel.is_finite() {
            travel.max(0.)
        } else {
            0.
        };
        self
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

    /// Set the finger drag threshold in logical points. Defaults to
    /// egui's click distance. Mouse drags and wheel input are unchanged.
    pub fn touch_slop(mut self, points: f32) -> Self {
        self.touch_slop = points.is_finite().then_some(points.max(0.));
        self
    }

    /// Allow content to stretch and spring back at either edge (default on).
    /// Turning this off clears any stretch immediately. The list keeps its
    /// position, ongoing drag, in-range momentum and wheel handling.
    pub fn overscroll_enabled(mut self, enabled: bool) -> Self {
        self.overscroll_disabled = !enabled;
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
        let mut wheel = self
            .line_wheel
            .then(|| ui.data(|d| d.get_temp::<LineWheel>(id)).unwrap_or_default());
        if let Some(offset) = self.offset {
            if offset != state.offset
                && let Some(wheel) = &mut wheel
            {
                wheel.stop_for_jump();
            }
            state.set_offset(offset);
        }
        let mut input = ScrollInput::new::<HORIZONTAL>(ui, id, rect, false);
        input.overscroll_disabled = self.overscroll_disabled;
        input.allow_cross_axis_overflow = self.allow_cross_axis_overflow;
        input.touch_slop = self.touch_slop;
        input.header = self.header;
        input.line_wheel = wheel;
        let range = ui.ctx().screen_rect().size()[usize::from(!HORIZONTAL)].max(1.);
        let scroll_to = state
            .update_scroll::<HORIZONTAL>(ui, &input, range, None)
            .or(self.offset);
        let out = state.show_scroll(ui, &input, rect, scroll_to, self.bar, |ui, _| content(ui));
        if self.overscroll_disabled {
            observer::mark_disabled(ui, out.scroll.id);
        }
        out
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

impl ScrollScope {
    fn current(ui: &Ui) -> Self {
        let frame = ui.ctx().cumulative_frame_nr();
        let mut scope = if ui.stack().contained_in(UiKind::ScrollArea) {
            ui.data(|d| d.get_temp::<ScrollScope>(ui.layer_id().id))
                .filter(|parent| parent.frame == frame)
                .unwrap_or_default()
        } else {
            ScrollScope::default()
        };
        scope.frame = frame;
        scope
    }
}

pub(super) struct ScrollInput {
    pub(super) free_pan: bool,
    pub(super) overscroll_disabled: bool,
    pub(super) touch_slop: Option<f32>,
    pub(super) header: f32,
    pub(super) id: Id,
    pub(super) rect: Rect,
    pub(super) drag: Response,
    pub(super) direction: f32,
    scope: ScrollScope,
    line_wheel: Option<LineWheel>,
    allow_cross_axis_overflow: bool,
}

impl ScrollInput {
    pub(super) fn new<const HORIZONTAL: bool>(ui: &Ui, id: Id, rect: Rect, busy: bool) -> Self {
        let axis = usize::from(!HORIZONTAL);
        let owner = id.with("drag");
        let mut scope = ScrollScope::current(ui);
        let frame = scope.frame;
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
            free_pan: false,
            overscroll_disabled: false,
            direction,
            scope,
            line_wheel: None,
            allow_cross_axis_overflow: false,
            touch_slop: None,
            header: 0.,
        }
    }

    pub(super) fn locked(&self) -> bool {
        self.scope.locked
    }
}

impl PullToRefreshState {
    fn set_offset(&mut self, offset: f32) {
        if offset != self.offset {
            self.offset = offset;
            self.velocity = 0.;
            self.haptic.begin_fling(0.);
            if self.gesture.is_none() {
                self.edge = Default::default();
            }
        }
    }

    fn translation(&self, density: f32) -> f32 {
        (self.edge.offset * density).round_ties_even() / density
    }

    // Consume only the remaining distance on this axis. A wheel has no
    // pointer-up event and must never initiate an elastic displacement.
    fn take_wheel(
        &mut self,
        ui: &Ui,
        axis: usize,
        view: Rect,
        direction: f32,
        offset: f32,
        max: f32,
    ) -> f32 {
        let delta = ui.input(|i| i.smooth_scroll_delta[axis]) * direction;
        if delta == 0. || !ui.rect_contains_pointer(view) {
            return 0.;
        }
        self.velocity = 0.;
        self.haptic.begin_fling(0.);
        if axis == 1 {
            self.haptic.on_pre_scroll(delta * ui.pixels_per_point());
        }
        let used = delta.clamp(offset - max, offset);
        if used != 0. {
            ui.input_mut(|i| i.smooth_scroll_delta[axis] = (delta - used) * direction);
            ui.ctx().request_repaint();
        }
        -used
    }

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
        let mut wheel = input.line_wheel;
        let scroll_to = if let Some(wheel) = &mut wheel {
            let from = scroll_to.unwrap_or(self.offset);
            if input.locked() || !ui.is_enabled() || from != self.offset || self.is_dragging() {
                wheel.stop_for_jump();
            }
            let next = wheel.before(ui, from, 0., false);
            if next != from {
                let max = (self.content_extent - view.height()).max(0.);
                if next == 0. || next >= max {
                    wheel.stop_for_jump();
                }
                Some(next.min(max))
            } else {
                scroll_to
            }
        } else {
            scroll_to
        };
        let density = ui.pixels_per_point();
        let mut shift = Vec2::ZERO;
        shift[axis] = self.translation(density) * input.direction;
        // LazyColumn places the rows at integer pixels. Apply the pending
        // title padding and pixel alignment to content coordinates only.
        // Translating the entire viewport would crop its lower edge while
        // expanding the title. Keep the full precision for the next move.
        let mut paint_to = scroll_to.map(|target| {
            // The first layout can still have the old padding. An actual
            // remeasure of this list sees the updated bar at the same time.
            let padding = if self
                .coast_header_pass
                .is_some_and(|pass| pass != ui.ctx().cumulative_pass_nr())
            {
                0.
            } else {
                self.pending_header
            };
            let previous = (target - padding).max(0.);
            // A settled LazyColumn still places its first visible item at
            // an integer pixel. Otherwise the final fractional offset can
            // put later rows across a glyph rounding boundary. Keep the
            // original target for the next gesture and the scrollbar.
            let settled_body = input.header > 0.
                && previous > input.header
                && self.gesture.is_none()
                && self.velocity == 0.;
            if (self.spline.is_some() && self.velocity != 0.) || settled_body {
                (previous * density).round() / density
            } else {
                previous
            }
        });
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
        if !HORIZONTAL
            && let Some(target) = &mut paint_to
            && *target > input.header * 0.5
            && *target < input.header
            && self.pending_header == 0.
            && self.gesture.is_none()
            && self.velocity == 0.
        {
            // ScrollArea::id_salt wraps the salt in Id before combining it
            // with its parent. Match the ID handed to record_overscroll.
            let area_id = slot.make_persistent_id(Id::new(id));
            *target = crate::TopAppBarState::measured_padding(ui, area_id, *target);
        }
        if let Some(offset) = paint_to {
            area = if HORIZONTAL {
                area.horizontal_scroll_offset(offset)
            } else {
                area.vertical_scroll_offset(offset)
            };
        }
        // Reuse one entry per layer. Restore the enclosing scope before
        // returning so an adjacent list cannot inherit this list's drag.
        let layer = ui.layer_id().id;
        // Both ordinary and refreshable lists have advanced their springs
        // before layout. Make this sample visible to the content immediately.
        OverscrollState::publish(ui, self.edge.offset.abs(), density);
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
        if let (Some(target), Some(painted)) = (scroll_to, paint_to)
            && target != painted
            && scroll.state.offset[axis] == painted
        {
            // Respect a child-requested jump or a change in content extent.
            let max = (scroll.content_size[axis] - view.size()[axis]).max(0.);
            scroll.state.offset[axis] = target.clamp(0., max);
            scroll.state.store(ui.ctx(), scroll.id);
        }
        let mut wheel_delta = 0.;
        if !locked && ui.is_enabled() && !self.is_dragging() {
            let offset = scroll.state.offset[axis];
            let max = (scroll.content_size[axis] - view.size()[axis]).max(0.);
            wheel_delta = self.take_wheel(ui, axis, view, input.direction, offset, max);
            if wheel_delta != 0.
                && let Some(wheel) = &mut wheel
            {
                let next = wheel.after(ui, true, offset, offset + wheel_delta, 0., view.height());
                if next == 0. || next >= max {
                    wheel.stop_for_jump();
                }
                if next != offset + wheel_delta {
                    wheel_delta = next.min(max) - offset;
                }
            }
            if wheel_delta != 0. {
                scroll.state.offset[axis] = offset + wheel_delta;
                scroll.state.store(ui.ctx(), scroll.id);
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
            if let Some(wheel) = wheel {
                d.insert_temp(id, wheel);
            }
        });
        OverscrollAreaOutput {
            scroll,
            scrolling: self.is_dragging() || self.velocity != 0.,
            wheel_delta,
            overscroll_offset: self.edge.offset * input.direction,
            rebounding: !self.is_dragging() && self.edge.rebounding(density),
        }
    }
}

/// The Miuix theme's two-axis overscroll effect for custom canvases.
/// Both axes share one contact but retain independent edge springs and
/// logical positions. Call [Self::apply] explicitly for the drag response.
/// Installing a palette does not intercept arbitrary egui scroll widgets.
/// Use [OverscrollArea] for a list that should lock to its scrolling axis.
///
/// ```
/// use egui::{Color32, Rect, Sense, Ui, Vec2, vec2};
/// use miuix::OverscrollEffect;
///
/// // Store `offset` with the canvas and pass it back each frame.
/// fn map(ui: &mut Ui, offset: &mut Vec2) {
///     let view = ui.allocate_response(vec2(360., 220.), Sense::drag());
///     let size = vec2(1600., 1200.);
///     let pan = OverscrollEffect::apply(ui, &view, size, offset);
///     let origin = view.rect.min - *offset + pan.translation;
///     let paint = ui.painter_at(pan.clip_rect(view.rect));
///     paint.rect_filled(Rect::from_min_size(origin, size), 0., Color32::DARK_GRAY);
///     for point in [vec2(90., 80.), vec2(610., 250.), vec2(1400., 900.)] {
///         paint.circle_filled(origin + point, 12., Color32::LIGHT_BLUE);
///     }
/// }
/// ```
#[derive(Clone, Copy, Debug, Default)]
#[must_use = "apply the translation when painting the scrollable content"]
pub struct OverscrollEffect {
    /// Damped edge displacement in points, before rounding.
    pub overscroll_offset: Vec2,
    /// Translation for painting, rounded to physical pixels.
    pub translation: Vec2,
    /// Returning springs for x and y, respectively.
    pub rebounding: [bool; 2],
    /// Either displacement exceeds one physical pixel.
    pub in_progress: bool,
}

impl OverscrollEffect {
    /// Default layer clip within a stationary viewport. For decorations
    /// outside the translated layer, paint with the parent clip instead.
    pub fn clip_rect(&self, viewport: Rect) -> Rect {
        viewport.intersect(viewport.translate(self.translation))
    }

    /// Update a bounded surface after allocating its drag response. The
    /// response id owns the motion in this viewport. Keep it stable.
    /// Offsets measure distance from the physical top left in points.
    /// Positive drag moves the content right or down. A wheel passes any
    /// unused distance to the parent. Do not also scroll the same region
    /// with an egui ScrollArea.
    pub fn apply(ui: &Ui, drag: &Response, content_size: Vec2, offset: &mut Vec2) -> Self {
        let key = crate::list_popup::viewport_key(ui.ctx(), drag.id.with("miuix.pan"));
        let range = ui.ctx().screen_rect().size().max(Vec2::splat(1.));
        let density = ui.pixels_per_point();
        let mut input = ScrollInput {
            id: key,
            rect: drag.rect,
            drag: drag.clone(),
            direction: 1.,
            scope: ScrollScope::current(ui),
            line_wheel: None,
            allow_cross_axis_overflow: false,
            touch_slop: None,
            header: 0.,
            free_pan: true,
            overscroll_disabled: false,
        };
        input.scope.locked |= !drag.enabled();
        let mut out = Self::default();
        for axis in 0..2 {
            input.id = key.with(axis);
            let (mut state, _) = PullToRefreshState::load(ui, input.id);
            state.content_extent = if content_size[axis].is_finite() {
                content_size[axis].max(0.)
            } else {
                0.
            };
            let max = (state.content_extent - input.rect.size()[axis]).max(0.);
            state.set_offset(offset[axis].max(0.).min(max));
            let _ = if axis == 0 {
                state.update_scroll::<true>(ui, &input, range.x, None)
            } else {
                state.update_scroll::<false>(ui, &input, range.y, None)
            };
            if !input.locked() && ui.is_enabled() && !state.is_dragging() {
                let wheel = state.take_wheel(ui, axis, drag.interact_rect, 1., state.offset, max);
                state.offset += wheel;
            }
            offset[axis] = state.offset;
            out.overscroll_offset[axis] = state.edge.offset;
            out.translation[axis] = state.translation(density);
            out.rebounding[axis] = !state.is_dragging() && state.edge.rebounding(density);
            ui.data_mut(|data| *data.get_temp_mut_or_default(input.id) = state);
        }
        out.in_progress = OverscrollState::report(ui, out.overscroll_offset);
        out
    }
}

#[cfg(test)]
mod tests;
