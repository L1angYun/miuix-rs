// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 BottomSheetSection.kt and GlassBottomSheetDemo.kt.

use crate::{examples::group, gpu::OVERLAY_GLASS};
use egui::{Frame, Margin, Rect, TextureId, Ui, UiBuilder, Vec2, vec2};
use miuix::{
    ArrowPreference, BottomSheet, Card, Colors, DropdownPreference, EdgeStroke, GlassBottomSheet,
    GlassBottomSheetDefaults, GlassCard, GlassDialogButton, GlassIconButton, GlassTabRow,
    GlassTextField, IconButton, PagerGesture, PagerState, Preference, SmallTitle, Surface,
    SwitchPreference, Symbol, TextField,
};
use std::{cell::Cell, fmt::Write};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct SheetDemo {
    overlay: Classic,
    window: Classic,
    settings: SharedSettings,
    full: bool,
    half: bool,
    glass: GlassSheets,
}

struct SharedSettings {
    choice: usize,
    checked: bool,
}

impl Default for SharedSettings {
    fn default() -> Self {
        Self {
            choice: 0,
            checked: true,
        }
    }
}

struct Classic {
    open: bool,
    allow: bool,
    nested: bool,
    text: String,
}

impl Default for Classic {
    fn default() -> Self {
        Self {
            open: false,
            allow: true,
            nested: true,
            text: String::new(),
        }
    }
}

impl SheetDemo {
    pub(crate) fn show(&mut self, ui: &mut Ui) {
        group(ui, "Overlay", 0, |ui| {
            entry(
                ui,
                "BottomSheet",
                "Standard overlay sheet",
                &mut self.overlay.open,
            );
            entry(
                ui,
                "GlassBottomSheet",
                "Sheet with a glass backdrop",
                &mut self.full,
            );
            entry(
                ui,
                "Half GlassBottomSheet",
                "Half-height sheet with a glass backdrop",
                &mut self.half,
            );
        });
        group(ui, "Window", 0, |ui| {
            entry(
                ui,
                "BottomSheet",
                "Standard sheet in a separate window",
                &mut self.window.open,
            );
        });
        self.glass.show(
            ui,
            &mut self.full,
            &mut self.half,
            Some(EdgeStroke::middle(Colors::of(ui).dark)),
        );
        self.overlay.show(ui, false, &mut self.settings);
        self.window.show(ui, true, &mut self.settings);
    }
}

fn entry(ui: &mut Ui, name: &str, summary: &str, open: &mut bool) {
    if ui
        .add(
            ArrowPreference::new(name)
                .summary(summary)
                .hold_down_state(*open),
        )
        .clicked()
    {
        *open = true;
    }
}

fn action(ui: &mut Ui, symbol: Symbol, label: &str, ink: egui::Color32) {
    if ui
        .add(IconButton::symbol(symbol, label).content_color(ink))
        .clicked()
    {
        ui.close();
    }
}

fn settings_card(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    let colors = Colors::of(ui);
    if colors.dark && !colors.is_dynamic() {
        Surface::new()
            .color(colors.secondary_container)
            .content_color(colors.on_surface_container)
            .corner_radius(16.)
            .show(ui, content);
    } else {
        Card::new().show(ui, content);
    }
    ui.add_space(12.);
}

impl Classic {
    fn show(&mut self, ui: &Ui, window: bool, settings: &mut SharedSettings) {
        let colors = Colors::of(ui);
        let mut panel = BottomSheet::new(ui.id().with(("demo-sheet", window)))
            .window(window)
            .window_bounds(ui.ctx().available_rect())
            .allow_dismiss(self.allow)
            .enable_nested_scroll(self.nested)
            .title("BottomSheet")
            .start_action(|ui| action(ui, Symbol::Close, "Cancel", colors.on_background))
            .end_action(|ui| action(ui, Symbol::Ok, "Confirm", colors.on_background));
        if !window {
            panel = panel.dim_color(colors.window_dimming.to_opaque().gamma_multiply(0.2));
        }
        let result = panel.show_in_ui(ui, &mut self.open, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.add(SmallTitle::new("Settings").inset(16.));
            settings_card(ui, |ui| {
                ui.add(
                    SwitchPreference::new("Allow Dismiss", &mut self.allow)
                        .summary("Drag or Back to dismiss"),
                );
                ui.add(
                    SwitchPreference::new("Enable Nested Scroll", &mut self.nested)
                        .summary("Scroll content vs Drag sheet"),
                );
            });
            ui.add(SmallTitle::new("Content").inset(16.));
            ui.add(TextField::new(&mut self.text).label("TextField"));
            ui.add_space(12.);
            settings_card(ui, |ui| {
                ui.add(
                    DropdownPreference::new(
                        "DropdownPref",
                        &mut settings.choice,
                        &["Option 1", "Option 2"],
                    )
                    .window(window),
                );
                ui.add(SwitchPreference::new("SwitchPref", &mut settings.checked));
            });
        });
        if result.finished {
            // BottomSheetContent remembers this field inside its lazy list.
            // The switches and dropdown live outside the dismissed content.
            self.text = String::new();
        }
    }
}

