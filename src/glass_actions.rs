// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 GlassActionBar.kt and GlassFloatingToolbar.kt.

//! A stateless row of glass actions and a content-sized glass toolbar.
//!
//! ```
//! use miuix::{GlassActionBar, GlassFloatingToolbar, Symbol};
//! fn actions(ui: &mut egui::Ui) {
//!     let action = GlassActionBar::new(&["Share", "More"])
//!         .icons(&[Symbol::Share, Symbol::More]).show(ui);
//!     if action.inner == Some(0) { ui.label("Share"); }
//!     GlassFloatingToolbar::new().show(ui, |ui| {
//!         ui.horizontal(|ui| { ui.label("Options"); });
//!     });
//! }
//! ```

use crate::{GlassNavigationBar, GlassSurface, Symbol};
use egui::{Frame, InnerResponse, Margin, Sense, TextureId, Ui};

/// Each item is a button. It has no selected state and sliding from one
/// pressed button onto another cannot trigger the second action.
pub struct GlassActionBar<'a> {
    labels: &'a [&'a str],
    icons: &'a [Symbol],
    texture: Option<TextureId>,
    padding: bool,
    alpha: f32,
    scale: f32,
    margin: f32,
}

impl<'a> GlassActionBar<'a> {
    pub fn new(labels: &'a [&'a str]) -> Self {
        Self {
            labels,
            icons: &[],
            texture: None,
            padding: true,
            alpha: 1.,
            scale: 1.,
            margin: 24.,
        }
    }

    pub fn icons(mut self, icons: &'a [Symbol]) -> Self {
        self.icons = icons;
        self
    }
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.texture = Some(texture);
        self
    }
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.padding = enabled;
        self
    }
    pub fn horizontal_margin(mut self, points: f32) -> Self {
        self.margin = points;
        self
    }
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }
    pub fn font_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Returns the index that was activated during this frame.
    pub fn show(self, ui: &mut Ui) -> InnerResponse<Option<usize>> {
        let mut placeholder = 0;
        let mut bar = GlassNavigationBar::new(&mut placeholder, self.labels)
            .default_window_insets_padding(self.padding)
            .surface_alpha(self.alpha)
            .font_scale(self.scale)
            .horizontal_margin(self.margin);
        if let Some(texture) = self.texture {
            bar = bar.backdrop_texture(texture);
        }
        if !self.icons.is_empty() {
            bar = bar.icon_painter(|p, i, rect, color, _| {
                if let Some(icon) = self.icons.get(i) {
                    icon.paint(p, rect, color);
                }
            });
        }
        let mut inner = None;
        let response = bar.render(ui, Some(&mut inner));
        InnerResponse { inner, response }
    }
}

/// A content-sized panel whose outer padding lies outside the glass.
pub struct GlassFloatingToolbar {
    surface: GlassSurface,
    padding: Margin,
}

impl Default for GlassFloatingToolbar {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassFloatingToolbar {
    pub fn new() -> Self {
        Self {
            surface: GlassSurface::new().padding(0).corner_radius(50.),
            padding: Margin::symmetric(12, 8),
        }
    }
    pub fn outside_padding(mut self, padding: Margin) -> Self {
        self.padding = padding;
        self
    }
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.surface = self.surface.backdrop_texture(texture);
        self
    }
    pub fn corner_radius(mut self, points: f32) -> Self {
        self.surface = self.surface.corner_radius(points);
        self
    }
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.surface = self.surface.surface_alpha(alpha);
        self
    }
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        Frame::NONE.inner_margin(self.padding).show(ui, |ui| {
            ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
                self.surface.show(ui, content).inner
            })
            .inner
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    #[test]
    fn repeated_activation_and_canceled_drag_do_not_select_a_tab() {
        let ctx = Context::default();
        let run = |events: Vec<Event>, enabled| {
            let mut fired = None;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 160.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            let bar = GlassActionBar::new(&["Share", "Move"]).show(ui);
                            assert!(!bar.response.changed());
                            fired = bar.inner;
                        });
                    });
            });
            fired
        };
        let click = |x, pressed| Event::PointerButton {
            pos: pos2(x, 25.),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(vec![], true);
        for _ in 0..2 {
            assert_eq!(run(vec![click(100., true)], true), None);
            assert_eq!(run(vec![click(100., false)], true), Some(0));
        }
        run(vec![click(100., true)], true);
        run(vec![Event::PointerMoved(pos2(280., 25.))], true);
        assert_eq!(run(vec![click(280., false)], true), None);
        run(vec![click(280., true)], false);
        assert_eq!(run(vec![click(280., false)], false), None);
    }

    #[test]
    fn toolbar_wraps_content_and_keeps_its_padding_outside() {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    let panel = GlassFloatingToolbar::new().show(ui, |ui| {
                        ui.allocate_exact_size(vec2(88., 44.), Sense::click()).0
                    });
                    assert_eq!(panel.inner.min, pos2(12., 8.));
                    assert_eq!(panel.response.rect.size(), vec2(112., 60.));
                });
        });
    }
}
