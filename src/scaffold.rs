// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/{Scaffold,PullToRefresh,ScrollBar}.kt and utils/SpringUtils.kt.
// The original Kotlin implementations are licensed under Apache-2.0.

//! Page layout, touch refresh and overlay scrollbars for egui.
//!
//! ```
//! use miuix::{TopAppBar, FloatingActionButton, scaffold::*};
//! let ctx = egui::Context::default();
//! let mut refreshing = false;
//! let _ = ctx.run(Default::default(), |ctx| {
//!     egui::CentralPanel::default().show(ctx, |ui| {
//!         let page = Scaffold::new()
//!             .top_bar(52.0, |ui| {
//!                 TopAppBar::new("Photos").small().show(ui, |_| {}, |_| {});
//!             })
//!             .floating_action_button(FabPosition::End, |ui| {
//!                 ui.add(FloatingActionButton::new("+", "Add"));
//!             })
//!             .show(ui, |ui| {
//!                 PullToRefresh::new(&mut refreshing).show(ui, |ui| {
//!                     for i in 0..100 { ui.label(format!("Photo {i}")); }
//!                 })
//!             });
//!         if page.inner.refresh_requested {
//!             // Start the application update. Set refreshing to false when it finishes.
//!         }
//!     });
//! });
//! ```

use std::hash::Hash;

use egui::{
    Align, Align2, Color32, Id, Layout, Margin, PointerButton, Rect, Response, ScrollArea, Sense,
    Shape, Stroke, Ui, UiBuilder, Vec2,
    scroll_area::{ScrollAreaOutput, ScrollBarVisibility},
    vec2,
};

use crate::{
    Palette, SafeInsets,
    geometry::squircle_points_with_extension,
    typography::{TextStyle, paint_galley},
};

/// Position above the bottom bar, or over it for `EndOverlay`.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum FabPosition {
    Start,
    Center,
    #[default]
    End,
    EndOverlay,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum ToolbarPosition {
    TopStart,
    CenterStart,
    BottomStart,
    TopEnd,
    CenterEnd,
    BottomEnd,
    TopCenter,
    #[default]
    BottomCenter,
}

impl ToolbarPosition {
    /// Place the whole toolbar, including its outside padding, in the inset
    /// viewport below the top bar. All eight alignments use the same offset.
    pub fn place(self, viewport: Rect, size: Vec2, rtl: bool) -> Rect {
        self.alignment(rtl)
            .align_size_within_rect(fit(size, viewport), viewport)
            .translate(vec2(0., -4.))
    }

    fn alignment(self, rtl: bool) -> Align2 {
        use ToolbarPosition::*;
        let horizontal = match self {
            TopStart | CenterStart | BottomStart => edge(true, rtl),
            TopEnd | CenterEnd | BottomEnd => edge(false, rtl),
            TopCenter | BottomCenter => Align::Center,
        };
        let vertical = match self {
            TopStart | TopEnd | TopCenter => Align::Min,
            CenterStart | CenterEnd => Align::Center,
            BottomStart | BottomEnd | BottomCenter => Align::Max,
        };
        Align2([horizontal, vertical])
    }
}

impl FabPosition {
    /// Position a regular or glass button. The viewport excludes safe
    /// insets. Only EndOverlay can extend over the bottom bar.
    pub fn place(self, viewport: Rect, bar_top: f32, diameter: f32, rtl: bool) -> Rect {
        let mut bounds = viewport;
        if self != Self::EndOverlay {
            bounds.max.y = bar_top.clamp(viewport.top(), viewport.bottom());
        }
        let inset = 12_f32.min(bounds.size().min_elem().max(0.) * 0.5);
        let bounds = bounds.shrink(inset);
        let side = extent(diameter, bounds.size().min_elem().max(0.));
        let x = match self {
            Self::Start => edge(true, rtl),
            Self::Center => Align::Center,
            Self::End | Self::EndOverlay => edge(false, rtl),
        };
        Align2([x, Align::Max]).align_size_within_rect(Vec2::splat(side), bounds)
    }
}

fn edge(start: bool, rtl: bool) -> Align {
    if start != rtl { Align::Min } else { Align::Max }
}

type Content<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;

