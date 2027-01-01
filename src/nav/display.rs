// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of miuix-nav's NavDisplay, NavPresentation, NavSwipeDismiss,
// NavSwipeArbitrator, NavReconciler and NavTransitions (Apache-2.0).

use super::{
    CrossActivityEdge, GestureVelocity, NavChange, NavController, NavDriver, NavEntryLifecycle,
    NavPhase, NavTransition, NavTransitionSource, NavTransitionSpec, nav_back_commit_decision,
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

mod effects;
mod expansion;
mod state;
mod swipe;
mod window;
pub use effects::{NavCornerClipMode, NavDisplayEffects};
pub use expansion::NavExpansionHost;
pub use state::{NavPageStateError, NavPageStates, NavSavedPage};
pub use swipe::{NavSwipeDismiss, NavSwipeGesture, NavSwipeResponse};
pub use window::{
    NavBackAction, NavBackUpdate, PredictiveBackHandler, WindowNavigationEventBridge,
    WindowNavigationEventScope,
};

#[cfg(test)]
mod input_tests;
#[cfg(test)]
mod presentation_tests;
#[cfg(test)]
#[path = "reentry_tests.rs"]
mod reentry_tests;
#[cfg(test)]
mod transition_tests;

// A page can still be drawn when covered or exiting. Its descendants must
// inherit its lifecycle ceiling independently of their own stack depth.
const STARTED: &str = "miuix-nav-started";
const CREATED: &str = "miuix-nav-created";

fn parent_lifecycle(ui: &Ui) -> NavEntryLifecycle {
    let mut ceiling = NavEntryLifecycle::Resumed;
    for node in ui.stack().iter() {
        if node.tags().contains(CREATED) {
            return NavEntryLifecycle::Created;
        }
        if node.tags().contains(STARTED) {
            ceiling = NavEntryLifecycle::Started;
        }
    }
    ceiling
}

#[derive(Clone, Copy)]
struct Window {
    start: usize,
    end: usize,
    depth: f32,
    paint_depth: f32,
}

struct Entry<K> {
    key: K,
    id: Id,
    // Keep the leaving route's override until the instance unloads.
    transition: Option<NavTransitionSpec>,
    // Live entries are contiguous. An outgoing entry keeps its former
    // stack index even when a neighbour is revived at a lower position.
    index: usize,
}

/// One visible entry. Both offsets use the current viewport dimensions.
pub struct NavLayer<'a, K> {
    pub key: &'a K,
    pub id: Id,
    pub index: usize,
    /// Width fraction toward the trailing edge, mirrored for RTL.
    pub translation: f32,
    /// Height fraction toward the physical bottom, independent of RTL.
    pub translation_y: f32,
    pub opacity: f32,
    pub scrim: f32,
    /// True for the visible logical top unless a gesture or transition blocks it.
    pub interactive: bool,
    /// True in the lifecycle's resumed depth window. Applications can use
    /// this to pause work without tying it to input or to the spring tail.
    pub resumed: bool,
    pub removing: bool,
}

impl<'a, K> NavLayer<'a, K> {
    /// A stationary, interactive page for hosts constructing their own layers.
    pub fn new(key: &'a K, id: Id, index: usize) -> Self {
        Self {
            key,
            id,
            index,
            translation: 0.,
            translation_y: 0.,
            opacity: 1.,
            scrim: 0.,
            interactive: true,
            resumed: true,
            removing: false,
        }
    }

