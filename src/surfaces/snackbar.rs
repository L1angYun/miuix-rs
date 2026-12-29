// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from miuix-ui basic/Snackbar.kt, licensed under Apache-2.0.

use std::{
    collections::VecDeque,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use egui::{
    Align2, Area, Color32, Context, Id, Order, Rect, Sense, Ui, UiBuilder, epaint::MarginF32, vec2,
};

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

/// The five color roles used by a snackbar and its optional controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnackbarColors {
    pub container: Color32,
    pub content: Color32,
    pub action_container: Color32,
    pub action_content: Color32,
    pub dismiss_action_content: Color32,
}

impl SnackbarColors {
    pub fn of(ui: &Ui) -> Self {
        let p = crate::Colors::of(ui);
        Self {
            container: p.on_secondary_variant,
            content: p.secondary_variant,
            action_container: p.primary,
            action_content: p.on_primary,
            dismiss_action_content: p.on_surface_container_variant,
        }
    }
}

/// Borrowed description of a queued row passed to a custom body renderer.
#[derive(Clone, Copy, Debug)]
pub struct SnackbarData<'a> {
    pub id: Id,
    pub message: &'a str,
    pub action_label: Option<&'a str>,
    pub with_dismiss_action: bool,
    /// Lifetime after applying the host's accessibility policy.
    pub duration: Option<Duration>,
}

type BodyRenderer<'a> = dyn FnMut(&mut Ui, SnackbarData<'_>) -> Option<SnackbarResult> + 'a;

/// A temporary message. Store it and call [`Self::show`] until
/// [`SnackbarResponse::finished`], or pass it to [`SnackbarHostState::enqueue`].
pub struct Snackbar {
    message: String,
    action: Option<String>,
    close_button: bool,
    colors: Option<SnackbarColors>,
    corner_radius: f32,
    margin: Option<MarginF32>,
    body_height: Option<f32>,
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
const HEIGHT_STIFFNESS: f32 = 400.;
// (1 + t) * exp(-t) drops below 1% at t = 6.63835…
const SPRING_END: f32 = 6.64;

fn remaining(seconds: f64, stiffness: f32) -> f32 {
    let t = stiffness.sqrt() * seconds.max(0.) as f32;
    if t >= SPRING_END {
        return 0.;
    }
    let value = (1. + t) * (-t).exp();
    if value < 0.01 { 0. } else { value }
}

struct Frame {
    now: f64,
    animate: bool,
    predicted_dt: f32,
}

impl Frame {
    fn finished(&self, bar: &Snackbar) -> bool {
        bar.exit.is_some() && bar.height(self.now, self.animate) == 0.
    }

    fn wake_at(&self, ctx: &Context, deadline: f64) {
        if let Ok(delay) = Duration::try_from_secs_f64(deadline - self.now) {
            // egui subtracts the predicted frame duration. Keep idle timers
            // asleep until the deadline, including the final fraction of a frame.
            let prediction = Duration::try_from_secs_f32(self.predicted_dt).unwrap_or_default();
            ctx.request_repaint_after(delay.saturating_add(prediction));
        }
    }
}

impl Snackbar {
    /// Create a message with a four-second lifetime.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            action: None,
            close_button: false,
            colors: None,
            corner_radius: 16.,
            margin: None,
            body_height: None,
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

    /// Override this row's colors. Without an override the row follows its current UI theme.
    pub fn colors(mut self, colors: SnackbarColors) -> Self {
        self.colors = Some(colors);
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        if radius.is_finite() {
            self.corner_radius = radius.max(0.);
        }
        self
    }

    /// Inner padding in points. Left and right mean start and end in reading order.
    pub fn inside_margin(mut self, margin: impl Into<MarginF32>) -> Self {
        let m = margin.into();
        if m.sum().is_finite() {
            self.margin = Some(MarginF32 {
                left: m.left.max(0.),
                right: m.right.max(0.),
                top: m.top.max(0.),
                bottom: m.bottom.max(0.),
            });
        }
        self
    }

