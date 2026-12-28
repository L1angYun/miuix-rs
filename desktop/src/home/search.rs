// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Controlled search and suggestions from component/SearchBarSection.kt.

use egui::{Sense, Ui, Vec2, vec2};
use miuix::{
    Colors, Preference, SearchBar,
    typography::{TextStyle, TextStyles, paint_galley, platform_dp},
};

#[derive(Default)]
pub(super) struct Search {
    pub(super) query: String,
    pub(super) expanded: bool,
    slots_visible: bool,
}

impl Search {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        let mut cancel = false;
        let mut picked = None;
        let mut slots_visible = false;
        let mut bar = SearchBar::new(&mut self.query)
            .hint("Search")
            // Home already supplies the 12-point margins on both sides.
            .inside_margin(Vec2::ZERO)
            .expanded(self.expanded);
        // SearchBar invokes both slots until the last frame of its exit.
        // Avoid measuring Cancel or boxing the slots while fully collapsed.
        if self.expanded || self.slots_visible {
            let ink = Colors::of(ui).primary;
            let style = TextStyle {
                font_size: 17.,
                ..TextStyles::of(ui).main
            }
            .bold();
            let text = style.layout_galley(ui, "Cancel", ink, f32::INFINITY);
            let width = style
                .single_line_width(ui, "Cancel")
                .unwrap_or(text.size().x);
            let gap = platform_dp(ui, 12.);
            let clicked = &mut cancel;
            bar = bar
                .outside_end_action(width + gap, move |ui| {
                    if !ui.layout().prefer_right_to_left() {
                        ui.add_space(gap);
                    }
                    let (r, hit) =
                        ui.allocate_exact_size(vec2(width, ui.available_height()), Sense::click());
                    hit.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, hit.enabled(), "Cancel")
                    });
                    if ui.is_rect_visible(r) {
                        let origin = r.left_center() - vec2(0., text.size().y * 0.5)
                            + style.galley_offset(ui, &text);
                        paint_galley(ui.painter(), origin, text, ink);
                    }
                    *clicked = hit.clicked();
                })
                .content(|ui| {
                    slots_visible = true;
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
                });
        }
        let result = bar.show(ui);
        self.slots_visible = slots_visible;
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, RawInput};

    #[test]
    fn action_and_suggestion_slots_stay_mounted_only_through_the_exit() {
        let ctx = Context::default();
        let mut search = Search::default();
        let mut frame = |expanded| {
            search.expanded = expanded;
            let input = RawInput {
                time: Some(ctx.cumulative_frame_nr() as f64 / 60.),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| search.show(ui));
            });
            search.slots_visible
        };
        assert!(!frame(false));
        for _ in 0..20 {
            frame(true);
        }
        assert!(frame(true));
        assert!(frame(false));
        for _ in 0..20 {
            frame(false);
        }
        assert!(!frame(false));
    }
}