/// Both the BottomSheet destination and Glass Component use these demos.
pub(crate) struct GlassSheets {
    tab: usize,
    pager: PagerState,
    offsets: [f32; 2],
    text: String,
    label: String,
}

impl Default for GlassSheets {
    fn default() -> Self {
        Self {
            tab: 0,
            pager: PagerState::new(0),
            offsets: [0.; 2],
            text: String::new(),
            label: String::new(),
        }
    }
}

fn panel(ui: &Ui, half: bool, stroke: Option<EdgeStroke>) -> GlassBottomSheet<'static> {
    GlassBottomSheet::new(ui.id().with(("glass-sheet", half)))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .backdrop_texture(OVERLAY_GLASS)
        .stroke(stroke)
}

// Scope the top-to-bottom gradient to this header. The blur playground can
// independently select a different direction, radius and falloff.
fn header_capture(ui: &Ui, texture: TextureId) -> egui::PaintCallback {
    egui::PaintCallback {
        rect: ui.min_rect().intersect(ui.clip_rect()),
        callback: std::sync::Arc::new(crate::effects::Preview {
            config: crate::effects::Config {
                radius: GlassBottomSheetDefaults::PROGRESSIVE_BLUR_RADIUS,
                direction: 0,
                ..Default::default()
            },
            blend: 0,
            dark: ui.visuals().dark_mode,
            texture,
        }),
    }
}

impl GlassSheets {
    pub(crate) fn show(
        &mut self,
        ui: &Ui,
        full: &mut bool,
        half: &mut bool,
        stroke: Option<EdgeStroke>,
    ) {
        self.full_sheet(ui, full, stroke);
        panel(ui, true, stroke)
            .title("Half BottomSheet")
            .start_action(|ui| glass_action(ui, Symbol::Close, "Close", 0.))
            .end_action(|ui| glass_action(ui, Symbol::Ok, "Confirm", 0.))
            .show(ui.ctx(), half, |ui| {
                ui.spacing_mut().item_spacing.y = 12.;
                ui.add(GlassTextField::new(&mut self.text).hint("Text field"));
                GlassCard::new().show(ui, |ui| {
                    for i in 1..=5 {
                        self.label.clear();
                        write!(self.label, "Setting {i}").unwrap();
                        Preference::new(&self.label).clickable().show(ui, |_| {});
                    }
                });
                let more = GlassCard::new().show(ui, |ui| {
                    Preference::new("More settings")
                        .clickable()
                        .show(ui, |_| {})
                        .response
                });
                if more.inner.clicked() {
                    ui.close();
                }
                ui.add_space(4.); // 12 points of item spacing plus 4 below the last card.
            });
    }

