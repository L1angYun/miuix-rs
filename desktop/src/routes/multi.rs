// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from example/shared/MultiScaffoldTestPage.kt (Apache-2.0).

use super::header::{Header, TitleMotion};
use egui::{
    Align, Frame, Layout, Margin, Rect, ScrollArea, Sense, Ui, UiBuilder, Vec2, pos2, vec2,
};
use miuix::{Card, Colors, IconButton, Scaffold, SmallTitle, SpinnerPreference, Symbol};

const TITLE: &str = "Multi-Scaffold Test";
const LABELS: [&str; 4] = ["Top Left", "Top Right", "Bottom Left", "Bottom Right"];

#[derive(Default)]
pub(super) struct MultiScaffold {
    selected: [usize; 4],
}

impl MultiScaffold {
    pub(super) fn show(&mut self, ui: &mut Ui, chrome: Header) -> bool {
        let wide = crate::demo::Demo::is_wide_screen(ui.ctx());
        let (_, travel) = chrome.dimensions(ui, TITLE, wide);
        let key = ui.make_persistent_id("multi.title");
        let mut motion = ui
            .data(|d| d.get_temp::<TitleMotion>(key))
            .unwrap_or_default();
        let offset = motion.offset(ui, travel, chrome.glass);
        let mut back = false;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if chrome.enabled {
            if chrome.glass {
                chrome.glass_bar(TITLE, wide).scroll_offset(offset).show(
                    ui,
                    |nav| {
                        back = nav.icon_button(Symbol::ChevronBackward, "Back").clicked();
                    },
                    |_| {},
                );
            } else {
                let colors = Colors::of(ui);
                let bar = chrome
                    .classic_bar(TITLE, wide)
                    .collapsed_fraction(offset / travel.max(1.));
                let (inset, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), chrome.bar_top),
                    Sense::hover(),
                );
                ui.painter().rect_filled(inset, 0., colors.surface);
                bar.show(
                    ui,
                    |ui| {
                        back = ui
                            .add(
                                IconButton::symbol(Symbol::Back, "Back")
                                    .content_color(colors.on_background),
                            )
                            .clicked();
                    },
                    |_| {},
                );
            }
        }
        let height = (ui.available_height() - 12.).max(2. * 104.);
        let mut out = ScrollArea::vertical()
            .id_salt("multi.layout")
            .vertical_scroll_offset(offset)
            .min_scrolled_height(0.)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                // The title consumes the first part of the scroll range. The
                // weighted rows grow into the released space, keeping the
                // first row pinned to the visible bar until it is compact.
                ui.add_space(offset.min(travel));
                let (grid, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                for (index, title) in LABELS.into_iter().enumerate() {
                    let bounds = pane(grid, index, ui.pixels_per_point());
                    let mut cell = ui.new_child(
                        UiBuilder::new()
                            .id_salt(("multi.pane", index))
                            .max_rect(bounds)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    cell.shrink_clip_rect(bounds);
                    // Kotlin's surfaceVariant modifier sits underneath the
                    // Scaffold's opaque surface. The card alone uses the
                    // container color.
                    Scaffold::new()
                        .content_window_insets(Margin::ZERO)
                        .show(&mut cell, |ui| {
                            ui.add(SmallTitle::new(title));
                            Frame::NONE
                                .inner_margin(Margin::symmetric(12, 0))
                                .show(ui, |ui| {
                                    Card::new().show(ui, |ui| {
                                        ui.add(
                                            SpinnerPreference::new(
                                                "Dropdown",
                                                &mut self.selected[index],
                                                &["A", "B", "C"],
                                            )
                                            .render_in_root_scaffold(false),
                                        );
                                    });
                                });
                        });
                }
                ui.add_space(12. + (travel - offset).max(0.));
                TitleMotion::wheel_pending(ui)
            });
        motion.finish(ui, key, &mut out, offset, [0., 12.], &[height]);
        back
    }
}

