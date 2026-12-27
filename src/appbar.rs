// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Native egui adaptation of Miuix basic/TopAppBar.kt.

use crate::theme::Palette;
use egui::{
    Align, Color32, Galley, Id, Layout, Rect, Response, Sense, Ui, UiBuilder, WidgetInfo,
    WidgetType, pos2, vec2,
};
use std::{f32::consts::TAU, sync::Arc};

const ROW: f32 = 52.0;
const TITLE_PADDING: f32 = 26.0;
const ICON_PADDING: f32 = 16.0;
const CONTROL_GAP: f32 = 12.0;

/// A large, collapsible page title with optional navigation and action controls.
#[must_use = "Call .show(ui, navigation, actions) to display the bar"]
pub struct TopAppBar<'a> {
    title: &'a str,
    large_title: &'a str,
    subtitle: &'a str,
    fraction: f32,
    small: bool,
    backdrop: Option<egui::TextureId>,
}

impl<'a> TopAppBar<'a> {
    /// Creates a fully expanded bar.
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            large_title: title,
            subtitle: "",
            fraction: 0.0,
            small: false,
            backdrop: None,
        }
    }

    /// Overrides the expanded title only.
    pub fn large_title(mut self, title: &'a str) -> Self {
        self.large_title = title;
        self
    }

    /// Adds a secondary line below both titles.
    pub fn subtitle(mut self, subtitle: &'a str) -> Self {
        self.subtitle = subtitle;
        self
    }

    /// Sets the scroll progress from expanded (0) to collapsed (1).
    pub fn collapsed_fraction(mut self, fraction: f32) -> Self {
        self.fraction = if fraction.is_nan() {
            0.0
        } else {
            fraction.clamp(0.0, 1.0)
        };
        self
    }

    /// Use a host-supplied screen-space blur with the example's 80% surface tint.
    pub fn backdrop_texture(mut self, texture: egui::TextureId) -> Self {
        self.backdrop = Some(texture);
        self
    }

    /// Uses the pinned SmallTopAppBar layout, ignoring scroll progress.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Full unscrolled height at the available width, excluding host insets.
    /// Measures the same wrapped title as [Self::show], without running slots.
    pub fn expanded_height(&self, ui: &Ui) -> f32 {
        let width = ui.available_width() - 2. * TITLE_PADDING;
        let expansion = if self.small || width <= 0. {
            0.
        } else {
            self.layout(ui, Palette::of(ui), width, true).height()
        };
        self.measured_height(ui, expansion)
    }

    fn measured_height(&self, ui: &Ui, expansion: f32) -> f32 {
        let subtitle = !self.subtitle.is_empty();
        if self.small && subtitle {
            let lines = self
                .layout(ui, Palette::of(ui), ui.available_width().max(1.), false)
                .height();
            ROW.max(25. + lines * 0.5 + 8.)
        } else if self.small {
            ROW
        } else {
            ROW + expansion + if subtitle { 8. } else { 4. }
        }
    }

    /// Each slot runs once. Actions are added from the right edge inward.
    /// Pass `|_| {}` for an empty slot.
    pub fn show(
        self,
        ui: &mut Ui,
        navigation: impl FnOnce(&mut Ui),
        actions: impl FnOnce(&mut Ui),
    ) -> Response {
        let palette = Palette::of(ui);
        let width = ui.available_width().max(0.0);
        let center_y = if self.small { 25.0 } else { ROW / 2.0 };
        let large_width = width - 2.0 * TITLE_PADDING;
        let large = (!self.small && self.fraction < 1.0 && large_width > 0.0)
            .then(|| self.layout(ui, palette, large_width, true));
        let expansion = large.as_ref().map_or(0.0, |g| g.height()) * (1.0 - self.fraction);
        let height = self.measured_height(ui, expansion);
        let (bar, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        response
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, response.enabled(), self.title));
        if let Some(texture) = self.backdrop {
            let uv = egui::emath::RectTransform::from_to(
                ui.ctx().screen_rect(),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            )
            .transform_rect(bar);
            ui.painter().image(texture, bar, uv, Color32::WHITE);
            ui.painter()
                .rect_filled(bar, 0., crate::Colors::of(ui).surface.gamma_multiply(0.8));
        } else {
            ui.painter().rect_filled(bar, 0.0, palette.background);
        }

        let padding = ICON_PADDING.min(width / 6.0);
        let mut row =
            Rect::from_min_size(bar.min, vec2(width, 2.0 * center_y)).shrink2(vec2(padding, 0.0));
        let mut leading = row;
        leading.max.x = row.center().x;
        let nav = controls(
            ui,
            leading,
            Layout::left_to_right(Align::Center),
            navigation,
        );
        row.min.x += nav;
        let end = controls(ui, row, Layout::right_to_left(Align::Center), actions);
        let inset = |occupied: f32| {
            if occupied > 0.0 {
                padding + occupied + CONTROL_GAP
            } else {
                TITLE_PADDING
            }
        };
        let mut bounds = bar;
        bounds.min.x += inset(nav);
        bounds.max.x -= inset(end);

        let visible = self.small || self.fraction * 3.0 >= 1.0;
        let alpha = if self.small {
            1.0
        } else {
            transition(
                ui,
                response.id.with("compact"),
                visible,
                if visible { 0.3 } else { 0.15 },
            )
        };
        if bounds.width() > 0.0 && alpha > 0.0 {
            let group = self.layout(ui, palette, bounds.width(), false);
            let centered = can_center(bar.center().x, bounds, group.width());
            let alignment = transition(ui, response.id.with("center"), centered, 0.35);
            let top = bar.top() + center_y - group.height() / 2.0 + 20.0 * (1.0 - alpha);
            group.paint(ui, bounds, top, bar.center().x, alignment, alpha);
        }
        if let Some(group) = large {
            let alpha = (1.0 - 3.0 * self.fraction).max(0.0);
            let top = bar.top() + ROW + expansion - group.height();
            group.paint(
                ui,
                bar.shrink2(vec2(TITLE_PADDING, 0.0)),
                top,
                bar.center().x,
                0.0,
                alpha,
            );
        }
        response
    }

    fn layout(&self, ui: &Ui, palette: Palette, width: f32, large: bool) -> Titles {
        let text = |s: &str, size, color| {
            crate::typography::app_bar_line(ui, s, size, color, width, large)
        };
        let summary = if palette.dark {
            Color32::from_white_alpha(128)
        } else {
            Color32::from_black_alpha(153)
        };
        let title = if large {
            text(self.large_title, 32.0, palette.on_surface)
        } else {
            text(self.title, 20.0, palette.on_surface)
        };
        Titles {
            title,
            subtitle: (!self.subtitle.is_empty()).then(|| text(self.subtitle, 14.0, summary)),
        }
    }
}

