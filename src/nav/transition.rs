// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavTransitions.kt and NavDirectionalTransition.kt (Apache-2.0).

use super::{CrossActivityGesture, NavMotion, NavPhase, NavSwipeDirection};

/// One rendered entry. The same scope is used for its covered treatment,
/// including the dim curve requested by the entry directly above it.
#[derive(Clone, Copy, Debug)]
pub struct NavTransitionScope {
    pub id: egui::Id,
    pub index: usize,
    /// Animated top minus this index. Negative on entry, positive when covered.
    pub relative_depth: f32,
    pub removing: bool,
    /// Last logical stack edit. A predictive gesture only changes it on commit.
    pub change: super::NavChange,
    /// Backward visual direction, including an uncommitted gesture.
    pub pop: bool,
    pub phase: NavPhase,
    pub bounds: egui::Rect,
    pub pixels_per_point: f32,
    /// Live while dragging and frozen throughout commit and cancellation.
    pub gesture: Option<CrossActivityGesture>,
    /// Signed depth velocity in pages per second.
    pub velocity: f32,
    /// Finger velocity toward back at release, including tween commits.
    pub release_velocity: f32,
    /// Time on the current settle clock, zero during drag and at rest.
    pub elapsed_seconds: f32,
}

/// Fractions of the viewport dimensions. The horizontal offset follows
/// layout direction. Layout, paint, clipping and pointer hits move together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavTransform {
    pub translation: f32,
    pub translation_y: f32,
    pub opacity: f32,
}

impl Default for NavTransform {
    fn default() -> Self {
        Self {
            translation: 0.,
            translation_y: 0.,
            opacity: 1.,
        }
    }
}

/// Shared, statically registered callbacks. The entry's route selects its
/// descriptor during reconciliation. Only visible layers are sampled.
///
/// ```
/// use miuix::nav::{NavDisplay, NavGraphicsTransition, NavMotion,
///     NavSettleSpec, NavTransform, NavTransition};
/// use std::time::Duration;
///
/// static FADE: NavGraphicsTransition = NavGraphicsTransition {
///     motion: NavMotion {
///         programmatic: NavSettleSpec::linear(Duration::from_millis(160)),
///         ..NavMotion::DEFAULT
///     },
///     scrim: Some(|s| s.relative_depth.clamp(0., 1.).powi(2)),
///     ..NavGraphicsTransition::new(|s| NavTransform {
///         opacity: 1. + s.relative_depth.min(0.),
///         ..Default::default()
///     })
/// };
/// let mut display = NavDisplay::<u32>::new("demo");
/// display.entry_transition = Some(|key| (*key == 2).then(|| NavTransition::Custom(&FADE).into()));
/// ```
#[derive(Debug)]
pub struct NavGraphicsTransition {
    pub transform: fn(NavTransitionScope) -> NavTransform,
    /// The covered layer's scope yields a multiplier for the host dim amount.
    pub scrim: Option<fn(NavTransitionScope) -> f32>,
    pub motion: NavMotion,
    /// Maximum covered depth kept in the presentation window, at least one.
    pub opaque_depth: usize,
}

impl NavGraphicsTransition {
    pub const fn new(transform: fn(NavTransitionScope) -> NavTransform) -> Self {
        Self {
            transform,
            scrim: None,
            motion: NavMotion::DEFAULT,
            opaque_depth: 1,
        }
    }
}

/// Optional per-display override for a [NavTransition::Custom] descriptor.
/// Return `None` to use its ordinary scope callback. The descriptor belongs
/// to the boundary, while the context describes the layer being sampled.
/// Touch samples freeze on release. Use the live relative depth to bring
/// offsets and dimming back to their resting values on cancellation.
///
/// ```
/// use miuix::nav::{NavDisplay, NavGraphicsTransition, NavSwipeDirection,
///     NavTransform, NavTransition};
///
/// static SLIDE: NavGraphicsTransition = NavGraphicsTransition::new(|s| NavTransform {
///     translation: (-s.relative_depth).clamp(0., 1.),
///     ..Default::default()
/// });
/// let mut display = NavDisplay::<u32>::new("articles");
/// display.transition = Some(NavTransition::Custom(&SLIDE)
///     .with_swipe(NavSwipeDirection::LeftToRight));
/// display.transform_with_context = Some(|style, page| {
///     let drag = page.swipe?;
///     let height = page.window_to_local(page.scope.bounds.max)?.y;
///     if height <= 0. || page.scope.relative_depth > 0. {
///         return None;
///     }
///     let offset = (drag.touch_y - drag.initial_touch_y) / height;
///     Some(NavTransform {
///         translation_y: -page.scope.relative_depth * 0.15 * offset,
///         ..(style.transform)(page.scope)
///     })
/// });
/// display.scrim_with_context = Some(|_, covered| {
///     let depth = covered.scope.relative_depth.clamp(0., 1.);
///     Some(depth * (1. - covered.predictive?.progress * (1. - depth)))
/// });
/// ```
pub type NavGraphicsCallback<K, R> =
    fn(&'static NavGraphicsTransition, NavTransitionContext<'_, K>) -> Option<R>;

