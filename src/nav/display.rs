// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of miuix-nav's NavDisplay, NavPresentation, NavSwipeDismiss,
// NavSwipeArbitrator, NavReconciler and MiuixDefault transition (Apache-2.0).

use super::{
    CrossActivityEdge, GestureVelocity, NavController, NavDriver, NavPhase,
    nav_back_commit_decision,
};
use egui::{
    Color32, Context, Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Sense, TouchPhase, Ui,
    UiBuilder, Vec2, vec2,
};
use std::{
    collections::HashMap,
    hash::Hash,
    sync::atomic::{AtomicUsize, Ordering},
};

#[cfg(test)]
#[path = "reentry_tests.rs"]
mod reentry_tests;

struct Entry<K> {
    key: K,
    id: Id,
    // Live entries are contiguous. An outgoing entry keeps its former
    // stack index even when a neighbour is revived at a lower position.
    index: usize,
}

/// One visible entry. The position is a fraction of the viewport width.
pub struct NavLayer<'a, K> {
    pub key: &'a K,
    pub id: Id,
    pub index: usize,
    pub translation: f32,
    pub opacity: f32,
    pub scrim: f32,
    /// True for the visible logical top when no uncommitted gesture owns it.
    pub interactive: bool,
    /// True in the lifecycle's resumed depth window. Applications can use
    /// this to pause work without tying it to input or to the spring tail.
    pub resumed: bool,
    pub removing: bool,
}

impl<K> NavLayer<'_, K> {
    /// Paint only this entry's subtree. Its clip, layout and widgets all use
    /// the same translated bounds, including nested scroll views.
    pub fn show<R>(
        &self,
        ui: &mut Ui,
        viewport: Rect,
        background: Color32,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        let layer = ui.layer_id();
        self.show_on_layer(ui, viewport, background, layer, content)
    }

    /// Render in a separate egui layer while keeping the same page and
    /// widget IDs. Hosts that composite a scaled or translated page can
    /// register its transform on this layer for matching pointer coordinates.
    pub fn show_on_layer<R>(
        &self,
        ui: &mut Ui,
        viewport: Rect,
        background: Color32,
        layer: egui::LayerId,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        if self.scrim > 0.0 {
            ui.painter().rect_filled(
                viewport,
                0.0,
                Color32::from_black_alpha((self.scrim * 255.0).round() as u8),
            );
        }
        let sign = if ui.layout().prefer_right_to_left() {
            -1.0
        } else {
            1.0
        };
        let x = sign * self.translation * viewport.width();
        let x = if self.translation > 0.0 {
            // Kotlin's fastRoundToInt rounds half-pixel ties towards +∞.
            let scale = ui.pixels_per_point();
            (f64::from(x * scale) + 0.5).floor() as f32 / scale
        } else {
            x
        };
        let rect = viewport.translate(vec2(x, 0.0));
        let mut builder = UiBuilder::new()
            .id_salt(self.id)
            .layer_id(layer)
            .max_rect(rect);
        if !self.interactive && super::paint_enabled(ui) {
            builder =
                builder.ui_stack_info(egui::UiStackInfo::default().with_tag(super::PAINT_ENABLED));
        }
        let mut page = ui.new_child(builder);
        let clip = ui.clip_rect().intersect(viewport);
        let mut page_clip = clip.intersect(rect);
        if layer != ui.layer_id() {
            // A transformed child must not acquire a pointer outside its
            // parent's viewport, e.g. under a persistent navigation rail.
            let global = ui
                .ctx()
                .layer_transform_to_global(ui.layer_id())
                .unwrap_or_default();
            let local = ui
                .ctx()
                .layer_transform_from_global(layer)
                .unwrap_or_default();
            page_clip = page_clip.intersect(local * (global * clip));
        }
        page.set_clip_rect(page_clip);
        if !self.removing {
            // Every live surface is opaque to pointer hits, including the
            // uncovered strip below a push. A leaving page instead lets the
            // new top receive taps. Child widgets are registered afterwards.
            page.interact(
                rect,
                self.id.with("opaque"),
                Sense::click() - Sense::focusable_noninteractive(),
            );
        }
        if !self.interactive {
            page.disable();
            // Blocking an entry must not turn its contents into disabled colors.
            page.set_opacity(ui.opacity());
        }
        page.multiply_opacity(self.opacity);
        page.painter().rect_filled(rect, 0.0, background);
        content(&mut page)
    }
}

