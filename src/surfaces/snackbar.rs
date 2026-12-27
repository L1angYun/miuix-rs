// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from miuix-ui basic/Snackbar.kt, licensed under Apache-2.0.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use egui::{Align2, Area, Context, Id, Order, Rect, Sense, Ui, UiBuilder, vec2};

mod paint;
use paint::{Layout, Swipe};
#[cfg(test)]
mod tests;

/// Per-frame result of [`Snackbar::show`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SnackbarResponse {
    /// True once when the action is activated.
    pub action_clicked: bool,
    /// True once when the separate close icon is activated.
    pub close_clicked: bool,
    /// The exit animation has ended and the message may be dropped.
    pub finished: bool,
}

/// Logical outcome, delivered at the beginning of the exit animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnackbarResult {
    /// Timeout, swipe, close icon or programmatic dismissal.
    Dismissed,
    ActionPerformed,
}

/// Completion of the message identified by [`SnackbarHostState::enqueue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnackbarEvent {
    pub id: Id,
    pub result: SnackbarResult,
}

/// A temporary message. Store it and call [`Self::show`] until
/// [`SnackbarResponse::finished`], or pass it to [`SnackbarHostState::enqueue`].
pub struct Snackbar {
    message: String,
    action: Option<String>,
    close_button: bool,
    duration: Option<Duration>,
    pub(super) id: Id,
    // A row can participate in stack layout before it is in the viewport.
    entered: Option<f64>,
    pub(super) start: Option<f64>,
    pending: Option<SnackbarResult>,
    exit: Option<Exit>,
    announced: bool,
    can_swipe: bool,
    swipe: Swipe,
}

#[derive(Clone, Copy)]
struct Exit {
    start: f64,
    height: f32,
    offset_x: f32,
    swiped: bool,
}

// Critically damped spring from 1 to 0. Compose uses medium-low stiffness
// for the vertical transitions and medium stiffness for an older entry's fade.
fn remaining(seconds: f64, stiffness: f32) -> f32 {
    let t = stiffness.sqrt() * seconds.max(0.) as f32;
    let value = (1. + t) * (-t).exp();
    if value < 0.01 { 0. } else { value }
}

impl Snackbar {
    /// Create a message with a four-second lifetime.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            action: None,
            close_button: false,
            duration: Some(Duration::from_secs(4)),
            id: Id::new("miuix_snackbar"),
            entered: None,
            start: None,
            pending: None,
            exit: None,
            announced: false,
            can_swipe: true,
            swipe: Swipe::default(),
        }
    }

    pub fn action(mut self, label: impl Into<String>) -> Self {
        let label = label.into();
        self.action = (!label.is_empty()).then_some(label);
        self
    }

    /// Add a dismiss icon independently of the optional action.
    pub fn close_button(mut self, show: bool) -> Self {
        self.close_button = show;
        self
    }

    pub fn indefinite(mut self) -> Self {
        self.duration = None;
        self
    }

    /// Set a custom lifetime. Use [`Self::indefinite`] to disable the timeout.
    ///
    /// # Panics
    /// Panics if `duration` is zero.
    pub fn duration(mut self, duration: Duration) -> Self {
        assert!(!duration.is_zero(), "duration must be positive");
        self.duration = Some(duration);
        self
    }

    pub fn id(mut self, id: Id) -> Self {
        self.id = id;
        self
    }

    pub fn can_swipe_to_dismiss(mut self, enabled: bool) -> Self {
        self.can_swipe = enabled;
        self
    }

    /// Render one standalone message. Use a shared host for concurrent messages.
    pub fn show(&mut self, ctx: &Context) -> SnackbarResponse {
        let mut screen = ctx.screen_rect();
        // Preserve the standalone desktop width limit.
        screen = Rect::from_center_size(
            screen.center(),
            vec2(screen.width().min(584.), screen.height()),
        );
        let mut result = SnackbarResponse::default();
        draw(
            ctx,
            None,
            screen,
            self.id,
            std::slice::from_mut(self),
            &mut 0.,
            |_, response| {
                result = response;
            },
        );
        result.finished = self.finished(ctx);
        result
    }

    fn active(&self) -> bool {
        self.exit.is_none() && self.pending.is_none()
    }

    fn height(&self, now: f64, animate: bool) -> f32 {
        if !animate {
            return if self.exit.is_some() { 0. } else { 1. };
        }
        match self.exit {
            Some(exit) => exit.height * remaining(now - exit.start, 400.),
            None => 1. - remaining(now - self.entered.unwrap_or(now), 400.),
        }
    }

    fn finished(&self, ctx: &Context) -> bool {
        self.exit.is_some()
            && self.height(ctx.input(|i| i.time), ctx.style().animation_time > 0.) == 0.
    }

    fn horizontal_offset(&self, width: f32) -> f32 {
        self.exit.map_or(self.swipe.offset * width, |e| e.offset_x)
    }

    fn finish(&mut self, now: f64, animate: bool, width: f32, swiped: bool) {
        self.exit = Some(Exit {
            start: now,
            height: self.height(now, animate),
            // Snackbar.kt remembers the settled offset at the start of exit.
            // Changing the anchor width must not move an exiting row.
            offset_x: self.swipe.offset * width,
            swiped,
        });
    }
}

