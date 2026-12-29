// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Layout and defaults adapted from AppContent.kt, SettingsPage.kt and AppState.kt.

use super::{choice, dropdown, toggle};
use egui::{Align, Color32, Frame, Layout, Rect, TextureId, Ui, UiBuilder, Vec2, vec2};
use miuix::{
    FabPosition, FloatingActionButton, FloatingToolbar, GlassFloatingActionButton,
    GlassFloatingToolbar, IconButton, Palette, Symbol, ToolbarPosition,
};

const TOOLBAR: [(&str, ToolbarPosition); 8] = [
    ("TopStart", ToolbarPosition::TopStart),
    ("CenterStart", ToolbarPosition::CenterStart),
    ("BottomStart", ToolbarPosition::BottomStart),
    ("TopEnd", ToolbarPosition::TopEnd),
    ("CenterEnd", ToolbarPosition::CenterEnd),
    ("BottomEnd", ToolbarPosition::BottomEnd),
    ("TopCenter", ToolbarPosition::TopCenter),
    ("BottomCenter", ToolbarPosition::BottomCenter),
];
const BUTTON: [(&str, FabPosition); 4] = [
    ("Start", FabPosition::Start),
    ("Center", FabPosition::Center),
    ("End", FabPosition::End),
    ("EndOverlay", FabPosition::EndOverlay),
];

#[derive(Clone, Copy, Debug)]
pub(crate) struct FloatingActions {
    toolbar: bool,
    toolbar_position: usize,
    vertical: bool,
    glass_toolbar: bool,
    fab: bool,
    fab_position: usize,
    glass_fab: bool,
}

impl Default for FloatingActions {
    fn default() -> Self {
        Self {
            toolbar: false,
            toolbar_position: 1,
            vertical: true,
            glass_toolbar: true,
            fab: false,
            fab_position: 2,
            glass_fab: true,
        }
    }
}

impl FloatingActions {
    pub(super) fn options(&mut self, ui: &mut Ui) {
        toggle(ui, "Show FloatingToolbar", &mut self.toolbar);
        if self.toolbar {
            dropdown(
                ui,
                "FloatingToolbar Position",
                &mut self.toolbar_position,
                &TOOLBAR.map(|x| x.0),
            );
            choice(
                ui,
                "FloatingToolbar Orientation",
                ["Horizontal", "Vertical"],
                &mut self.vertical,
            );
            choice(
                ui,
                "FloatingToolbar Style",
                ["Original", "Glass"],
                &mut self.glass_toolbar,
            );
        }
        toggle(ui, "Show FloatingActionButton", &mut self.fab);
        if self.fab {
            dropdown(
                ui,
                "FloatingActionButton Position",
                &mut self.fab_position,
                &BUTTON.map(|x| x.0),
            );
            choice(
                ui,
                "FloatingActionButton Style",
                ["Original", "Glass"],
                &mut self.glass_fab,
            );
        }
    }

    fn toolbar_bounds(&self, safe: Rect, vertical: bool, rtl: bool) -> Rect {
        // Three 40dp buttons, 8dp inside padding and gaps, 12×8 outside.
        let size = if vertical {
            vec2(80., 168.)
        } else {
            vec2(176., 72.)
        };
        TOOLBAR[self.toolbar_position].1.place(safe, size, rtl)
    }

    fn fab_bounds(&self, safe: Rect, bottom: f32, rtl: bool) -> Rect {
        BUTTON[self.fab_position]
            .1
            .place(safe, bottom, if self.glass_fab { 56. } else { 60. }, rtl)
    }

    pub(crate) fn show(&self, ui: &mut Ui, safe: Rect, bottom: f32, backdrop: Option<TextureId>) {
        let rtl = ui.layout().prefer_right_to_left();
        let animate = ui.style().animation_time > 0.;
        let fade = |tag, on| {
            if animate {
                ui.ctx().animate_bool_with_time(ui.id().with(tag), on, 0.22)
            } else {
                if on { 1. } else { 0. }
            }
        };
        let visible = fade("floating.toolbar", self.toolbar);
        let direction = fade("floating.direction", self.vertical);
        if visible > 0. {
            for (vertical, opacity) in [(false, 1. - direction), (true, direction)] {
                if opacity <= 0. {
                    continue;
                }
                let rect = self.toolbar_bounds(safe, vertical, rtl);
                if !rect.is_positive() {
                    continue;
                }
                let mut panel = ui.new_child(
                    UiBuilder::new()
                        .id_salt(("floating.toolbar", vertical))
                        .max_rect(rect)
                        // AppContent's Row starts with Edit at the logical start.
                        .layout(Layout::top_down(if rtl { Align::Max } else { Align::Min })),
                );
                panel.multiply_opacity(opacity * visible);
                if !self.toolbar || self.vertical != vertical {
                    panel.disable();
                }
                let _ = self.draw_toolbar(&mut panel, vertical, backdrop);
            }
        }
        if self.fab {
            let rect = self.fab_bounds(safe, bottom, rtl);
            if !rect.is_positive() {
                return;
            }
            let mut panel = ui.new_child(
                UiBuilder::new()
                    .id_salt("floating.fab")
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            let hit = if self.glass_fab {
                let mut fab = GlassFloatingActionButton::new(Symbol::Link, "GitHub");
                if let Some(id) = backdrop {
                    fab = fab.backdrop_texture(id);
                }
                panel.add(fab)
            } else {
                panel.add(FloatingActionButton::symbol(Symbol::Link, "GitHub"))
            };
            if hit.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(super::REPOSITORY));
            }
        }
    }

    fn draw_toolbar(
        &self,
        ui: &mut Ui,
        vertical: bool,
        backdrop: Option<TextureId>,
    ) -> egui::InnerResponse<[egui::Response; 3]> {
        let p = Palette::of(ui);
        if self.glass_toolbar {
            let mut bar = GlassFloatingToolbar::new().corner_radius(20.);
            if let Some(id) = backdrop {
                bar = bar.backdrop_texture(id);
            }
            bar.show(ui, |ui| {
                Frame::NONE
                    .inner_margin(8)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(8.);
                        if vertical {
                            ui.vertical(|ui| buttons(ui, p.on_surface)).inner
                        } else {
                            ui.horizontal(|ui| buttons(ui, p.on_surface)).inner
                        }
                    })
                    .inner
            })
        } else {
            FloatingToolbar::new()
                .corner_radius(20.)
                .color(p.primary)
                .inside_padding(Vec2::splat(8.))
                .spacing(8.)
                .vertical(vertical)
                .show(ui, |ui| buttons(ui, p.on_primary))
        }
    }
}