fn controls(ui: &mut Ui, rect: Rect, layout: Layout, add: impl FnOnce(&mut Ui)) -> f32 {
    let mut slot = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    slot.shrink_clip_rect(rect);
    slot.spacing_mut().item_spacing.x = 0.0;
    add(&mut slot);
    slot.min_size().x.min(rect.width())
}

fn can_center(center: f32, bounds: Rect, width: f32) -> bool {
    center - width / 2.0 >= bounds.left() && center + width / 2.0 <= bounds.right()
}

struct Titles {
    title: Arc<Galley>,
    subtitle: Option<Arc<Galley>>,
}

impl Titles {
    fn width(&self) -> f32 {
        self.title
            .size()
            .x
            .max(self.subtitle.as_ref().map_or(0.0, |s| s.size().x))
    }

    fn height(&self) -> f32 {
        self.title.size().y + self.subtitle.as_ref().map_or(0.0, |s| s.size().y)
    }

    fn paint(self, ui: &Ui, bounds: Rect, mut y: f32, center: f32, alignment: f32, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let mut painter = ui.painter_at(bounds);
        painter.multiply_opacity(alpha);
        for line in std::iter::once(self.title).chain(self.subtitle) {
            let start = if ui.layout().prefer_right_to_left() {
                bounds.right() - line.size().x
            } else {
                bounds.left()
            };
            let x = egui::lerp(start..=center - line.size().x / 2.0, alignment);
            let pos = pos2(
                x - line.rect.left(),
                y + crate::typography::app_bar_baseline(ui, &line),
            );
            y += line.size().y;
            if !crate::typography::mask::heading(&painter, &line, pos2(x, y - line.size().y)) {
                painter.galley(pos, line, Color32::WHITE);
            }
        }
    }
}