    /// Reserve a body of this height in points for [SnackbarHostState::show_with].
    /// The message remains the accessible label and the fallback for simple hosts.
    /// An empty action label declares custom controls to the timeout policy
    /// without drawing a second action button.
    pub fn custom_body(mut self, height: f32) -> Self {
        if height.is_finite() && height > 0. {
            self.body_height = Some(height);
        }
        self
    }

    pub fn action(mut self, label: impl Into<String>) -> Self {
        self.action = Some(label.into());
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
        let frame = draw(
            ctx,
            None,
            screen,
            Stack {
                id: self.id,
                entries: std::slice::from_mut(self),
                scroll: &mut 0.,
                rows: &mut VecDeque::new(),
            },
            None,
            |_, response| {
                result = response;
            },
        );
        result.finished = frame.finished(self);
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
            Some(exit) => exit.height * remaining(now - exit.start, HEIGHT_STIFFNESS),
            None => 1. - remaining(now - self.entered.unwrap_or(now), HEIGHT_STIFFNESS),
        }
    }

    fn horizontal_offset(&self, width: f32) -> f32 {
        self.exit.map_or(self.swipe.offset * width, |e| e.offset_x)
    }

    fn finish(&mut self, now: f64, animate: bool, width: f32, swiped: bool) {
        self.exit = Some(Exit {
            start: now,
            height: if self.start.is_some() {
                self.height(now, animate)
            } else {
                0.
            },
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
    // Reuse the visible window's storage, never the previous pass's galleys.
    rows: VecDeque<Row>,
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
            rows: VecDeque::new(),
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

    /// Resolve a live message programmatically, even if the default row
    /// has no visible action button. Like dismiss, this succeeds only once.
    pub fn perform_action(&mut self, id: Id) -> bool {
        self.resolve(id, SnackbarResult::ActionPerformed)
    }

    fn resolve(&mut self, id: Id, result: SnackbarResult) -> bool {
        if let Some(bar) = self.entries.iter_mut().find(|b| b.id == id && b.active()) {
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
        self.show_in_region(ctx, None, bounds, None)
    }

    /// Draw above an individual page's contents on its own layer. The stack
    /// follows the page's full bounds, inherited clipping and enabled state,
    /// so it can slide underneath adjacent pages, rails and modal overlays.
    /// Call after laying out the page. No additional space is allocated.
    pub fn show_in_ui(&mut self, ui: &mut Ui, bounds: Rect) -> Vec<SnackbarEvent> {
        self.show_in_region(&ui.ctx().clone(), Some(ui), bounds, None)
    }

    /// Render visible [custom bodies](Snackbar::custom_body) from borrowed application
    /// state, once per visible UI pass and never during measurement. Plain messages
    /// keep their standard labels. The action and close buttons remain independent.
    /// Return a result to finish the row. Exiting rows paint disabled and cannot
    /// complete twice. Use the returned events for one-time application effects.
    ///
    /// ```
    /// # fn example(ctx: &egui::Context, progress: f32) {
    /// use miuix::{Snackbar, SnackbarHostState, SnackbarResult};
    /// let mut host = SnackbarHostState::new();
    /// let upload = host.enqueue(Snackbar::new("Uploading").custom_body(28.).indefinite());
    /// host.enqueue(Snackbar::new("Upload failed").action("Retry"));
    /// // Keep the host and upload ID between frames.
    /// let events = host.show_with(ctx, |ui, row| {
    ///     if row.id == upload {
    ///         ui.add(egui::ProgressBar::new(progress).show_percentage());
    ///         if progress >= 1. { return Some(SnackbarResult::Dismissed); }
    ///     }
    ///     None
    /// });
    /// # }
    /// ```
    pub fn show_with(
        &mut self,
        ctx: &Context,
        render: impl FnMut(&mut Ui, SnackbarData<'_>) -> Option<SnackbarResult>,
    ) -> Vec<SnackbarEvent> {
        self.show_in_with(ctx, ctx.screen_rect(), render)
    }

    /// Like [Self::show_with], restricted to the supplied scaffold bounds.
    pub fn show_in_with(
        &mut self,
        ctx: &Context,
        bounds: Rect,
        mut render: impl FnMut(&mut Ui, SnackbarData<'_>) -> Option<SnackbarResult>,
    ) -> Vec<SnackbarEvent> {
        self.show_in_region(ctx, None, bounds, Some(&mut render))
    }

    /// Like [Self::show_with], inheriting the page's clipping, layout and theme.
    pub fn show_in_ui_with(
        &mut self,
        ui: &mut Ui,
        bounds: Rect,
        mut render: impl FnMut(&mut Ui, SnackbarData<'_>) -> Option<SnackbarResult>,
    ) -> Vec<SnackbarEvent> {
        self.show_in_region(&ui.ctx().clone(), Some(ui), bounds, Some(&mut render))
    }

    fn show_in_region(
        &mut self,
        ctx: &Context,
        parent: Option<&mut Ui>,
        bounds: Rect,
        render: Option<&mut BodyRenderer<'_>>,
    ) -> Vec<SnackbarEvent> {
        let mut events = Vec::new();
        if self.entries.is_empty() {
            return events;
        }
        let frame = draw(
            ctx,
            parent,
            bounds,
            Stack {
                id: self.id,
                entries: &mut self.entries,
                scroll: &mut self.scroll,
                rows: &mut self.rows,
            },
            render,
            |event, _| {
                events.push(event);
            },
        );
        self.entries.retain(|b| !frame.finished(b));
        if self.entries.is_empty() {
            self.scroll = 0.;
        }
        // Release burst capacity geometrically without reallocating the
        // small buffer used by a host that usually shows one message.
        if self.entries.capacity() > 4 && self.entries.len() <= self.entries.capacity() / 4 {
            self.entries.shrink_to((self.entries.len() * 2).max(4));
        }
        if self.rows.capacity() > 4 && self.entries.len() <= self.rows.capacity() / 4 {
            self.rows.shrink_to((self.entries.len() * 2).max(4));
        }
        events
    }
}

struct Row {
    index: usize,
    layout: Layout,
    fraction: f32,
    offset: f32,
    target: f32,
}

struct Stack<'a> {
    id: Id,
    entries: &'a mut [Snackbar],
    scroll: &'a mut f32,
    rows: &'a mut VecDeque<Row>,
}

fn draw(
    ctx: &Context,
    parent: Option<&mut Ui>,
    bounds: Rect,
    stack: Stack<'_>,
    mut render: Option<&mut BodyRenderer<'_>>,
    mut emit: impl FnMut(SnackbarEvent, SnackbarResponse),
) -> Frame {
    let Stack {
        id,
        entries,
        scroll,
        rows,
    } = stack;
    let (now, predicted_dt) = ctx.input(|i| (i.time, i.predicted_dt));
    let animate = ctx.style().animation_time > 0.;
    let frame = Frame {
        now,
        animate,
        predicted_dt,
    };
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
    let visible_host = clip.is_positive() && bounds.height() > 12.;
    let mut newest = None;
    let mut next_timeout = f64::INFINITY;
    for (index, bar) in entries.iter_mut().enumerate() {
        if bar.exit.is_none() {
            let deadline = bar
                .start
                .zip(bar.duration)
                .map(|(t, d)| t + d.as_secs_f64());
            let expired = deadline.filter(|&t| t <= now);
            let swiped = bar.pending.is_none() && bar.swipe.advance(ctx, now, animate);
            if swiped || expired.is_some() || bar.pending.is_some() {
                // A late wake should not bring an expired message back for
                // another full transition. Explicit completions win races.
                let at = if bar.pending.is_some() || swiped {
                    now
                } else {
                    expired.unwrap_or(now)
                };
                let result = bar.pending.take().unwrap_or(SnackbarResult::Dismissed);
                bar.finish(at, animate, bounds.width().max(0.), swiped);
                emit(
                    SnackbarEvent { id: bar.id, result },
                    SnackbarResponse::default(),
                );
            } else if let Some(end) = deadline {
                next_timeout = next_timeout.min(end);
            }
        }
        if frame.finished(bar) {
            continue;
        }
        newest = Some(index);
        if let Some(exit) = bar.exit {
            // A clipped page or scrolled-off exit needs one cleanup wake
            // even when no visible animation is driving subsequent frames.
            next_timeout =
                next_timeout.min(exit.start + f64::from(SPRING_END / HEIGHT_STIFFNESS.sqrt()));
        } else if visible_host {
            bar.entered.get_or_insert(now);
        }
    }
    if newest.is_none() || !visible_host {
        frame.wake_at(ctx, next_timeout);
        return frame;
    }
    let side = 12_f32.min(bounds.width() * 0.1);
    let width = bounds.width() - 2. * side;
    let bottom = bounds.bottom() - 12.;
    let mut paint = |ui: &mut Ui| {
        ui.shrink_clip_rect(clip);
        let viewport = bottom - bounds.top();
        let stack = Rect::from_min_size(
            egui::pos2(bounds.left() + side, bounds.top()),
            vec2(width, viewport),
        );
        let wheel = if ui.rect_contains_pointer(stack) {
            ui.input(|i| i.smooth_scroll_delta.y)
        } else {
            0.
        };
        let requested = (*scroll + wheel).max(0.);
        let limit = viewport + requested;
        let mut total = 0.;
        let mut target = 0.;
        rows.clear();
        let mut more = false;
        let mut moving = false;
        for (index, bar) in entries.iter().enumerate().rev() {
            if frame.finished(bar) {
                continue;
            }
            // Like the reverse LazyColumn, stop measuring once the window
            // is covered. New rows must fit at their settled height too.
            if total >= limit {
                more = true;
                break;
            }
            if bar.start.is_none() && target >= limit {
                // A burst may still be expanding in front of a previously
                // visible row. Keep that row until it has slid out of view.
                more = true;
                continue;
            }
            let layout = Layout::measure(ui, bar, width, render.is_some());
            let fraction = bar.height(now, animate);
            moving |= fraction < 1. || bar.exit.is_some();
            total += (layout.height + 8.) * fraction;
            target += (layout.height + 8.) * if bar.active() { 1. } else { fraction };
            // As we scroll towards older entries, discard galleys already
            // below the viewport even if we hit the end and clamp scroll.
            let edge = bottom + requested.min((total - viewport).max(0.));
            while rows
                .front()
                .is_some_and(|r| edge - r.target + 8. >= clip.bottom())
            {
                rows.pop_front();
            }
            rows.push_back(Row {
                index,
                layout,
                fraction,
                offset: total,
                target,
            });
        }
        if moving {
            ctx.request_repaint();
        }
        let visible = total.min(viewport);
        ui.set_min_size(vec2(width, visible));
        // A drag changes the requested window for the next pass. Only
        // clamp its upper limit once the oldest entry has been measured.
        let max_scroll = if more && total >= viewport {
            f32::INFINITY
        } else {
            total - visible
        };
        if max_scroll > 0. && wheel != 0. {
            ui.input_mut(|i| i.smooth_scroll_delta.y = 0.);
        }
        *scroll = requested.min(total - visible);
        // Paint the newest last. An older exit can still overlap it
        // while its slot shrinks.
        let edge = bottom + *scroll;
        for Row {
            index,
            layout,
            fraction,
            offset,
            target,
        } in rows.drain(..).rev()
        {
            let bar = &mut entries[index];
            if bar.exit.is_some_and(|e| e.swiped) {
                continue;
            }
            // The latest item can change during an exit. Only the item
            // currently nearest the bottom gets slideOutVertically.
            let slide = bar.exit.is_none() || Some(index) == newest;
            let y = edge - offset + 8. + if slide { 12. * (1. - fraction) } else { 0. };
            if bar.active() && bar.start.is_none() {
                // During expansion a stack can temporarily compress dozens
                // of covered entries into one slot. They should neither
                // announce themselves nor start expiring behind the front row.
                let slot_y = edge - target + 8.;
                if slot_y >= clip.bottom()
                    || slot_y + layout.height <= clip.top()
                    || stack.left() >= clip.right()
                    || stack.right() <= clip.left()
                {
                    continue;
                }
                bar.start = Some(now);
                if let Some(delay) = bar.duration {
                    next_timeout = next_timeout.min(now + delay.as_secs_f64());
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
                result = layout.paint(ui, bar, moved, opacity, &mut render);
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
    frame.wake_at(ctx, next_timeout);
    frame
}