/// A bottom-aligned stack. Each message has an independent lifetime. The
/// newest one appears at the bottom. An exiting entry stops accepting actions
/// immediately but keeps its place until its height has shrunk to zero.
///
/// ```
/// # fn example(ctx: &egui::Context) {
/// use miuix::{Snackbar, SnackbarHostState, SnackbarResult};
/// let mut host = SnackbarHostState::new();
/// let id = host.enqueue(Snackbar::new("Saved").action("Undo"));
/// // Keep the host in application state and call show once per frame.
/// for event in host.show(ctx) {
///     if event.id == id && event.result == SnackbarResult::ActionPerformed {
///         // Undo the change.
///     }
/// }
/// # }
/// ```
pub struct SnackbarHostState {
    id: Id,
    entries: Vec<Snackbar>,
    serial: u64,
    scroll: f32,
    can_swipe: bool,
    timeout: Option<fn(Duration, bool) -> Option<Duration>>,
}

impl Default for SnackbarHostState {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            id: Id::new(("miuix_snackbar_host", NEXT.fetch_add(1, Ordering::Relaxed))),
            entries: Vec::new(),
            serial: 0,
            scroll: 0.,
            can_swipe: true,
            timeout: None,
        }
    }
}

impl SnackbarHostState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn can_swipe_to_dismiss(mut self, enabled: bool) -> Self {
        self.can_swipe = enabled;
        self
    }

    /// Supply the platform's accessibility timeout policy. Its arguments are
    /// the requested duration and whether an action is present. Returning
    /// `None` keeps the message visible until dismissed. Indefinite messages
    /// always stay indefinite.
    pub fn timeout_policy(mut self, policy: fn(Duration, bool) -> Option<Duration>) -> Self {
        self.timeout = Some(policy);
        self
    }

    /// Return a stable handle even if two messages have identical contents.
    pub fn enqueue(&mut self, mut bar: Snackbar) -> Id {
        while bar.id == Id::new("miuix_snackbar") || self.entries.iter().any(|b| b.id == bar.id) {
            self.serial += 1;
            bar.id = self.id.with(self.serial);
        }
        if let (Some(duration), Some(policy)) = (bar.duration, self.timeout) {
            bar.duration = policy(duration, bar.action.is_some());
        }
        bar.can_swipe &= self.can_swipe;
        let id = bar.id;
        self.entries.push(bar);
        id
    }

    pub fn oldest(&self) -> Option<Id> {
        self.entries.iter().find(|b| b.active()).map(|b| b.id)
    }

    pub fn newest(&self) -> Option<Id> {
        self.entries.iter().rfind(|b| b.active()).map(|b| b.id)
    }

    /// True when no messages remain, including those animating out.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Dismiss a live message. The next [`Self::show`] yields its result.
    pub fn dismiss(&mut self, id: Id) -> bool {
        self.resolve(id, SnackbarResult::Dismissed)
    }

    pub fn perform_action(&mut self, id: Id) -> bool {
        self.resolve(id, SnackbarResult::ActionPerformed)
    }

    fn resolve(&mut self, id: Id, result: SnackbarResult) -> bool {
        if let Some(bar) = self.entries.iter_mut().find(|b| b.id == id && b.active())
            && (result == SnackbarResult::Dismissed || bar.action.is_some())
        {
            bar.pending = Some(result);
            return true;
        }
        false
    }

    pub fn show(&mut self, ctx: &Context) -> Vec<SnackbarEvent> {
        self.show_in(ctx, ctx.screen_rect())
    }

    /// Place the stack inside a scaffold's available region, in screen points.
    /// Supply the full region even when it is partially outside the window.
    pub fn show_in(&mut self, ctx: &Context, bounds: Rect) -> Vec<SnackbarEvent> {
        self.show_in_region(ctx, None, bounds)
    }

    /// Draw above an individual page's contents on its own layer. The stack
    /// follows the page's full bounds, inherited clipping and enabled state,
    /// so it can slide underneath adjacent pages, rails and modal overlays.
    /// Call after laying out the page. No additional space is allocated.
    pub fn show_in_ui(&mut self, ui: &mut Ui, bounds: Rect) -> Vec<SnackbarEvent> {
        self.show_in_region(&ui.ctx().clone(), Some(ui), bounds)
    }

    fn show_in_region(
        &mut self,
        ctx: &Context,
        parent: Option<&mut Ui>,
        bounds: Rect,
    ) -> Vec<SnackbarEvent> {
        let mut events = Vec::new();
        draw(
            ctx,
            parent,
            bounds,
            self.id,
            &mut self.entries,
            &mut self.scroll,
            |event, _| {
                events.push(event);
            },
        );
        self.entries.retain(|b| !b.finished(ctx));
        events
    }
}