// Closed-form critically damped Folme spring. Preserve velocity when reversing.
fn transition(ui: &Ui, id: Id, visible: bool, response: f32) -> f32 {
    let target = if visible { 1.0_f32 } else { 0.0 };
    let frame = ui.ctx().cumulative_frame_nr();
    let dt = ui.input(|i| i.stable_dt);
    let enabled = ui.style().animation_time > 0.0;
    let (position, velocity, _) = ui.data_mut(|data| {
        let state = data.get_temp_mut_or_insert_with(id, || (target, 0.0_f32, frame));
        if !enabled {
            *state = (target, 0.0, frame);
        } else if state.2 != frame {
            let w = TAU / response;
            let x = state.0 - target;
            let v = state.1;
            let delta = (v + w * x) * dt;
            let decay = (-w * dt).exp();
            *state = (target + (x + delta) * decay, (v - w * delta) * decay, frame);
            if (state.0 - target).abs() < 0.0005 && state.1.abs() < 0.0005 * w {
                *state = (target, 0.0, frame);
            }
        }
        *state
    });
    if position != target || velocity != 0.0 {
        ui.ctx().request_repaint();
    }
    position.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_wrapped_and_subtitle_heights_match_their_rendered_bounds() {
        for density in [1., 1.25, 1.75, 2.] {
            let ctx = egui::Context::default();
            let mut fonts = egui::FontDefinitions::default();
            fonts.families.insert(
                crate::typography::FontWeight::Normal.family(),
                fonts.families[&egui::FontFamily::Proportional].clone(),
            );
            ctx.set_fonts(fonts);
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        ui.set_width(296.);
                        for subtitle in ["", "Version 1"] {
                            for small in [false, true] {
                                let bar = TopAppBar::new("Wrapped title in a narrow window")
                                    .subtitle(subtitle);
                                let bar = if small { bar.small() } else { bar };
                                let measured = bar.expanded_height(ui);
                                let response = bar.show(ui, |_| {}, |_| {});
                                assert!((response.rect.height() - measured).abs() < 0.02);
                            }
                            let glass = crate::GlassTopAppBar::new("Home")
                                .top_inset(80. / 1.75)
                                .subtitle(subtitle);
                            let expected = glass.expanded_height(ui);
                            let response = glass.show(ui, |_| {}, |_| {});
                            assert!((response.rect.height() - expected).abs() < 0.02);
                        }
                    });
            });
            assert!(
                !out.shapes.iter().any(
                    |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Unaligned")
                )
            );
        }
    }

    #[test]
    fn center_only_when_both_edges_clear_the_controls() {
        let bounds = Rect::from_min_max(pos2(68.0, 0.0), pos2(212.0, 52.0));
        assert!(can_center(160.0, bounds, 104.0));
        assert!(!can_center(160.0, bounds, 105.0));
    }

    #[test]
    fn measures_empty_slots_and_reserves_the_large_titles_height() {
        let _ = egui::Context::default().run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(320.0);
                let mut height = |bar: TopAppBar<'_>| bar.show(ui, |_| {}, |_| {}).rect.height();
                let expanded = height(TopAppBar::new("Settings"));
                let half = height(TopAppBar::new("Settings").collapsed_fraction(0.5));
                let compact = height(TopAppBar::new("Settings").collapsed_fraction(2.0));
                assert!(expanded > half && half > compact);
                assert!((half - (expanded + compact) / 2.0).abs() < 0.1);
                assert_eq!(compact, 56.0);
                assert_eq!(height(TopAppBar::new("Settings").small()), 52.0);
                assert_eq!(
                    height(
                        TopAppBar::new("Settings")
                            .subtitle("Account")
                            .collapsed_fraction(1.0)
                    ),
                    60.0
                );
            });
        });
    }

    #[test]
    fn narrow_bar_keeps_both_slots_separate() {
        let _ = egui::Context::default().run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(64.0);
                let mut left = Rect::NOTHING;
                let mut right = Rect::NOTHING;
                let bar = TopAppBar::new("A long title")
                    .subtitle("Subtitle")
                    .small()
                    .show(
                        ui,
                        |ui| left = ui.add(crate::IconButton::new("<", "Back")).rect,
                        |ui| right = ui.add(crate::IconButton::new("+", "Add")).rect,
                    );
                assert!(bar.rect.contains_rect(left) && bar.rect.contains_rect(right));
                assert!(left.right() <= right.left() + 0.01);
            });
        });
    }
}
