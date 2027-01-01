// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// SettingsPage.kt and AboutPage.kt use the same AppNavHost transitions as the catalog.

use super::Settings;
use crate::routes::Transition;
use egui::{Id, Response, Sense, Ui};
use miuix::{
    NavController, Palette,
    nav::{NavDisplay, NavLifecycle, NavSourceShape, NavSwipeDirection, NavTransitionSource},
};
use std::collections::HashMap;

pub(super) fn link(
    ui: &mut Ui,
    style: usize,
    target: usize,
    pending: &mut Option<NavTransitionSource>,
    content: impl FnOnce(&mut Ui) -> Response,
) -> bool {
    let (hit, origin) = if style == 2 {
        // About occupies an entire card. Theme and Licenses are bottom rows.
        let corners = if target == 2 {
            [16.; 4]
        } else {
            [0., 0., 16., 16.]
        };
        let (hit, source) = NavTransitionSource::capture(
            ui,
            NavSourceShape::Corners(corners),
            Palette::of(ui).surface_container,
            content,
        );
        (hit, Some(source))
    } else {
        (content(ui), None)
    };
    if hit.clicked() {
        *pending = origin;
        true
    } else {
        false
    }
}

impl Settings {
    pub(super) fn destination(
        &mut self,
        ui: &mut Ui,
        target: usize,
        content: impl FnOnce(&mut Ui) -> Response,
    ) {
        if link(
            ui,
            self.transition_style,
            target,
            &mut self.pending,
            content,
        ) {
            self.sub = target;
        }
    }
}

/// The shell owns system Back and the selected settings page. Keep the visible
/// entries alive through a drag and its settle, including About below Licenses.
pub(crate) struct SettingsNavigation {
    nav: NavController<usize>,
    display: NavDisplay<usize>,
    anchors: HashMap<Id, NavTransitionSource>,
    lifecycle: NavLifecycle,
}

impl Default for SettingsNavigation {
    fn default() -> Self {
        let mut display = NavDisplay::new("settings-routes");
        display.system_back_enabled = false;
        Self {
            nav: NavController::new(0),
            display,
            anchors: HashMap::new(),
            lifecycle: NavLifecycle::default(),
        }
    }
}

impl SettingsNavigation {
    pub(crate) fn covers_main(&self) -> bool {
        self.display.layers().any(|layer| *layer.key != 0)
    }

    pub(crate) fn leave_from_glass_sidebar(
        &mut self,
        ctx: &egui::Context,
        bounds: egui::Rect,
        settings: &mut Settings,
    ) {
        if settings.sub == 0 && self.nav.current() == Some(&0) {
            return;
        }
        settings.sub = 0;
        settings.pending = None;
        settings.scale_input = None;
        settings.license = false;
        crate::routes::switch_glass_destination(
            ctx,
            bounds,
            &mut self.nav,
            &mut self.display,
            None,
        );
        self.retain_presented_pages(settings);
    }

    fn retain_presented_pages(&mut self, settings: &mut Settings) {
        // Theme Settings can switch styles while it is itself on the stack.
        // A captured row must not override the newly selected return motion.
        self.anchors
            .retain(|id, _| settings.transition_style == 2 && self.display.contains(*id));
        self.lifecycle.retain(|id| self.display.contains(id));
        if !self.display.layers().any(|layer| *layer.key == 2) {
            if settings.sub == 3 {
                settings.about_state.pause();
            } else if settings.sub < 2 {
                settings.about_state = Default::default();
            }
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        settings: &mut Settings,
        active: bool,
        mut paint: impl FnMut(&mut Ui, &mut Settings, usize, bool),
    ) {
        let screen = ui.max_rect();
        let ctx = ui.ctx();
        let previous = self.display.current_id();
        if self.nav.current() != Some(&settings.sub) {
            self.nav.back_stack.truncate(1);
            if settings.sub == 3 {
                self.nav.push(2);
            }
            if settings.sub != 0 {
                self.nav.push(settings.sub);
            }
        }
        self.display.swipe_enabled = settings.swipe_back;
        self.display.swipe_direction = if ui.layout().prefer_right_to_left() {
            NavSwipeDirection::RightToLeft
        } else {
            NavSwipeDirection::LeftToRight
        };
        self.display.cross_activity = settings.transition_style == 1;
        let input = active
            && ui.is_enabled()
            && !settings.license
            && !settings.about_state.sheet
            && settings.scale_input.is_none();
        self.display
            .update(ctx, &mut self.nav, screen.intersect(ui.clip_rect()), input);
        if self.nav.current() != Some(&settings.sub) {
            settings.back();
            ctx.request_repaint();
        }
        let current = self.display.current_id();
        if active && (self.display.blocks_input() || (previous.is_some() && previous != current)) {
            ctx.memory_mut(|memory| {
                if let Some(id) = memory.focused() {
                    memory.surrender_focus(id);
                }
            });
        }
        self.retain_presented_pages(settings);
        if let Some(source) = settings.pending.take()
            && settings.transition_style == 2
            && let Some(target) = current
            && previous != Some(target)
        {
            self.anchors.insert(target, source);
        }
        let upper_id = self.display.layers().nth(1).map(|layer| layer.id);
        let expansion = upper_id.and_then(|id| self.anchors.get(&id));
        if let Some(source) = expansion {
            source.request_live(ctx);
        }
        let cross = (self.display.cross_activity && expansion.is_none() && upper_id.is_some())
            .then(|| self.display.cross_activity_sample(ctx, screen));
        let transition = Transition {
            screen,
            palette: Palette::of(ui),
            upper_id,
            expansion,
            cross,
            driver: self.display.driver(),
            dim: settings.dim,
            corner_clip: settings.corner_clip,
            squircle: settings.squircle,
        };
        let shield = settings.block_input && self.display.driver().depth().fract() != 0.;
        for mut layer in self.display.layers() {
            layer.interactive &= !shield;
            transition.show(ui, &mut self.lifecycle, layer, |ui, layer| {
                paint(ui, settings, *layer.key, upper_id.is_some());
            });
        }
        if shield {
            ui.interact(
                screen,
                ui.id().with("settings-shield"),
                Sense::click_and_drag(),
            );
        } else {
            self.display.shield(ui, screen);
        }
    }
}
