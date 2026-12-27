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
    Align, Align2, Color32, FontId, Id, Layout, Margin, PointerButton, Rect, Response, ScrollArea,
    Sense, Shape, Stroke, Ui, UiBuilder, Vec2,
    scroll_area::{ScrollAreaOutput, ScrollBarVisibility, ScrollSource},
    vec2,
};

use crate::{Palette, geometry::squircle_points_with_extension};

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
    insets: Margin,
    background: Option<Color32>,
    rtl: bool,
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
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.shrink_clip_rect(rect);
    draw(&mut child)
}

impl<'a> Scaffold<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bars consume their own top or bottom inset. Horizontal insets apply to
    /// the body and floating items, leaving the bars edge-to-edge.
    pub fn content_window_insets(mut self, insets: Margin) -> Self {
        self.insets = insets;
        self
    }
    pub fn container_color(mut self, color: Color32) -> Self {
        self.background = Some(color);
        self
    }
    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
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
        ui.painter().rect_filled(
            page,
            0.,
            self.background
                .unwrap_or_else(|| Palette::of(ui).page_surface),
        );
        let left = extent(self.insets.left as f32, page.width());
        let right = extent(self.insets.right as f32, page.width() - left);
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
            extent(self.insets.top as f32, page.height() - bottom)
        };
        let end = if bottom > 0. {
            bottom
        } else {
            extent(self.insets.bottom as f32, page.height() - start)
        };
        let body = Rect::from_min_max(page.min + vec2(left, start), page.max - vec2(right, end));
        let mut floating = body;
        floating.min.y = page.top() + top + extent(self.insets.top as f32, page.height() - top);
        floating.max.y = page.bottom()
            - extent(
                self.insets.bottom as f32,
                (page.bottom() - floating.top()).max(0.),
            );
        let floating_toolbar = self
            .toolbar
            .as_ref()
            .map(|(position, size, _)| position.place(floating, *size, self.rtl));
        let floating_action_button = self.fab.as_ref().map(|(position, diameter, _)| {
            position.place(floating, body.bottom(), *diameter, self.rtl)
        });
        let snackbar = self.snackbar.as_ref().map(|(size, _)| {
            let mut bounds = body;
            if let Some(fab) = floating_action_button {
                bounds.max.y = bounds.bottom().min(fab.top());
            }
            if let (Some(toolbar), Some((position, _, _))) = (floating_toolbar, &self.toolbar)
                && position.alignment(self.rtl).y() == Align::Max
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
                .ui_stack_info(
                    egui::UiStackInfo::default()
                        .with_tag_value("miuix.scaffold.bounds", page.intersect(ui.clip_rect())),
                ),
        );
        let ui = &mut host;
        let inner = slot(ui, id.with("body"), body, content);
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

#[cfg(test)]
mod floating_tests;
mod scrollbar;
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
    pub drag_offset: f32,
    origin: Option<(egui::Pos2, f32)>,
    offset: f32,
    velocity: f32,
    spring_velocity: f32,
    spring_time: Option<f64>,
    completed: f64,
    completion_offset: f32,
}