fn buttons(ui: &mut Ui, color: Color32) -> [egui::Response; 3] {
    // Like the example these are action slots, with no destructive operation.
    [Symbol::Edit, Symbol::Delete, Symbol::More]
        .map(|icon| ui.add(IconButton::symbol(icon, icon.name()).content_color(color)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Context, Event, Frame, Modifiers, OutputCommand, PointerButton, RawInput,
        pos2,
    };

    #[test]
    fn floating_defaults_match_the_upstream_app_state() {
        let a = FloatingActions::default();
        assert!(!a.toolbar && !a.fab);
        assert!(a.vertical && a.glass_toolbar && a.glass_fab);
        assert_eq!(TOOLBAR[a.toolbar_position].1, ToolbarPosition::CenterStart);
        assert_eq!(BUTTON[a.fab_position].1, FabPosition::End);
    }

    #[test]
    fn both_toolbar_materials_paint_inside_each_measured_slot_in_both_directions() {
        let ctx = Context::default();
        let safe = Rect::from_min_max(pos2(12., 44.), pos2(408., 810.));
        for (i, _) in TOOLBAR.iter().enumerate() {
            for vertical in [false, true] {
                for glass_toolbar in [false, true] {
                    let actions = FloatingActions {
                        toolbar_position: i,
                        toolbar: true,
                        vertical,
                        glass_toolbar,
                        ..Default::default()
                    };
                    let expected = actions.toolbar_bounds(safe, vertical, false);
                    let _ = ctx.run(RawInput::default(), |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            let mut panel = ui.new_child(
                                UiBuilder::new()
                                    .id_salt("bar")
                                    .max_rect(expected)
                                    .layout(Layout::top_down(Align::Min)),
                            );
                            let bar = actions.draw_toolbar(&mut panel, vertical, None);
                            assert_eq!(
                                bar.response.rect, expected,
                                "position {i} vertical {vertical} glass {glass_toolbar}"
                            );
                            let step = if vertical {
                                vec2(0., 48.)
                            } else {
                                vec2(48., 0.)
                            };
                            for (index, button) in bar.inner.iter().enumerate() {
                                let pos = expected.min + vec2(20., 16.) + step * index as f32;
                                let hit = Rect::from_min_size(pos, Vec2::splat(40.));
                                assert_eq!(button.rect, hit, "button {index}");
                                assert_eq!(button.interact_rect, hit);
                                assert!(button.sense.senses_click());
                            }
                        });
                    });
                }
            }
        }
    }

    #[test]
    fn rtl_toolbar_places_edit_at_start_and_keeps_the_outer_insets() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let safe = Rect::from_min_max(pos2(12., 44.), pos2(408., 810.));
        for glass_toolbar in [false, true] {
            let actions = FloatingActions {
                toolbar: true,
                vertical: false,
                glass_toolbar,
                ..Default::default()
            };
            let rect = actions.toolbar_bounds(safe, false, true);
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        actions.show(ui, safe, safe.bottom(), None);
                    });
                });
            });
            // IconButton paints each symbol through the button's own clip.
            let hits: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Mesh(mesh) if mesh.texture_id != TextureId::default() => {
                        Some(s.clip_rect)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(hits.len(), 3);
            for (i, hit) in hits.iter().enumerate() {
                let corner = rect.right_top() + vec2(-20. - 48. * i as f32, 16.);
                assert_eq!(hit.right_top(), corner);
                assert_eq!(hit.size(), Vec2::splat(40.));
            }
        }
    }

    #[test]
    fn all_fab_slots_activate_only_the_repository_link_on_release() {
        let safe = Rect::from_min_max(pos2(12., 44.), pos2(408., 810.));
        for (i, _) in BUTTON.iter().enumerate() {
            for glass_fab in [false, true] {
                let ctx = Context::default();
                ctx.style_mut(|s| s.animation_time = 0.);
                let actions = FloatingActions {
                    fab: true,
                    fab_position: i,
                    glass_fab,
                    ..Default::default()
                };
                let hit = actions.fab_bounds(safe, 734., false);
                assert_eq!(hit.bottom(), if i == 3 { 798. } else { 722. });
                let pos = hit.center();
                let button = |pressed| Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                };
                for (events, expected) in [
                    (vec![], 0),
                    (vec![Event::PointerMoved(pos), button(true)], 0),
                    (vec![button(false)], 1),
                    (vec![], 0),
                ] {
                    let output = ctx.run(
                        RawInput {
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                                actions.show(ui, safe, 734., None);
                            });
                        },
                    );
                    let count = output.platform_output.commands.iter().filter(|cmd|
                        matches!(cmd, OutputCommand::OpenUrl(url) if url.url == super::super::REPOSITORY)).count();
                    assert_eq!(count, expected, "position {i} glass {glass_fab}");
                }
            }
        }
    }
}
