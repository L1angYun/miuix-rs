// SPDX-License-Identifier: GPL-3.0-only

//! Advance only on actual presentations and native Destroyed events.

use super::{COLORS, MAIN};
use std::time::{Duration, Instant};

/// Check native client geometry before the first popup frame is acquired.
pub(super) fn check_popup(
    owner: &tauri::Window,
    popup: &tauri::Window,
    size: [u32; 2],
    scale: f32,
) -> crate::Result<()> {
    let actual: [u32; 2] = popup.inner_size()?.into();
    let dpi = popup.scale_factor()? as f32;
    if popup.is_visible()? || actual != size || dpi != scale {
        return Err(format!(
            "Expected hidden popup at {size:?} scale {scale}, got {actual:?} scale {dpi}"
        )
        .into());
    }
    if cfg!(windows) && popup.inner_position()? != owner.inner_position()? {
        return Err("Hidden popup and owner have different client origins".into());
    }
    Ok(())
}

/// Probe the actual window request marker between the first two owner
/// presentations. No animation, so the next Escape immediately returns to
/// the owner and the test does not depend on how quickly the GPU runs.
pub(super) fn popup(ctx: &egui::Context, open: &mut bool) {
    let saved = ctx.style();
    ctx.style_mut(|style| style.animation_time = 0.);
    let id = egui::Id::new("miuix-native-popup-smoke");
    let ui = egui::Ui::new(ctx.clone(), id, egui::UiBuilder::new());
    let anchor = ui.interact(
        egui::Rect::from_min_size(egui::pos2(24., 72.), egui::vec2(220., 40.)),
        id.with("anchor"),
        egui::Sense::click(),
    );
    let _ = miuix::ListPopup::new(&anchor)
        .open(open)
        .window(true)
        .show(|ui| {
            ui.label("Native popup");
        });
    ctx.set_style(saved);
}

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
    fn popup_request_is_consumed_once_and_native_close_releases_escape() {
        let ctx = egui::Context::default();
        let mut open = true;
        let _ = ctx.run(Default::default(), |ctx| popup(ctx, &mut open));
        assert!(open && miuix::take_window_popup(&ctx));
        assert!(!miuix::take_window_popup(&ctx));
        let mut input = egui::RawInput::default();
        super::super::dialog::send_escape(&mut input);
        let _ = ctx.run(input, |ctx| popup(ctx, &mut open));
        assert!(!open && !miuix::take_window_popup(&ctx));
        assert!(!ctx.input(|i| i.key_down(egui::Key::Escape)));
    }

    #[test]
    fn only_the_last_layout_pass_selects_the_popup_surface() {
        for requested_pass in [0, 1] {
            let ctx = egui::Context::default();
            let initial = ctx.cumulative_pass_nr();
            let mut open = true;
            let _ = ctx.run(Default::default(), |ctx| {
                let pass = ctx.cumulative_pass_nr() - initial;
                if pass == requested_pass {
                    popup(ctx, &mut open);
                }
                if pass == 0 {
                    ctx.request_discard("remeasure desktop popup");
                }
            });
            assert_eq!(ctx.cumulative_pass_nr() - initial, 2);
            assert_eq!(miuix::take_window_popup(&ctx), requested_pass == 1);
            assert!(!miuix::take_window_popup(&ctx));
        }
    }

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
