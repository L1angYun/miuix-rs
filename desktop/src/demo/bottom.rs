// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! AppContent.kt's nested bottom navigation visibility transitions.

use super::{ICONS, LABELS, Reveal, Settings, destinations};
use egui::{Align, Layout, Rect, Sense, Shape, Ui, UiBuilder, emath::GuiRounding, pos2, vec2};
use miuix::{
    Badge, FloatingNavigationBar, GlassNavigationBar, NavigationBar, NavigationBarDisplayMode,
};

#[derive(Default)]
pub(super) struct State {
    outer: Option<Reveal>,
    dock: Option<Reveal>,
    owner: Option<(bool, bool, bool)>,
    generation: u64,
}

#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Bottom {
    pub(super) height: f32,
    parent_height: f32,
    dock_height: f32,
    dock_reveal: f32,
    float_height: f32,
    gap: f32,
    safe: f32,
    opacity: f32,
    dock_opacity: f32,
    generation: u64,
    mode: NavigationBarDisplayMode,
    floating: bool,
    glass: bool,
    enabled: bool,
}

fn glass(page: &mut usize) -> GlassNavigationBar<'_> {
    GlassNavigationBar::new(page, &LABELS)
        .horizontal_margin(24.)
        .icon_painter(|p, i, r, c, _| ICONS[i].paint_vector(p, r, c))
        .default_window_insets_padding(false)
}

impl State {
    pub(super) fn clear(&mut self) {
        self.outer = None;
        self.dock = None;
        self.owner = None;
    }

    pub(super) fn measure(
        &mut self,
        ui: &Ui,
        s: &Settings,
        page: usize,
        wide: bool,
        safe: f32,
    ) -> Bottom {
        // Switching scaffolds disposes both visibility scopes.
        if wide || s.sub != 0 {
            self.clear();
            return Bottom::default();
        }
        self.measure_main(ui, s, page, safe)
    }

    // A Main entry exposed by a gesture is still a full compact scaffold,
    // even when Settings::sub names the destination above it.
    pub(super) fn measure_main(
        &mut self,
        ui: &Ui,
        s: &Settings,
        mut page: usize,
        safe: f32,
    ) -> Bottom {
        let owner = (s.nav, s.floating, s.floating && s.glass);
        if self.owner != Some(owner) {
            self.owner = Some(owner);
            self.generation = self.generation.wrapping_add(1);
        }
        let opacity = Reveal::sample(&mut self.outer, ui, s.nav);
        if opacity <= 0. && !s.nav {
            self.dock = None;
            return Bottom::default();
        }
        let dock_opacity = Reveal::sample(&mut self.dock, ui, !s.floating);
        let mode = match s.nav_mode {
            1 => NavigationBarDisplayMode::IconOnly,
            2 => NavigationBarDisplayMode::IconWithSelectedLabel,
            _ => NavigationBarDisplayMode::IconAndText,
        };
        let dock_height = if dock_opacity > 0. {
            NavigationBar::new(&mut page, &LABELS)
                .symbols(&ICONS)
                .mode(mode)
                .bottom_inset(safe)
                .height(ui)
        } else {
            0.
        };
        // NavigationBarInsets.kt rounds the gap before bottom alignment.
        // At 1.5x, rounding the glass body's top first leaves 31 px instead
        // of 32. Keep the compact preview's existing logical measurements.
        let gap = if s.glass {
            miuix::typography::platform_dp(ui, safe.max(21.))
        } else {
            safe.max(21.).round_to_pixels(ui.pixels_per_point())
        };
        let float_height = if !s.floating {
            0.
        } else if s.glass {
            glass(&mut page).height(ui) + gap
        } else {
            FloatingNavigationBar::new(&mut page, &LABELS)
                .symbols(&ICONS)
                .default_window_insets_padding(false)
                .height(ui)
                + gap
        };
        let reveal = |full: f32, fraction: f32| {
            if fraction == 1. {
                full
            } else {
                (full * fraction)
                    .round_to_pixels(ui.pixels_per_point())
                    .min(full)
            }
        };
        let dock_reveal = reveal(dock_height, dock_opacity);
        // AnimatedVisibility overlaps children and reports their largest
        // extent, including the floating safe gap.
        let parent_height = float_height.max(dock_reveal);
        let height = reveal(parent_height, opacity);
        Bottom {
            height,
            parent_height,
            dock_height,
            dock_reveal,
            float_height,
            gap,
            safe,
            opacity,
            dock_opacity,
            generation: self.generation,
            mode,
            floating: s.floating,
            glass: s.glass,
            enabled: s.nav,
        }
    }
}