/// Route-bound expansion settings, shared like [NavGraphicsTransition].
/// The first opaque color wins: preset, display backdrop, page background,
/// then captured source. Without an opaque fill the display uses a slide.
/// The host's clip radius still controls the final moving outline.
///
/// ~~~
/// use miuix::nav::{NavExpansionPreset, NavMotion, NavTransition, NavTransitionSpec};
/// static TILE: NavExpansionPreset = NavExpansionPreset::new(
///     Some(egui::Color32::WHITE), 32., NavMotion::DEFAULT,
/// );
/// let route = NavTransitionSpec::new(NavTransition::ExpansionWith(&TILE));
/// assert!(route.needs_source());
/// ~~~
#[derive(Debug)]
pub struct NavExpansionPreset {
    container_color: Option<egui::Color32>,
    corner_radius: f32,
    motion: NavMotion,
}

impl NavExpansionPreset {
    /// Panics for negative or non-finite radii.
    pub const fn new(
        container_color: Option<egui::Color32>,
        corner_radius: f32,
        motion: NavMotion,
    ) -> Self {
        assert!(corner_radius.is_finite() && corner_radius >= 0.);
        Self {
            container_color,
            corner_radius,
            motion,
        }
    }

    pub(super) fn background(
        &self,
        backdrop: Option<egui::Color32>,
        page: egui::Color32,
    ) -> egui::Color32 {
        super::nav_expansion_container_color(self.container_color, backdrop).unwrap_or(page)
    }

    pub(super) fn options(&self, target_radius: f32) -> super::NavExpandOptions {
        super::NavExpandOptions {
            target_radius,
            corner_radius: self.corner_radius,
            ..Default::default()
        }
    }
}

/// Visual treatment of a destination and of the page it covers.
#[derive(Clone, Copy, Debug, Default)]
pub enum NavTransition {
    /// Slide from the trailing edge. The covered page parallaxes and fades.
    #[default]
    MiuixDefault,
    /// Slide up from the physical bottom. Leave the covered page stationary.
    Modal,
    /// Use the host's component expansion, or MiuixDefault without a bound
    /// source and an opaque container. See [super::NavDisplay::layers_with_expansion].
    Expansion,
    /// The same source binding and fallback rules as [Self::Expansion],
    /// with independent surface, corner and motion settings for this branch.
    ExpansionWith(&'static NavExpansionPreset),
    /// Identity transform. The depth driver still owns presentation lifetime.
    None,
    /// Compare policies by descriptor identity, never by callback address.
    Custom(&'static NavGraphicsTransition),
}

impl PartialEq for NavTransition {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Custom(a), Self::Custom(b)) => std::ptr::eq(*a, *b),
            (Self::ExpansionWith(a), Self::ExpansionWith(b)) => std::ptr::eq(*a, *b),
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}

impl Eq for NavTransition {}

impl NavTransition {
    pub(super) fn expansion_preset(self) -> Option<&'static NavExpansionPreset> {
        static DEFAULT: NavExpansionPreset = NavExpansionPreset::new(None, 28., NavMotion::DEFAULT);
        match self {
            Self::Expansion => Some(&DEFAULT),
            Self::ExpansionWith(preset) => Some(preset),
            _ => None,
        }
    }

    pub const fn opaque_depth(self) -> usize {
        match self {
            Self::Modal => 2,
            Self::Custom(spec) if spec.opaque_depth > 1 => spec.opaque_depth,
            _ => 1,
        }
    }

    /// Opt in to a physical dismiss direction independently of the visual axis.
    pub const fn with_swipe(self, direction: NavSwipeDirection) -> NavTransitionSpec {
        NavTransitionSpec::new(self).with_swipe(direction)
    }

    // (width fraction, height fraction, opacity). Only the horizontal
    // entering offset is mirrored and pixel-snapped at layout time.
    pub(super) fn transform(
        self,
        depth: f32,
        custom: impl FnOnce(&'static NavGraphicsTransition) -> NavTransform,
    ) -> (f32, f32, f32) {
        let entering = (-depth).clamp(0., 1.);
        let covered = depth.clamp(0., 1.);
        match self {
            Self::MiuixDefault if depth <= 0. => (entering, 0., 1.),
            Self::MiuixDefault => (-0.25 * covered, 0., 1. - 0.1 * covered),
            Self::Modal => (0., entering, 1.),
            Self::Expansion | Self::ExpansionWith(_) | Self::None => (0., 0., 1.),
            Self::Custom(spec) => {
                let transform = custom(spec);
                let offset = |v: f32| if v.is_finite() { v } else { 0. };
                (
                    offset(transform.translation),
                    offset(transform.translation_y),
                    if transform.opacity.is_finite() {
                        transform.opacity.clamp(0., 1.)
                    } else {
                        1.
                    },
                )
            }
        }
    }
}

/// Per-entry policy. Gestures use the predictive branch through release,
/// including cancellation. A pure stack pop uses the pop branch. Replacing
/// or reordering pages uses the forward branch.
///
/// ```
/// use miuix::nav::{NavDisplay, NavSwipeDirection, NavTransition, NavTransitionSpec};
/// let mut display = NavDisplay::<u32>::new("inbox");
/// display.transition = Some(NavTransitionSpec::default());
/// display.entry_transition = Some(|key| match key {
///     1 => Some(NavTransition::Modal.with_swipe(NavSwipeDirection::TopToBottom)),
///     2 => Some(NavTransition::None.into()),
///     _ => None, // inherit
/// });
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavTransitionSpec {
    pub push: NavTransition,
    pub pop: NavTransition,
    pub predictive_pop: NavTransition,
    /// None disables the pointer gesture. System back is independent.
    pub swipe_dismiss: Option<NavSwipeDirection>,
}

impl From<NavTransition> for NavTransitionSpec {
    fn from(transition: NavTransition) -> Self {
        Self::new(transition)
    }
}

impl NavTransitionSpec {
    pub const fn new(transition: NavTransition) -> Self {
        Self::directional(transition, transition, transition)
    }

