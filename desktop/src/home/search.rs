// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Controlled search and suggestions from component/SearchBarSection.kt.

use egui::{Align2, Sense, Ui, Vec2};
use miuix::{Colors, Preference, SearchBar, typography::TextStyle};

#[derive(Default)]
pub(super) struct Search {
    pub(super) query: String,
    pub(super) expanded: bool,
}

impl Search {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        let ink = Colors::of(ui).primary;
        let font = TextStyle::new(17.).bold().font_id(ui);
        let width = ui
            .painter()
            .layout_no_wrap("Cancel".into(), font.clone(), ink)
            .size()
            .x;
        let mut cancel = false;
        let mut picked = None;
        let result = SearchBar::new(&mut self.query)
            .hint("Search")
            // Home already supplies the 12-point margins on both sides.
            .inside_margin(Vec2::ZERO)
            .expanded(self.expanded)
            .outside_end_action(width + 12., |ui| {
                if !ui.layout().prefer_right_to_left() {
                    ui.add_space(12.);
                }
                let (r, hit) = ui
                    .allocate_exact_size(egui::vec2(width, ui.available_height()), Sense::click());
                hit.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, hit.enabled(), "Cancel")
                });
                ui.painter()
                    .text(r.center(), Align2::CENTER_CENTER, "Cancel", font, ink);
                cancel = hit.clicked();
            })
            .content(|ui| {
                for item in [
                    "Suggestion 0",
                    "Suggestion 1",
                    "Suggestion 2",
                    "Suggestion 3",
                ] {
                    if Preference::new(item)
                        .inside_margin(egui::Margin::symmetric(4, 16))
                        .clickable()
                        .show(ui, |_| {})
                        .response
                        .clicked()
                    {
                        picked = Some(item);
                    }
                }
            })
            .show(ui);
        let previous = self.expanded;
        if let Some(next) = result.expanded_change {
            self.expanded = next;
        }
        if cancel {
            self.query.clear();
        } else if let Some(item) = picked {
            self.query = item.into();
        }
        if cancel || result.submitted || picked.is_some() {
            self.expanded = false;
        }
        if previous != self.expanded {
            ui.ctx().request_repaint();
        }
    }
}