    /// Resolve the layout, paint and hit-test offset with one shared rounding rule.
    pub fn offset(&self, ui: &Ui, viewport: Rect) -> Vec2 {
        let sign = if ui.layout().prefer_right_to_left() {
            -1.
        } else {
            1.
        };
        let mut x = sign * self.translation * viewport.width();
        if self.translation > 0. {
            // Kotlin's fastRoundToInt rounds half-pixel ties towards +∞.
            let scale = ui.pixels_per_point();
            x = (f64::from(x * scale) + 0.5).floor() as f32 / scale;
        }
        vec2(x, self.translation_y * viewport.height())
    }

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
        let clip = ui.clip_rect().intersect(viewport);
        self.show_clipped(ui, viewport, background, layer, clip, content)
    }

    pub(super) fn paint_scrim(&self, painter: &egui::Painter, viewport: Rect) {
        if self.scrim > 0.0 {
            painter.rect_filled(
                viewport,
                0.0,
                Color32::from_black_alpha((self.scrim * 255.0).round() as u8),
            );
        }
    }

    pub(super) fn show_clipped<R>(
        &self,
        ui: &mut Ui,
        viewport: Rect,
        background: Color32,
        layer: egui::LayerId,
        clip: Rect,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        self.paint_scrim(ui.painter(), viewport);
        let rect = viewport.translate(self.offset(ui, viewport));
        let mut info = super::page_stack_info(ui, self.interactive);
        if !self.resumed {
            info = info.with_tag(if self.removing { CREATED } else { STARTED });
        }
        let builder = UiBuilder::new()
            .id_salt(self.id)
            .layer_id(layer)
            .max_rect(rect)
            .ui_stack_info(info);
        let mut page = ui.new_child(builder);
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
            // Clip in the child's space once. Intersecting beforehand in
            // parent coordinates can discard pixels that move into view.
            page_clip = rect.intersect(local * (global * clip));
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
        if page.is_enabled() {
            return content(&mut page);
        }
        // Response::request_focus is unconditional even on a disabled UI.
        // A covered or leaving page must not steal focus from the live page.
        let before = page.memory(|m| m.focused());
        let result = content(&mut page);
        page.memory_mut(|m| {
            if let Some(next) = m.focused()
                && Some(next) != before
            {
                m.surrender_focus(next);
                if let Some(previous) = before {
                    m.request_focus(previous);
                }
            }
        });
        result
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
    // A restored stack or a new handler can reuse its original host ID.
    // Never give its predecessor's pending callbacks a valid token.
    fn new(display: Id) -> Self {
        static NEXT_SESSION: AtomicUsize = AtomicUsize::new(1);
        Self {
            display,
            generation: NEXT_SESSION.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// Only the current owner may advance or resolve a platform stream.
    pub fn is_active<K: Clone + PartialEq>(self, display: &NavDisplay<K>) -> bool {
        display.predictive_session() == Some(self)
    }

    /// Publish one event, including its physical edge and touch displacement.
    pub fn progress<K: Clone + PartialEq>(
        self,
        display: &mut NavDisplay<K>,
        ctx: &Context,
        gesture: super::CrossActivityGesture,
    ) -> bool {
        if !self.is_active(display) || !gesture.progress.is_finite() {
            return false;
        }
        display.apply_prediction(ctx, gesture, None)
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
        self.is_active(display) && display.end_predictive_back(ctx, nav, completed, velocity)
    }
}

type BackHandler<K> = Box<dyn FnMut(&mut NavController<K>) + Send + Sync>;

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
fn back_press(event: &Event) -> Option<bool> {
    match event {
        Event::Key {
            key: Key::Escape | Key::BrowserBack,
            pressed: true,
            repeat,
            modifiers,
            ..
        } if *modifiers == Modifiers::NONE => Some(!*repeat),
        Event::PointerButton {
            button: PointerButton::Extra1,
            pressed: true,
            ..
        } => Some(true),
        _ => None,
    }
}

// Consult the remaining events, not the pointer summary. A child that
// consumed the press cannot clear the per-frame button_pressed flag.
// Some(false) still needs consuming, but contains only auto-repeats.
pub(crate) fn pending_discrete_back(input: &egui::InputState) -> Option<bool> {
    input.events.iter().filter_map(back_press).max()
}

pub(crate) fn take_discrete_back(input: &mut egui::InputState) -> bool {
    if !input.focused || !window::accepts_back(input) {
        return false;
    }
    let mut remaining = 0;
    input.events.retain(|event| {
        if let Some(fresh) = back_press(event) {
            remaining += usize::from(fresh);
            return false;
        }
        true
    });
    if remaining == 0 {
        return false;
    }
    // A host menu can consume just Escape with egui's consume_key. Drain
    // any aliases of that press without dispatching Back to a second owner.
    // Removing a repeat or a modified shortcut does not claim a fresh press.
    let original = input
        .raw
        .events
        .iter()
        .filter(|event| back_press(event) == Some(true))
        .count();
    remaining >= original
}

/// Stateful presenter for a NavController. Keep one instance per stack.
/// Use show for a self-contained viewport, or update and layers when the root
/// is drawn by a separate application shell.
pub struct NavDisplay<K> {
    id: Id,
    parent_enabled: bool,
    serial: u64,
    predictive_generation: usize,
    predictive_progress: Option<f32>,
    predictive_gesture: Option<super::NavBackGesture>,
    gesture_exit: Option<Id>,
    window_gesture: Option<std::sync::Weak<WindowNavigationEventScope>>,
    entries: Vec<Entry<K>>,
    // Includes leaving entries, whose logical indices may no longer
    // coincide with physical positions in the presentation vector.
    indices: HashMap<Id, usize>,
    same_content: Option<fn(&K, &K) -> bool>,
    live: usize,
    change: NavChange,
    // Only focus acquired inside this display belongs to its current entry.
    focus_owner: Option<(Id, Id)>,
    /// Display-wide effects, independent of the selected transition.
    pub effects: NavDisplayEffects,
    driver: NavDriver,
    swipe: Option<Swipe>,
    swipe_gesture: Option<NavSwipeGesture>,
    edge: CrossActivityEdge,
    bounds: Rect,
    host_scale: f32,
    layout_direction: egui::Direction,
    pixels_per_point: f32,
    touch_delta_y: f32,
    /// Select the sample's 450 ms motion instead of the default navigation spring.
    pub cross_activity: bool,
    /// Global visual and swipe policy. Leaving this unset preserves the
    /// original horizontal slide and [Self::swipe_direction] behavior.
    pub transition: Option<NavTransitionSpec>,
    /// Optional per-destination override. None returned by the callback
    /// inherits [Self::transition]. See [NavTransitionSpec] for an example.
    pub entry_transition: Option<fn(&K) -> Option<NavTransitionSpec>>,
    /// Override a custom transform with the rendered page's full context.
    /// See [super::NavGraphicsCallback] for coordinate conversion and fallback.
    pub transform_with_context: Option<super::NavGraphicsCallback<K, super::NavTransform>>,
    /// Override the custom boundary's dim multiplier using the covered page.
    /// Return None to keep the descriptor's scrim or the default depth curve.
    pub scrim_with_context: Option<super::NavGraphicsCallback<K, f32>>,
    /// Disable pointer-driven back without disabling keyboard or platform back.
    pub swipe_enabled: bool,
    /// Use RightToLeft for an RTL back swipe. A change during a swipe
    /// cancels that sequence, including the pending release.
    pub swipe_direction: NavSwipeDirection,
    /// Route discrete and platform back events to a nested display without
    /// disabling the enclosing display's pointer swipe.
    pub system_back_enabled: bool,
    on_back: Option<BackHandler<K>>,
}

impl<K: Clone + PartialEq> NavDisplay<K> {
    pub fn new(id_salt: impl Hash) -> Self {
        Self {
            id: Id::new(id_salt),
            parent_enabled: true,
            serial: 0,
            predictive_generation: 0,
            predictive_progress: None,
            predictive_gesture: None,
            gesture_exit: None,
            window_gesture: None,
            entries: vec![],
            indices: HashMap::new(),
            same_content: None,
            live: 0,
            change: NavChange::None,
            focus_owner: None,
            effects: NavDisplayEffects::default(),
            driver: NavDriver::new(0),
            swipe: None,
            swipe_gesture: None,
            edge: CrossActivityEdge::Left,
            bounds: Rect::ZERO,
            host_scale: 1.,
            layout_direction: egui::Direction::LeftToRight,
            pixels_per_point: 1.,
            touch_delta_y: 0.,
            cross_activity: false,
            transition: None,
            entry_transition: None,
            transform_with_context: None,
            scrim_with_context: None,
            swipe_enabled: true,
            swipe_direction: NavSwipeDirection::default(),
            system_back_enabled: true,
            on_back: None,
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

    /// Last nonempty edit of the logical stack. The first update compares
    /// against an empty stack. Repainting or updating route payloads alone
    /// keeps the edit available to an ongoing transition.
    pub fn change(&self) -> NavChange {
        self.change
    }

    /// Lifecycle ceiling of a live or exiting instance. Duplicate keys have independent IDs.
    pub fn lifecycle(&self, id: Id) -> Option<super::NavEntryLifecycle> {
        // Platform callbacks can begin, move and finish a gesture between
        // update passes. Use the same live sample as layers() in that window.
        let &index = self.indices.get(&id)?;
        Some(self.driver.lifecycle_for(index, index >= self.live))
    }

    /// Stable state key of a live destination, even for duplicate route values.
    pub fn current_id(&self) -> Option<Id> {
        self.live.checked_sub(1).map(|index| self.entries[index].id)
    }

    /// Includes pages that are no longer on the stack but still animating out.
    pub fn contains(&self, id: Id) -> bool {
        self.indices.contains_key(&id)
    }

    fn matches_stack(&self, nav: &NavController<K>) -> bool {
        nav.back_stack.len() == self.live
            && self
                .entries
                .iter()
                .zip(&nav.back_stack)
                .all(|(entry, key)| entry.key == *key)
    }

    /// Save page state in root-to-top order, including covered pages. Use the
    /// instance ID to look up local state, e.g. `|id, key| (key, drafts.get(&id))`.
    /// A popped page may still be drawn and revived with the same ID, but its
    /// saver is skipped while it is off the logical stack.
    ///
    /// If content edited the stack since the last update, returns `None` without
    /// calling any saver. Retry after the next [Self::update] or [Self::show].
    pub fn save_entry_states_with<'a, T>(
        &self,
        nav: &'a NavController<K>,
        mut save: impl FnMut(Id, &'a K) -> T,
    ) -> Option<Vec<T>> {
        self.matches_stack(nav).then(|| {
            self.entries
                .iter()
                .zip(&nav.back_stack)
                .map(|(entry, key)| save(entry.id, key))
                .collect()
        })
    }

    /// Requested transition for a presented entry, including an exiting one.
    /// Expansion still requires the host to supply a usable source.
    pub fn transition_for(&self, id: Id) -> Option<NavTransition> {
        Some(self.resolve(self.entry_for(id)?.transition))
    }

    /// Read this frame's transition data for a retained route instance.
    /// Use the [NavLayer] instance ID to distinguish repeated keys and outgoing pages.
    /// After the exit completes and the instance unloads, this returns None.
    pub fn transition_scope(&self, id: Id) -> Option<super::NavTransitionScope> {
        Some(self.entry_scope(self.entry_for(id)?))
    }

    /// The retained key, host geometry and motion sample for a page instance.
    /// The same ID remains valid through exit until the display unloads it.
    pub fn transition_context(&self, id: Id) -> Option<super::NavTransitionContext<'_, K>> {
        Some(self.entry_context(self.entry_for(id)?))
    }

    /// Absolute platform samples during a gesture and its commit or cancel
    /// settle. A displacement-only session does not supply absolute positions.
    pub fn predictive_gesture(&self) -> Option<super::NavBackGesture> {
        self.gesture_sample(self.predictive_gesture)
    }

    fn gesture_sample<T>(&self, sample: Option<T>) -> Option<T> {
        let sample = sample?;
        match self.driver.phase() {
            NavPhase::Gesture | NavPhase::Cancel => Some(sample),
            NavPhase::Commit | NavPhase::Programmatic => {
                // A custom Back can retarget a commit across several pages.
                // Both pointer and platform samples follow the original exit,
                // even after the driver switches to a programmatic settle.
                let &index = self.indices.get(&self.gesture_exit?)?;
                (index >= self.live && self.driver.depth() - index as f32 > -1.).then_some(sample)
            }
            NavPhase::Idle => None,
        }
    }

    fn entry_context<'a>(&self, entry: &'a Entry<K>) -> super::NavTransitionContext<'a, K> {
        self.layer_context(entry, self.entry_scope(entry))
    }

    fn layer_context<'a>(
        &self,
        entry: &'a Entry<K>,
        scope: super::NavTransitionScope,
    ) -> super::NavTransitionContext<'a, K> {
        super::NavTransitionContext {
            scope,
            swipe: self.gesture_sample(self.swipe_gesture),
            predictive: self.predictive_gesture(),
            route_key: &entry.key,
            layout_direction: self.layout_direction,
            host_scale: self.host_scale,
        }
    }

    fn entry_scope(&self, entry: &Entry<K>) -> super::NavTransitionScope {
        self.layer_scope(entry, self.paint_depth() - entry.index as f32)
    }

    // Match the depth used by the entry's transform and scrim callbacks.
    fn paint_depth(&self) -> f32 {
        self.driver
            .depth()
            .min(self.entries.last().map_or(0., |e| e.index as f32))
    }

    fn entry_for(&self, id: Id) -> Option<&Entry<K>> {
        let &index = self.indices.get(&id)?;
        if index < self.live {
            return self.entries.get(index);
        }
        let at = self
            .entries
            .binary_search_by_key(&index, |e| e.index)
            .ok()?;
        Some(&self.entries[at])
    }

    fn resolve(&self, policy: Option<NavTransitionSpec>) -> NavTransition {
        policy
            .or(self.transition)
            .unwrap_or_default()
            .resolve(self.driver.phase(), self.change.is_pop())
    }

    /// Gesture ownership follows the logical top, even when a popped entry
    /// is still drawing above it.
    pub fn dismiss_direction(&self) -> Option<NavSwipeDirection> {
        if !self.swipe_enabled || self.live < 2 {
            return None;
        }
        self.entries[self.live - 1]
            .transition
            .or(self.transition)
            .map_or(Some(self.swipe_direction), |spec| spec.swipe_dismiss)
    }

    /// Visible layers from bottom to top. Without a bound expansion source
    /// the two sides of that boundary both fall back to the default slide.
    pub fn layers(&self) -> impl Iterator<Item = NavLayer<'_, K>> {
        self.visible_layers(false, None)
    }

    /// Supply the instance with a bound source and an opaque container.
    /// The host renders that entry using [super::NavExpansion] instead of
    /// the ordinary slide. Its covered neighbour stays fully opaque and still.
    pub fn layers_with_expansion(&self, id: Id) -> impl Iterator<Item = NavLayer<'_, K>> {
        self.visible_layers(false, Some(id))
    }

    fn visible_layers(
        &self,
        keep_covered: bool,
        expansion: Option<Id>,
    ) -> impl Iterator<Item = NavLayer<'_, K>> {
        let window = self.window(keep_covered);
        (window.start..window.end)
            .map(move |at| self.layer_at(window, at, |id, _| Some(id) == expansion))
    }

    fn window(&self, keep_covered: bool) -> Window {
        let depth = self.driver.depth();
        // Reordering can move the old top down without leaving any surface
        // above it. Avoid parallax against a page that no longer exists.
        let paint_depth = self.paint_depth();
        let end = self
            .entries
            .partition_point(|e| depth - e.index as f32 > -1.);
        let mut start = end.saturating_sub(1);
        if start > 0 {
            let upper = self.entries[start].index;
            let configured = self.transition.is_some()
                || self.entry_transition.is_some()
                || self.entries[self.live..]
                    .iter()
                    .any(|e| e.transition.is_some());
            // Compose the covered neighbour at d == 1 in the self-contained
            // host and on the first frame of a pop. A separate shell may
            // elide a fully covered page at rest.
            if depth < upper as f32 || keep_covered || upper >= self.live || configured {
                start -= 1;
            }
            // Maximum across the global and all presented policies, even
            // if the deepest branch is not the currently active one.
            if configured {
                let limit = self
                    .entries
                    .iter()
                    .filter_map(|e| e.transition)
                    .chain(self.transition)
                    .map(NavTransitionSpec::opaque_depth)
                    .max()
                    .unwrap_or(1) as f32;
                while start > 0 && depth - self.entries[start - 1].index as f32 <= limit {
                    start -= 1;
                }
            }
        }
        Window {
            start,
            end,
            depth,
            paint_depth,
        }
    }

    fn layer_scope(&self, entry: &Entry<K>, relative_depth: f32) -> super::NavTransitionScope {
        let sample = self.driver.layer_sample(self.bounds, self.pixels_per_point);
        super::NavTransitionScope {
            id: entry.id,
            index: entry.index,
            relative_depth,
            removing: entry.index >= self.live,
            change: self.change,
            pop: self.change.is_pop() || sample.gesture.is_some(),
            phase: sample.phase,
            bounds: self.bounds,
            pixels_per_point: sample.pixels_per_point,
            gesture: sample.gesture.map(|g| super::CrossActivityGesture {
                progress: self.predictive_progress.unwrap_or(g.progress),
                edge: self.edge,
                touch_delta_y: self.touch_delta_y,
            }),
            release_velocity: sample.release_velocity,
            elapsed_seconds: sample.elapsed_seconds,
            velocity: self.driver.velocity(),
        }
    }

    fn scrim_fraction(
        &self,
        window: Window,
        at: usize,
        transition: NavTransition,
        depth: f32,
    ) -> f32 {
        if let NavTransition::Custom(spec) = transition
            && (self.scrim_with_context.is_some() || spec.scrim.is_some())
        {
            let below = &self.entries[at - 1];
            let scope = self.layer_scope(below, window.paint_depth - below.index as f32);
            let fraction = self
                .scrim_with_context
                .and_then(|scrim| scrim(spec, self.layer_context(below, scope)))
                .or_else(|| spec.scrim.map(|scrim| scrim(scope)));
            if let Some(fraction) = fraction.filter(|v| v.is_finite()) {
                return fraction.clamp(0., 1.);
            }
        }
        (1. + depth).min(1.)
    }

    fn layer_at(
        &self,
        window: Window,
        at: usize,
        bound: impl FnOnce(Id, &super::NavExpansionPreset) -> bool,
    ) -> NavLayer<'_, K> {
        let entry = &self.entries[at];
        let index = entry.index;
        let d = window.paint_depth - index as f32;
        // The immediate upper entry governs coverage through its
        // entire exit. A reorder can leave a gap at index + 1.
        let owner = if d <= 0. {
            Some(entry)
        } else {
            self.entries.get(at + 1).filter(|e| e.index == index + 1)
        };
        let mut transition = self.resolve(owner.and_then(|e| e.transition));
        if let Some(preset) = transition.expansion_preset()
            && owner.is_none_or(|e| !bound(e.id, preset))
        {
            transition = NavTransition::MiuixDefault;
        }
        let (translation, translation_y, opacity) = transition.transform(d, |spec| {
            let scope = self.layer_scope(entry, d);
            self.transform_with_context
                .and_then(|transform| transform(spec, self.layer_context(entry, scope)))
                .unwrap_or_else(|| (spec.transform)(scope))
        });
        let removing = index >= self.live;
        NavLayer {
            key: &entry.key,
            id: entry.id,
            index,
            translation,
            translation_y,
            opacity,
            scrim: if at > window.start && at + 1 == window.end && self.effects.dim_amount > 0. {
                self.effects.dim_amount.min(1.) * self.scrim_fraction(window, at, transition, d)
            } else {
                0.0
            },
            interactive: index + 1 == self.live && !self.blocks_in(window),
            resumed: self.driver.lifecycle_for(index, removing).resumed(),
            removing,
        }
    }

    fn sync_motion(&mut self) {
        // A new Back can arrive on the exact frame a previous exit clears
        // the viewport, before the end-of-pass cleanup removes its entry.
        let depth = self.driver.depth();
        let policy = self
            .entries
            .iter()
            .rfind(|e| e.index < self.live || depth - e.index as f32 > -1.)
            .and_then(|entry| entry.transition)
            .or(self.transition);
        self.driver
            .set_motion(policy.and_then(|spec| spec.custom_motion(self.cross_activity)));
    }

    fn unload_finished_exits(&mut self) {
        // A multi-pop unloads each leaving page at its own depth boundary.
        let depth = self.driver.depth();
        while self
            .entries
            .last()
            .is_some_and(|e| e.index >= self.live && depth - e.index as f32 <= -1.)
        {
            let entry = self.entries.pop().unwrap();
            self.indices.remove(&entry.id);
        }
    }

    fn reconcile(&mut self, stack: &[K], now: f64) {
        // Native callbacks may reconcile before this frame's update.
        self.driver.advance(now);
        // The first sample past an exit can also reopen that route.
        // Retire its old state key before looking for a reusable instance.
        self.unload_finished_exits();
        let same = self.same_content.unwrap_or(K::eq);
        let refresh = |entry: &mut Entry<K>, key: &K| {
            entry.transition = self.entry_transition.and_then(|resolve| resolve(key));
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
        let edit = NavChange::from_suffixes(self.live - common, stack.len() - common);
        if edit == NavChange::None {
            self.sync_motion();
            return;
        }
        let first = self.live == 0;
        self.change = edit;
        self.gesture_exit = None;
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
                        transition: self.entry_transition.and_then(|resolve| resolve(key)),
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
        }
        self.sync_motion();
        if !first && self.live != 0 {
            if replacing {
                self.driver.replace_top(now);
            } else {
                self.driver.animate_to(index, now);
            }
        }
    }

    fn accepts_system_back(&self) -> bool {
        self.system_back_enabled && self.parent_enabled
    }

    fn predictive_session(&self) -> Option<NavPredictiveBackSession> {
        (self.swipe.is_none()
            && self.driver.phase() == NavPhase::Gesture
            && self
                .window_gesture
                .as_ref()
                .is_none_or(|owner| owner.strong_count() > 0))
        .then_some(NavPredictiveBackSession {
            display: self.id,
            generation: self.predictive_generation,
        })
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
        if !self.accepts_system_back()
            || !ctx.input(window::accepts_prediction)
            || !window::unobstructed(ctx)
            || !self.begin_back_at(nav, ctx.input(|i| i.time))
        {
            return false;
        }
        ctx.request_repaint();
        true
    }

    fn begin_back_at(&mut self, nav: &NavController<K>, now: f64) -> bool {
        self.driver.set_cross_activity(self.cross_activity);
        self.reconcile(&nav.back_stack, now);
        // A window can close and another take over between display passes.
        // Clear only the orphaned stream, preserving its live grab anchor.
        if self.window_gesture.as_ref().is_some_and(|owner| {
            owner
                .upgrade()
                .is_none_or(|window| !window.accepts_native_back())
        }) {
            self.cancel_prediction(now);
        }
        // An engaged pointer already owns Gesture. Keep its release path
        // intact if the platform fails to acquire the driver.
        if !self.driver.begin_back(now) {
            return false;
        }
        self.predictive_generation = NavPredictiveBackSession::new(self.id).generation;
        self.predictive_progress = Some(0.);
        self.predictive_gesture = None;
        self.swipe_gesture = None;
        self.window_gesture = None;
        self.swipe = None;
        self.edge = CrossActivityEdge::Left;
        self.touch_delta_y = 0.;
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
                None,
            );
        }
    }

    fn cancel_prediction(&mut self, now: f64) {
        self.window_gesture = None;
        self.driver.release_back(now, false, 0.);
    }

    fn local_prediction_enabled(&mut self, ctx: &Context) -> bool {
        // Bridged callbacks must use the source window's focus and DPI and
        // the target's clock. A bare session token cannot bypass that check.
        if self.window_gesture.is_some() {
            return false;
        }
        if self.accepts_system_back()
            && ctx.input(window::accepts_prediction)
            && window::unobstructed(ctx)
        {
            return true;
        }
        self.cancel_prediction(ctx.input(|i| i.time));
        ctx.request_repaint();
        false
    }

    pub(super) fn apply_prediction(
        &mut self,
        ctx: &Context,
        gesture: super::CrossActivityGesture,
        absolute: Option<super::NavBackGesture>,
    ) -> bool {
        if !self.local_prediction_enabled(ctx) {
            return false;
        }
        if self.set_prediction(gesture, absolute) {
            ctx.request_repaint();
        }
        true
    }

    fn set_prediction(
        &mut self,
        gesture: super::CrossActivityGesture,
        absolute: Option<super::NavBackGesture>,
    ) -> bool {
        let previous_depth = self.driver.depth();
        let travel = gesture.progress.clamp(0., super::driver::MAX_PROGRESS);
        let progress = Some(travel);
        self.driver.predict_back(travel);
        if self.driver.depth() != previous_depth
            || self.predictive_progress != progress
            || self.predictive_gesture != absolute
            || self.edge != gesture.edge
            || self.touch_delta_y != gesture.touch_delta_y
        {
            self.predictive_progress = progress;
            self.predictive_gesture = absolute;
            self.edge = gesture.edge;
            self.touch_delta_y = gesture.touch_delta_y;
            return true;
        }
        false
    }

    /// Replace the default pop for discrete Back, predictive completion and
    /// swipe dismissal. The current handler runs once per accepted action.
    /// It can pop one or more entries, or keep the stack unchanged while
    /// asking for confirmation. A retained page springs back after a drag.
    /// Cancelled gestures and Back at the root never call the handler.
    pub fn set_on_back(
        &mut self,
        handler: impl FnMut(&mut NavController<K>) + Send + Sync + 'static,
    ) {
        self.on_back = Some(Box::new(handler));
    }

    /// Restore the default single pop for the next Back action.
    pub fn clear_on_back(&mut self) {
        self.on_back = None;
    }

    /// Platform completion is authoritative except for a strong reverse fling.
    /// Returns whether the stack shrank, including when [Self::set_on_back]
    /// overrides the default pop.
    pub fn end_predictive_back(
        &mut self,
        ctx: &Context,
        nav: &mut NavController<K>,
        completed: bool,
        velocity: f32,
    ) -> bool {
        if self.predictive_session().is_none() || !self.local_prediction_enabled(ctx) {
            return false;
        }
        let now = ctx.input(|i| i.time);
        let popped = self.end_back_at(nav, now, completed, velocity);
        ctx.request_repaint();
        popped
    }

    fn end_back_at(
        &mut self,
        nav: &mut NavController<K>,
        now: f64,
        completed: bool,
        velocity: f32,
    ) -> bool {
        self.reconcile(&nav.back_stack, now);
        let commit = completed && (!velocity.is_finite() || velocity > -1.0);
        // A platform cancellation has no hand-off velocity. In particular,
        // a fast motion that was cancelled by the OS mustn't fling a page
        // past the unload boundary before springing back.
        self.release(nav, now, commit, if commit { velocity } else { 0. })
    }

    // A host that keeps its page still consumed the discrete press.
    fn discrete_back(&mut self, nav: &mut NavController<K>, now: f64) -> bool {
        if self.live < 2 {
            return false;
        }
        self.commit_back(nav, now, 0.);
        true
    }

    // The logical stack and display are synchronized on entry.
    fn commit_back(&mut self, nav: &mut NavController<K>, now: f64, velocity: f32) -> bool {
        self.swipe = None;
        self.window_gesture = None;
        let gesture = self.driver.phase() == NavPhase::Gesture;
        let owner = self.current_id();
        let popped = if let Some(handler) = &mut self.on_back {
            handler(nav);
            nav.back_stack.len() < self.live
        } else {
            nav.pop()
        };
        if gesture {
            self.driver
                .release_back(now, popped, if popped { velocity } else { 0. });
        }
        if self.on_back.is_some() {
            // Keep a single-pop settle, retarget a multi-pop, or reconcile
            // a replacement without assuming the prefix is unchanged.
            self.reconcile(&nav.back_stack, now);
        } else if popped {
            // The default pop never changes the retained prefix.
            self.live -= 1;
            self.change = NavChange::Pop;
            if !gesture {
                self.driver.animate_to(self.live - 1, now);
            }
        }
        self.gesture_exit = owner.filter(|_| gesture && popped && self.change.is_pop());
        popped
    }

    fn release(
        &mut self,
        nav: &mut NavController<K>,
        now: f64,
        commit: bool,
        velocity: f32,
    ) -> bool {
        if commit && self.driver.phase() == NavPhase::Gesture {
            return self.commit_back(nav, now, velocity);
        }
        self.swipe = None;
        self.window_gesture = None;
        self.driver.release_back(now, false, velocity);
        false
    }

    fn pointer(
        &mut self,
        ctx: &Context,
        nav: &mut NavController<K>,
        target: InputTarget,
        now: f64,
        direction: NavSwipeDirection,
    ) {
        let mut capture = SwipeCapture {
            id: self.id,
            bounds: self.bounds,
            scale: self.host_scale,
            swipe: &mut self.swipe,
            driver: &mut self.driver,
            gesture: None,
        };
        let commit = capture.poll(ctx, target, now, direction);
        if let Some(gesture) = capture.gesture {
            self.edge = gesture.edge;
            // The legacy scope pairs window-space displacement with window bounds.
            self.touch_delta_y = (gesture.touch_y - gesture.initial_touch_y) * self.host_scale;
            self.swipe_gesture = Some(gesture);
            self.predictive_progress = None;
            self.predictive_gesture = None;
        }
        // Application callbacks may open a dialog in this context. Leave
        // the input lock before changing the stack or invoking user code.
        if let Some(velocity) = commit {
            self.release(nav, now, true, velocity);
            if self.on_back.is_some() {
                ctx.request_repaint();
            }
        }
    }
}