fn pane(grid: Rect, index: usize, density: f32) -> Rect {
    // Compose rounds both equal weights up on an odd physical span,
    // then removes the excess pixel from the first child on each axis.
    let pixels = (grid.size() * density).round();
    let mid = grid.min + (pixels * 0.5).floor() / density;
    let (left, right) = if index.is_multiple_of(2) {
        (grid.left(), mid.x)
    } else {
        (mid.x, grid.right())
    };
    let (top, bottom) = if index < 2 {
        (grid.top(), mid.y)
    } else {
        (mid.y, grid.bottom())
    };
    Rect::from_min_max(pos2(left, top), pos2(right, bottom))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Context, Event, FullOutput, MouseWheelUnit, PointerButton, Popup, Pos2,
        RawInput, Shape,
    };

    struct Rig {
        ctx: Context,
        page: MultiScaffold,
        size: Vec2,
        top: bool,
        glass: bool,
    }

    impl Rig {
        fn new(size: Vec2) -> Self {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            Self {
                ctx,
                page: Default::default(),
                size,
                top: false,
                glass: false,
            }
        }

        fn render(&mut self, events: Vec<Event>) -> FullOutput {
            self.render_inset(events, 0.)
        }

        fn render_inset(&mut self, events: Vec<Event>, start: f32) -> FullOutput {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            };
            self.ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let mut view = ui.available_rect_before_wrap();
                    view.min.x += start;
                    let mut detail = ui.new_child(UiBuilder::new().max_rect(view));
                    self.page.show(
                        &mut detail,
                        Header::unobstructed(self.top, self.glass, true),
                    );
                });
            })
        }

        fn click(&mut self, pos: Pos2) {
            let button = |pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Default::default(),
            };
            self.render(vec![Event::PointerMoved(pos), button(true)]);
            self.render(vec![button(false)]);
        }
    }

    fn labels(output: &FullOutput, text: &str) -> Vec<Pos2> {
        output
            .shapes
            .iter()
            .filter_map(|s| {
                let Shape::Text(t) = &s.shape else {
                    return None;
                };
                let center = t.visual_bounding_rect().center();
                (t.galley.text() == text && s.clip_rect.contains(center)).then_some(center)
            })
            .collect()
    }

    #[test]
    fn panes_keep_the_page_surface_behind_their_cards_in_both_themes() {
        for dark in [false, true] {
            let mut r = Rig::new(vec2(480., 800.));
            let colors = Colors::fixed(dark);
            colors.apply(&r.ctx);
            let output = r.render(vec![]);
            let grid = Rect::from_min_size(Pos2::ZERO, r.size - vec2(0., 12.));
            assert_ne!(colors.surface, colors.surface_container);
            for i in 0..4 {
                let host = pane(grid, i, 1.);
                assert!(
                    output.shapes.iter().any(|s| {
                        matches!(&s.shape, Shape::Rect(rect)
                        if rect.rect == host && rect.fill == colors.surface)
                    }),
                    "pane {i}, dark={dark}"
                );
                assert!(
                    output.shapes.iter().any(|s| {
                        let shape = match &s.shape {
                            Shape::Vec(shapes) => shapes.first(),
                            shape => Some(shape),
                        };
                        matches!(shape, Some(Shape::Path(path))
                        if path.fill == colors.surface_container
                            && host.contains_rect(path.visual_bounding_rect()))
                    }),
                    "card {i}, dark={dark}"
                );
            }
        }
    }

    #[test]
    fn a_wide_window_keeps_the_header_pinned_in_a_narrow_detail_pane() {
        for glass in [false, true] {
            let first_title = |width, inset| {
                let mut r = Rig::new(vec2(width, 720.));
                r.top = true;
                r.glass = glass;
                let out = r.render_inset(vec![], inset);
                labels(&out, "Top Left")[0].y
            };
            let wide = first_title(900., 0.);
            assert_eq!(first_title(900., 340.), wide);
            assert!(first_title(560., 0.) > wide);
        }
    }

    #[test]
    fn scrolling_collapses_the_title_and_redistributes_both_rows() {
        for glass in [false, true] {
            let mut r = Rig::new(vec2(480., 800.));
            r.top = true;
            r.glass = glass;
            let positions =
                |out: FullOutput| ["Top Left", "Bottom Left"].map(|label| labels(&out, label)[0].y);
            r.render(vec![]);
            let before = positions(r.render(vec![]));
            r.render(vec![
                Event::PointerMoved(pos2(160., 320.)),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., -160.),
                    modifiers: Default::default(),
                },
            ]);
            for _ in 0..32 {
                r.render(vec![]);
            }
            let after = positions(r.render(vec![]));
            let released = before[0] - after[0];
            assert!(released > 0., "glass={glass}, {before:?} -> {after:?}");
            assert!((before[1] - after[1] - released / 2.).abs() <= 1.);
        }
    }

    #[test]
    fn a_local_backdrop_dismisses_only_on_taps_within_its_host() {
        let mut r = Rig::new(vec2(480., 800.));
        let output = r.render(vec![]);
        let host = pane(
            Rect::from_min_size(Pos2::ZERO, r.size - vec2(0., 12.)),
            0,
            1.,
        );
        let anchor = labels(&output, "Dropdown")
            .into_iter()
            .find(|p| host.contains(*p))
            .unwrap();
        r.click(anchor);
        r.render(vec![]);
        assert!(Popup::is_any_open(&r.ctx));
        let inside = host.center_bottom() - vec2(0., 20.);
        r.click(inside + vec2(host.width(), 0.));
        assert!(Popup::is_any_open(&r.ctx));
        r.click(inside);
        assert!(!Popup::is_any_open(&r.ctx));
        assert_eq!(r.page.selected, [0; 4]);
    }

    #[test]
    fn four_local_menus_select_independently_and_stay_inside_their_own_scaffolds() {
        let mut r = Rig::new(vec2(480., 800.));
        r.render(vec![]);
        let grid = Rect::from_min_size(Pos2::ZERO, vec2(480., 788.));
        for (i, index) in [(0, 1), (3, 2), (1, 2), (2, 1)] {
            let output = r.render(vec![]);
            let host = pane(grid, i, 1.);
            let choices = labels(&output, "Dropdown");
            assert_eq!(choices.len(), 4);
            let pos = choices
                .into_iter()
                .find(|p| host.contains(*p))
                .expect("own dropdown");
            r.click(pos);
            let id = r
                .ctx
                .interaction_snapshot(|s| s.clicked)
                .expect("pane received tap");
            let menu = Popup::default_response_id(&r.ctx.read_response(id).unwrap());
            assert!(Popup::is_id_open(&r.ctx, menu), "pane {i}");
            for _ in 0..3 {
                r.render(vec![]);
            }
            assert!(!miuix::take_window_popup(&r.ctx));
            for option in 0..3usize {
                let item = r
                    .ctx
                    .read_response(menu.with((0usize, option)))
                    .expect("dropdown item");
                assert!(
                    host.contains_rect(item.interact_rect),
                    "pane {i} host {host:?}, item {:?}",
                    item.interact_rect
                );
                assert!(item.interact_rect.is_positive());
            }
            let item = r.ctx.read_response(menu.with((0usize, index))).unwrap();
            let mut next = r.page.selected;
            next[i] = index;
            r.click(item.interact_rect.center());
            r.render(vec![]);
            assert_eq!(r.page.selected, next);
            assert!(!Popup::is_id_open(&r.ctx, menu));
        }
    }

    #[test]
    fn titles_and_visibility_follow_the_outer_chrome_in_both_width_classes() {
        for size in [vec2(480., 800.), vec2(1100., 720.)] {
            let mut r = Rig::new(size);
            for (top, glass) in [(false, false), (true, false), (true, true), (false, true)] {
                r.top = top;
                r.glass = glass;
                for _ in 0..2 {
                    r.render(vec![]);
                }
                let output = r.render(vec![]);
                let titles = labels(&output, "Multi-Scaffold Test");
                assert_eq!(
                    !titles.is_empty(),
                    top,
                    "top={top} glass={glass} size={size:?}"
                );
                for name in LABELS {
                    assert_eq!(labels(&output, name).len(), 1, "{name}");
                }
            }
        }
    }

    #[test]
    fn dropdown_rows_follow_the_weighted_split_after_page_padding() {
        // Exclude the leading rail and the page's 12 dp bottom padding.
        // Changing each usable extent by one pixel crosses the odd/even tie.
        for (height, start, expected) in
            [(663., 81., vec2(259., 325.)), (664., 80., vec2(260., 326.))]
        {
            let mut r = Rig::new(vec2(600., height));
            let output = r.render_inset(vec![], start);
            let captions = labels(&output, "Dropdown");
            assert_eq!(captions.len(), 4);
            let span = Rect::from_points(&captions).size();
            assert_eq!(span.round(), expected);
        }
    }

    #[test]
    fn odd_screen_pixels_are_shared_without_overlaps_or_gaps() {
        let grid = Rect::from_min_size(pos2(4., 8.), vec2(721. / 1.75, 1301. / 1.75));
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| pane(grid, i, 1.75));
        assert_eq!(a.right(), b.left());
        assert_eq!(a.bottom(), c.top());
        assert_eq!(a.max, d.min);
        assert_eq!(a.union(b).union(c).union(d), grid);
        assert_eq!((a.size() * 1.75).round(), vec2(360., 650.));
        assert_eq!((d.size() * 1.75).round(), vec2(361., 651.));
    }
}
