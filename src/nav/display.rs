// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of miuix-nav's NavDisplay, NavPresentation, NavSwipeDismiss,
// NavSwipeArbitrator, NavReconciler and MiuixDefault transition (Apache-2.0).

use super::{NavController, NavDriver, NavPhase, nav_back_commit_decision};
use egui::{
    Color32, Context, Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Sense, TouchPhase, Ui,
    UiBuilder, vec2,
};
use std::{collections::VecDeque, hash::Hash};

#[cfg(test)]
#[path = "reentry_tests.rs"]
mod reentry_tests;

struct Entry<K> {
    key: K,
    id: Id,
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
        if self.scrim > 0.0 {
            ui.painter().rect_filled(
                viewport,
                0.0,
                Color32::from_black_alpha((self.scrim * 255.0).round() as u8),
            );
        }
        let x = self.translation * viewport.width();
        let x = if self.translation > 0.0 {
            (x * ui.pixels_per_point()).round() / ui.pixels_per_point()
        } else {
            x
        };
        let rect = viewport.translate(vec2(x, 0.0));
        let mut builder = UiBuilder::new().id_salt(self.id).max_rect(rect);
        if !self.interactive && super::paint_enabled(ui) {
            builder =
                builder.ui_stack_info(egui::UiStackInfo::default().with_tag(super::PAINT_ENABLED));
        }
        let mut page = ui.new_child(builder);
        page.set_clip_rect(ui.clip_rect().intersect(viewport).intersect(rect));
        if !self.interactive {
            page.disable();
            // Blocking an entry must not turn its contents into disabled colors.
            page.set_opacity(ui.opacity());
        } else {
            // Register before the children so their own targets win. Blank
            // areas on a leaving page must never mask the new live top.
            page.interact(
                rect,
                self.id.with("opaque"),
                Sense::click() - Sense::focusable_noninteractive(),
            );
        }
        page.multiply_opacity(self.opacity);
        page.painter().rect_filled(rect, 0.0, background);
        content(&mut page)
    }
}

struct Swipe {
    origin: Pos2,
    extent: f32,
    history: VecDeque<(f64, f32)>,
}

impl Swipe {
    fn sample(&mut self, t: f64, x: f32) -> f32 {
        // Keep only recent movement. Pausing before release is a stationary
        // release, even after a fast initial swipe.
        while self.history.front().is_some_and(|(time, _)| t - time > 0.1) {
            self.history.pop_front();
        }
        if self.history.back().is_some_and(|(time, _)| *time == t) {
            self.history.pop_back();
        }
        self.history.push_back((t, x));
        let (first, start) = self.history[0];
        let dt = (t - first) as f32;
        if dt > 0.001 {
            (x - start) / (dt * self.extent)
        } else {
            0.0
        }
    }
}

/// Stateful presenter for a NavController. Keep one instance per stack.
/// Use show for a self-contained viewport, or update and layers when the root
/// is drawn by a separate application shell.
pub struct NavDisplay<K> {
    id: Id,
    serial: u64,
    entries: Vec<Entry<K>>,
    live: usize,
    lifecycle: super::NavLifecycle,
    driver: NavDriver,
    swipe: Option<Swipe>,
    touch_delta_y: f32,
    /// Select the sample's 450 ms motion instead of the default navigation spring.
    pub cross_activity: bool,
    /// Disable pointer-driven back without disabling keyboard or platform back.
    pub swipe_enabled: bool,
}

impl<K: Clone + PartialEq> NavDisplay<K> {
    pub fn new(id_salt: impl Hash) -> Self {
        Self {
            id: Id::new(id_salt),
            serial: 0,
            entries: vec![],
            live: 0,
            lifecycle: super::NavLifecycle::default(),
            driver: NavDriver::new(0),
            swipe: None,
            touch_delta_y: 0.,
            cross_activity: false,
            swipe_enabled: true,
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
            gesture.touch_delta_y = self.touch_delta_y;
        }
        sample
    }

    pub fn driver(&self) -> &NavDriver {
        &self.driver
    }

    /// Lifecycle ceiling of a live or exiting instance. Duplicate keys have independent IDs.
    pub fn lifecycle(&self, id: Id) -> Option<super::NavEntryLifecycle> {
        self.lifecycle.state(id)
    }

    /// Stable state key of a live destination, even for duplicate route values.
    pub fn current_id(&self) -> Option<Id> {
        self.live.checked_sub(1).map(|index| self.entries[index].id)
    }

    /// Includes pages that are no longer on the stack but still animating out.
    pub fn contains(&self, id: Id) -> bool {
        self.entries.iter().any(|e| e.id == id)
    }