fn refresh_swipe(ctx: &Context, active: &mut Option<Swipe>, driver: &mut NavDriver, now: f64) {
    if let Some(swipe) = active.as_mut() {
        let frame = ctx.cumulative_frame_nr();
        if frame.wrapping_sub(swipe.frame) > 1 {
            // A nested display may miss UP entirely while offscreen.
            // Run the cancellation from its last visible instant so a
            // long absence doesn't start a fresh spring on return.
            driver.release_back(swipe.last_seen, false, 0.);
            *active = None;
        } else {
            swipe.frame = frame;
            swipe.last_seen = now;
        }
    }
}

#[derive(Clone, Copy)]
struct InputTarget {
    layer: egui::LayerId,
    clip: Rect,
}

impl InputTarget {
    fn contains(self, ctx: &Context, pos: Pos2) -> bool {
        self.clip.is_positive()
            && self.clip.contains(pos)
            && ctx.memory(|m| {
                m.allows_interaction(self.layer)
                    && m.layer_id_at(pos).is_none_or(|top| {
                        // A raw Ui or a transformed sublayer can sit above
                        // its host without an Area of its own.
                        top == self.layer
                            || (m.area_rect(self.layer.id).is_none()
                                && (top.order < self.layer.order
                                    || m.areas().parent_layer(self.layer) == Some(top)))
                    })
            })
    }