/// A single-pass layout. Slot sizes are in egui points so every closure runs
/// exactly once, including when a button mutates application state.
#[derive(Default)]
#[must_use = "call show(ui, ...) to lay out the page"]
pub struct Scaffold<'a> {
    insets: Option<SafeInsets>,
    background: Option<Color32>,
    rtl: Option<bool>,
    top: Option<(f32, Content<'a>)>,
    bottom: Option<(f32, Content<'a>)>,
    toolbar: Option<(ToolbarPosition, Vec2, Content<'a>)>,
    fab: Option<(FabPosition, f32, Content<'a>)>,
    snackbar: Option<(Vec2, Content<'a>)>,
    popup: Option<Content<'a>>,
}

/// The content's result and the final positions of the scaffold slots.
pub struct ScaffoldOutput<R> {
    pub inner: R,
    pub response: Response,
    pub content_rect: Rect,
    pub top_bar: Option<Rect>,
    pub bottom_bar: Option<Rect>,
    pub floating_toolbar: Option<Rect>,
    pub floating_action_button: Option<Rect>,
    pub snackbar: Option<Rect>,
}

fn extent(value: f32, limit: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0., limit.max(0.))
    } else {
        0.
    }
}

fn fit(size: Vec2, bounds: Rect) -> Vec2 {
    vec2(
        extent(size.x, bounds.width()),
        extent(size.y, bounds.height()),
    )
}

fn viewport(ui: &mut Ui) -> (Rect, Response) {
    let size = ui.available_size();
    let limit = ui.ctx().screen_rect().size();
    let axis = |v: f32, default: f32| if v.is_finite() { v.max(0.) } else { default };
    ui.allocate_exact_size(
        vec2(axis(size.x, limit.x), axis(size.y, limit.y)),
        Sense::hover(),
    )
}

fn slot<R>(ui: &mut Ui, id: Id, rect: Rect, draw: impl FnOnce(&mut Ui) -> R) -> R {
    slot_with_info(ui, id, rect, egui::UiStackInfo::default(), draw)
}

fn slot_with_info<R>(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    info: egui::UiStackInfo,
    draw: impl FnOnce(&mut Ui) -> R,
) -> R {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .ui_stack_info(info),
    );
    child.shrink_clip_rect(rect);
    draw(&mut child)
}

impl<'a> Scaffold<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Override the remaining [crate::WindowInsets] for this scaffold.
    /// Pass [Margin::ZERO] for an edge-to-edge body. Bars consume their own
    /// top or bottom inset. Horizontal insets apply to
    /// the body and floating items, leaving the bars edge-to-edge.
    pub fn content_window_insets(mut self, insets: Margin) -> Self {
        self.insets = Some(SafeInsets {
            left: f32::from(insets.left),
            top: f32::from(insets.top),
            right: f32::from(insets.right),
            bottom: f32::from(insets.bottom),
        });
        self
    }
    pub fn container_color(mut self, color: Color32) -> Self {
        self.background = Some(color);
        self
    }
    /// Override the inherited direction for slot placement and child layouts.
    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.rtl = Some(rtl);
        self
    }
    pub fn top_bar(mut self, height: f32, draw: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.top = Some((height, Box::new(draw)));
        self
    }
    pub fn bottom_bar(mut self, height: f32, draw: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.bottom = Some((height, Box::new(draw)));
        self
    }
    /// The standard 60-point button has a 12-point edge inset.
    pub fn floating_action_button(
        self,
        position: FabPosition,
        draw: impl FnOnce(&mut Ui) + 'a,
    ) -> Self {
        self.floating_action_button_sized(position, 60., draw)
    }

    /// Choose the measured outer diameter, for example 56 for a glass button.
    pub fn floating_action_button_sized(
        mut self,
        position: FabPosition,
        diameter: f32,
        draw: impl FnOnce(&mut Ui) + 'a,
    ) -> Self {
        self.fab = Some((position, diameter, Box::new(draw)));
        self
    }
    pub fn floating_toolbar(
        mut self,
        position: ToolbarPosition,
        size: Vec2,
        draw: impl FnOnce(&mut Ui) + 'a,
    ) -> Self {
        self.toolbar = Some((position, size, Box::new(draw)));
        self
    }
    pub fn snackbar(mut self, size: Vec2, draw: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.snackbar = Some((size, Box::new(draw)));
        self
    }
    /// The last slot paints over the whole scaffold, including the bars.
    pub fn popup_host(mut self, draw: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.popup = Some(Box::new(draw));
        self
    }

    /// Fill the available area and clip the body between both bars.
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> ScaffoldOutput<R> {
        let (page, response) = viewport(ui);
        let id = response.id;
        let rtl = self
            .rtl
            .unwrap_or_else(|| ui.layout().prefer_right_to_left());
        let palette = Palette::of(ui);
        ui.painter()
            .rect_filled(page, 0., self.background.unwrap_or(palette.page_surface));
        let scope = crate::window::insets::Scope::of(ui);
        let insets = self
            .insets
            .unwrap_or_else(|| scope.map(|s| s.remaining(ui)).unwrap_or_default());
        let left = extent(insets.left, page.width());
        let right = extent(insets.right, page.width() - left);
        let top = extent(self.top.as_ref().map_or(0., |s| s.0), page.height());
        let bottom = extent(
            self.bottom.as_ref().map_or(0., |s| s.0),
            page.height() - top,
        );
        let top_bar = (top > 0.).then(|| Rect::from_min_size(page.min, vec2(page.width(), top)));
        let bottom_bar = (bottom > 0.)
            .then(|| Rect::from_min_max(page.left_bottom() - vec2(0., bottom), page.max));
        let start = if top > 0. {
            top
        } else {
            extent(insets.top, page.height() - bottom)
        };
        let end = if bottom > 0. {
            bottom
        } else {
            extent(insets.bottom, page.height() - start)
        };
        let body = Rect::from_min_max(page.min + vec2(left, start), page.max - vec2(right, end));
        let mut floating = body;
        floating.min.y = page.top() + top + extent(insets.top, page.height() - top);
        floating.max.y =
            page.bottom() - extent(insets.bottom, (page.bottom() - floating.top()).max(0.));
        let floating_toolbar = self
            .toolbar
            .as_ref()
            .map(|(position, size, _)| position.place(floating, *size, rtl));
        let floating_action_button = self
            .fab
            .as_ref()
            .map(|(position, diameter, _)| position.place(floating, body.bottom(), *diameter, rtl));
        let snackbar = self.snackbar.as_ref().map(|(size, _)| {
            let mut bounds = body;
            if let Some(fab) = floating_action_button {
                bounds.max.y = bounds.bottom().min(fab.top());
            }
            if let (Some(toolbar), Some((position, _, _))) = (floating_toolbar, &self.toolbar)
                && position.alignment(rtl).y() == Align::Max
            {
                bounds.max.y = bounds.bottom().min(toolbar.top() - 4.).max(bounds.top());
            }
            Align2::CENTER_BOTTOM.align_size_within_rect(fit(*size, bounds), bounds)
        });
        // Descendants can opt into this scaffold as their overlay host.
        // Record the full pane, including bars, rather than a nested row's clip.
        let mut host = ui.new_child(
            UiBuilder::new()
                .id_salt(id.with("slots"))
                .max_rect(page)
                .layout(Layout::top_down(if rtl { Align::Max } else { Align::Min }))
                .ui_stack_info(
                    crate::text::content_scope()
                        .with_tag_value("miuix.scaffold.bounds", page.intersect(ui.clip_rect())),
                ),
        );
        // Scaffold.kt wraps all slots, including the popup host, in a
        // Surface. Its onSurface ink is independent of the page fill.
        if host.visuals().override_text_color != Some(palette.on_surface) {
            host.visuals_mut().override_text_color = Some(palette.on_surface);
        }
        let ui = &mut host;
        // Only the body consumes its padding. Bars and popup hosts retain
        // the original root edges, even on a translated navigation page.
        let body_info = scope
            .map(|s| {
                s.consume(SafeInsets {
                    left,
                    right,
                    top: start,
                    bottom: end,
                })
            })
            .unwrap_or_default();
        let inner = slot_with_info(ui, id.with("body"), body, body_info, content);
        if let (Some(rect), Some((_, draw))) = (top_bar, self.top) {
            slot(ui, id.with("top"), rect, draw);
        }
        if let (Some(rect), Some((_, draw))) = (snackbar, self.snackbar) {
            slot(ui, id.with("message"), rect, draw);
        }
        if let (Some(rect), Some((_, draw))) = (bottom_bar, self.bottom) {
            slot(ui, id.with("bottom"), rect, draw);
        }
        if let (Some(rect), Some((_, _, draw))) = (floating_toolbar, self.toolbar) {
            slot(ui, id.with("toolbar"), rect, draw);
        }
        if let (Some(rect), Some((_, _, draw))) = (floating_action_button, self.fab) {
            slot(ui, id.with("fab"), rect, draw);
        }
        if let Some(draw) = self.popup {
            slot(ui, id.with("popup"), page, draw);
        }
        ScaffoldOutput {
            inner,
            response,
            content_rect: body,
            top_bar,
            bottom_bar,
            floating_toolbar,
            floating_action_button,
            snackbar,
        }
    }
}

