// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavDisplayEffects.kt, NavDisplay.kt and NavExpansionPreset.kt (Apache-2.0).

use super::{NavDisplay, NavLayer};
use crate::{
    geometry::{DEFAULT_EXTENSION, squircle_points_with_corners},
    nav::NavFilter,
};
use egui::{Color32, Pos2, Rect, Shape, Ui};

/// Which corners to round while a page is moving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavCornerClipMode {
    /// Entering page, left in LTR and right in RTL.
    #[default]
    Leading,
    /// All four corners of both moving pages.
    All,
}

/// Independent of the motion selected by [NavDisplay::transition].
/// Change these settings on the display without restarting the animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavDisplayEffects {
    pub enable_corner_clip: bool,
    /// In logical points. Zero keeps square corners.
    pub corner_clip_radius: f32,
    pub corner_clip_mode: NavCornerClipMode,
    /// Maximum black scrim alpha, immediately below the top visible layer.
    pub dim_amount: f32,
    /// Suppress page interactions at fractional depth, including re-entry
    /// taps during a pop. Back navigation itself remains available.
    pub block_input_during_transition: bool,
    /// Fill behind the whole stack. None leaves the parent visible.
    pub backdrop_color: Option<Color32>,
}

impl Default for NavDisplayEffects {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl NavDisplayEffects {
    pub const DEFAULT: Self = Self {
        enable_corner_clip: true,
        corner_clip_radius: 0.,
        corner_clip_mode: NavCornerClipMode::Leading,
        dim_amount: 0.5,
        block_input_during_transition: false,
        backdrop_color: None,
    };

    /// Disable the effects while preserving the transition geometry.
    pub const NONE: Self = Self {
        enable_corner_clip: false,
        dim_amount: 0.,
        ..Self::DEFAULT
    };

    /// Opt in to the nearest host's screen radius. Resolve each frame to
    /// follow density changes. Desktop windows without a host report zero.
    pub fn with_system_corner_radius(mut self, ui: &Ui) -> Self {
        self.corner_clip_radius = crate::WindowInsets::nav_system_corner_radius(ui);
        self
    }

    /// Depth gate independent of the radius and the transition's own clip.
    pub fn should_clip_corners_at(self, depth: f32) -> bool {
        self.enable_corner_clip
            && match self.corner_clip_mode {
                NavCornerClipMode::Leading => depth > -1. && depth < 0.,
                NavCornerClipMode::All => depth > -1. && depth < 1. && depth != 0.,
            }
    }

    pub fn should_block_input_at(self, depth: f32) -> bool {
        self.block_input_during_transition && depth.fract() != 0.
    }

    /// Draw once before [NavDisplay::layers] in a custom shell.
    pub fn paint_backdrop(self, ui: &Ui, viewport: Rect) {
        if let Some(color) = self.backdrop_color {
            ui.painter().rect_filled(viewport, 0., color);
        }
    }

    pub(super) fn target_radius(self) -> f32 {
        if self.enable_corner_clip && self.corner_clip_radius.is_finite() {
            self.corner_clip_radius.max(0.)
        } else {
            0.
        }
    }