    fn starts(self, ctx: &Context) -> Vec<Pos2> {
        // A batched UP clears pointer.press_origin(). Test the actual DOWN
        // positions, never the last move. Release the input lock before
        // consulting area order and modal ownership.
        let mut starts = ctx.input(|i| {
            if !i.pointer.button_pressed(PointerButton::Primary) {
                return Vec::new();
            }
            i.events
                .iter()
                .filter_map(|event| match event {
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        ..
                    } => Some(*pos),
                    _ => None,
                })
                .collect()
        });
        starts.retain(|&pos| self.contains(ctx, pos));
        starts
    }
}

/// Borrow the caller's live driver so an interrupted settle retains its anchor.
struct SwipeCapture<'a> {
    id: Id,
    bounds: Rect,
    scale: f32,
    swipe: &'a mut Option<Swipe>,
    driver: &'a mut NavDriver,
    gesture: Option<NavSwipeGesture>,
}

impl SwipeCapture<'_> {
    fn cancel(&mut self, now: f64, velocity: f32) {
        *self.swipe = None;
        self.driver.release_back(now, false, velocity);
    }

    // Returns release velocity only for a committed swipe.
    fn poll(
        &mut self,
        ctx: &Context,
        target: InputTarget,
        now: f64,
        direction: NavSwipeDirection,
    ) -> Option<f32> {
        const SLOP: f32 = 8.0;
        let starts = target.starts(ctx);
        if self.swipe.is_none() && starts.is_empty() {
            return None;
        }
        let Some(local) = super::transition::window_to_host(self.bounds, self.scale)
            .filter(|_| self.bounds.is_positive())
        else {
            self.cancel(now, 0.);
            return None;
        };
        let handle = self.id.with("back");
        let axis = direction.axis();
        if self
            .swipe
            .as_ref()
            .is_some_and(|swipe| swipe.direction != direction)
        {
            self.cancel(now, 0.);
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
        let mut pending_commit = None;
        ctx.input(|i| {
            if !i.focused
                || !window::accepts_back(i)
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
                self.cancel(now, 0.0);
                return;
            }
            // multi_touch() only sees the contacts still down at frame end.
            // A second finger can arrive and leave before this pass. Accept
            // the first touch Start on either side of its pointer-button echo.
            let mut contact_down = self.swipe.is_some();
            let mut lifted_at = None;
            for event in &i.events {
                match *event {
                    Event::Touch {
                        phase: TouchPhase::Start,
                        ..
                    } => {
                        if contact_down {
                            self.cancel(now, 0.);
                            return;
                        }
                        contact_down = true;
                    }
                    Event::Touch {
                        phase: TouchPhase::End,
                        pos,
                        ..
                    } => {
                        contact_down = false;
                        lifted_at = Some(pos);
                    }
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        ..
                    } if self.swipe.is_none() && !child_drag && starts.contains(&pos) => {
                        let mut history = GestureVelocity::default();
                        history.add(now, 0.);
                        *self.swipe = Some(Swipe {
                            origin: local * pos,
                            direction,
                            extent: (self.bounds.size().dot(axis).abs() * local.scaling).max(1.0),
                            frame,
                            last_seen: now,
                            history,
                        });
                    }
                    Event::PointerMoved(pos) => {
                        // The desktop adapter echoes a displaced touch UP as a
                        // move to suppress clicks. Only pressed moves drive
                        // NavSwipeDismiss. UP still contributes to velocity.
                        if lifted_at.take() == Some(pos) {
                            continue;
                        }
                        let Some(swipe) = self.swipe.as_mut() else {
                            continue;
                        };
                        let pos = local * pos;
                        let delta = pos - swipe.origin;
                        let travel = delta.dot(axis);
                        swipe.history.add(now, travel);
                        if self.driver.phase() != NavPhase::Gesture {
                            if child_drag
                                || travel < -SLOP
                                || delta.dot(axis.rot90()).abs() > travel.abs().max(SLOP)
                            {
                                *self.swipe = None;
                                continue;
                            }
                            if travel <= SLOP || !self.driver.begin_back(now) {
                                continue;
                            }
                        }
                        self.driver.predict_back((travel - SLOP) / swipe.extent);
                        self.gesture = Some(NavSwipeGesture {
                            progress: self.driver.progress(),
                            edge: direction.edge(),
                            initial_touch_y: swipe.origin.y,
                            touch_y: pos.y,
                        });
                    }
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: false,
                        ..
                    } => {
                        contact_down = false;
                        lifted_at = None;
                        let Some(mut swipe) = self.swipe.take() else {
                            continue;
                        };
                        if self.driver.phase() != NavPhase::Gesture {
                            continue;
                        }
                        // Only pressed movement drives progress and touch Y.
                        // The lift contributes to velocity, never a final jump.
                        swipe
                            .history
                            .add(now, (local * pos - swipe.origin).dot(axis));
                        let velocity = swipe.history.velocity().unwrap_or_default() / swipe.extent;
                        let commit = nav_back_commit_decision(self.driver.progress(), velocity);
                        if commit {
                            pending_commit = Some(velocity);
                            return;
                        }
                        self.cancel(now, velocity);
                    }
                    // Loss and recovery can be batched with a synthetic
                    // button release. Cancel before that release is sampled.
                    Event::WindowFocused(false) | Event::PointerGone => {
                        self.cancel(now, 0.0);
                    }
                    _ => {}
                }
            }
        });
        if self.swipe.is_some() && self.driver.phase() == NavPhase::Gesture {
            ctx.set_dragged_id(handle);
        }
        pending_commit
    }
}