/// Physical direction of the pointer gesture. The host can select a
/// direction per top route, independently of the layout's reading order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavSwipeDirection {
    #[default]
    LeftToRight,
    RightToLeft,
    TopToBottom,
    BottomToTop,
}

impl NavSwipeDirection {
    fn axis(self) -> Vec2 {
        match self {
            Self::LeftToRight => vec2(1., 0.),
            Self::RightToLeft => vec2(-1., 0.),
            Self::TopToBottom => vec2(0., 1.),
            Self::BottomToTop => vec2(0., -1.),
        }
    }

    fn edge(self) -> CrossActivityEdge {
        match self {
            Self::LeftToRight => CrossActivityEdge::Left,
            Self::RightToLeft => CrossActivityEdge::Right,
            Self::TopToBottom | Self::BottomToTop => CrossActivityEdge::None,
        }
    }
}

/// Identifies one asynchronous platform stream. Keep this token with its
/// callbacks so delayed progress or cancellation cannot affect another stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavPredictiveBackSession {
    display: Id,
    generation: usize,
}

impl NavPredictiveBackSession {
    /// Publish one event, including its physical edge and touch displacement.
    pub fn progress<K: Clone + PartialEq>(
        self,
        display: &mut NavDisplay<K>,
        ctx: &Context,
        gesture: super::CrossActivityGesture,
    ) -> bool {
        if display.predictive_session() != Some(self) || !gesture.progress.is_finite() {
            return false;
        }
        display.apply_prediction(ctx, gesture);
        true
    }

    /// Resolve this stream once, returning whether it popped a destination.
    pub fn finish<K: Clone + PartialEq>(
        self,
        display: &mut NavDisplay<K>,
        ctx: &Context,
        nav: &mut NavController<K>,
        completed: bool,
        velocity: f32,
    ) -> bool {
        display.predictive_session() == Some(self)
            && display.end_predictive_back(ctx, nav, completed, velocity)
    }
}

struct Swipe {
    origin: Pos2,
    direction: NavSwipeDirection,
    extent: f32,
    frame: u64,
    last_seen: f64,
    history: GestureVelocity,
}

// A side button can report both a pointer event and keyboard aliases.
// Consume all matching presses once, including repeats, but a held key
// must not pop the newly revealed destination on the following frames.
fn take_discrete_back(input: &mut egui::InputState) -> bool {
    let mut back = false;
    input.events.retain(|event| match event {
        Event::Key {
            key: Key::Escape | Key::BrowserBack,
            pressed: true,
            repeat,
            modifiers,
            ..
        } if *modifiers == Modifiers::NONE => {
            back |= !*repeat;
            false
        }
        Event::PointerButton {
            button: PointerButton::Extra1,
            pressed: true,
            ..
        } => {
            back = true;
            false
        }
        _ => true,
    });
    back
}