mod fling;
#[cfg(test)]
mod floating_tests;
mod line_wheel;
mod overscroll;
mod pull;
mod scrollbar;
pub use line_wheel::LineWheel;
pub use overscroll::{
    OverscrollArea, OverscrollAreaOutput, OverscrollEffect, OverscrollObserver, OverscrollState,
};
pub use scrollbar::*;

fn scroll_area(id: Id, horizontal: bool) -> ScrollArea {
    ScrollArea::new([horizontal, !horizontal])
        .id_salt(id)
        .min_scrolled_height(0.)
        .min_scrolled_width(0.)
        .auto_shrink([false, false])
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum RefreshState {
    #[default]
    Idle,
    Pulling,
    ThresholdReached,
    Refreshing,
    RefreshComplete,
}

/// The refresh header, gesture and content scrolling share a persistent id.
#[derive(Default, Clone, Copy, Debug)]
pub struct PullToRefreshState {
    pub phase: RefreshState,
    /// Progress relative to the larger of the visual and trigger thresholds.
    pub pull_progress: f32,
    /// Progress relative to a full-height finger drag, after damping.
    pub full_drag_progress: f32,
    /// Damped refresh pull in points. A reversal may briefly cross below zero.
    pub drag_offset: f32,
    gesture: Option<pull::Gesture>,
    edge: pull::Edge,
    haptic: crate::haptic::ScrollEndHaptic,
    animation_sample: Option<(u64, f64)>,
    offset: f32,
    content_extent: f32,
    velocity: f32,
    spline: Option<fling::Spline>,
    pending_header: f32,
    coast_header_pass: Option<u64>,
    spring_velocity: f32,
    spring_time: Option<f64>,
    completed: f64,
    completion_offset: f32,
}

impl PullToRefreshState {
    /// Visual list displacement at a scroll boundary, in points. A negative
    /// value means the end was pulled upward. This never changes the logical
    /// scroll position or contributes to refresh progress.
    pub fn overscroll_offset(&self) -> f32 {
        self.edge.offset
    }

    // SpringUtils.kt SpringEngine, with no initial velocity. The threshold is
    // one physical pixel, even though our scroll positions are logical points.
    fn settle(&mut self, ui: &Ui, target: f32, time: f64) -> bool {
        if let Some(last) = self.spring_time.replace(time)
            && time > last
        {
            pull::step(
                &mut self.drag_offset,
                &mut self.spring_velocity,
                target,
                (time - last) as f32,
                false,
            );
        }
        if ui.style().animation_time <= 0.
            || (self.drag_offset - target).abs() * ui.pixels_per_point() < 1.
        {
            self.drag_offset = target;
            self.spring_velocity = 0.;
            self.spring_time = None;
            true
        } else {
            ui.ctx().request_repaint();
            false
        }
    }
}

pub struct PullToRefreshOutput<R> {
    pub scroll: ScrollAreaOutput<R>,
    pub state: PullToRefreshState,
    /// True once after an armed release settles at the refresh position.
    /// Programmatic refreshes do not emit a second request.
    pub refresh_requested: bool,
}

/// Drag down at the beginning of a vertical list. A successful release sets the
/// borrowed flag to true. Clear it after loading to play the completion animation.
#[must_use = "call show to display the refreshable list"]
pub struct PullToRefresh<'a> {
    refreshing: &'a mut bool,
    threshold: f32,
    top_padding: f32,
    salt: Option<Id>,
    bar: Option<VerticalScrollBar>,
    color: Color32,
    circle_size: f32,
    refresh_text_style: TextStyle,
    texts: [&'a str; 4],
}

impl<'a> PullToRefresh<'a> {
    pub fn new(refreshing: &'a mut bool) -> Self {
        Self {
            refreshing,
            threshold: 0.25,
            top_padding: 0.,
            salt: None,
            bar: Some(VerticalScrollBar::new()),
            color: Color32::GRAY,
            circle_size: 20.,
            refresh_text_style: TextStyle::new(14.).bold(),
            texts: [
                "Pull down to refresh",
                "Release to refresh",
                "Refreshing...",
                "Refreshed successfully",
            ],
        }
    }
    pub fn id_salt(mut self, salt: impl Hash) -> Self {
        self.salt = Some(Id::new(salt));
        self
    }
    /// Fraction of maximum damped travel required to trigger a refresh.
    pub fn refresh_threshold(mut self, fraction: f32) -> Self {
        if fraction.is_finite() {
            self.threshold = fraction.clamp(0., 1.);
        }
        self
    }
    /// Offset the refresh indicator by the same top padding the list content
    /// reserves for its overlaid app bar. The list itself remains scrollable
    /// under that bar.
    pub fn content_top_padding(mut self, padding: f32) -> Self {
        self.top_padding = padding.max(0.);
        self
    }
    pub fn scroll_bar(mut self, bar: Option<VerticalScrollBar>) -> Self {
        self.bar = bar;
        self
    }
    pub fn color(mut self, color: Color32) -> Self {
        self.color = color;
        self
    }
    /// Set the ring diameter in points (default 20). The expanded header
    /// reserves another 36 points for the caption. The drag threshold is
    /// independent of the diameter. Nonpositive or nonfinite sizes are ignored.
    pub fn circle_size(mut self, size: f32) -> Self {
        if size.is_finite() && size > 0. {
            self.circle_size = size;
        }
        self
    }
    /// Style all four refresh captions. Defaults to 14-point bold.
    /// [Self::color] applies to both the ring and the caption.
    pub fn refresh_text_style(mut self, style: TextStyle) -> Self {
        self.refresh_text_style = style;
        self
    }
    pub fn refresh_texts(mut self, texts: [&'a str; 4]) -> Self {
        self.texts = texts;
        self
    }

    pub fn show<R>(
        self,
        ui: &mut Ui,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> PullToRefreshOutput<R> {
        self.show_with_state(ui, |ui, _| content(ui))
    }

    /// Render the content with this frame's gesture and animation sample.
    /// Use `state.full_drag_progress` for a readout independent of the threshold.
    pub fn show_with_state<R>(
        self,
        ui: &mut Ui,
        content: impl FnOnce(&mut Ui, PullToRefreshState) -> R,
    ) -> PullToRefreshOutput<R> {
        let (rect, response) = viewport(ui);
        let id = self
            .salt
            .map_or(response.id, |key| ui.make_persistent_id(key))
            .with("refresh");
        let (mut state, time) = PullToRefreshState::load(ui, id);
        let height = ui.ctx().screen_rect().height().max(1.);
        let full = height / 3.;
        let rest = height / 24.;
        let trigger = full * self.threshold;
        let animation = ui.style().animation_time > 0.;
        let mut requested = false;
        // PullToRefresh.kt samples a new programmatic request only at Idle.
        // Finish any pull or completion first. A short request that ends
        // while the header is closing must not restart the indicator.
        if *self.refreshing && matches!(state.phase, RefreshState::Idle | RefreshState::Refreshing)
        {
            if state.phase != RefreshState::Refreshing {
                state.spring_velocity = 0.;
                state.spring_time = None;
            } else if state.spring_time.is_none() {
                // A settled indicator tracks changes in the window height.
                state.drag_offset = rest;
            }
            state.phase = RefreshState::Refreshing;
            state.cancel_gesture(ui, id.with("drag"));
            state.edge = Default::default();
            state.velocity = 0.;
        } else if state.phase == RefreshState::Refreshing {
            state.phase = RefreshState::RefreshComplete;
            state.completed = time;
            state.completion_offset = state.drag_offset.min(rest);
            state.spring_time = None;
            state.spring_velocity = 0.;
        }
        let busy = matches!(
            state.phase,
            RefreshState::Refreshing | RefreshState::RefreshComplete
        );
        // Register before the children. A slider, text field or thumb under the
        // pointer keeps its own drag, even when the list cannot scroll.
        let input = overscroll::ScrollInput::new::<false>(ui, id, rect, busy);
        let scroll_to = if busy {
            if ui.is_enabled() && ui.rect_contains_pointer(rect) {
                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            }
            None
        } else {
            state.update_scroll::<false>(ui, &input, height, Some(trigger))
        };
        if state.phase == RefreshState::RefreshComplete {
            let progress = if animation {
                ((time - state.completed) / 0.2).clamp(0., 1.) as f32
            } else {
                1.
            };
            // CubicBezierEasing(0, 0, 0, .37) has x(u) = u³.
            let u = progress.cbrt();
            state.drag_offset = state.completion_offset * (1. - u * u * (1.11 - 0.11 * u));
            if progress >= 1. {
                state.phase = RefreshState::Idle;
            } else {
                ui.ctx().request_repaint();
            }
        } else if state.gesture.is_none() && state.phase != RefreshState::Idle {
            let armed = state.phase == RefreshState::ThresholdReached;
            let target = if state.phase == RefreshState::Refreshing || armed {
                rest
            } else {
                0.
            };
            if state.settle(ui, target, time) && state.phase != RefreshState::Refreshing {
                if armed {
                    state.phase = RefreshState::Refreshing;
                    requested = !*self.refreshing;
                    *self.refreshing = true;
                } else {
                    state.phase = RefreshState::Idle;
                }
            }
        }
        if *self.refreshing && state.phase == RefreshState::Idle {
            ui.ctx().request_repaint();
        }
        state.pull_progress = (state.drag_offset / rest.max(trigger)).clamp(0., 1.);
        state.full_drag_progress = (state.drag_offset / full).clamp(0., 1.);
        let visible = if trigger > 0. {
            (state.drag_offset / rest.min(trigger)).clamp(0., 1.)
        } else if state.drag_offset > 0. {
            1.
        } else {
            0.
        };
        let stretch = (state.drag_offset - rest).max(0.);
        // RefreshHeightModifier rounds both heights during measurement.
        let density = ui.pixels_per_point();
        let header = extent(
            (((self.circle_size + 36.) * visible + stretch) * density).round() / density,
            rect.height(),
        );
        if header > 0. && self.top_padding < rect.height() {
            let bounds = Rect::from_min_size(
                rect.min + vec2(0., (self.top_padding * density).round() / density),
                vec2(rect.width(), header),
            );
            self.indicator(ui, bounds.intersect(rect), &state, visible, rest, time);
        }
        let view = Rect::from_min_max(rect.min + vec2(0., header), rect.max);
        let scroll = state
            .show_scroll(ui, &input, view, scroll_to, self.bar, content)
            .scroll;
        PullToRefreshOutput {
            scroll,
            state,
            refresh_requested: requested,
        }
    }

    fn indicator(
        &self,
        ui: &Ui,
        bounds: Rect,
        state: &PullToRefreshState,
        visible: f32,
        rest: f32,
        time: f64,
    ) {
        if !ui.is_rect_visible(bounds) {
            return;
        }
        let painter = ui.painter().with_clip_rect(bounds);
        let size = self.circle_size;
        let center = bounds.center_top() + vec2(0., size / 1.8);
        let width = size / 11.;
        let stretch = (state.drag_offset - rest).max(0.);
        let density = ui.pixels_per_point();
        let height = ((size * visible + stretch) * density).round() / density;
        let canvas = ((size * density).round() / density).min(bounds.width());
        let radius = (height.min(canvas) / 2.).max(size / 3.5);
        let remaining = (state.drag_offset / rest).min(1.);
        let alpha = match state.phase {
            RefreshState::Idle => return,
            RefreshState::Pulling if stretch == 0. => (visible - 0.2).max(0.),
            RefreshState::Pulling | RefreshState::ThresholdReached => 1.,
            RefreshState::Refreshing => ((visible - 0.2) / 0.8).clamp(0., 1.),
            RefreshState::RefreshComplete => (remaining - 0.35).max(0.),
        };
        let tint = self.color.gamma_multiply(alpha);
        let stroke = Stroke::new(width, tint);
        if state.phase == RefreshState::RefreshComplete {
            let reduced = radius * remaining.max(0.9);
            painter.circle_stroke(center + vec2(0., reduced - radius - width), reduced, stroke);
        } else if stretch > 0. {
            let ring = Rect::from_min_max(
                center - Vec2::splat(radius),
                center + vec2(radius, radius + stretch),
            );
            painter.add(Shape::closed_line(
                squircle_points_with_extension(ring, radius, 1.),
                stroke,
            ));
        } else {
            painter.circle_stroke(center, radius, stroke);
        }
        if state.phase == RefreshState::Refreshing {
            let orbit = Rect::from_center_size(center, Vec2::splat(2. * (radius - width)));
            let angle = if ui.style().animation_time > 0. && ui.is_rect_visible(orbit) {
                ui.ctx().request_repaint();
                (time / 0.8).fract() as f32 * std::f32::consts::TAU
            } else {
                0.
            };
            painter.circle_filled(
                center + Vec2::angled(angle) * (radius - 2. * width),
                width,
                tint,
            );
        }
        let fade = ((visible - 0.5) * 2.).clamp(0., 1.);
        let (label, alpha) = match state.phase {
            RefreshState::Idle => return,
            RefreshState::Pulling if visible <= 0.6 => return,
            RefreshState::Pulling => (self.texts[0], fade),
            RefreshState::ThresholdReached => (self.texts[1], 1.),
            RefreshState::Refreshing => (self.texts[2], fade),
            RefreshState::RefreshComplete => (self.texts[3], remaining),
        };
        if alpha > 0. && !label.is_empty() {
            let style = self.refresh_text_style;
            let text = style.layout_galley(ui, label, Color32::PLACEHOLDER, bounds.width());
            let gap = (6. * density).round() / density;
            let origin = bounds.center_top()
                + vec2(-text.size().x / 2., height + gap)
                + style.galley_offset(ui, &text);
            paint_galley(&painter, origin, text, self.color.gamma_multiply(alpha));
        }
    }
}

// SpringMath.obtainDampingDistance, normalized by the viewport height.
fn damping(distance: f32, height: f32) -> f32 {
    // Kotlin evaluates this polynomial in Double, including the endpoint.
    let t = f64::from((distance / height).clamp(0., 1.));
    (f64::from(height) * (t - t * t + t * t * t / 3.)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, Frame, Modifiers, Pos2, RawInput, pos2};

    fn frame<T>(ctx: &Context, events: Vec<Event>, mut draw: impl FnMut(&mut Ui) -> T) -> T {
        let mut result = None;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            result = Some(
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, &mut draw)
                    .inner,
            );
        });
        result.unwrap()
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn scaffold_provides_surface_ink_to_every_slot_and_restores_the_parent() {
        let ctx = Context::default();
        let palette = Palette::DARK;
        palette.apply(&ctx);
        frame(&ctx, vec![], |ui| {
            assert_eq!(crate::content_color(ui), palette.on_background);
            let check = |ui: &mut Ui| {
                assert_eq!(crate::content_color(ui), palette.on_surface);
                let line = crate::Text::new("Value").layout(ui, Vec2::INFINITY);
                assert_eq!(line.galley.job.sections[0].format.color, palette.on_surface);
            };
            Scaffold::new()
                .container_color(Color32::BLACK)
                .top_bar(52., check)
                .bottom_bar(56., check)
                .floating_action_button(FabPosition::End, check)
                .snackbar(vec2(280., 48.), check)
                .floating_toolbar(ToolbarPosition::BottomCenter, vec2(170., 48.), check)
                .popup_host(check)
                .show(ui, check);
            assert_eq!(crate::content_color(ui), palette.on_background);
        });
    }

    #[test]
    fn scaffold_measures_once_and_draws_overlays_above_content() {
        use std::cell::RefCell;
        let order = RefCell::new(Vec::new());
        let result = frame(&Context::default(), vec![], |ui| {
            order.borrow_mut().clear();
            Scaffold::new()
                .content_window_insets(Margin::same(10))
                .top_bar(52., |_| order.borrow_mut().push("top"))
                .bottom_bar(56., |_| order.borrow_mut().push("bottom"))
                .floating_action_button(FabPosition::End, |_| order.borrow_mut().push("button"))
                .snackbar(vec2(280., 48.), |_| order.borrow_mut().push("message"))
                .floating_toolbar(ToolbarPosition::BottomCenter, vec2(170., 48.), |_| {
                    order.borrow_mut().push("toolbar")
                })
                .popup_host(|_| order.borrow_mut().push("popup"))
                .show(ui, |ui| {
                    order.borrow_mut().push("body");
                    ui.available_rect_before_wrap()
                })
        });
        assert_eq!(
            result.inner,
            Rect::from_min_max(pos2(10., 52.), pos2(390., 544.))
        );
        let fab = result.floating_action_button.unwrap();
        assert_eq!(fab.right_bottom(), pos2(378., 532.));
        assert_eq!(fab.size(), Vec2::splat(60.));
        assert_eq!(result.floating_toolbar.unwrap().bottom(), 586.);
        assert!(result.snackbar.unwrap().bottom() <= fab.top());
        assert_eq!(
            *order.borrow(),
            [
                "body", "top", "message", "bottom", "toolbar", "button", "popup"
            ]
        );
    }

    #[test]
    fn overlay_button_follows_rtl_and_system_inset() {
        let result = frame(&Context::default(), vec![], |ui| {
            Scaffold::new()
                .content_window_insets(Margin::same(10))
                .right_to_left(true)
                .bottom_bar(72., |_| {})
                .floating_action_button(FabPosition::EndOverlay, |_| {})
                .show(ui, |_| {})
        });
        assert_eq!(result.content_rect.top(), 10.);
        assert_eq!(
            result.floating_action_button.unwrap().left_bottom(),
            pos2(22., 578.)
        );
    }

    #[test]
    fn horizontal_scrollbar_preserves_height_and_scrolls_only_the_x_axis() {
        let ctx = Context::default();
        let draw = |ui: &mut Ui| {
            HorizontalScrollBar::new().fade(false).show(ui, |ui| {
                ui.set_min_width(1600.);
                ui.available_height()
            })
        };
        let initial = frame(&ctx, vec![], draw);
        assert_eq!(initial.inner, 600.);
        let pos = initial.inner_rect.center_bottom() - vec2(0., 5.);
        let scroll = frame(
            &ctx,
            vec![Event::PointerMoved(pos), button(pos, true)],
            draw,
        );
        assert_eq!(scroll.state.offset, vec2(600., 0.));
        let dragged = pos + vec2(50., 0.);
        let scroll = frame(&ctx, vec![Event::PointerMoved(dragged)], draw);
        assert_eq!(scroll.state.offset, vec2(800., 0.));
        frame(&ctx, vec![button(dragged, false)], draw);
        assert_eq!(frame(&ctx, vec![], draw).state.offset, scroll.state.offset);
    }

    #[test]
    fn scrollbar_axes_have_independent_ids_and_mirror_in_rtl() {
        let ctx = Context::default();
        let mut x = 0.;
        let mut y = 0.;
        let mut draw = |ui: &mut Ui| {
            let id = Id::new("canvas");
            let view = ui.max_rect();
            let horizontal = HorizontalScrollBar::new()
                .right_to_left(true)
                .track_padding(Margin::symmetric(20, 0))
                .fade(false)
                .attach_adapter(
                    ui,
                    id,
                    view,
                    &mut HorizontalScrollAdapter::new(&mut x, 1600., 400.),
                )
                .unwrap();
            let vertical = VerticalScrollBar::new()
                .right_to_left(true)
                .interactive(false)
                .attach_adapter(
                    ui,
                    id,
                    view,
                    &mut VerticalScrollAdapter::new(&mut y, 2400., 600.),
                )
                .unwrap();
            assert_ne!(horizontal.id, vertical.id);
            assert_eq!(horizontal.rect.width(), 360.);
            assert_eq!(vertical.rect.left(), view.left());
            assert!(!vertical.sense.senses_click());
        };
        frame(&ctx, vec![], &mut draw);
        let pos = pos2(25., 594.);
        frame(
            &ctx,
            vec![
                Event::PointerMoved(pos),
                button(pos, true),
                button(pos, false),
            ],
            &mut draw,
        );
        assert_eq!(x, 1200.);
        assert_eq!(y, 0.);
    }

    #[test]
    fn standalone_horizontal_adapter_handles_keyboard_and_hidden_tracks() {
        use egui::Key;
        let ctx = Context::default();
        let mut value = 200.;
        for (key, expected) in [
            (None, 200.),
            (Some(Key::ArrowRight), 190.),
            (Some(Key::End), 400.),
            (Some(Key::Home), 0.),
        ] {
            let events = key
                .into_iter()
                .map(|key| Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect();
            frame(&ctx, events, |ui| {
                let mut adapter = HorizontalScrollAdapter::new(&mut value, 500., 100.);
                let bar = HorizontalScrollBar::new().right_to_left(true);
                let response = bar.show_adapter(ui, &mut adapter).unwrap();
                if key.is_none() {
                    response.request_focus();
                }
                assert_eq!(response.changed(), key.is_some());
                let mut fitting = HorizontalScrollAdapter::new(&mut value, 100., 100.);
                assert!(bar.show_adapter(ui, &mut fitting).is_none());
            });
            assert_eq!(value, expected);
        }
    }

    #[test]
    fn scrollbar_click_scrolls_and_persists_without_reserving_width() {
        let ctx = Context::default();
        let draw = |ui: &mut Ui| {
            VerticalScrollBar::new().fade(false).show(ui, |ui| {
                ui.set_min_height(2400.);
                ui.available_width()
            })
        };
        let initial = frame(&ctx, vec![], draw);
        assert_eq!(initial.inner, 400.);
        let pos = initial.inner_rect.right_center() - vec2(5., 0.);
        let moved = frame(
            &ctx,
            vec![
                Event::PointerMoved(pos),
                button(pos, true),
                button(pos, false),
            ],
            draw,
        );
        assert!((moved.state.offset.y - 900.).abs() < 1.);
        assert_eq!(
            frame(&ctx, vec![], draw).state.offset.y,
            moved.state.offset.y
        );
    }

    #[test]
    fn refresh_indicator_scales_the_ring_and_reserves_the_caption_below_it() {
        use crate::typography::FontWeight;

        for custom in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut fonts = egui::FontDefinitions::default();
            let stack = fonts.families[&egui::FontFamily::Proportional].clone();
            fonts.families.insert(FontWeight::Bold.family(), stack);
            ctx.set_fonts(fonts);
            let size = if custom { 32. } else { 20. };
            let style = if custom {
                TextStyle::new(16.).line_height(1.5)
            } else {
                TextStyle::new(14.).bold()
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
                ..Default::default()
            };
            let mut baseline_offset = 0.;
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let mut active = true;
                    let mut refresh = PullToRefresh::new(&mut active)
                        .content_top_padding(8.)
                        .color(Color32::BLUE)
                        .refresh_texts(["Pull", "Release", "Loading", "Done"]);
                    if custom {
                        refresh = refresh.circle_size(size).refresh_text_style(style);
                    }
                    let out = refresh.show(ui, |_| ());
                    assert_eq!(out.scroll.inner_rect.top(), size + 36.);
                    assert_eq!(out.state.drag_offset, 25.);
                    assert_eq!(out.state.pull_progress, 0.5);
                    assert!(!out.refresh_requested);
                    let caption = style.layout_galley(ui, "Loading", Color32::PLACEHOLDER, 400.);
                    baseline_offset = style.galley_offset(ui, &caption).y;
                });
            });
            let ring = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Circle(c) if c.stroke.color == Color32::BLUE => Some(c),
                    _ => None,
                })
                .expect("outlined refresh ring");
            assert_eq!(ring.radius, size / 2.);
            assert_eq!(ring.stroke.width, size / 11.);
            assert_eq!(ring.center, pos2(200., 8. + size / 1.8));
            let text = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == "Loading" => Some(t),
                    _ => None,
                })
                .expect("refresh caption");
            let format = &text.galley.job.sections[0].format;
            assert_eq!(format.font_id.size, style.font_size);
            assert_eq!(format.line_height, Some(style.line_height_points()));
            let family = if custom {
                egui::FontFamily::Proportional
            } else {
                FontWeight::Bold.family()
            };
            assert_eq!(format.font_id.family, family);
            assert_eq!(text.fallback_color, Color32::BLUE);
            assert!((text.pos.y - baseline_offset - (8. + size + 6.)).abs() < 0.001);
        }
    }

    #[test]
    fn refresh_circle_size_changes_partial_and_stretched_height_without_rearming() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |events, size| {
            frame(&ctx, events, |ui| {
                let mut active = false;
                PullToRefresh::new(&mut active)
                    .circle_size(size)
                    .show(ui, |_| ())
            })
        };
        let start = pos2(120., 80.);
        draw(vec![], 20.);
        draw(vec![Event::PointerMoved(start), button(start, true)], 20.);
        let partial = draw(vec![Event::PointerMoved(start + vec2(0., 20.))], 32.);
        assert_eq!(partial.state.phase, RefreshState::Pulling);
        assert!((0.0..25.0).contains(&partial.state.drag_offset));
        assert_eq!(
            partial.scroll.inner_rect.top(),
            (68. * partial.state.drag_offset / 25.).round()
        );
        let armed = draw(vec![Event::PointerMoved(start + vec2(0., 100.))], 32.);
        assert_eq!(armed.state.phase, RefreshState::ThresholdReached);
        assert_eq!(
            armed.scroll.inner_rect.top(),
            (68. + armed.state.drag_offset - 25.).round()
        );
        let changed = draw(vec![], 20.);
        assert_eq!(changed.state.drag_offset, armed.state.drag_offset);
        assert_eq!(changed.state.phase, armed.state.phase);
        assert_eq!(
            armed.scroll.inner_rect.top() - changed.scroll.inner_rect.top(),
            12.
        );
        assert!(!changed.refresh_requested);
    }

    #[test]
    fn refresh_arms_on_pull_and_requests_once_on_release() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut refreshing = false;
        let draw = |events, flag: &mut bool| {
            frame(&ctx, events, |ui| {
                PullToRefresh::new(flag).show(ui, |ui| {
                    ui.label("Short list");
                })
            })
        };
        let start = pos2(120., 80.);
        let end = pos2(120., 180.);
        draw(vec![], &mut refreshing);
        draw(
            vec![Event::PointerMoved(start), button(start, true)],
            &mut refreshing,
        );
        let armed = draw(vec![Event::PointerMoved(end)], &mut refreshing);
        assert_eq!(armed.state.phase, RefreshState::ThresholdReached);
        assert!(!armed.refresh_requested);
        let released = draw(vec![button(end, false)], &mut refreshing);
        assert!(released.refresh_requested && refreshing);
        assert_eq!(released.state.phase, RefreshState::Refreshing);
        assert!(!draw(vec![], &mut refreshing).refresh_requested);
        refreshing = false;
        assert_eq!(
            draw(vec![], &mut refreshing).state.phase,
            RefreshState::Idle
        );
    }

    #[test]
    fn measuring_the_release_again_does_not_request_a_second_refresh() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut refreshing = false;
        let mut draw = |events, retry| {
            let mut requests = Vec::new();
            frame(&ctx, events, |ui| {
                let out = PullToRefresh::new(&mut refreshing).show(ui, |_| ());
                requests.push((out.state.phase, out.refresh_requested));
                if retry && requests.len() == 1 {
                    ui.ctx().request_discard("measure again on refresh release");
                }
            });
            requests
        };
        let start = pos2(120., 80.);
        let end = pos2(120., 180.);
        draw(vec![], false);
        draw(vec![Event::PointerMoved(start), button(start, true)], false);
        draw(vec![Event::PointerMoved(end)], false);
        assert_eq!(
            draw(vec![button(end, false)], true),
            [
                (RefreshState::Refreshing, true),
                (RefreshState::Refreshing, false)
            ]
        );
        assert_eq!(draw(vec![], false), [(RefreshState::Refreshing, false)]);
    }

    #[test]
    fn refresh_cancelled_release_rebounds_without_requesting_data() {
        let ctx = Context::default();
        let mut refreshing = false;
        let mut draw = |events| {
            let out = frame(&ctx, events, |ui| {
                PullToRefresh::new(&mut refreshing)
                    .show_with_state(ui, |_, state| state.full_drag_progress)
            });
            assert_eq!(out.scroll.inner, out.state.full_drag_progress);
            assert!(!out.refresh_requested && !refreshing);
            out.state
        };
        let start = pos2(120., 80.);
        let end = pos2(120., 180.);
        draw(vec![]);
        draw(vec![Event::PointerMoved(start), button(start, true)]);
        let armed = draw(vec![Event::PointerMoved(end)]);
        assert_eq!(armed.phase, RefreshState::ThresholdReached);
        assert!((armed.full_drag_progress - 91. / 216.).abs() < 1e-6);
        let cancelled = draw(vec![Event::WindowFocused(false), button(end, false)]);
        assert_eq!(cancelled.phase, RefreshState::Pulling);
        for _ in 0..50 {
            draw(vec![]);
        }
        assert_eq!(draw(vec![]).phase, RefreshState::Idle);
    }

    #[test]
    fn refresh_programmatic_completion_picks_up_partial_expansion() {
        let ctx = Context::default();
        let draw = |mut active| {
            let out = frame(&ctx, vec![], |ui| {
                PullToRefresh::new(&mut active).show(ui, |_| ())
            });
            assert!(!out.refresh_requested);
            out.state
        };
        draw(false);
        draw(true);
        let partial = draw(true);
        assert_eq!(partial.phase, RefreshState::Refreshing);
        assert!(partial.drag_offset > 0. && partial.drag_offset < 25.);
        let done = draw(false);
        assert_eq!(done.phase, RefreshState::RefreshComplete);
        assert_eq!(done.drag_offset, partial.drag_offset);
        let fading = draw(false);
        assert!(fading.drag_offset < partial.drag_offset);
        let pending = draw(true);
        assert_eq!(pending.phase, RefreshState::RefreshComplete);
        assert!(pending.drag_offset < fading.drag_offset);
        let idle = (0..20)
            .map(|_| draw(true))
            .find(|s| s.phase != RefreshState::RefreshComplete)
            .expect("completion must end while the new request is pending");
        assert_eq!(idle.phase, RefreshState::Idle);
        assert_eq!(idle.drag_offset, 0.);
        let again = draw(true);
        assert_eq!(again.phase, RefreshState::Refreshing);
        assert_eq!(again.drag_offset, 0.);
        for _ in 0..50 {
            draw(true);
        }
        assert_eq!(draw(true).drag_offset, 25.);
    }

    #[test]
    fn reversing_a_pull_consumes_the_crossing_delta_once_even_at_zero_threshold() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |events| {
            frame(&ctx, events, |ui| {
                let mut flag = false;
                PullToRefresh::new(&mut flag)
                    .scroll_bar(None)
                    .refresh_threshold(0.)
                    .show(ui, |ui| ui.set_min_height(1000.))
            })
        };
        let start = pos2(100., 200.);
        draw(vec![]);
        draw(vec![Event::PointerMoved(start), button(start, true)]);
        let armed = draw(vec![Event::PointerMoved(start + vec2(0., 80.))]);
        assert_eq!(armed.state.phase, RefreshState::ThresholdReached);
        let crossed = draw(vec![Event::PointerMoved(start - vec2(0., 20.))]);
        assert_eq!(crossed.state.phase, RefreshState::Idle);
        assert_eq!(crossed.state.drag_offset, -damping(20., 600.));
        assert_eq!(crossed.state.pull_progress, 0.);
        assert_eq!(crossed.state.full_drag_progress, 0.);
        assert_eq!(crossed.scroll.state.offset.y, 0.);
        assert_eq!(crossed.state.overscroll_offset(), 0.);
        let end = start - vec2(0., 80.);
        let scrolling = draw(vec![Event::PointerMoved(end)]);
        assert_eq!(scrolling.scroll.state.offset.y, 60.);
        assert!(!draw(vec![button(end, false)]).refresh_requested);
    }

    #[test]
    fn end_drag_moves_only_the_content_and_rebounds_once_per_frame() {
        let ctx = Context::default();
        let draw = |events, repeat: bool| {
            let mut samples = Vec::new();
            let out = frame(&ctx, events, |ui| {
                let mut flag = false;
                let out = PullToRefresh::new(&mut flag)
                    .scroll_bar(None)
                    .show(ui, |ui| {
                        ui.set_min_height(680.);
                        ui.min_rect().top()
                    });
                samples.push(out.state.overscroll_offset());
                if repeat && samples.len() == 1 {
                    ui.ctx().request_discard("repeat layout during rebound");
                }
                out
            });
            if repeat {
                assert_eq!(samples.len(), 2);
                assert_eq!(samples[0], samples[1]);
            }
            assert_eq!(out.state.phase, RefreshState::Idle);
            assert_eq!(out.state.full_drag_progress, 0.);
            assert!(!out.refresh_requested);
            out
        };
        let start = pos2(100., 400.);
        let end = start - vec2(0., 160.);
        let initial = draw(vec![], false);
        draw(vec![Event::PointerMoved(start), button(start, true)], false);
        let held = draw(vec![Event::PointerMoved(end)], false);
        let stretch = -damping(80., 600.);
        assert_eq!(held.state.overscroll_offset(), stretch);
        assert_eq!(held.scroll.inner_rect, initial.scroll.inner_rect);
        assert_eq!(held.scroll.state.offset.y, 80.);
        assert_eq!(
            held.scroll.inner,
            initial.scroll.inner - 80. + stretch.round()
        );
        for _ in 0..10 {
            draw(vec![], false);
        }
        draw(vec![button(end, false)], false);
        let rebounding = draw(vec![], true);
        assert!((stretch..0.).contains(&rebounding.state.overscroll_offset()));
        for _ in 0..80 {
            draw(vec![], false);
        }
        let idle = draw(vec![], false);
        assert_eq!(idle.state.overscroll_offset(), 0.);
        assert_eq!(idle.scroll.state.offset.y, 80.);
        assert!(!ctx.has_requested_repaint());
    }

    #[test]
    fn external_refresh_during_a_pull_joins_the_armed_release() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |events, mut flag| {
            frame(&ctx, events, |ui| {
                PullToRefresh::new(&mut flag).show(ui, |_| ())
            })
        };
        let start = pos2(100., 200.);
        let end = start + vec2(0., 100.);
        draw(vec![], false);
        draw(vec![Event::PointerMoved(start), button(start, true)], false);
        draw(vec![Event::PointerMoved(end)], false);
        let holding = draw(vec![], true);
        assert_eq!(holding.state.phase, RefreshState::ThresholdReached);
        let joined = draw(vec![button(end, false)], true);
        assert_eq!(joined.state.phase, RefreshState::Refreshing);
        assert!(!joined.refresh_requested);
    }

    #[test]
    fn wheel_never_stretches_and_a_clipped_settled_spinner_stops_repainting() {
        let ctx = Context::default();
        let draw = |events, mut flag| {
            frame(&ctx, events, |ui| {
                if flag {
                    ui.shrink_clip_rect(Rect::from_min_max(pos2(0., 100.), pos2(400., 600.)));
                }
                PullToRefresh::new(&mut flag)
                    .scroll_bar(None)
                    .show(ui, |_| ())
            })
        };
        draw(vec![], false);
        let wheel = draw(
            vec![
                Event::PointerMoved(pos2(40., 100.)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., 80.),
                    modifiers: Modifiers::NONE,
                },
            ],
            false,
        );
        assert_eq!(wheel.state.phase, RefreshState::Idle);
        assert_eq!(wheel.state.overscroll_offset(), 0.);
        for _ in 0..80 {
            draw(vec![], true);
        }
        assert_eq!(draw(vec![], true).state.phase, RefreshState::Refreshing);
        assert!(!ctx.has_requested_repaint());
    }

    #[test]
    fn a_visible_refresh_label_alone_does_not_drive_the_spinner() {
        let ctx = Context::default();
        for _ in 0..80 {
            let out = frame(&ctx, vec![], |ui| {
                ui.shrink_clip_rect(Rect::from_min_max(pos2(0., 24.), pos2(400., 600.)));
                let mut refreshing = true;
                PullToRefresh::new(&mut refreshing)
                    .scroll_bar(None)
                    .show(ui, |_| ())
            });
            assert_eq!(out.state.phase, RefreshState::Refreshing);
        }
        assert!(!ctx.has_requested_repaint());
    }

    #[test]
    fn damping_is_monotonic_and_capped() {
        let mut previous = 0.;
        for dy in 0..=700 {
            let offset = damping(dy as f32, 600.);
            assert!(offset >= previous - 0.0001 && offset <= 200.0001);
            previous = offset;
        }
        assert_eq!(damping(-20., 600.), 0.);
        assert_eq!(damping(900., 600.), 200.);
    }
}