    pub fn layers(&self) -> impl Iterator<Item = NavLayer<'_, K>> {
        let depth = self
            .driver
            .depth()
            .clamp(0.0, self.entries.len().saturating_sub(1) as f32);
        let first = depth.floor() as usize;
        let last = depth.ceil() as usize;
        (first..=last).filter_map(move |index| {
            let entry = self.entries.get(index)?;
            let d = depth - index as f32;
            let covered = d.max(0.0);
            let removing = index >= self.live;
            let dragging = self.driver.gesture_dragging();
            Some(NavLayer {
                key: &entry.key,
                id: entry.id,
                index,
                translation: if d <= 0.0 { -d } else { -0.25 * covered },
                opacity: 1.0 - 0.1 * covered,
                scrim: if index > first { 0.5 * (1.0 + d) } else { 0.0 },
                interactive: index + 1 == self.live && !dragging,
                resumed: super::nav_max_lifecycle_for(d, removing, dragging).resumed(),
                removing,
            })
        })
    }

    // NavPresentation revives a still-present content key. K can stand in for
    // that key only when unique, since Rust also permits repeated routes.
    fn revive(&mut self, key: &K) -> bool {
        let index = self.live;
        let Some(slot) = self.entries.get(index) else {
            return false;
        };
        // An ordinary push can reclaim its own slot. A source tap can also
        // reopen the topmost exiting entry after a multi-pop, at a lower slot.
        let old = if slot.key == *key {
            index
        } else {
            self.entries.len() - 1
        };
        if self.entries[old].key != *key
            || self
                .entries
                .iter()
                .enumerate()
                .any(|(i, e)| i != old && e.key == *key)
        {
            return false;
        }
        if old != index {
            // Keep intermediate leaving entries at their original indices.
            let replaced = self.entries.swap_remove(index);
            self.lifecycle.remove(replaced.id);
        }
        self.entries[index].key = key.clone();
        true
    }

    fn reconcile(&mut self, stack: &[K], now: f64) {
        let common = self
            .entries
            .iter()
            .take(self.live)
            .zip(stack)
            .take_while(|(e, key)| e.key == **key)
            .count();
        if self.live == stack.len() && common == self.live {
            return;
        }
        let first = self.live == 0;
        self.swipe = None;
        let revived =
            common == self.live && stack.len() == common + 1 && self.revive(&stack[common]);
        if common < stack.len() && !revived {
            // A new entry supersedes only the occupant of its own index.
            // In [A, B, C] -> [A, D], C still has to slide away above D.
            let end = stack.len().min(self.entries.len());
            let incoming = stack[common..].iter().map(|key| {
                self.serial = self.serial.wrapping_add(1);
                Entry {
                    key: key.clone(),
                    id: self.id.with(self.serial),
                }
            });
            for replaced in self.entries.splice(common..end, incoming) {
                self.lifecycle.remove(replaced.id);
            }
        }
        self.live = stack.len();
        let index = self.live.saturating_sub(1);
        if first || self.live == 0 {
            self.driver = NavDriver::new(index);
        } else {
            self.driver.animate_to(index, now);
        }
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
        self.swipe = None;
        self.touch_delta_y = 0.;
        true
    }

    pub fn predict_back(&mut self, ctx: &Context, progress: f32) {
        if self.swipe.is_none() && self.driver.phase() == NavPhase::Gesture {
            self.driver.predict_back(progress);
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
        let now = ctx.input(|i| i.time);
        self.reconcile(&nav.back_stack, now);
        if self.swipe.is_some() {
            return false;
        }
        let commit = completed && (!velocity.is_finite() || velocity > -1.0);
        let popped = self.release(nav, now, commit, velocity);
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
        let handle = self.id.with("back");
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
                        self.swipe = Some(Swipe {
                            origin: pos,
                            extent: bounds.width().max(1.0),
                            history: VecDeque::from([(now, pos.x)]),
                        });
                    }
                    Event::PointerMoved(pos) => {
                        let Some(swipe) = &mut self.swipe else {
                            continue;
                        };
                        swipe.sample(now, pos.x);
                        let delta = pos - swipe.origin;
                        if self.driver.phase() != NavPhase::Gesture {
                            if child_drag
                                || delta.x < -SLOP
                                || delta.y.abs() > delta.x.abs().max(SLOP)
                            {
                                self.swipe = None;
                                continue;
                            }
                            if delta.x <= SLOP || !self.driver.begin_back(now) {
                                continue;
                            }
                        }
                        self.touch_delta_y = delta.y;
                        self.driver.predict_back((delta.x - SLOP) / swipe.extent);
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
                        let velocity = swipe.sample(now, pos.x);
                        self.touch_delta_y = pos.y - swipe.origin.y;
                        self.driver
                            .predict_back((pos.x - swipe.origin.x - SLOP) / swipe.extent);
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
        self.driver.advance(now);
        self.reconcile(&nav.back_stack, now);
        let enabled = input
            && self.live > 1
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ctx);
        if !enabled {
            self.release(nav, now, false, 0.0);
        } else if ctx.current_pass_index() == 0 {
            let back = ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::NONE, Key::BrowserBack)
                    || i.pointer.button_pressed(PointerButton::Extra1)
            });
            if back {
                self.swipe = None;
                if self.driver.phase() == NavPhase::Gesture {
                    self.release(nav, now, false, 0.0);
                } else if nav.pop() {
                    self.reconcile(&nav.back_stack, now);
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
        let presented = if self.live == 0 {
            0
        } else {
            self.live.max(self.driver.depth().ceil() as usize + 1)
        };
        for removed in self.entries.drain(presented.min(self.entries.len())..) {
            self.lifecycle.remove(removed.id);
        }
        let depth = self.driver.depth();
        let dragging = self.driver.gesture_dragging();
        for (index, entry) in self.entries.iter().enumerate() {
            self.lifecycle
                .update(entry.id, depth - index as f32, index >= self.live, dragging);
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
        self.update(ui.ctx(), nav, bounds, ui.is_enabled());
        for layer in self.layers() {
            layer.show(ui, bounds, background, |ui| content(ui, layer.key, nav));
        }
        self.shield(ui, bounds);
        if nav.back_stack.len() != self.live
            || nav.current()
                != self
                    .entries
                    .get(self.live.saturating_sub(1))
                    .map(|e| &e.key)
        {
            ui.ctx().request_repaint();
        }
    }
}
