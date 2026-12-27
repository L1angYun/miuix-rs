// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from example/shared/MultiScaffoldTestPage.kt (Apache-2.0).

use egui::{
    Align, Frame, Layout, Margin, Rect, ScrollArea, Sense, Ui, UiBuilder, Vec2, pos2, vec2,
};
use miuix::{
    Card, Colors, GlassTopAppBar, IconButton, Scaffold, SmallTitle, SpinnerPreference, Symbol,
    TopAppBar,
};

const LABELS: [&str; 4] = ["Top Left", "Top Right", "Bottom Left", "Bottom Right"];

#[derive(Default)]
pub(super) struct MultiScaffold {
    selected: [usize; 4],
    scroll: f32,
}

impl MultiScaffold {
    pub(super) fn show(&mut self, ui: &mut Ui, top: bool, glass: bool, blur: bool) -> bool {
        let size = ui.available_size();
        let wide = size.x >= 840. || (size.x >= 600. && size.y < 1.2 * size.x);
        let mut back = false;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if top {
            let title = "Multi-Scaffold Test";
            if glass {
                let mut bar = GlassTopAppBar::new(title)
                    .expandable(!wide)
                    .scroll_offset(self.scroll)
                    .is_content_scrolled(self.scroll > 1.);
                if blur {
                    bar = bar
                        .backdrop_texture(egui::TextureId::User(u64::MAX - 1))
                        .progressive_blur(true)
                        .foreground_filter(crate::gpu::bar_filter);
                }
                bar.show(
                    ui,
                    |nav| {
                        back = nav.icon_button(Symbol::ChevronBackward, "Back").clicked();
                    },
                    |_| {},
                );
            } else {
                let mut bar = TopAppBar::new(title).collapsed_fraction(self.scroll / 40.);
                if wide {
                    bar = bar.small();
                }
                if blur {
                    bar = bar.backdrop_texture(crate::gpu::NAV_BLUR);
                }
                bar.show(
                    ui,
                    |ui| {
                        back = ui
                            .add(IconButton::symbol(Symbol::ChevronBackward, "Back"))
                            .clicked();
                    },
                    |_| {},
                );
            }
        }
        let height = (ui.available_height() - 12.).max(2. * 104.);
        let out = ScrollArea::vertical()
            .id_salt("multi.layout")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                let (grid, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                let color = Colors::of(ui).surface_variant;
                for (index, title) in LABELS.into_iter().enumerate() {
                    let bounds = pane(grid, index, ui.pixels_per_point());
                    let mut cell = ui.new_child(
                        UiBuilder::new()
                            .id_salt(("multi.pane", index))
                            .max_rect(bounds)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    cell.shrink_clip_rect(bounds);
                    Scaffold::new()
                        .container_color(color)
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
                ui.add_space(12.);
            });
        self.scroll = out.state.offset.y;
        back
    }
}

fn pane(grid: Rect, index: usize, density: f32) -> Rect {
    // Weight rounding gives the leftover pixel to the first child.
    let half = grid.size() * (0.5 * density);
    let mid = grid.min + vec2(half.x.round(), half.y.round()) / density;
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
        CentralPanel, Context, Event, FullOutput, PointerButton, Popup, Pos2, RawInput, Shape,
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
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            };
            self.ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    self.page.show(ui, self.top, self.glass, true);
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
    fn odd_screen_pixels_are_shared_without_overlaps_or_gaps() {
        let grid = Rect::from_min_size(pos2(4., 8.), vec2(721. / 1.75, 1301. / 1.75));
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| pane(grid, i, 1.75));
        assert_eq!(a.right(), b.left());
        assert_eq!(a.bottom(), c.top());
        assert_eq!(a.max, d.min);
        assert_eq!(a.union(b).union(c).union(d), grid);
        assert_eq!((a.width() * 1.75).round(), 361.);
    }
}
