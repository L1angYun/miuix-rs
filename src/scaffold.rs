// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/{Scaffold,PullToRefresh,ScrollBar}.kt and utils/SpringUtils.kt.
// The original Kotlin implementations are licensed under Apache-2.0.

//! Page layout, touch refresh and an overlay scrollbar for egui.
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

use std::{hash::Hash, time::Duration};

use egui::{
    Align, Align2, Color32, CursorIcon, FontId, Id, Layout, Margin, PointerButton, Rect, Response,
    ScrollArea, Sense, Shape, Stroke, Ui, UiBuilder, Vec2, WidgetInfo, pos2,
    scroll_area::{ScrollAreaOutput, ScrollBarVisibility, ScrollSource},
    vec2,
};

use crate::{
    Palette,
    geometry::{fill_squircle, squircle_points},
    motion::{snap, spring},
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
    fab: Option<(FabPosition, Content<'a>)>,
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
    /// The standard 64-point button has a 12-point edge inset.
    pub fn floating_action_button(
        mut self,
        position: FabPosition,
        draw: impl FnOnce(&mut Ui) + 'a,
    ) -> Self {
        self.fab = Some((position, Box::new(draw)));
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
        let floating_toolbar = self.toolbar.as_ref().map(|(position, size, _)| {
            let bounds = body.shrink2(vec2(0., 4.0_f32.min(body.height() * 0.5)));
            position
                .alignment(self.rtl)
                .align_size_within_rect(fit(*size, bounds), bounds)
        });
        let floating_action_button = self.fab.as_ref().map(|(position, _)| {
            let mut bounds = body;
            if *position == FabPosition::EndOverlay {
                bounds.max.y =
                    page.bottom() - extent(self.insets.bottom as f32, page.height() - start);
            }
            bounds = bounds.shrink(12.0_f32.min(bounds.size().min_elem() * 0.5));
            let side = 64.0_f32.min(bounds.size().min_elem()).max(0.);
            let x = match position {
                FabPosition::Start => edge(true, self.rtl),
                FabPosition::Center => Align::Center,
                _ => edge(false, self.rtl),
            };
            Align2([x, Align::Max]).align_size_within_rect(Vec2::splat(side), bounds)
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
        if let (Some(rect), Some((_, draw))) = (floating_action_button, self.fab) {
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

/// Floating, draggable scrollbar that does not reserve horizontal space.
#[derive(Clone, Copy, Debug)]
#[must_use = "call show or attach to display a scrollbar"]
pub struct VerticalScrollBar {
    fade: bool,
    interactive: bool,
    padding: Margin,
    color: Option<Color32>,
    track: Option<Color32>,
    salt: Option<Id>,
}

#[derive(Clone, Copy)]
struct BarState {
    offset: f32,
    activity: f64,
    grab: f32,
}

impl Default for VerticalScrollBar {
    fn default() -> Self {
        Self {
            fade: true,
            interactive: true,
            padding: Margin::ZERO,
            color: None,
            track: None,
            salt: None,
        }
    }
}

impl VerticalScrollBar {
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
    pub fn track_padding(mut self, padding: Margin) -> Self {
        self.padding = padding;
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
    pub fn id_salt(mut self, salt: impl Hash) -> Self {
        self.salt = Some(Id::new(salt));
        self
    }

    /// Create an egui scroll area with wheel, touch and kinetic scrolling.
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> ScrollAreaOutput<R> {
        let salt = self.salt.unwrap_or_else(|| ui.auto_id_with("miuix-scroll"));
        let mut out = scroll_area(salt).show(ui, content);
        self.attach(ui, &mut out);
        out
    }

    /// Overlay an existing vertical ScrollArea configured with AlwaysHidden.
    /// Returns None when there is no overflow or the track has no room.
    pub fn attach<R>(self, ui: &mut Ui, out: &mut ScrollAreaOutput<R>) -> Option<Response> {
        let view = out.inner_rect;
        let max = out.content_size.y - view.height();
        let top = view.top() + f32::from(self.padding.top.max(0));
        let bottom = view.bottom() - f32::from(self.padding.bottom.max(0));
        let height = bottom - top;
        let right = view.right() - 3.46 - f32::from(self.padding.right.max(0));
        if !max.is_finite()
            || max <= 0.
            || !view.is_positive()
            || height <= 1.
            || right <= view.left()
        {
            return None;
        }
        let length =
            (height * view.height() / out.content_size.y).clamp(36.0_f32.min(height * 0.8), height);
        let travel = height - length;
        if travel <= 0. {
            return None;
        }
        let id = out.id.with("miuix-thumb");
        let now = ui.input(|i| i.time);
        let mut offset = out.state.offset.y.clamp(0., max);
        let mut state = ui.data(|d| d.get_temp::<BarState>(id)).unwrap_or(BarState {
            offset,
            activity: f64::NEG_INFINITY,
            grab: length / 2.,
        });
        let y = top + travel * offset / max;
        let strip = Rect::from_min_max(
            pos2((right - 20.54).max(view.left()), top),
            pos2(view.right(), bottom),
        );
        let interactive = self.interactive && ui.is_enabled();
        let sense = if interactive {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let mut response = ui.interact(strip, id, sense);
        if interactive {
            let pointer = response.interact_pointer_pos();
            if response.drag_started_by(PointerButton::Primary) {
                let origin = ui
                    .input(|i| i.pointer.press_origin())
                    .map(|pos| {
                        ui.ctx()
                            .layer_transform_from_global(response.layer_id)
                            .map_or(pos, |t| t * pos)
                    })
                    .or(pointer);
                if let Some(pos) = origin {
                    state.grab = if (y..=y + length).contains(&pos.y) {
                        pos.y - y
                    } else {
                        length / 2.
                    };
                }
            }
            let drag = response.dragged_by(PointerButton::Primary)
                || response.drag_stopped_by(PointerButton::Primary);
            if let Some(pos) = pointer {
                if drag {
                    offset = ((pos.y - top - state.grab) / travel).clamp(0., 1.) * max;
                } else if response.clicked() && !(y..=y + length).contains(&pos.y) {
                    offset = ((pos.y - top - length / 2.) / travel).clamp(0., 1.) * max;
                }
            }
            if response.has_focus() {
                offset = ui.input(|input| {
                    use egui::Key;
                    if input.key_pressed(Key::Home) {
                        0.
                    } else if input.key_pressed(Key::End) {
                        max
                    } else if input.key_pressed(Key::PageDown) {
                        (offset + view.height()).min(max)
                    } else if input.key_pressed(Key::PageUp) {
                        (offset - view.height()).max(0.)
                    } else {
                        offset
                    }
                });
            }
            if offset != out.state.offset.y {
                out.state.offset.y = offset;
                out.state.store(ui.ctx(), out.id);
                response.mark_changed();
                ui.ctx().request_repaint();
            }
            response = response.on_hover_cursor(if drag {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });
        }
        response
            .widget_info(|| WidgetInfo::slider(interactive, f64::from(offset), "Scroll position"));
        let active =
            interactive && (response.hovered() || response.dragged() || response.has_focus());
        if active || state.offset != offset || response.changed() {
            state.activity = now;
            state.offset = offset;
        }
        ui.data_mut(|d| d.insert_temp(id, state));
        let elapsed = (now - state.activity).max(0.);
        let opacity = if !self.fade || active {
            1.
        } else if elapsed < 1. {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(1. - elapsed));
            1.
        } else if elapsed < 1.5 && ui.style().animation_time > 0. {
            ui.ctx().request_repaint();
            (3. - 2. * elapsed) as f32
        } else {
            0.
        };
        let highlight = if ui.style().animation_time > 0. {
            ui.ctx()
                .animate_bool_with_time(id.with("highlight"), active, 0.15)
        } else if active {
            1.
        } else {
            0.
        };
        if opacity > 0. {
            let width = egui::lerp(3.64..=6., highlight);
            let track = Rect::from_min_max(pos2(right - width, top), pos2(right, bottom));
            let painter = ui.painter().with_clip_rect(view);
            if let Some(color) = self.track {
                fill_squircle(&painter, track, width / 2., color.gamma_multiply(opacity));
            }
            let thumb = Rect::from_min_size(
                track.min + vec2(0., travel * offset / max),
                vec2(width, length),
            );
            let color = self.color.unwrap_or_else(|| {
                Palette::of(ui)
                    .on_surface
                    .gamma_multiply(0.1 + 0.2 * highlight)
            });
            fill_squircle(&painter, thumb, width / 2., color.gamma_multiply(opacity));
        }
        Some(response)
    }
}

fn scroll_area(id: Id) -> ScrollArea {
    ScrollArea::vertical()
        .id_salt(id)
        .min_scrolled_height(0.)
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
    completed: f64,
    completion_offset: f32,
}

pub struct PullToRefreshOutput<R> {
    pub scroll: ScrollAreaOutput<R>,
    pub state: PullToRefreshState,
    /// True once when an armed gesture is released. Programmatic refreshes do
    /// not emit a second request.
    pub refresh_requested: bool,
}

/// Drag down at the beginning of a vertical list. A successful release sets the
/// borrowed flag to true. Clear it after loading to play the completion animation.
#[must_use = "call show to display the refreshable list"]
pub struct PullToRefresh<'a> {
    refreshing: &'a mut bool,
    threshold: f32,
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
            state.phase = RefreshState::Refreshing;
            state.origin = None;
            state.velocity = 0.;
        } else if state.phase == RefreshState::Refreshing {
            state.phase = RefreshState::RefreshComplete;
            state.completed = time;
            state.completion_offset = state.drag_offset;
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
        if !busy
            && ui.is_enabled()
            && (drag.dragged_by(PointerButton::Primary)
                || drag.drag_stopped_by(PointerButton::Primary))
        {
            if drag.drag_started() {
                state.velocity = 0.;
                state.origin = ui.input(|i| i.pointer.press_origin()).map(|pos| {
                    let local = ui
                        .ctx()
                        .layer_transform_from_global(drag.layer_id)
                        .map_or(pos, |t| t * pos);
                    (local, state.offset)
                });
            }
            if let Some((origin, initial)) = state.origin
                && let Some(pointer) = drag.interact_pointer_pos()
            {
                let delta = pointer - origin;
                let travel = delta.y - initial;
                scroll_to = Some((-travel).max(0.));
                if travel > 0. && delta.y > delta.x.abs() {
                    state.drag_offset = damping(travel, height);
                    state.phase = if state.drag_offset >= trigger {
                        RefreshState::ThresholdReached
                    } else {
                        RefreshState::Pulling
                    };
                    pulling = true;
                    snap(ui, id.with("return"), state.drag_offset);
                } else {
                    state.phase = RefreshState::Idle;
                }
                if drag.drag_stopped() {
                    if state.phase == RefreshState::ThresholdReached && ui.input(|i| i.focused) {
                        *self.refreshing = true;
                        requested = true;
                        state.phase = RefreshState::Refreshing;
                    } else {
                        if travel < 0. && animation {
                            state.velocity = -ui.input(|i| i.pointer.velocity().y);
                        }
                        state.phase = RefreshState::Idle;
                    }
                    state.origin = None;
                    pulling = false;
                }
            }
        } else if !busy {
            state.origin = None;
            state.phase = RefreshState::Idle;
            if !ui.is_enabled()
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
            state.drag_offset = state.completion_offset * (1. - progress).powi(2);
            snap(ui, id.with("return"), state.drag_offset);
            if progress >= 1. {
                state.phase = RefreshState::Idle;
            } else {
                ui.ctx().request_repaint();
            }
        } else if !pulling {
            let target = if *self.refreshing { rest } else { 0. };
            state.drag_offset = spring(ui, id.with("return"), target).max(0.);
        }
        state.pull_progress = (state.drag_offset / rest.max(trigger)).min(1.);
        state.full_drag_progress = (state.drag_offset / full).min(1.);
        let visible = (state.drag_offset / rest.min(trigger).max(0.01)).min(1.);
        let stretch = (state.drag_offset - rest).max(0.);
        let header = extent(56. * visible + stretch, rect.height());
        if header > 0. {
            let bounds = Rect::from_min_size(rect.min, vec2(rect.width(), header));
            self.indicator(ui, bounds, &state, visible, stretch, time);
        }
        let locked = state.phase != RefreshState::Idle;
        let view = Rect::from_min_max(rect.min + vec2(0., header), rect.max);
        let scroll = slot(ui, id.with("list"), view, |ui| {
            let source = if locked {
                ScrollSource::NONE
            } else {
                ScrollSource::MOUSE_WHEEL
            };
            let mut area = scroll_area(id).scroll_source(source);
            if let Some(offset) = scroll_to {
                area = area.vertical_scroll_offset(offset);
            }
            let mut out = area.show(ui, content);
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
        stretch: f32,
        time: f64,
    ) {
        let painter = ui.painter().with_clip_rect(bounds);
        let center = bounds.center_top() + vec2(0., 20. / 1.8);
        let width = 20. / 11.;
        let radius = (10. * visible).max(20. / 3.5);
        let alpha = ((visible - 0.2) / 0.8).clamp(0., 1.);
        let tint = self.color.gamma_multiply(alpha);
        let ring = Rect::from_min_max(
            center - Vec2::splat(radius),
            center + vec2(radius, radius + stretch),
        );
        painter.add(Shape::closed_line(
            squircle_points(ring, radius),
            Stroke::new(width, tint),
        ));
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
        let label = match state.phase {
            RefreshState::Pulling | RefreshState::Idle => self.texts[0],
            RefreshState::ThresholdReached => self.texts[1],
            RefreshState::Refreshing => self.texts[2],
            RefreshState::RefreshComplete => self.texts[3],
        };
        if visible > 0.6 {
            painter.text(
                bounds.center_top() + vec2(0., 26. + stretch),
                Align2::CENTER_TOP,
                label,
                FontId::proportional(14.),
                self.color.gamma_multiply((visible - 0.5) * 2.),
            );
        }
    }
}

// SpringMath.obtainDampingDistance, normalized by the viewport height.
fn damping(distance: f32, height: f32) -> f32 {
    let t = (distance / height).clamp(0., 1.);
    height * (t - t * t + t * t * t / 3.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, Frame, Modifiers, Pos2, RawInput};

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
