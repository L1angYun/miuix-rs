// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// BottomSheetContentLayout.kt, GlassHeaderContext.kt and GlassMotion.kt (Apache-2.0).

use egui::{TextureId, Ui, UiStackInfo};

const MATERIAL: &str = "miuix.glass.header.material";

#[derive(Clone, Copy)]
pub(crate) struct HeaderMaterial {
    pub(crate) alpha: f32,
    pub(crate) backdrop: Option<TextureId>,
}

pub(crate) fn material_info(alpha: f32, backdrop: Option<TextureId>) -> UiStackInfo {
    UiStackInfo::default().with_tag_value(MATERIAL, HeaderMaterial { alpha, backdrop })
}

pub(crate) fn header_material(ui: &Ui) -> Option<HeaderMaterial> {
    ui.stack()
        .iter()
        .find_map(|s| s.tags().get_downcast::<HeaderMaterial>(MATERIAL).copied())
}

// All three animations belong to the current sheet session. A reversed
// dismissal keeps them, a completed dismissal drops them with the sheet.
#[derive(Clone, Copy, Default)]
pub(super) struct HeaderMotion {
    press: Tween,
    mask: Tween,
    material: Tween,
}

impl HeaderMotion {
    pub(super) fn press(&mut self, ui: &Ui, held: bool) -> f32 {
        self.press.update(
            ui,
            held,
            if held { 0.10 } else { 0.15 },
            crate::easing::fast_out_slow_in,
        )
    }

    pub(super) fn reset_overlay(&mut self) {
        // Switching to a stacked header disposes the floating transition.
        // A handle press can continue across the switch.
        self.mask = Tween::default();
        self.material = Tween::default();
    }

    pub(super) fn overlay(&mut self, ui: &Ui, scrolled: bool) -> (f32, f32) {
        // GlassMotion.headerBandFade and topBarButtonFloat are independent
        // linear tweens. Only the button surfaces fade, never the title or ink.
        let mask = self.mask.update(ui, scrolled, 0.10, |t| t);
        let alpha = self.material.update(ui, scrolled, 0.35, |t| t);
        (mask, alpha)
    }
}

#[derive(Clone, Copy, Default)]
struct Tween {
    start: f64,
    from: f32,
    target: f32,
    duration: f32,
}

impl Tween {
    fn update(&mut self, ui: &Ui, active: bool, duration: f32, ease: fn(f32) -> f32) -> f32 {
        let goal = if active { 1. } else { 0. };
        if self.from == goal && self.target == goal {
            return goal;
        }
        if ui.style().animation_time <= 0. {
            self.from = goal;
            self.target = goal;
            return goal;
        }
        let now = ui.input(|i| i.time);
        let value = if self.from == self.target {
            self.target
        } else {
            let t = ((now - self.start) as f32 / self.duration).clamp(0., 1.);
            egui::lerp(self.from..=self.target, ease(t))
        };
        if goal != self.target {
            self.start = now;
            self.from = value;
            self.target = goal;
            self.duration = duration;
        }
        if value == self.target {
            self.from = self.target;
        } else {
            ui.ctx().request_repaint();
        }
        value
    }
}