/// Stateful presenter for a NavController. Keep one instance per stack.
/// Use show for a self-contained viewport, or update and layers when the root
/// is drawn by a separate application shell.
pub struct NavDisplay<K> {
    id: Id,
    serial: u64,
    predictive_generation: usize,
    predictive_progress: Option<f32>,
    entries: Vec<Entry<K>>,
    // Includes leaving entries, whose logical indices may no longer
    // coincide with physical positions in the presentation vector.
    indices: HashMap<Id, usize>,
    same_content: Option<fn(&K, &K) -> bool>,
    live: usize,
    driver: NavDriver,
    swipe: Option<Swipe>,
    edge: CrossActivityEdge,
    touch_delta_y: f32,
    /// Select the sample's 450 ms motion instead of the default navigation spring.
    pub cross_activity: bool,
    /// Disable pointer-driven back without disabling keyboard or platform back.
    pub swipe_enabled: bool,
    /// Use RightToLeft for an RTL back swipe. A change during a swipe
    /// cancels that sequence, including the pending release.
    pub swipe_direction: NavSwipeDirection,
    /// Route discrete back events to a nested display without disabling the
    /// enclosing display's pointer swipe.
    pub system_back_enabled: bool,
}

impl<K: Clone + PartialEq> NavDisplay<K> {
    pub fn new(id_salt: impl Hash) -> Self {
        Self {
            id: Id::new(id_salt),
            serial: 0,
            predictive_generation: 0,
            predictive_progress: None,
            entries: vec![],
            indices: HashMap::new(),
            same_content: None,
            live: 0,
            driver: NavDriver::new(0),
            swipe: None,
            edge: CrossActivityEdge::Left,
            touch_delta_y: 0.,
            cross_activity: false,
            swipe_enabled: true,
            swipe_direction: NavSwipeDirection::default(),
            system_back_enabled: true,
        }
    }

    /// Match destinations by stable content identity while retaining full
    /// route equality for argument changes. For example, two detail routes
    /// may share a document ID while selecting different sections.
    ///
    /// The predicate must be an equivalence relation and `K::eq` must
    /// compare the full payload. Unchanged payloads need no clone on
    /// redraw. [Self::new] also supports types whose equality compares
    /// identity alone, so it always refreshes the payload of a match.
    pub fn new_with_content_identity(id_salt: impl Hash, same_content: fn(&K, &K) -> bool) -> Self {
        Self {
            same_content: Some(same_content),
            ..Self::new(id_salt)
        }
    }

    /// Per-frame card motion with vertical finger travel held through release.
    pub fn cross_activity_sample(
        &self,
        ctx: &Context,
        viewport: Rect,
    ) -> super::CrossActivitySample {
        let mut sample = self.driver.cross_activity_sample(
            viewport.size(),
            ctx.pixels_per_point(),
            ctx.input(|i| i.time),
        );
        if let Some(gesture) = &mut sample.gesture {
            // System progress is the platform's raw event. Only the depth
            // driver adds the grab anchor when a push/pop is interrupted.
            if let Some(progress) = self.predictive_progress {
                gesture.progress = progress;
            }
            gesture.edge = self.edge;
            gesture.touch_delta_y = self.touch_delta_y;
        }
        sample
    }

    pub fn driver(&self) -> &NavDriver {
        &self.driver
    }

    /// Lifecycle ceiling of a live or exiting instance. Duplicate keys have independent IDs.
    pub fn lifecycle(&self, id: Id) -> Option<super::NavEntryLifecycle> {
        // Platform callbacks can begin, move and finish a gesture between
        // update passes. Use the same live sample as layers() in that window.
        let &index = self.indices.get(&id)?;
        Some(super::nav_max_lifecycle_for(
            self.driver.depth() - index as f32,
            index >= self.live,
            self.driver.gesture_dragging(),
        ))
    }

    /// Stable state key of a live destination, even for duplicate route values.
    pub fn current_id(&self) -> Option<Id> {
        self.live.checked_sub(1).map(|index| self.entries[index].id)
    }

    /// Includes pages that are no longer on the stack but still animating out.
    pub fn contains(&self, id: Id) -> bool {
        self.indices.contains_key(&id)
    }

