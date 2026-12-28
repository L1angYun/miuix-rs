// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavTransitions.kt and NavDirectionalTransition.kt (Apache-2.0).

use super::{NavPhase, NavSwipeDirection};

/// Visual treatment of a destination and of the page it covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavTransition {
    /// Slide from the trailing edge. The covered page parallaxes and fades.
    #[default]
    MiuixDefault,
    /// Slide up from the physical bottom. Leave the covered page stationary.
    Modal,
    /// Use the host's component expansion, or MiuixDefault without a bound
    /// source and an opaque container. See [super::NavDisplay::layers_with_expansion].
    Expansion,
    /// Identity transform. The depth driver still owns presentation lifetime.
    None,
}

impl NavTransition {
    pub const fn opaque_depth(self) -> usize {
        match self {
            Self::Modal => 2,
            _ => 1,
        }
    }

    /// Opt in to a physical dismiss direction independently of the visual axis.
    pub const fn with_swipe(self, direction: NavSwipeDirection) -> NavTransitionSpec {
        NavTransitionSpec::new(self).with_swipe(direction)
    }

    // (width fraction, height fraction, opacity). Only the horizontal
    // entering offset is mirrored and pixel-snapped at layout time.
    pub(super) fn transform(self, depth: f32) -> (f32, f32, f32) {
        let entering = (-depth).clamp(0., 1.);
        let covered = depth.clamp(0., 1.);
        match self {
            Self::MiuixDefault if depth <= 0. => (entering, 0., 1.),
            Self::MiuixDefault => (-0.25 * covered, 0., 1. - 0.1 * covered),
            Self::Modal => (0., entering, 1.),
            Self::Expansion | Self::None => (0., 0., 1.),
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
        [self.push, self.pop, self.predictive_pop].contains(&NavTransition::Expansion)
    }

    pub(super) fn resolve(self, phase: NavPhase, popping: bool) -> NavTransition {
        match phase {
            NavPhase::Gesture | NavPhase::Commit | NavPhase::Cancel => self.predictive_pop,
            _ if popping => self.pop,
            _ => self.push,
        }
    }
}
