// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from MainPage.kt and GroupedCardItems.kt (Apache-2.0).

use egui::{
    Id, Ui,
    epaint::{TextureAtlas, mutex::Mutex},
};
use miuix::typography::{TextStyle, TextStyles, uses_platform_metrics};
use std::sync::{Arc, Weak};

/// The catalog has a fixed set of non-interactive headings. Keep only
/// their measured sizes. The visible text always uses the live palette.
#[derive(Default)]
pub(super) struct Captions {
    atlas: Weak<Mutex<TextureAtlas>>,
    layout: Option<(TextStyle, bool, f32)>,
    sizes: Vec<(&'static str, egui::Vec2)>,
}

impl Captions {
    pub(super) fn begin(&mut self, ui: &Ui) {
        let layout = (
            TextStyles::of(ui).subtitle,
            uses_platform_metrics(ui),
            ui.pixels_per_point(),
        );
        let atlas = ui.fonts(|fonts| fonts.texture_atlas());
        if self.layout != Some(layout) || !std::ptr::eq(self.atlas.as_ptr(), Arc::as_ptr(&atlas)) {
            self.layout = Some(layout);
            self.atlas = Arc::downgrade(&atlas);
            self.sizes.clear();
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, name: &'static str) {
        let previous = self.sizes.iter_mut().find(|(label, _)| *label == name);
        if let Some((_, size)) = &previous
            && size.x == ui.available_width()
            && !ui.is_rect_visible(egui::Rect::from_min_size(
                ui.available_rect_before_wrap().min,
                *size,
            ))
        {
            // Same allocation and auto ID as SmallTitle, with no text layout.
            ui.allocate_space(*size);
            return;
        }
        // Parent and subtitle insets sum to the source's 28dp.
        let hit = ui.add(miuix::SmallTitle::new(name).inset(16.));
        let measured = hit.intrinsic_size.unwrap_or(hit.rect.size());
        if let Some((_, size)) = previous {
            *size = measured;
        } else {
            self.sizes.push((name, measured));
        }
    }
}

/// Boundaries follow LazyColumn items, including off-screen rows. Marking
/// each start after the gap assigns that gap to the preceding item's padding.
pub(super) struct Items {
    start: f32,
    sizes: Option<Vec<f32>>,
}

impl Items {
    pub(super) fn new(ui: &Ui, last_count: Option<usize>) -> Self {
        Self {
            start: ui.next_widget_position().y,
            // The scroll area consumes the vector. Reserve its last measured
            // length on subsequent passes, never the old item heights.
            sizes: last_count.map(Vec::with_capacity),
        }
    }

    pub(super) fn next(&mut self, ui: &Ui) {
        let Some(sizes) = &mut self.sizes else { return };
        let y = ui.next_widget_position().y;
        sizes.push(y - self.start);
        self.start = y;
    }

    pub(super) fn finish(mut self, ui: &Ui) -> Option<Vec<f32>> {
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
    fn clipped_headings_reserve_the_same_height_and_id_after_reflow() {
        let ctx = Context::default();
        miuix::typography::set_platform_metrics(&ctx, true);
        let mut captions = Captions::default();
        let mut render = |width, font_size, clipped| {
            TextStyles {
                subtitle: TextStyle::new(font_size),
                ..Default::default()
            }
            .apply(&ctx);
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
                ..Default::default()
            };
            let mut layout = None;
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    if clipped {
                        ui.set_clip_rect(Rect::NOTHING);
                    }
                    captions.begin(ui);
                    captions.show(ui, "Basic Component");
                    layout = Some((ui.next_auto_id(), ui.next_widget_position().y));
                });
            });
            layout.unwrap()
        };
        let wide = render(480., 16., false);
        assert_eq!(render(480., 16., true), wide);
        let narrow = render(100., 16., true);
        assert!(narrow.1 > wide.1);
        assert_eq!(render(100., 16., false), narrow);
        let larger = render(100., 26., true);
        assert!(larger.1 > narrow.1);
        assert_eq!(render(100., 26., false), larger);
        assert_eq!(captions.sizes.len(), 1);
    }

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
    fn dragging_the_catalog_moves_its_origin_without_changing_lazy_item_sizes() {
        use egui::{Event, PointerButton, TouchDeviceId, TouchId, TouchPhase, pos2};
        let ctx = Context::default();
        miuix::Palette::LIGHT.apply(&ctx);
        let mut home = Home::default();
        let mut routes = Routes::default();
        let mut draw = |events| {
            let mut result = None;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 800.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    result = Some(miuix::OverscrollArea::vertical().show(ui, |list| {
                        list.add_space(80.);
                        let origin = list.next_widget_position().y;
                        home.show(list, &mut routes);
                        (origin, item_sizes(list))
                    }));
                });
            });
            result.unwrap()
        };
        let first = draw(vec![]);
        let touch = |phase, pos| Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos,
            force: None,
        };
        let start = pos2(120., 40.);
        let end = start + vec2(0., 100.);
        draw(vec![
            touch(TouchPhase::Start, start),
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                pressed: true,
                button: PointerButton::Primary,
                modifiers: Default::default(),
            },
        ]);
        let held = draw(vec![touch(TouchPhase::Move, end), Event::PointerMoved(end)]);
        assert!(held.overscroll_offset > 0.);
        assert_eq!(held.scroll.state.offset.y, 0.);
        assert_eq!(
            held.scroll.inner.0 - first.scroll.inner.0,
            held.overscroll_offset.round_ties_even()
        );
        assert_eq!(held.scroll.inner.1.len(), first.scroll.inner.1.len());
        assert!(!held.scroll.inner.1.is_empty());
        for (a, b) in held.scroll.inner.1.iter().zip(&first.scroll.inner.1) {
            assert!((a - b).abs() < 0.1);
        }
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