impl<K: Clone + PartialEq> NavDisplay<K> {
    /// Reconcile logical destinations and sample input before painting.
    /// Set input to false for a covered display or if a nested stack owns back.
    /// Bounds are in window points on the background layer with LTR reading
    /// order. Use [Self::update_in] for floating, transformed or RTL hosts.
    pub fn update(&mut self, ctx: &Context, nav: &mut NavController<K>, bounds: Rect, input: bool) {
        self.host_scale = 1.;
        self.layout_direction = egui::Direction::LeftToRight;
        let target = InputTarget {
            layer: egui::LayerId::background(),
            clip: bounds,
        };
        let _ = self.update_impl(ctx, nav, bounds, target, input, false);
        self.driver.parent_lifecycle = NavEntryLifecycle::Resumed;
    }

    /// Like [Self::update], using a UI's layer, clip and reading order.
    /// Supply the full host bounds in the UI's coordinates before page offsets.
    pub fn update_in(&mut self, ui: &Ui, nav: &mut NavController<K>, bounds: Rect, input: bool) {
        let _ = self.update_ui(ui, nav, bounds, input && ui.is_enabled(), false);
    }

    fn update_ui(
        &mut self,
        ui: &Ui,
        nav: &mut NavController<K>,
        bounds: Rect,
        input: bool,
        defer_back: bool,
    ) -> Option<f64> {
        // Clip only new pointer starts. Travel and custom transforms still
        // use the full page, including while an ancestor is moving.
        let global = ui
            .ctx()
            .layer_transform_to_global(ui.layer_id())
            .unwrap_or_default();
        self.host_scale = global.scaling;
        self.layout_direction = if ui.layout().prefer_right_to_left() {
            egui::Direction::RightToLeft
        } else {
            egui::Direction::LeftToRight
        };
        let pending = self.update_impl(
            ui.ctx(),
            nav,
            global * bounds,
            InputTarget {
                layer: ui.layer_id(),
                clip: global * bounds.intersect(ui.clip_rect()),
            },
            input && ui.is_visible(),
            defer_back,
        );
        self.driver.parent_lifecycle = parent_lifecycle(ui);
        pending
    }

