// SPDX-License-Identifier: GPL-3.0-only

//! Advance only on actual presentations and native Destroyed events.

use super::{COLORS, MAIN};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Single,
    Pair,
    ClosingColors,
    AfterColors,
    ClosingMain,
    Complete,
}

pub(super) struct Smoke {
    phase: Phase,
    pub deadline: Instant,
}

impl Smoke {
    pub fn new(pair: bool) -> Self {
        Self {
            phase: if pair { Phase::Pair } else { Phase::Single },
            deadline: Instant::now() + Duration::from_secs(60),
        }
    }

    /// A view that finishes first must not present again while its peer catches up.
    pub fn target(&self) -> u64 {
        match self.phase {
            Phase::Single | Phase::Pair => 3,
            Phase::AfterColors => 4,
            _ => 0,
        }
    }

    /// Which window should be closed at this checkpoint, if any?
    pub fn after_present(&mut self, frames: [u64; 2]) -> Option<usize> {
        match (self.phase, frames) {
            (Phase::Pair, [3, 3]) => {
                self.phase = Phase::ClosingColors;
                Some(COLORS)
            }
            (Phase::Single, [3, 0]) | (Phase::AfterColors, [4, 0]) => {
                self.phase = Phase::ClosingMain;
                Some(MAIN)
            }
            _ => None,
        }
    }

    pub fn destroyed(&mut self, slot: usize) {
        self.phase = match (self.phase, slot) {
            (Phase::ClosingColors, COLORS) => Phase::AfterColors,
            (Phase::ClosingMain, MAIN) => Phase::Complete,
            // An unexpected destruction cannot lead to a successful test.
            _ => {
                self.deadline = Instant::now();
                return;
            }
        };
    }

    pub fn complete(&self) -> bool {
        self.phase == Phase::Complete
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_for_both_surfaces_then_require_a_present_after_child_destruction() {
        let mut test = Smoke::new(true);
        assert_eq!(test.target(), 3);
        assert_eq!(test.after_present([3, 2]), None);
        assert_eq!(test.after_present([3, 3]), Some(COLORS));
        assert_eq!(test.target(), 0);
        assert_eq!(test.after_present([3, 3]), None);
        test.destroyed(COLORS);
        assert_eq!(test.target(), 4);
        assert_eq!(test.after_present([3, 0]), None);
        assert_eq!(test.after_present([4, 0]), Some(MAIN));
        assert!(!test.complete());
        test.destroyed(MAIN);
        assert!(test.complete());
    }

    #[test]
    fn single_window_keeps_the_three_frame_contract() {
        let mut test = Smoke::new(false);
        assert_eq!(test.after_present([2, 0]), None);
        assert_eq!(test.after_present([3, 0]), Some(MAIN));
        test.destroyed(MAIN);
        assert!(test.complete());
    }
}