impl PullToRefreshState {
    // SpringUtils.kt SpringEngine, with no initial velocity. The threshold is
    // one physical pixel, even though our scroll positions are logical points.
    fn settle(&mut self, ui: &Ui, target: f32, time: f64) -> bool {
        if let Some(last) = self.spring_time.replace(time)
            && time > last
        {
            let dt = ((time - last) as f32).clamp(0.001, 0.016);
            let omega = std::f32::consts::TAU / 0.4;
            self.spring_velocity = self.spring_velocity * (1. - 2. * omega * dt)
                + omega * omega * (target - self.drag_offset) * dt;
            self.drag_offset += dt * self.spring_velocity;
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
        let mut state = ui
            .data(|d| d.get_temp::<PullToRefreshState>(id))
            .unwrap_or_default();
        let (time, dt) = ui.input(|i| (i.time, i.stable_dt.clamp(0., 0.05)));
        let height = ui.ctx().screen_rect().height().max(1.);
        let full = height / 3.;
        let rest = height / 24.;
        let trigger = full * self.threshold;
        let animation = ui.style().animation_time > 0.;
        let mut requested = false;
        if *self.refreshing {
            if state.phase != RefreshState::Refreshing {
                state.spring_velocity = 0.;
                state.spring_time = None;
            } else if state.spring_time.is_none() {
                // A settled indicator tracks changes in the window height.
                state.drag_offset = rest;
            }
            state.phase = RefreshState::Refreshing;
            state.origin = None;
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
        let drag = ui.interact(
            rect,
            id.with("drag"),
            if busy { Sense::hover() } else { Sense::drag() },
        );
        let mut scroll_to = None;
        let mut pulling = false;
        let cancelled = ui.input(|i| {
            !i.focused
                || i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Touch {
                            phase: egui::TouchPhase::Cancel,
                            ..
                        } | egui::Event::WindowFocused(false)
                    )
                })
        });
        if !busy
            && ui.is_enabled()
            && !cancelled
            && (drag.dragged_by(PointerButton::Primary)
                || drag.drag_stopped_by(PointerButton::Primary))
        {
            if drag.drag_started() {
                state.velocity = 0.;
                state.spring_time = None;
                state.spring_velocity = 0.;
                // Invert damping to catch a returning header without a jump.
                let touch = height * (1. - (1. - 3. * state.drag_offset / height).max(0.).cbrt());
                state.origin = ui.input(|i| i.pointer.press_origin()).map(|pos| {
                    let local = ui
                        .ctx()
                        .layer_transform_from_global(drag.layer_id)
                        .map_or(pos, |t| t * pos);
                    (local, state.offset - touch)
                });
            }
            if let Some((origin, initial)) = state.origin
                && let Some(pointer) = drag.interact_pointer_pos()
            {
                let delta = pointer - origin;
                let travel = delta.y - initial;
                scroll_to = Some((-travel).max(0.));
                if travel > 0. && (initial < 0. || delta.y > delta.x.abs()) {
                    state.drag_offset = damping(travel, height);
                    state.phase = if state.drag_offset >= trigger {
                        RefreshState::ThresholdReached
                    } else {
                        RefreshState::Pulling
                    };
                    pulling = !drag.drag_stopped();
                } else {
                    state.phase = RefreshState::Idle;
                    state.drag_offset = 0.;
                }
                if drag.drag_stopped() {
                    if travel < 0. && animation {
                        state.velocity = -ui.input(|i| i.pointer.velocity().y);
                    }
                    state.origin = None;
                }
            }
        } else if !busy {
            // Loss of the pointer is not a release. A cancelled or interrupted
            // pull can only rebound, even if it crossed the threshold.
            if (state.origin.take().is_some() || cancelled || !ui.is_enabled())
                && state.phase == RefreshState::ThresholdReached
            {
                state.phase = RefreshState::Pulling;
                state.spring_velocity = 0.;
            }
            if !ui.is_enabled()
                || cancelled
                || !animation
                || ui.input(|i| i.pointer.any_pressed() || i.smooth_scroll_delta.y != 0.)
            {
                state.velocity = 0.;
            }
            if state.velocity.abs() > 3. {
                scroll_to = Some((state.offset + state.velocity * dt).max(0.));
                state.velocity *= (-8. * dt).exp();
                ui.ctx().request_repaint();
            }
        }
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
        } else if !pulling {
            let armed = state.phase == RefreshState::ThresholdReached;
            let target = if *self.refreshing || armed { rest } else { 0. };
            if state.settle(ui, target, time) && !*self.refreshing {
                if armed {
                    state.phase = RefreshState::Refreshing;
                    *self.refreshing = true;
                    requested = true;
                } else {
                    state.phase = RefreshState::Idle;
                }
            }
        }
        state.pull_progress = (state.drag_offset / rest.max(trigger)).min(1.);
        state.full_drag_progress = (state.drag_offset / full).min(1.);
        let visible = if trigger > 0. {
            (state.drag_offset / rest.min(trigger)).min(1.)
        } else if state.drag_offset > 0. {
            1.
        } else {
            0.
        };
        let stretch = (state.drag_offset - rest).max(0.);
        let header = extent(56. * visible + stretch, rect.height());
        if header > 0. {
            let bounds = Rect::from_min_size(
                rect.min + vec2(0., self.top_padding.min(rect.height())),
                vec2(rect.width(), header),
            );
            self.indicator(ui, bounds, &state, visible, rest, time);
        }
        let locked = state.phase != RefreshState::Idle;
        let view = Rect::from_min_max(rect.min + vec2(0., header), rect.max);
        let scroll = slot(ui, id.with("list"), view, |ui| {
            let source = if locked {
                ScrollSource::NONE
            } else {
                ScrollSource::MOUSE_WHEEL
            };
            let mut area = scroll_area(id, false).scroll_source(source);
            if let Some(offset) = scroll_to {
                area = area.vertical_scroll_offset(offset);
            }
            let mut out = area.show(ui, |ui| content(ui, state));
            if let Some(bar) = self.bar {
                bar.interactive(bar.interactive && !locked)
                    .attach(ui, &mut out);
            }
            out
        });
        if scroll_to.is_some_and(|y| (scroll.state.offset.y - y).abs() > 0.5) {
            state.velocity = 0.;
        }
        state.offset = scroll.state.offset.y;
        ui.data_mut(|d| d.insert_temp(id, state));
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
        let painter = ui.painter().with_clip_rect(bounds);
        let center = bounds.center_top() + vec2(0., 20. / 1.8);
        let width = 20. / 11.;
        let radius = (10. * visible).max(20. / 3.5);
        let stretch = (state.drag_offset - rest).max(0.);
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
            let angle = if ui.style().animation_time > 0. {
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
        if alpha > 0. {
            painter.text(
                bounds.center_top() + vec2(0., 20. * visible + stretch + 6.),
                Align2::CENTER_TOP,
                label,
                FontId::proportional(14.),
                self.color.gamma_multiply(alpha),
            );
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
        let again = draw(true);
        assert_eq!(again.phase, RefreshState::Refreshing);
        assert_eq!(again.drag_offset, fading.drag_offset);
        for _ in 0..50 {
            draw(true);
        }
        assert_eq!(draw(true).drag_offset, 25.);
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