    fn update_impl(
        &mut self,
        ctx: &Context,
        nav: &mut NavController<K>,
        bounds: Rect,
        target: InputTarget,
        input: bool,
        defer_back: bool,
    ) -> Option<f64> {
        self.parent_enabled = input;
        self.bounds = bounds;
        let (now, back, wheel) = ctx.input(|i| {
            self.pixels_per_point = i.pixels_per_point();
            let back = if self.accepts_system_back() && window::accepts_back(i) {
                pending_discrete_back(i)
            } else {
                None
            };
            let wheel = if i.raw_scroll_delta != Vec2::ZERO
                || i.smooth_scroll_delta != Vec2::ZERO
                || i.events
                    .iter()
                    .any(|e| matches!(e, Event::MouseWheel { .. }))
            {
                i.pointer.interact_pos()
            } else {
                None
            };
            (i.time, back, wheel)
        });
        let mut pending = None;
        self.driver.set_cross_activity(self.cross_activity);
        refresh_swipe(ctx, &mut self.swipe, &mut self.driver, now);
        self.reconcile(&nav.back_stack, now);
        if self.driver.phase() != NavPhase::Gesture {
            self.window_gesture = None;
        } else if self.swipe.is_none()
            && (!self.accepts_system_back()
                || !self.window_gesture.as_ref().map_or_else(
                    || ctx.input(window::accepts_prediction),
                    |owner| {
                        owner
                            .upgrade()
                            .is_some_and(|window| window.accepts_native_back())
                    },
                ))
        {
            self.cancel_prediction(now);
        }
        let enabled = input && self.live > 1 && window::unobstructed(ctx);
        if !enabled {
            self.release(nav, now, false, 0.0);
        } else if ctx.current_pass_index() == 0 {
            // show() visits parents first. Leave a fresh press available to
            // the interactive page's descendants until its content returns.
            // During a drag no descendant can receive input.
            if defer_back && back == Some(true) && !self.driver.gesture_dragging() {
                self.swipe = None;
                pending = Some(now);
            } else if back.is_some() && ctx.input_mut(take_discrete_back) {
                if self.discrete_back(nav, now) && self.on_back.is_some() {
                    ctx.request_repaint();
                }
            } else if let Some(direction) = self.dismiss_direction()
                && (self.swipe.is_some() || self.driver.phase() != NavPhase::Gesture)
            {
                self.pointer(ctx, nav, target, now, direction);
            } else if self.swipe.is_some() {
                self.release(nav, now, false, 0.0);
            }
        }
        if self.driver.phase() != NavPhase::Gesture && ctx.style().animation_time <= 0.0 {
            self.driver = NavDriver::new(self.live.saturating_sub(1));
        }
        self.unload_finished_exits();
        // The click/drag shield alone cannot stop a parent ScrollArea or
        // a page reading wheel events directly. Block both representations
        // before painting, leaving a covering overlay's wheel untouched.
        if let Some(pos) = wheel
            && input
            && self.blocks_input()
            && target.contains(ctx, pos)
            && (enabled || window::unobstructed(ctx))
        {
            ctx.input_mut(|i| {
                i.raw_scroll_delta = Vec2::ZERO;
                i.smooth_scroll_delta = Vec2::ZERO;
                i.events.retain(|e| !matches!(e, Event::MouseWheel { .. }));
            });
        }
        if !matches!(self.driver.phase(), NavPhase::Idle | NavPhase::Gesture) {
            ctx.request_repaint();
        }
        if self.swipe.is_none() && ctx.is_being_dragged(self.id.with("back")) {
            ctx.stop_dragging();
        }
        pending
    }