fn draw(
    ctx: &Context,
    parent: Option<&mut Ui>,
    bounds: Rect,
    id: Id,
    entries: &mut [Snackbar],
    scroll: &mut f32,
    mut emit: impl FnMut(SnackbarEvent, SnackbarResponse),
) {
    let now = ctx.input(|i| i.time);
    let animate = ctx.style().animation_time > 0.;
    // The clip changes during a page transition. It must not change line
    // wrapping, the anchors or the threshold for swiping a message away.
    let screen = ctx.screen_rect();
    let bounds = if bounds.is_finite() {
        bounds
    } else {
        bounds.intersect(screen)
    };
    let clip = parent
        .as_ref()
        .map_or(screen, |ui| ui.clip_rect())
        .intersect(bounds);
    let newest = entries.len().saturating_sub(1);
    let mut next_timeout = f64::INFINITY;
    for bar in entries.iter_mut() {
        if bar.exit.is_some() {
            continue;
        }
        let deadline = bar
            .start
            .zip(bar.duration)
            .map(|(t, d)| t + d.as_secs_f64());
        let swiped = bar.swipe.advance(ctx, now, animate);
        if swiped || deadline.is_some_and(|t| t <= now) || bar.pending.is_some() {
            let result = bar.pending.take().unwrap_or(SnackbarResult::Dismissed);
            bar.finish(now, animate, bounds.width().max(0.), swiped);
            emit(
                SnackbarEvent { id: bar.id, result },
                SnackbarResponse::default(),
            );
            ctx.request_repaint();
        } else if let Some(end) = deadline {
            next_timeout = next_timeout.min(end);
        }
    }
    if let Ok(delay) = Duration::try_from_secs_f64(next_timeout - now) {
        ctx.request_repaint_after(delay);
    }
    if entries.iter().all(|b| b.finished(ctx)) {
        *scroll = 0.;
        return;
    }
    if !clip.is_positive() || bounds.height() <= 12. {
        return;
    }
    let side = 12_f32.min(bounds.width() * 0.1);
    let width = bounds.width() - 2. * side;
    let bottom = bounds.bottom() - 12.;
    let mut paint = |ui: &mut Ui| {
        ui.shrink_clip_rect(clip);
        let mut total = 0.;
        let mut target = 0.;
        let mut rows = Vec::with_capacity(entries.len());
        for bar in entries.iter_mut().rev() {
            let layout = Layout::measure(ui, bar, width);
            bar.entered.get_or_insert(now);
            let fraction = bar.height(now, animate);
            if fraction > 0. && fraction < 1. || (fraction == 0. && bar.exit.is_none()) {
                ctx.request_repaint();
            }
            total += (layout.height + 8.) * fraction;
            // A new row starts at zero height. Use the space it is about
            // to occupy for the first composition, otherwise an entire
            // off-screen queue would start timing out at the same point.
            target += (layout.height + 8.) * if bar.active() { 1. } else { fraction };
            rows.push((layout, fraction, total, target));
        }
        let visible = total.min((bottom - bounds.top()).max(0.));
        ui.set_min_size(vec2(width, visible));
        let max_scroll = total - visible;
        let stack = Rect::from_min_size(
            egui::pos2(bounds.left() + side, bottom - visible),
            vec2(width, visible),
        );
        if max_scroll > 0. && ui.rect_contains_pointer(stack) {
            *scroll += ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
        }
        *scroll = scroll.clamp(0., max_scroll);
        // Paint the newest last. An older exit can still overlap it
        // while its slot shrinks.
        let edge = bottom + *scroll;
        for (index, (bar, (layout, fraction, offset, target))) in
            entries.iter_mut().zip(rows.into_iter().rev()).enumerate()
        {
            if bar.exit.is_some_and(|e| e.swiped) {
                continue;
            }
            // The latest item can change during an exit. Only the item
            // currently nearest the bottom gets slideOutVertically.
            let slide = bar.exit.is_none() || index == newest;
            let y = edge - offset + 8. + if slide { 12. * (1. - fraction) } else { 0. };
            let slot_y = if fraction == 0. {
                edge - target + 8.
            } else {
                y
            };
            if bar.active()
                && bar.start.is_none()
                && slot_y < clip.bottom()
                && slot_y + layout.height > clip.top()
                && bounds.left() + side < clip.right()
                && bounds.right() - side > clip.left()
            {
                bar.start = Some(now);
                if let Some(delay) = bar.duration {
                    ctx.request_repaint_after(delay);
                }
            }
            if fraction <= 0. {
                continue;
            }
            let origin = egui::pos2(bounds.left() + side, y);
            let rect = Rect::from_min_size(origin, vec2(width, layout.height));
            if !rect.intersects(clip) {
                continue;
            }
            let mut result = SnackbarResponse::default();
            let swiped = bar.interact(ui, rect, bounds.width(), scroll, max_scroll);
            if !swiped {
                let opacity = bar
                    .exit
                    .filter(|_| !slide)
                    .map_or(1., |e| remaining(now - e.start, 1500.));
                let moved = rect.translate(vec2(bar.horizontal_offset(bounds.width()), 0.));
                result = layout.paint(ui, bar, moved, opacity);
            }
            if swiped || result.action_clicked || result.close_clicked {
                let outcome = if result.action_clicked {
                    SnackbarResult::ActionPerformed
                } else {
                    SnackbarResult::Dismissed
                };
                bar.finish(now, animate, bounds.width(), swiped);
                emit(
                    SnackbarEvent {
                        id: bar.id,
                        result: outcome,
                    },
                    result,
                );
                ctx.request_repaint();
            }
        }
    };
    if let Some(ui) = parent {
        let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(bounds));
        paint(&mut child);
    } else {
        Area::new(id)
            .order(Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(egui::pos2(bounds.left() + side, bottom))
            .constrain(false)
            .movable(false)
            .fade_in(false)
            .sense(Sense::hover())
            .show(ctx, paint);
    }
}