    fn corners(self, rtl: bool) -> [f32; 4] {
        let r = self.target_radius();
        match self.corner_clip_mode {
            NavCornerClipMode::All => [r; 4],
            NavCornerClipMode::Leading if rtl => [0., r, r, 0.],
            NavCornerClipMode::Leading => [r, 0., 0., r],
        }
    }
}

impl<K: Clone + PartialEq> NavDisplay<K> {
    /// Paint a translated [Self::layers] page with the configured corner clip.
    /// Pass a group compositor to include custom paint callbacks. The default
    /// clips ordinary egui meshes in the current paint layer. A bound expansion
    /// owns its own outline and uses [NavLayer::show] on the page directly below.
    pub fn show_layer<R>(
        &self,
        ui: &mut Ui,
        viewport: Rect,
        background: Color32,
        layer: &NavLayer<'_, K>,
        filter: Option<NavFilter>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        if self.effects.target_radius() == 0.
            || !self
                .effects
                .should_clip_corners_at(self.driver.depth() - layer.index as f32)
        {
            return layer.show(ui, viewport, background, content);
        }
        let rect = viewport.translate(layer.offset(ui, viewport));
        let corners = self.effects.corners(ui.layout().prefer_right_to_left());
        let path = squircle_points_with_corners(rect, corners, DEFAULT_EXTENSION);
        layer.show_masked(ui, viewport, background, &path, filter, content)
    }
}

impl<K> NavLayer<'_, K> {
    pub(super) fn show_masked<R>(
        &self,
        ui: &mut Ui,
        viewport: Rect,
        background: Color32,
        path: &[Pos2],
        filter: Option<NavFilter>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        // The fullscreen scrim must not be clipped to the moving surface.
        self.paint_scrim(ui.painter(), viewport);
        let start = ui.painter().add(Shape::Noop);
        let page = NavLayer { scrim: 0., ..*self };
        let result = page.show(ui, viewport, background, content);
        if let Some(filter) = filter {
            filter(ui.painter(), start, path, 1.);
        } else {
            crate::material::clip::children(ui, start, viewport, path, false);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::NavController;
    use egui::{Context, Id, RawInput, UiBuilder, vec2};

    #[test]
    fn clip_and_input_gates_are_distinct_at_integer_and_fractional_depths() {
        let leading = NavDisplayEffects {
            corner_clip_radius: 20.,
            ..Default::default()
        };
        let all = NavDisplayEffects {
            corner_clip_mode: NavCornerClipMode::All,
            block_input_during_transition: true,
            ..leading
        };
        assert_eq!(leading.corners(false), [20., 0., 0., 20.]);
        assert_eq!(leading.corners(true), [0., 20., 20., 0.]);
        assert_eq!(all.corners(true), [20.; 4]);
        for d in [-1., 0., 1., 2.] {
            assert!(!all.should_block_input_at(d));
            assert!(!all.should_clip_corners_at(d));
            assert!(!leading.should_clip_corners_at(d));
        }
        for d in [-0.5, 0.5, 1.5] {
            assert!(all.should_block_input_at(d));
            assert!(!leading.should_block_input_at(d));
            assert_eq!(leading.should_clip_corners_at(d), d < 0.);
            assert_eq!(all.should_clip_corners_at(d), d < 1.);
            assert!(!NavDisplayEffects::NONE.should_clip_corners_at(d));
        }
    }

    #[test]
    fn dim_is_independent_of_slide_and_gesture_ownership() {
        let mut display = NavDisplay::new("dim");
        display.reconcile(&[0, 1], 0.);
        assert!(display.driver.begin_back(0.));
        display.driver.predict_back(0.5);
        for (effects, alpha) in [
            (NavDisplayEffects::default(), 0.25),
            (NavDisplayEffects::NONE, 0.),
            (
                NavDisplayEffects {
                    dim_amount: 0.75,
                    ..Default::default()
                },
                0.375,
            ),
        ] {
            display.effects = effects;
            let top = display.layers().last().unwrap();
            assert_eq!((top.translation, top.scrim), (0.5, alpha));
            assert!(!top.interactive && display.blocks_input());
        }
    }

    #[test]
    fn painted_backdrop_and_scrim_stay_outside_the_moving_page_clip() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400., 640.));
        let mut display = NavDisplay::new("moving");
        display.effects.backdrop_color = Some(Color32::RED);
        display.effects.corner_clip_radius = 24.;
        display.effects.block_input_during_transition = true;
        display.reconcile(&[0], 0.);
        display.reconcile(&[0, 1], 0.);
        let mut nav = NavController {
            back_stack: vec![0, 1],
        };
        let out = ctx.run(
            RawInput {
                time: Some(0.1),
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ctx| {
                let mut ui = Ui::new(ctx.clone(), Id::new("nav"), UiBuilder::new().max_rect(rect));
                display.show(&mut ui, &mut nav, Color32::WHITE, |ui, key, _| {
                    assert!(!ui.is_enabled());
                    if *key == 1 {
                        ui.painter().rect_filled(ui.max_rect(), 0., Color32::BLUE);
                    }
                });
            },
        );
        assert!(display.blocks_input());
        let top = display.layers().last().unwrap();
        let left = (top.translation * rect.width()).round();
        assert!(left > 0. && left < rect.width());
        let mut fills = vec![];
        for command in &out.shapes {
            if let Shape::Rect(r) = &command.shape
                && r.rect == rect
            {
                fills.push(r.fill);
            }
        }
        assert_eq!(
            fills,
            [
                Color32::RED,
                Color32::from_black_alpha((top.scrim * 255.).round() as u8)
            ]
        );
        let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
        let mut blue = 0;
        for job in meshes {
            if let egui::epaint::Primitive::Mesh(mesh) = job.primitive {
                for vertex in mesh.vertices {
                    if vertex.color == Color32::BLUE {
                        blue += 1;
                        assert!(vertex.pos.x > left || vertex.pos.y > 0.);
                    }
                }
            }
        }
        assert!(blue > 0);
    }
}