    /// Dragging, springing back, or traversing intermediate pages in a
    /// multi-step change can leave no visible page ready to receive input.
    /// Also covers opt-in blocking while the top is at a fractional depth.
    pub fn blocks_input(&self) -> bool {
        self.blocks_in(self.window(false))
    }

    fn blocks_in(&self, window: Window) -> bool {
        self.live > 0
            && (self.driver.gesture_dragging()
                || !(window.start..window.end).contains(&(self.live - 1))
                || self
                    .effects
                    .should_block_input_at(window.depth - (self.live - 1) as f32))
    }

    /// Catch presses only while the display has no interactive page.
    pub fn shield(&self, ui: &mut Ui, bounds: Rect) {
        self.shield_in(ui, bounds, self.window(false));
    }

    fn shield_in(&self, ui: &mut Ui, bounds: Rect, window: Window) {
        if self.blocks_in(window) {
            ui.interact(
                bounds,
                self.id.with("shield"),
                Sense::click_and_drag() - Sense::focusable_noninteractive(),
            );
        }
    }

    /// Fill the remaining finite space. Each entry receives a stable identity.
    /// Editing the controller inside content starts a new transition next frame.
    /// Nested displays in the active page get first refusal on discrete Back.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        nav: &mut NavController<K>,
        background: Color32,
        mut content: impl FnMut(&mut Ui, &K, &mut NavController<K>),
    ) {
        self.show_impl(ui, nav, background, None, |ui, _, entry, nav| {
            content(ui, &entry.key, nav);
            None
        });
    }

    /// Like [Self::show], also passing this entry's transition scope.
    /// Pass the snapshot to descendants during this frame. The route and
    /// scope remain paired during an exit, even after the controller pops.
    /// Reading a scope does not require a custom graphics transition.
    pub fn show_scoped(
        &mut self,
        ui: &mut Ui,
        nav: &mut NavController<K>,
        background: Color32,
        mut content: impl FnMut(&mut Ui, &K, &mut NavController<K>, super::NavTransitionScope),
    ) {
        self.show_with_context(ui, nav, background, |ui, page, nav| {
            content(ui, page.route_key, nav, page.scope);
        });
    }

    /// Like [Self::show_scoped], grouping the retained key, transition scope
    /// and host coordinates in a single page context.
    pub fn show_with_context(
        &mut self,
        ui: &mut Ui,
        nav: &mut NavController<K>,
        background: Color32,
        mut content: impl FnMut(&mut Ui, super::NavTransitionContext<'_, K>, &mut NavController<K>),
    ) {
        self.show_impl(ui, nav, background, None, |ui, display, entry, nav| {
            content(ui, display.entry_context(entry), nav);
            None
        });
    }

    /// Like [Self::show], with component expansion. Return the captured
    /// [NavTransitionSource] from the page that just pushed a destination.
    /// [NavTransitionSource::capture_on_click] skips recording unrelated
    /// rows and can supply geometry alone after the source is covered.
    /// Capture that anchor again on redraw so a return can follow live layout.
    /// A missing source or translucent container falls back to the default slide.
    pub fn show_with_expansion(
        &mut self,
        ui: &mut Ui,
        nav: &mut NavController<K>,
        background: Color32,
        host: &mut NavExpansionHost<K>,
        mut content: impl FnMut(&mut Ui, &K, &mut NavController<K>) -> Option<NavTransitionSource>,
    ) {
        self.show_impl(ui, nav, background, Some(host), |ui, _, entry, nav| {
            content(ui, &entry.key, nav)
        });
    }

    /// Like [Self::show_with_expansion] with the same per-entry snapshot
    /// as [Self::show_scoped], including when no source could be bound.
    pub fn show_with_expansion_scoped(
        &mut self,
        ui: &mut Ui,
        nav: &mut NavController<K>,
        background: Color32,
        host: &mut NavExpansionHost<K>,
        mut content: impl FnMut(
            &mut Ui,
            &K,
            &mut NavController<K>,
            super::NavTransitionScope,
        ) -> Option<NavTransitionSource>,
    ) {
        self.show_with_expansion_context(ui, nav, background, host, |ui, page, nav| {
            content(ui, page.route_key, nav, page.scope)
        });
    }

    /// Like [Self::show_with_context], with [Self::show_with_expansion] source capture.
    pub fn show_with_expansion_context(
        &mut self,
        ui: &mut Ui,
        nav: &mut NavController<K>,
        background: Color32,
        host: &mut NavExpansionHost<K>,
        mut content: impl FnMut(
            &mut Ui,
            super::NavTransitionContext<'_, K>,
            &mut NavController<K>,
        ) -> Option<NavTransitionSource>,
    ) {
        self.show_impl(
            ui,
            nav,
            background,
            Some(host),
            |ui, display, entry, nav| content(ui, display.entry_context(entry), nav),
        );
    }

    fn show_impl(
        &mut self,
        ui: &mut Ui,
        nav: &mut NavController<K>,
        background: Color32,
        mut host: Option<&mut NavExpansionHost<K>>,
        mut content: impl FnMut(
            &mut Ui,
            &Self,
            &Entry<K>,
            &mut NavController<K>,
        ) -> Option<NavTransitionSource>,
    ) {
        let (bounds, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let pending = self.update_ui(ui, nav, bounds, ui.is_enabled(), true);
        let current = self.current_id();
        if let Some((entry, widget)) = self.focus_owner
            && (Some(entry) != current || !ui.is_enabled())
        {
            ui.memory_mut(|m| m.surrender_focus(widget));
            self.focus_owner = None;
        }
        let before = ui.memory(|m| m.focused());
        let window = self.window(true);
        let expansion = host
            .as_deref_mut()
            .and_then(|h| h.prepare(self, window, background));
        self.effects.paint_backdrop(ui, bounds);
        for at in window.start..window.end {
            let layer = self.layer_at(window, at, |id, preset| {
                host.as_deref().is_some_and(|h| {
                    h.is_bound(
                        id,
                        preset.background(self.effects.backdrop_color, background),
                    )
                })
            });
            // Multiple covered pages may reuse a trigger ID. Only the page
            // directly beneath the expanding one can answer its live request.
            if let Some((index, id)) = expansion
                && layer.index + 1 == index
                && let Some(host) = host.as_deref()
                && self.driver.phase() != NavPhase::Idle
            {
                host.request_live(ui.ctx(), id, 1. + window.depth - index as f32);
            }
            let draw = |ui: &mut Ui| content(ui, self, &self.entries[at], nav);
            let source = if expansion == Some((layer.index, layer.id))
                && let Some(host) = host.as_deref_mut()
            {
                host.show(&layer, self, ui, bounds, background, draw)
            } else if expansion.is_some_and(|(index, _)| layer.index + 1 == index) {
                // The bound transition owns both sides of this boundary.
                layer.show(ui, bounds, background, draw)
            } else {
                self.show_layer(
                    ui,
                    bounds,
                    background,
                    &layer,
                    host.as_deref().map(|h| h.filter),
                    draw,
                )
            };
            if let (Some(host), Some(source)) = (host.as_deref_mut(), source)
                && layer.interactive
                && nav.back_stack.len() > self.live
                && let Some(target) = nav.current()
            {
                host.remember(target, nav.back_stack.len(), source);
            }
        }
        self.shield_in(ui, bounds, window);
        let after = ui.memory(|m| m.focused());
        if after != before && ui.is_enabled() {
            self.focus_owner = current.zip(after);
        } else if self
            .focus_owner
            .is_some_and(|(_, widget)| Some(widget) != after)
        {
            self.focus_owner = None;
        }
        let changed = !self.matches_stack(nav);
        // A handler that already changed the stack has resolved this press.
        // Never apply a second pop to its replacement route.
        let handled = pending.is_some_and(|now| {
            // The page can open a popup or a pane dialog while drawing.
            // Give the new overlay first refusal before consuming the press.
            if !changed && !window::unobstructed(ui.ctx()) {
                return false;
            }
            ui.ctx().input_mut(take_discrete_back) && !changed && self.discrete_back(nav, now)
        });
        if changed || handled {
            ui.ctx().request_repaint();
        }
    }
}
