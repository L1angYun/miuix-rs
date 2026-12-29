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
        let page_clip = ui.clip_rect();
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
            // SearchBarSection places the outer 12 dp after the Cancel
            // text. The catalog already inset this Ui, so allow the moving
            // label to enter through that margin, up to the parent's clip.
            let row = ui
                .available_rect_before_wrap()
                .expand2(vec2(gap, 0.))
                .intersect(ui.clip_rect());
            let clicked = &mut cancel;
            bar = bar
                .outside_end_action(width + gap, move |ui| {
                    ui.set_clip_rect(ui.max_rect().intersect(row));
                    // This row already advances from the logical start. Keep
                    // the space beside the capsule outside Text.clickable.
                    ui.add_space(gap);
                    let (r, hit) =
                        ui.allocate_exact_size(vec2(width, text.size().y), Sense::click());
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
                    // SearchBarSection's BasicComponents fill the page, with
                    // 16 dp *inside* each clickable row. Restore the catalog
                    // inset while keeping both the page and animated y clips.
                    let bounds = ui
                        .available_rect_before_wrap()
                        .expand2(vec2(f32::from(super::CATALOG_INSET), 0.));
                    let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
                    let clip =
                        egui::Rect::from_x_y_ranges(bounds.x_range(), ui.clip_rect().y_range());
                    rows.set_clip_rect(clip.intersect(page_clip));
                    for item in [
                        "Suggestion 0",
                        "Suggestion 1",
                        "Suggestion 2",
                        "Suggestion 3",
                    ] {
                        if Preference::new(item)
                            .clickable()
                            .show(&mut rows, |_| {})
                            .response
                            .clicked()
                        {
                            picked = Some(item);
                        }
                    }
                    ui.advance_cursor_after_rect(rows.min_rect());
                });
        }
        let result = bar.show(ui);
        self.slots_visible = slots_visible;
        let previous = self.expanded;
        if let Some(next) = result.expanded_change {
            self.expanded = next;
        } else if self.expanded
            && !result.response.has_focus()
            && ui.is_enabled()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.memory(|m| m.top_modal_layer().is_none())
            && miuix::SearchEscape::consume_system_back(ui.ctx())
        {
            // Home has a single SearchBar. Its NavigationBackHandler stays
            // enabled when Tab moves beyond the four suggestions. The bar
            // already handled its own editor and actions, including IME.
            self.expanded = false;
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
    use egui::{Align, CentralPanel, Context, Event, Key, Layout, Modifiers, RawInput, Rect};

    #[test]
    fn tab_finds_the_centered_cancel_label_at_the_logical_end_of_the_row() {
        for rtl in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut search = Search {
                expanded: true,
                ..Default::default()
            };
            let mut frame = |events| {
                let mut bounds = Rect::NOTHING;
                let input = RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360., 420.))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let layout = Layout::top_down(if rtl { Align::Max } else { Align::Min });
                        ui.with_layout(layout, |ui| {
                            bounds = ui.available_rect_before_wrap();
                            search.show(ui);
                        });
                    });
                });
                let id = ctx.memory(|m| m.focused()).unwrap();
                (bounds, ctx.read_response(id).unwrap().rect)
            };
            let (_, field) = frame(vec![]);
            let (bounds, cancel) = frame(vec![Event::Key {
                key: Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            assert!(cancel.height() < field.height());
            assert!((cancel.center().y - field.center().y).abs() <= egui::emath::GUI_ROUNDING);
            let outer_gap = if rtl {
                cancel.left() - bounds.left()
            } else {
                bounds.right() - cancel.right()
            };
            assert!(outer_gap.abs() <= egui::emath::GUI_ROUNDING);
        }
    }

    #[test]
    fn cancel_slides_through_the_outer_padding_without_leaving_the_catalog() {
        let ctx = Context::default();
        let mut search = Search::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(360., 420.));
        let mut frame = |time, expanded| {
            search.expanded = expanded;
            ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default()
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 0)))
                        .show(ctx, |ui| search.show(ui));
                },
            )
        };
        frame(0., false);
        frame(0.1, true);
        let entering = frame(0.15, true);
        let clip = entering
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == "Cancel" => Some(s.clip_rect),
                _ => None,
            })
            .unwrap();
        assert_eq!(clip.right(), screen.right());
    }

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
