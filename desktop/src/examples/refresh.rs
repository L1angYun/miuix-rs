// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from example/shared PullToRefreshPage.kt (Apache-2.0).

use super::{Examples, OPTIONS, group};
use crate::routes::header::Header;
use egui::{FontId, RichText, Ui, UiBuilder, vec2};
use miuix::{
    Colors, IconButton, Preference, PullToRefresh, SliderPreference, SpinnerPreference, Symbol,
    VerticalScrollBar, typography::TextStyles,
};

#[cfg(test)]
#[path = "refresh_tests.rs"]
mod tests;

const THRESHOLD_MARKS: &[f32] = &[0., 0.25, 0.5, 0.75, 1.];
const BATCH: usize = 6;
const TITLE: &str = "PullToRefresh";

pub(super) struct RefreshDemo {
    refreshing: bool,
    threshold: f32,
    finish: f64,
    count: usize,
    selected: usize,
}

impl Default for RefreshDemo {
    fn default() -> Self {
        Self {
            refreshing: false,
            threshold: 0.25,
            finish: 0.,
            count: BATCH,
            selected: 0,
        }
    }
}

impl Examples {
    pub fn show_refresh(&mut self, ui: &mut Ui, show_top: bool) -> bool {
        self.show_refresh_styled(ui, Header::unobstructed(show_top, true, true))
    }

    pub(crate) fn show_refresh_styled(&mut self, ui: &mut Ui, chrome: Header) -> bool {
        ui.spacing_mut().item_spacing = vec2(12., 0.);
        ui.style_mut().override_font_id = Some(FontId::proportional(17.));
        self.refresh.show(ui, chrome)
    }
}

impl RefreshDemo {
    fn show(&mut self, ui: &mut Ui, chrome: Header) -> bool {
        let now = ui.input(|i| i.time);
        if self.refreshing && now >= self.finish {
            self.refreshing = false;
            self.count += BATCH;
        }

        let viewport = ui.available_rect_before_wrap();
        let wide = crate::demo::Demo::is_wide_screen(ui.ctx());
        let (fixed, travel) = chrome.dimensions(ui, TITLE, wide);
        let top = 12. + fixed + travel;
        let scrollbar = VerticalScrollBar::new().track_padding_f32(egui::epaint::MarginF32 {
            top,
            bottom: 12.,
            ..Default::default()
        });
        let output = PullToRefresh::new(&mut self.refreshing)
            .id_salt("refresh_demo")
            .content_top_padding(top)
            .scroll_bar(Some(scrollbar))
            .refresh_threshold(self.threshold)
            .show_with_state(ui, |ui, state| {
                // pageScrollModifiers lets the title collapse before the list
                // scrolls, even when all six initial rows fit. Measure against
                // the current list viewport, which excludes the pull indicator.
                ui.set_min_height(ui.available_height() + travel);
                ui.add_space(top);
                group(ui, "", 0, |ui| {
                    let percent = (state.full_drag_progress * 100.) as u32;
                    Preference::new("Pull Progress").show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{percent}%"))
                                .font(TextStyles::default().body2.font_id(ui))
                                .color(Colors::of(ui).on_surface_variant_actions),
                        );
                    });
                });
                group(ui, "Settings", 0, |ui| {
                    let value = format!("{}%", (self.threshold * 100.).round());
                    ui.add(
                        SliderPreference::new("Refresh Threshold", &mut self.threshold, 0.0..=1.0)
                            .value_text(&value)
                            .steps(99)
                            .key_points(THRESHOLD_MARKS)
                            .show_key_points(true),
                    );
                });
                group(ui, "Dropdown Demos", 0, |ui| {
                    for n in 1..=self.count {
                        let window = n % 2 == 0;
                        let kind = if window { "Window" } else { "Overlay" };
                        let title = format!("{kind}DropdownPref {n}");
                        // SpinnerPreference is DropdownMenu with the trailing
                        // value enabled, as in both Kotlin dropdown variants.
                        ui.add(
                            SpinnerPreference::new(&title, &mut self.selected, OPTIONS)
                                .window(window),
                        );
                    }
                });
            });

        // The list is the only scroll source. Overlaying the bar keeps its
        // buttons stationary while the large title collapses with the list.
        let mut back = false;
        let mut manual = false;
        if chrome.enabled {
            let mut header =
                ui.new_child(UiBuilder::new().id_salt("refresh-bar").max_rect(viewport));
            let offset = output.scroll.state.offset.y;
            if chrome.glass {
                chrome
                    .glass_bar(TITLE, wide)
                    .scroll_offset(offset)
                    .overscroll_offset(output.state.overscroll_offset())
                    .show(
                        &mut header,
                        |nav| back = nav.icon_button(Symbol::ChevronBackward, "Back").clicked(),
                        |actions| {
                            manual = actions.icon_button(Symbol::Refresh, "Refresh").clicked()
                        },
                    );
            } else {
                let classic = chrome
                    .classic_bar(TITLE, wide)
                    .collapsed_fraction(offset / travel.max(1.));
                let colors = Colors::of(&header);
                let (inset, _) = header.allocate_exact_size(
                    vec2(header.available_width(), chrome.bar_top),
                    egui::Sense::hover(),
                );
                header.painter().rect_filled(inset, 0., colors.surface);
                let button = |icon, label| {
                    IconButton::symbol(icon, label).content_color(colors.on_background)
                };
                classic.show(
                    &mut header,
                    |ui| back = ui.add(button(Symbol::Back, "Back")).clicked(),
                    |ui| manual = ui.add(button(Symbol::Refresh, "Refresh")).clicked(),
                );
            }
        }
        if output.refresh_requested || (manual && !self.refreshing) {
            self.refreshing = true;
            self.finish = now + 0.1;
            if !output.refresh_requested {
                // The overlaid action is evaluated after the list. Let the
                // indicator start on this click frame, including reduced motion.
                ui.ctx().request_discard("refresh toolbar action");
            }
            ui.ctx().request_repaint();
        }
        if self.refreshing {
            ui.ctx()
                .request_repaint_after_secs((self.finish - now).max(0.) as f32);
        }
        back
    }
}