    pub const fn directional(
        push: NavTransition,
        pop: NavTransition,
        predictive_pop: NavTransition,
    ) -> Self {
        Self {
            push,
            pop,
            predictive_pop,
            swipe_dismiss: None,
        }
    }

    #[must_use]
    pub const fn with_swipe(mut self, direction: NavSwipeDirection) -> Self {
        self.swipe_dismiss = Some(direction);
        self
    }

    /// Keep the deepest window any branch can require, including a branch
    /// which could take over a programmatic animation midway through.
    pub fn opaque_depth(self) -> usize {
        self.push
            .opaque_depth()
            .max(self.pop.opaque_depth())
            .max(self.predictive_pop.opaque_depth())
    }

    pub fn needs_source(self) -> bool {
        [self.push, self.pop, self.predictive_pop]
            .into_iter()
            .any(|b| b.expansion_preset().is_some())
    }

    // NavDirectionalTransition takes its full-step motion from pop, even
    // for a push. Both release curves come from the predictive branch.
    pub(super) fn custom_motion(self, cross_activity: bool) -> Option<NavMotion> {
        let motion = |branch| match branch {
            NavTransition::Custom(spec) => Some(spec.motion),
            NavTransition::ExpansionWith(preset) => Some(preset.motion),
            _ => None,
        };
        let programmatic = motion(self.pop);
        let predictive = motion(self.predictive_pop);
        if programmatic.is_none() && predictive.is_none() {
            return None;
        }
        let fallback = NavMotion::preset(cross_activity);
        Some(NavMotion {
            programmatic: programmatic.unwrap_or(fallback).programmatic,
            ..predictive.unwrap_or(fallback)
        })
    }

    pub(super) fn resolve(self, phase: NavPhase, popping: bool) -> NavTransition {
        match phase {
            NavPhase::Gesture | NavPhase::Commit | NavPhase::Cancel => self.predictive_pop,
            _ if popping => self.pop,
            _ => self.push,
        }
    }
}

/// The current page in its host's coordinate system. The key is borrowed
/// from the retained entry, including while it exits the logical stack.
/// See [super::NavDisplay::show_with_context] and [super::NavDisplay::transition_context].
#[derive(Debug)]
pub struct NavTransitionContext<'a, K> {
    pub scope: NavTransitionScope,
    pub route_key: &'a K,
    /// Local pointer samples in host points.
    pub swipe: Option<super::NavSwipeGesture>,
    /// Absolute predictive-back coordinates in the source window's physical
    /// pixels. Displacement-only sessions expose only `scope.gesture`.
    pub predictive: Option<super::NavBackGesture>,
    /// Horizontal reading order, independently of the physical swipe policy.
    pub layout_direction: egui::Direction,
    pub(super) host_scale: f32,
}

impl<K> NavTransitionContext<'_, K> {
    /// Top left of the whole host in window points, before moving this page.
    pub fn layout_position_in_window(&self) -> egui::Pos2 {
        self.scope.bounds.min
    }

    /// Convert an egui window position to points relative to the host origin.
    /// This undoes ancestor scale and translation, without mirroring for RTL
    /// or clipping offscreen anchors. Invalid or singular transforms return None.
    pub fn window_to_local(&self, position: egui::Pos2) -> Option<egui::Pos2> {
        let local = window_to_host(self.scope.bounds, self.host_scale)? * position;
        local.is_finite().then_some(local)
    }
}

// Host coordinates start at the full, unshifted page, not its visible clip.
pub(super) fn window_to_host(bounds: egui::Rect, scale: f32) -> Option<egui::emath::TSTransform> {
    if scale <= 0. || !scale.is_finite() || !bounds.is_finite() {
        return None;
    }
    let local = egui::emath::TSTransform::new(bounds.min.to_vec2(), scale).inverse();
    (local.scaling.is_finite() && local.translation.is_finite()).then_some(local)
}
