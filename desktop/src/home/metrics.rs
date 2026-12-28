// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from MainPage.kt and GroupedCardItems.kt (Apache-2.0).

use egui::{Id, Ui};

/// Boundaries follow LazyColumn items, including off-screen rows. Marking
/// each start after the gap assigns that gap to the preceding item's padding.
pub(super) struct Items {
    start: f32,
    sizes: Vec<f32>,
}

impl Items {
    pub(super) fn new(ui: &Ui) -> Self {
        Self {
            start: ui.next_widget_position().y,
            sizes: Vec::new(),
        }
    }

    pub(super) fn next(&mut self, ui: &Ui) {
        let y = ui.next_widget_position().y;
        self.sizes.push(y - self.start);
        self.start = y;
    }

    pub(super) fn finish(mut self, ui: &Ui) -> Vec<f32> {
        self.next(ui);
        self.sizes
    }
}

type Measurement = (u64, Vec<f32>);

fn key(list: &Ui) -> Id {
    list.unique_id()
        .with(("home-items", list.ctx().viewport_id(), list.layer_id()))
}

pub(super) fn record(list: &Ui, sizes: Option<Vec<f32>>) {
    let id = key(list);
    let pass = list.ctx().cumulative_pass_nr();
    list.data_mut(|data| {
        if let Some(sizes) = sizes {
            data.insert_temp(id, (pass, sizes));
        } else {
            data.remove::<Measurement>(id);
        }
    });
}

/// Consume the full catalog just laid out in this scroll area. A discarded
/// pass can reuse the same UI identity before the next frame starts.
pub(crate) fn item_sizes(list: &Ui) -> Vec<f32> {
    let id = key(list);
    let pass = list.ctx().cumulative_pass_nr();
    list.data_mut(|data| data.remove_temp::<Measurement>(id))
        .filter(|(measured, _)| *measured == pass)
        .map(|(_, sizes)| sizes)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{home::Home, routes::Routes};
    use egui::{CentralPanel, Context, Frame, Pos2, RawInput, Rect, ScrollArea, UiBuilder, vec2};

    #[test]
    fn home_measures_full_sections_fixed_rows_and_the_single_trailing_spacer() {
        let ctx = Context::default();
        miuix::Palette::LIGHT.apply(&ctx);
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut home = Home::default();
        let mut routes = Routes::default();
        let mut render = |expanded| {
            home.search.expanded = expanded;
            let mut sizes = Vec::new();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 800.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    let out = ScrollArea::vertical().show(ui, |list| {
                        list.add_space(80.);
                        home.show(list, &mut routes);
                        sizes = item_sizes(list);
                        assert!(item_sizes(list).is_empty());
                        list.add_space(60.);
                    });
                    assert!((sizes.iter().sum::<f32>() + 140. - out.content_size.y).abs() < 0.1);
                });
            });
            assert_eq!(sizes.len(), 33);
            assert!(sizes.iter().all(|size| *size > 0.));
            // The eight UI destinations are individual lazy rows. The
            // final row owns the gap before the preference title.
            assert_eq!(sizes[19], sizes[12] + 12.);
            assert_eq!(sizes[20], sizes[22]);
            assert_eq!(sizes[20], sizes[27]);
            // Only glass combines its title, preference and lower gap.
            assert_eq!(sizes[26], sizes[20] + sizes[21]);
            assert_eq!(sizes[32], 12.);
            sizes
        };
        let collapsed = render(false);
        let open = render(true);
        assert!(open[0] > collapsed[0]);
        assert_eq!(open[1..], collapsed[1..]);
    }

    #[test]
    fn measurements_are_local_to_one_ui_and_one_pass() {
        let ctx = Context::default();
        let mut passes = 0;
        let _ = ctx.run(RawInput::default(), |ctx| {
            let mut parent = Ui::new(ctx.clone(), Id::new("root"), UiBuilder::new());
            let first = parent.new_child(UiBuilder::new());
            let second = parent.new_child(UiBuilder::new());
            assert_eq!(first.id(), second.id());
            assert!(item_sizes(&first).is_empty());
            if passes == 0 {
                record(&first, Some(vec![20.]));
                record(&second, Some(vec![30.]));
                assert_eq!(item_sizes(&second), [30.]);
                ctx.request_discard("reflow the list");
            }
            passes += 1;
        });
        assert_eq!(passes, 2);
    }

    #[test]
    fn a_partial_catalog_never_supplies_home_metrics() {
        let ctx = Context::default();
        miuix::Palette::LIGHT.apply(&ctx);
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                record(ui, Some(vec![40.]));
                Home::default().catalog(ui, &mut Routes::default(), Some("Button"));
                assert!(item_sizes(ui).is_empty());
            });
        });
    }
}
