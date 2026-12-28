// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from MainPage.kt and GroupedCardItems.kt (Apache-2.0).

use crate::pages::catalog_metrics::Metrics;
use egui::{Align, Event, Layout, Response, Sense, Ui, UiBuilder, WidgetInfo, WidgetType};
use miuix::{ArrowPreference, SmallTitle};

pub(super) fn can_skip_layout(ui: &Ui) -> bool {
    // A row can be scrolled out between press and release. Keep the full
    // preference path for input, focus navigation and screen reader use.
    !ui.is_sizing_pass()
        && ui.memory(|m| m.focused().is_none() && !m.options.screen_reader)
        && ui.input(|i| {
            !i.pointer.any_down()
                && !i.pointer.any_released()
                && !i.events.iter().any(|e| matches!(e, Event::Key { .. }))
        })
}

pub(super) fn heading(ui: &mut Ui, sizes: &mut Metrics, name: &'static str) {
    let width = ui.available_width();
    if let Some(size) = sizes.clipped(ui, name, width) {
        ui.allocate_exact_size(size, Sense::hover());
    } else {
        let hit = ui.add(SmallTitle::new(name).inset(16.));
        sizes.record(name, width, hit.intrinsic_size.unwrap_or(hit.rect.size()));
    }
}

pub(super) fn link(
    ui: &mut Ui,
    sizes: &mut Metrics,
    name: &'static str,
    row: ArrowPreference<'_>,
) -> Response {
    let width = ui.available_width();
    let Some(size) = sizes.clipped(ui, name, width) else {
        let response = ui.add(row);
        sizes.record(name, width, response.rect.size());
        return response;
    };
    // Match Preference::show_slots' scope, including its input ID and button
    // metadata. Only omit the fully clipped glyphs and trailing chevron.
    let response = ui
        .scope_builder(
            UiBuilder::new()
                .sense(Sense::click())
                .layout(Layout::top_down(Align::Min)),
            |ui| ui.set_min_size(size),
        )
        .response;
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, response.enabled(), name));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::{GROUPS, Routes};
    use egui::{
        CentralPanel, Context, Frame, Id, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape,
        ViewportId, vec2,
    };

    #[derive(Debug, PartialEq)]
    struct List {
        starts: Vec<(f32, Id)>,
        labels: Vec<(String, Pos2)>,
    }

    fn frame(
        ctx: &Context,
        routes: &mut Routes,
        scroll: f32,
        density: f32,
        events: Vec<Event>,
    ) -> List {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(248., 290.))),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(density);
        let mut starts = Vec::new();
        let output = ctx.run(input, |ctx| {
            starts.clear();
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.add_space(-scroll);
                let mut boundary =
                    |ui: &Ui| starts.push((ui.next_widget_position().y, ui.next_auto_id()));
                assert!(routes.links(ui, "", &mut boundary));
                boundary(ui);
            });
        });
        let labels = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) => Some((
                    t.galley.text().to_owned(),
                    t.visual_bounding_rect().center(),
                )),
                _ => None,
            })
            .collect();
        List { starts, labels }
    }

    #[test]
    fn clipped_rows_preserve_lazy_boundaries_and_ids_at_fractional_density() {
        let ctx = Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts
            .families
            .insert(miuix::typography::FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        miuix::typography::set_platform_metrics(&ctx, true);
        let mut routes = Routes::default();
        let count = GROUPS.iter().map(|(_, links)| links.len()).sum::<usize>() + GROUPS.len() - 1;
        for density in [1., 1.25, 1.5] {
            let first = frame(&ctx, &mut routes, 0., density, vec![]);
            assert_eq!(routes.link_sizes.len(), count);
            let bottom = first.starts.last().unwrap().0;
            for scroll in [0., 233.25, bottom - 280.] {
                let cached = frame(&ctx, &mut routes, scroll, density, vec![]);
                assert!((1..count).contains(&routes.link_sizes.measured));
                // Screen reader mode retains the full preference tree.
                ctx.options_mut(|opts| opts.screen_reader = true);
                let full = frame(&ctx, &mut routes, scroll, density, vec![]);
                assert_eq!(cached, full);
                ctx.options_mut(|opts| opts.screen_reader = false);
            }
        }
    }

    #[test]
    fn clipped_link_scrolled_into_view_still_pushes_the_correct_destination() {
        let ctx = Context::default();
        let mut routes = Routes::default();
        let first = frame(&ctx, &mut routes, 0., 1., vec![]);
        let warm = frame(&ctx, &mut routes, 0., 1., vec![]);
        assert_eq!(first, warm);
        let target = "ColorPicker";
        assert!(!warm.labels.iter().any(|(name, _)| name == target));
        let scroll = warm.starts[5].0 - 36.;
        let visible = frame(&ctx, &mut routes, scroll, 1., vec![]);
        let pos = visible
            .labels
            .iter()
            .find(|(name, _)| name == target)
            .unwrap()
            .1;
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut routes,
                scroll,
                1.,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(routes.current_route(), target);
    }
}