    pub fn layers(&self) -> impl Iterator<Item = NavLayer<'_, K>> {
        self.visible_layers(false)
    }

    fn visible_layers(&self, keep_covered: bool) -> impl Iterator<Item = NavLayer<'_, K>> {
        let depth = self.driver.depth();
        // Reordering can move the old top down without leaving any surface
        // above it. Avoid parallax against a page that no longer exists.
        let paint_depth = depth.min(self.entries.last().map_or(0., |e| e.index as f32));
        let end = self
            .entries
            .partition_point(|e| depth - e.index as f32 > -1.);
        let mut start = end.saturating_sub(1);
        if start > 0 {
            let upper = self.entries[start].index;
            // Compose the covered neighbour at d == 1 in the self-contained
            // host and on the first frame of a pop. A separate shell may
            // elide a fully covered page at rest.
            if depth < upper as f32 || keep_covered || upper >= self.live {
                start -= 1;
            }
        }
        self.entries[start..end]
            .iter()
            .enumerate()
            .map(move |(offset, entry)| {
                let index = entry.index;
                let d = paint_depth - index as f32;
                // A revived route can leave a gap below an exiting page.
                // Keep the nearest lower surface in place behind that page.
                let covered = d.clamp(0.0, 1.0);
                let removing = index >= self.live;
                let dragging = self.driver.gesture_dragging();
                NavLayer {
                    key: &entry.key,
                    id: entry.id,
                    index,
                    translation: if d <= 0.0 { -d } else { -0.25 * covered },
                    opacity: 1.0 - 0.1 * covered,
                    scrim: if offset > 0 {
                        0.5 * (1.0 + d).min(1.)
                    } else {
                        0.0
                    },
                    interactive: index + 1 == self.live && !dragging,
                    resumed: super::nav_max_lifecycle_for(depth - index as f32, removing, dragging)
                        .resumed(),
                    removing,
                }
            })
    }

    fn reconcile(&mut self, stack: &[K], now: f64) {
        let same = self.same_content.unwrap_or(K::eq);
        let refresh = |entry: &mut Entry<K>, key: &K| {
            if self.same_content.is_none() || entry.key != *key {
                entry.key.clone_from(key);
            }
        };
        let mut common = 0;
        for (entry, key) in self.entries[..self.live].iter_mut().zip(stack) {
            if !same(&entry.key, key) {
                break;
            }
            refresh(entry, key);
            common += 1;
        }
        if self.live == stack.len() && common == self.live {
            return;
        }
        let first = self.live == 0;
        let replacing = self.live == stack.len();
        self.swipe = None;
        if stack.is_empty() {
            self.entries = Vec::new();
            self.indices = HashMap::new();
        } else if common < stack.len() {
            // Match across the whole changed suffix, including leaving
            // instances. Reorders and mixed replacements can move a page
            // without destroying its saved state. A repeated route value
            // is ambiguous, so only its unchanged prefix keeps identity.
            let additional = stack.len().saturating_sub(self.entries.len());
            self.entries.reserve(additional);
            self.indices.reserve(additional);
            let mut old = self.entries.split_off(common);
            for (index, key) in stack.iter().enumerate().skip(common) {
                let mut matches = old.iter().enumerate().filter(|(_, e)| same(&e.key, key));
                let reusable = matches.next().map(|(i, _)| i).filter(|_| {
                    matches.next().is_none()
                        && !stack[..index].iter().any(|k| same(k, key))
                        && !stack[index + 1..].iter().any(|k| same(k, key))
                });
                let entry = if let Some(i) = reusable {
                    let mut entry = old.remove(i);
                    refresh(&mut entry, key);
                    entry.index = index;
                    entry
                } else {
                    self.serial = self.serial.wrapping_add(1);
                    Entry {
                        key: key.clone(),
                        id: self.id.with(self.serial),
                        index,
                    }
                };
                self.indices.insert(entry.id, index);
                self.entries.push(entry);
            }
            for entry in old {
                if entry.index >= stack.len() {
                    self.entries.push(entry);
                } else {
                    self.indices.remove(&entry.id);
                }
            }
        }
        self.live = stack.len();
        let index = self.live.saturating_sub(1);
        if first || self.live == 0 {
            self.driver = NavDriver::new(index);
            self.driver.set_cross_activity(self.cross_activity);
        } else if replacing {
            self.driver.replace_top(now);
        } else {
            self.driver.animate_to(index, now);
        }
    }

    fn predictive_session(&self) -> Option<NavPredictiveBackSession> {
        (self.swipe.is_none() && self.driver.phase() == NavPhase::Gesture).then_some(
            NavPredictiveBackSession {
                display: self.id,
                generation: self.predictive_generation,
            },
        )
    }

    /// Start a platform stream with an ownership token for asynchronous callbacks.
    pub fn begin_predictive_back_session(
        &mut self,
        ctx: &Context,
        nav: &NavController<K>,
    ) -> Option<NavPredictiveBackSession> {
        if !self.begin_predictive_back(ctx, nav) {
            return None;
        }
        self.predictive_session()
    }

    /// Start a platform predictive-back stream at the current visual position.
    pub fn begin_predictive_back(&mut self, ctx: &Context, nav: &NavController<K>) -> bool {
        let now = ctx.input(|i| i.time);
        self.reconcile(&nav.back_stack, now);
        // An engaged pointer already owns Gesture. Keep its release path
        // intact if the platform fails to acquire the driver.
        if !self.driver.begin_back(now) {
            return false;
        }
        // A restored display can reuse its salt and first stack position.
        // A callback from the destroyed host must still be distinguishable.
        static NEXT_SESSION: AtomicUsize = AtomicUsize::new(1);
        self.predictive_generation = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        self.predictive_progress = Some(0.);
        self.swipe = None;
        self.edge = CrossActivityEdge::Left;
        self.touch_delta_y = 0.;
        ctx.request_repaint();
        true
    }

    pub fn predict_back(&mut self, ctx: &Context, progress: f32) {
        if self.predictive_session().is_some() && progress.is_finite() {
            self.apply_prediction(
                ctx,
                super::CrossActivityGesture {
                    progress,
                    edge: self.edge,
                    touch_delta_y: self.touch_delta_y,
                },
            );
        }
    }

    fn apply_prediction(&mut self, ctx: &Context, gesture: super::CrossActivityGesture) {
        let previous_depth = self.driver.depth();
        let progress = Some(gesture.progress.clamp(0., 1.));
        self.driver.predict_back(gesture.progress);
        if self.driver.depth() != previous_depth
            || self.predictive_progress != progress
            || self.edge != gesture.edge
            || self.touch_delta_y != gesture.touch_delta_y
        {
            self.predictive_progress = progress;
            self.edge = gesture.edge;
            self.touch_delta_y = gesture.touch_delta_y;
            ctx.request_repaint();
        }
    }

    /// Platform completion is authoritative except for a strong reverse fling.
    pub fn end_predictive_back(
        &mut self,
        ctx: &Context,
        nav: &mut NavController<K>,
        completed: bool,
        velocity: f32,
    ) -> bool {
        if self.predictive_session().is_none() {
            return false;
        }
        let now = ctx.input(|i| i.time);
        self.reconcile(&nav.back_stack, now);
        let commit = completed && (!velocity.is_finite() || velocity > -1.0);
        // A platform cancellation has no hand-off velocity. In particular,
        // a fast motion that was cancelled by the OS mustn't fling a page
        // past the unload boundary before springing back.
        let popped = self.release(nav, now, commit, if commit { velocity } else { 0. });
        ctx.request_repaint();
        popped
    }

    fn release(
        &mut self,
        nav: &mut NavController<K>,
        now: f64,
        commit: bool,
        velocity: f32,
    ) -> bool {
        self.swipe = None;
        if self.driver.phase() != NavPhase::Gesture {
            return false;
        }
        let popped = commit && nav.pop();
        self.live = nav.back_stack.len();
        self.driver.release_back(now, popped, velocity);
        popped
    }

    fn pointer(&mut self, ctx: &Context, nav: &mut NavController<K>, bounds: Rect, now: f64) {
        const SLOP: f32 = 8.0;
        if self.swipe.is_none() && !ctx.input(|i| i.pointer.button_pressed(PointerButton::Primary))
        {
            return;
        }
        let handle = self.id.with("back");
        let direction = self.swipe_direction;
        let axis = direction.axis();
        if self
            .swipe
            .as_ref()
            .is_some_and(|swipe| swipe.direction != direction)
        {
            self.release(nav, now, false, 0.);
        }
        let frame = ctx.cumulative_frame_nr();
        // Horizontal child controls own their drags. A vertical ScrollArea
        // captures a drag-only response on down, before the axis is known.
        let child_drag = ctx
            .dragged_id()
            .or_else(|| ctx.drag_stopped_id())
            .filter(|id| *id != handle && *id != self.id.with("shield"))
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|response| response.sense.senses_click());
        ctx.input(|i| {
            if !i.focused
                || i.multi_touch().is_some()
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::Touch {
                            phase: TouchPhase::Cancel,
                            ..
                        }
                    )
                })
            {
                self.release(nav, now, false, 0.0);
                return;
            }
            for event in &i.events {
                match *event {
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        ..
                    } if bounds.contains(pos) && self.swipe.is_none() && !child_drag => {
                        let mut history = GestureVelocity::default();
                        history.add(now, 0.);
                        self.swipe = Some(Swipe {
                            origin: pos,
                            direction,
                            extent: bounds.size().dot(axis).abs().max(1.0),
                            frame,
                            last_seen: now,
                            history,
                        });
                    }
                    Event::PointerMoved(pos) => {
                        let Some(swipe) = &mut self.swipe else {
                            continue;
                        };
                        let delta = pos - swipe.origin;
                        let travel = delta.dot(axis);
                        swipe.history.add(now, travel);
                        if self.driver.phase() != NavPhase::Gesture {
                            if child_drag
                                || travel < -SLOP
                                || delta.dot(axis.rot90()).abs() > travel.abs().max(SLOP)
                            {
                                self.swipe = None;
                                continue;
                            }
                            if travel <= SLOP || !self.driver.begin_back(now) {
                                continue;
                            }
                            self.edge = direction.edge();
                            self.predictive_progress = None;
                        }
                        self.touch_delta_y = delta.y;
                        self.driver.predict_back((travel - SLOP) / swipe.extent);
                    }
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: false,
                        ..
                    } => {
                        let Some(mut swipe) = self.swipe.take() else {
                            continue;
                        };
                        if self.driver.phase() != NavPhase::Gesture {
                            continue;
                        }
                        // Only pressed movement drives progress and touch Y.
                        // The lift contributes to velocity, never a final jump.
                        swipe.history.add(now, (pos - swipe.origin).dot(axis));
                        let velocity = swipe.history.velocity().unwrap_or_default() / swipe.extent;
                        let commit = nav_back_commit_decision(self.driver.progress(), velocity);
                        self.release(nav, now, commit, velocity);
                    }
                    Event::PointerGone => {
                        self.release(nav, now, false, 0.0);
                    }
                    _ => {}
                }
            }
        });
        if self.swipe.is_some() && self.driver.phase() == NavPhase::Gesture {
            ctx.set_dragged_id(handle);
        }
    }

    /// Reconcile logical destinations and sample input before painting.
    /// Set input to false for a covered display or if a nested stack owns back.
    pub fn update(&mut self, ctx: &Context, nav: &mut NavController<K>, bounds: Rect, input: bool) {
        let now = ctx.input(|i| i.time);
        self.driver.set_cross_activity(self.cross_activity);
        if let Some(swipe) = &mut self.swipe {
            let frame = ctx.cumulative_frame_nr();
            if frame.wrapping_sub(swipe.frame) > 1 {
                // A nested display may miss UP entirely while offscreen.
                // Run the cancellation from its last visible instant so a
                // long absence doesn't start a fresh spring on return.
                self.driver.release_back(swipe.last_seen, false, 0.);
                self.swipe = None;
            } else {
                swipe.frame = frame;
                swipe.last_seen = now;
            }
        }
        self.driver.advance(now);
        self.reconcile(&nav.back_stack, now);
        let enabled = input
            && self.live > 1
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ctx);
        if !enabled {
            self.release(nav, now, false, 0.0);
        } else if ctx.current_pass_index() == 0 {
            let back = self.system_back_enabled && ctx.input_mut(take_discrete_back);
            if back {
                if self.driver.phase() == NavPhase::Gesture {
                    // A discrete completion is authoritative even if the
                    // pointer hasn't reached the swipe commit threshold.
                    self.release(nav, now, true, 0.0);
                } else if nav.pop() {
                    // Already reconciled this pass. A single pop cannot
                    // change the retained prefix or its route arguments.
                    self.swipe = None;
                    self.live -= 1;
                    self.driver.animate_to(self.live - 1, now);
                }
            } else if self.swipe_enabled
                && (self.swipe.is_some() || self.driver.phase() != NavPhase::Gesture)
            {
                self.pointer(ctx, nav, bounds, now);
            } else if self.swipe.is_some() {
                self.release(nav, now, false, 0.0);
            }
        }
        if self.driver.phase() != NavPhase::Gesture && ctx.style().animation_time <= 0.0 {
            self.driver = NavDriver::new(self.live.saturating_sub(1));
        }
        // Discard a leaving page when its relative depth reaches -1, even
        // if a multi-page transition still has more pages to traverse.
        let depth = self.driver.depth();
        while self
            .entries
            .last()
            .is_some_and(|e| e.index >= self.live && depth - e.index as f32 <= -1.)
        {
            let entry = self.entries.pop().unwrap();
            self.indices.remove(&entry.id);
        }
        if !matches!(self.driver.phase(), NavPhase::Idle | NavPhase::Gesture) {
            ctx.request_repaint();
        }
        if self.swipe.is_none() && ctx.is_being_dragged(self.id.with("back")) {
            ctx.stop_dragging();
        }
    }

    /// Dragging, springing back, or traversing intermediate pages in a
    /// multi-step change can leave no visible page ready to receive input.
    pub fn blocks_input(&self) -> bool {
        self.live > 0 && !self.layers().any(|layer| layer.interactive)
    }

    /// Catch presses only while the display has no interactive page.
    pub fn shield(&self, ui: &mut Ui, bounds: Rect) {
        if self.blocks_input() {
            ui.interact(
                bounds,
                self.id.with("shield"),
                Sense::click_and_drag() - Sense::focusable_noninteractive(),
            );
        }
    }

    /// Fill the remaining finite space. Each entry receives a stable identity.
    /// Editing the controller inside content starts a new transition next frame.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        nav: &mut NavController<K>,
        background: Color32,
        mut content: impl FnMut(&mut Ui, &K, &mut NavController<K>),
    ) {
        let (bounds, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let previous = self.current_id();
        self.update(ui.ctx(), nav, bounds, ui.is_enabled());
        if previous.is_some() && self.current_id() != previous && ui.is_enabled() {
            // Clear the old page once, before the new page can request focus.
            ui.memory_mut(|memory| {
                if let Some(focused) = memory.focused() {
                    memory.surrender_focus(focused);
                }
            });
        }
        for layer in self.visible_layers(true) {
            layer.show(ui, bounds, background, |ui| content(ui, layer.key, nav));
        }
        self.shield(ui, bounds);
        if nav.back_stack.len() != self.live
            || self
                .entries
                .iter()
                .zip(&nav.back_stack)
                .any(|(e, key)| e.key != *key)
        {
            ui.ctx().request_repaint();
        }
    }
}