    fn full_sheet(&mut self, ui: &Ui, open: &mut bool, stroke: Option<EdgeStroke>) {
        let page = self.pager.position().round() as usize;
        let highlight = Cell::new(self.tab);
        let request = Cell::new(None);
        let is_scrolled = Cell::new(self.offsets[page] > 0.);
        panel(ui, false, stroke)
            .title("Glass BottomSheet")
            .inside_margin(Vec2::ZERO)
            .progressive_blur(true)
            .progressive_texture(TextureId::User(u64::MAX - 3))
            .progressive_capture(header_capture)
            .body_scroll_id(page)
            .start_action(|ui| glass_action(ui, Symbol::Close, "Close", 12.))
            .end_action(|ui| glass_action(ui, Symbol::Ok, "Confirm", 12.))
            .header_bottom_content(|ui| {
                Frame::NONE
                    .inner_margin(Margin {
                        left: 12,
                        right: 12,
                        top: 0,
                        bottom: 12,
                    })
                    .show(ui, |ui| {
                        let mut selected = highlight.get();
                        ui.add(
                            GlassTabRow::new(&mut selected, &["Featured", "Shortcuts"])
                                .segmented(true)
                                .track_color(
                                    Colors::of(ui).on_surface.to_opaque().gamma_multiply(0.06),
                                )
                                .backdrop_texture(OVERLAY_GLASS)
                                .surface_alpha(if is_scrolled.get() { 1. } else { 0. }),
                        );
                        if selected != highlight.get() {
                            request.set(Some(selected));
                        }
                    });
            })
            .show(ui.ctx(), open, |ui| {
                self.offsets[page] = BottomSheet::body_viewport(ui).map_or(0., |r| r.min.y);
                self.pages(ui, page);
                highlight.set(self.tab);
                is_scrolled.set(self.offsets[page] > 0.);
            });
        if let Some(tab) = request.get() {
            self.pager.request_page(tab);
            self.tab = tab;
            ui.ctx().request_repaint();
        }
    }

    fn pages(&mut self, ui: &mut Ui, page: usize) {
        let clip = ui.clip_rect();
        self.pager
            .set_layout_direction(ui.layout().prefer_right_to_left(), false);
        self.tab =
            self.pager
                .update_in(ui, self.tab, 2, clip, Some(PagerGesture::CrossAxis), false);
        let current = self.pager.position().round() as usize;
        if current != page {
            ui.ctx().request_discard("Switch bottom sheet scroll state");
        }
        let width = ui.available_width();
        let mut height = 0.;
        for (index, dx) in self.pager.visible_pages(2) {
            // One vertical scroller owns nested sheet handoff. During horizontal
            // travel paint its neighbor at that page's own saved scroll offset.
            let origin =
                ui.cursor().min + vec2(dx * width, self.offsets[page] - self.offsets[index]);
            let rect = Rect::from_min_size(origin, vec2(width, clip.height()));
            let mut child = ui.new_child(UiBuilder::new().id_salt(index).max_rect(rect));
            child.shrink_clip_rect(Rect::from_x_y_ranges(rect.x_range(), clip.y_range()));
            child.set_width(width);
            if index != current || self.pager.is_dragging() {
                child.visuals_mut().disabled_alpha = 1.;
                child.disable();
            }
            if page_content(&mut child, index, &mut self.label) {
                ui.close();
            }
            if index == current {
                height = child.min_rect().height();
            }
        }
        ui.allocate_space(vec2(width, height));
    }
}

fn glass_action(ui: &mut Ui, symbol: Symbol, label: &str, inset: f32) {
    // The half sheet already applies its inside margin to the header.
    ui.add_space(inset);
    let button = GlassIconButton::new(symbol, label)
        .icon_size(28.)
        .backdrop_texture(OVERLAY_GLASS)
        .content_color(Colors::of(ui).on_surface);
    if ui.add(button).clicked() {
        ui.close();
    }
}

fn page_content(ui: &mut Ui, index: usize, label: &mut String) -> bool {
    Frame::NONE
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 0,
            bottom: 16,
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.;
            let featured = index == 0;
            if featured {
                GlassCard::new().show(ui, |ui| {
                    Preference::new("Drag or scroll")
                        .summary("Drag the handle or scroll the content to try the sheet material.")
                        .clickable()
                        .show(ui, |_| {});
                });
            }
            let (name, summary) = if featured {
                ("Sheet item", "Content stays sharp above the blurred page.")
            } else {
                (
                    "Shortcut",
                    "Swipe horizontally or tap tabs to switch pages.",
                )
            };
            for group in 0..4 {
                GlassCard::new().show(ui, |ui| {
                    for i in 1..=4 {
                        label.clear();
                        write!(label, "{name} {}", group * 4 + i).unwrap();
                        Preference::new(label)
                            .summary(summary)
                            .clickable()
                            .show(ui, |_| {});
                    }
                });
            }
            featured
                && ui
                    .add(
                        GlassDialogButton::new("Done")
                            .primary()
                            .width(ui.available_width()),
                    )
                    .clicked()
        })
        .inner
}