impl Bottom {
    pub(super) fn clearance(self, safe: f32) -> f32 {
        if self.height > 0. { self.height } else { safe }
    }

    pub(super) fn show(
        self,
        ui: &mut Ui,
        page: &mut usize,
        s: &Settings,
        glass_texture: egui::TextureId,
    ) {
        if self.height <= 0. {
            return;
        }
        let bounds = ui.max_rect();
        let origin = pos2(bounds.left(), bounds.bottom() - self.parent_height);
        let rect = |h| Rect::from_min_size(origin, vec2(bounds.width(), h));
        let mut layer = ui.new_child(
            UiBuilder::new()
                .id_salt("navigation")
                .max_rect(rect(self.parent_height)),
        );
        // The outer transition reveals the bottom edge first. The child
        // transition reveals a full-size dock from its top, without ever
        // squeezing the row or scaling the symbols.
        let cap = (self.opacity < 1.).then(|| {
            layer.shrink_clip_rect(Rect::from_min_max(
                pos2(bounds.left(), bounds.bottom() - self.height),
                bounds.max,
            ));
            layer.painter().add(Shape::Noop)
        });
        // A centered vertical egui layout discards the parent's RTL flag.
        // These children fill the width and position the bar internally.
        let align = if ui.layout().prefer_right_to_left() {
            Align::Max
        } else {
            Align::Center
        };
        let child = |bounds| {
            UiBuilder::new()
                .layout(Layout::bottom_up(align))
                .max_rect(bounds)
        };
        if self.dock_reveal > 0. {
            // A dock still in AnimatedVisibility owns its 300 ms label
            // and icon tweens. Disabling the row below cancels its press
            // without also restarting those animations.
            let mut nav = layer.new_child(child(rect(self.dock_height)).id_salt("dock"));
            let slot = (self.dock_opacity < 1.).then(|| {
                nav.shrink_clip_rect(rect(self.dock_reveal));
                nav.painter().add(Shape::Noop)
            });
            let area = nav.clip_rect().intersect(rect(self.dock_height));
            if area.is_positive() {
                // Match the clickable Box around the dock. A release on
                // the safe inset must never activate the page underneath.
                nav.interact(area, nav.id().with("shield"), Sense::CLICK);
                if self.floating || !self.enabled {
                    nav.disable();
                    nav.set_opacity(ui.opacity());
                }
                let mut bar = NavigationBar::new(page, &LABELS)
                    .squircle_enabled(s.squircle)
                    .mode(self.mode)
                    .bottom_inset(self.safe);
                if s.blur {
                    bar = bar.material_texture(crate::gpu::NAV_DOCKED);
                }
                nav.add(destinations(bar, s.badges));
                if let Some(slot) = slot {
                    crate::gpu::popup_filter(nav.painter(), slot, area, self.dock_opacity, 0.);
                }
            }
        }
        if self.floating {
            // Reserve the preceding child slot after the dock finishes
            // shrinking. A floating press can straddle its last frame.
            if self.dock_reveal <= 0. {
                layer.skip_ahead_auto_ids(1);
            }
            let mut nav = layer.new_child(
                child(rect(self.float_height - self.gap)).id_salt(("floating", self.generation)),
            );
            if !self.enabled {
                nav.disable();
                nav.set_opacity(ui.opacity());
            }
            if self.glass {
                let mut bar = glass(page).squircle_enabled(s.squircle);
                if s.badges {
                    bar = bar.badge(1, Badge::new("8")).badge(3, Badge::dot());
                }
                if s.blur {
                    bar = bar.backdrop_texture(glass_texture);
                }
                nav.add(bar);
            } else {
                let align = match s.floating_position {
                    1 => Align::Min,
                    2 => Align::Max,
                    _ => Align::Center,
                };
                let mut bar = FloatingNavigationBar::new(page, &LABELS)
                    .squircle_enabled(s.squircle)
                    .horizontal_alignment(align)
                    .default_window_insets_padding(false);
                if s.blur {
                    bar = bar.material_texture(crate::gpu::NAV_FLOATING);
                }
                nav.add(destinations(bar, s.badges));
            }
        }
        if let Some(cap) = cap {
            crate::gpu::popup_filter(
                layer.painter(),
                cap,
                rect(self.parent_height),
                self.opacity,
                0.,
            );
        }
    }
}

#[cfg(test)]
mod tests;
