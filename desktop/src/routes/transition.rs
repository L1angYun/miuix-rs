// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Shared rendering of AppNavHost's component and settings destinations.

use super::*;
use miuix::nav::{CrossActivitySample, NavDriver};

pub(crate) struct Transition<'a> {
    pub(crate) screen: egui::Rect,
    pub(crate) palette: Palette,
    pub(crate) upper_id: Option<Id>,
    pub(crate) expansion: Option<&'a NavTransitionSource>,
    pub(crate) cross: Option<CrossActivitySample>,
    pub(crate) driver: &'a NavDriver,
    pub(crate) dim: bool,
    pub(crate) corner_clip: bool,
    pub(crate) squircle: bool,
}

impl Transition<'_> {
    pub(crate) fn show<K>(
        &self,
        host: &mut Ui,
        lifecycle: &mut NavLifecycle,
        mut layer: NavLayer<'_, K>,
        content: impl FnOnce(&mut Ui, &NavLayer<'_, K>),
    ) {
        let screen = self.screen;
        let p = self.palette;
        let depth = self.driver.depth();
        let is_upper = Some(layer.id) == self.upper_id;
        if !self.dim {
            layer.scrim = 0.;
        }
        if let Some(source) = self.expansion.filter(|_| is_upper) {
            let live = source.live(host.ctx());
            let returning = nav_is_returning(layer.removing, self.driver.phase(), false);
            if let Some(frame) = source.frame(
                lifecycle,
                layer.id,
                screen,
                1. + depth - layer.index as f32,
                returning,
                live.as_ref(),
            ) {
                if !frame.source_in_place()
                    && let Some(active) = &live
                {
                    active.hide(host.ctx());
                }
                let effect = NavExpansion {
                    source: live.as_ref().unwrap_or(source),
                    frame,
                    squircle: self.squircle,
                    filter: crate::gpu::nav_filter,
                };
                effect.show(&layer, host, p.page_surface, |ui| content(ui, &layer));
            }
        } else if let Some(sample) = self.cross {
            let frame = sample.frame_at_depth(depth - layer.index as f32, layer.removing);
            if is_upper && self.dim {
                let amount = if p.dark { 0.8 } else { 0.2 };
                let alpha = sample.frame_at_depth(depth.fract(), false).scrim * amount;
                host.painter().rect_filled(
                    screen,
                    0.,
                    egui::Color32::from_black_alpha((alpha * 255.).round() as u8),
                );
            }
            layer.translation = 0.;
            layer.opacity = 1.;
            layer.scrim = 0.;
            let start = host.painter().add(egui::Shape::Noop);
            layer.show(host, screen, p.page_surface, |ui| content(ui, &layer));
            let transform = frame.transform(screen);
            nav_transform_group(host.painter(), start, transform);
            let radius = if self.corner_clip && is_upper {
                32. * frame.scale
            } else {
                0.
            };
            let outline =
                NavSourceShape::Corners([radius; 4]).outline(transform * screen, self.squircle);
            crate::gpu::nav_filter(host.painter(), start, &outline, frame.opacity);
        } else {
            if self.expansion.is_some() {
                layer.translation = 0.;
                layer.opacity = 1.;
            }
            layer.show(host, screen, p.page_surface, |ui| content(ui, &layer));
        }
    }
}
