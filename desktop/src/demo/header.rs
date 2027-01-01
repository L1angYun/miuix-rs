// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from PageUtils.kt, MainPage.kt and IconPage.kt (Apache-2.0).

use super::{LABELS, Options, Pages};
use crate::routes::header::{
    TitleMotion, bar_dimensions, glass_material, glass_scroll, header_visible,
};
use egui::{Rect, ScrollArea, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use miuix::{
    Colors, GlassTopAppBar, IconButton, OverscrollArea, OverscrollAreaOutput, Symbol, TopAppBar,
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(super) struct PrimaryHeader {
    pub(super) page: usize,
    pub(super) sub: usize,
    pub(super) enabled: bool,
    pub(super) wide: bool,
    pub(super) glass: bool,
    pub(super) blur: bool,
    /// Primary chrome fades out while the sidebar becomes a centered capsule.
    pub(super) primary_title_alpha: f32,
    /// Logical starting edge of the capsule on a pushed page.
    pub(super) center_obstruction_start: Option<f32>,
    /// Remaining safe space above the action row, in logical points.
    pub(super) inset: f32,
    /// Actual lower navigation clearance, including its safe gap.
    pub(super) bottom: f32,
}

#[derive(Clone, Copy)]
struct Layout {
    fixed: f32,
    travel: f32,
    height_change: f32,
}

enum PrimaryList {
    Home(OverscrollAreaOutput<bool>),
    Native(egui::scroll_area::ScrollAreaOutput<bool>),
}

impl Layout {
    fn height(self, offset: f32) -> f32 {
        self.fixed + (self.height_change - offset).max(0.)
    }

    fn list_padding(self, offset: f32) -> f32 {
        // ScrollArea translates by the combined title and body offset.
        // Scaffold keeps the first row below the compact subtitle while
        // the large title consumes the rest of its collapse distance.
        self.fixed + self.height_change.max(offset.min(self.travel))
    }
}

impl PrimaryHeader {
    fn title(&self) -> &'static str {
        match self.sub {
            1 => "Theme Settings",
            2 => "About",
            3 => "Third Party Licenses",
            _ if self.page == 3 => "Text Style",
            _ => LABELS[self.page],
        }
    }

    fn subtitle(&self) -> &'static str {
        if self.page == 4 && self.sub == 0 {
            concat!("v", env!("CARGO_PKG_VERSION"))
        } else {
            ""
        }
    }

    fn glass_bar(&self) -> GlassTopAppBar<'static> {
        let mut bar = GlassTopAppBar::new(self.title())
            // Pinned bars must not resume a compact title's unfinished fade.
            .id_salt((self.page, self.sub, self.wide))
            .subtitle(self.subtitle())
            .top_inset(self.inset)
            .expandable(!self.wide);
        // AppContent overrides the title alpha and clears the obstruction
        // for Route.Main only. Pushed pages retain a visible leading title.
        if self.sub == 0 {
            bar = bar.title_alpha(self.primary_title_alpha);
        } else if let Some(start) = self.center_obstruction_start {
            bar = bar.center_obstruction_start(start);
        }
        bar
    }

    fn layout(&self, ui: &Ui) -> Layout {
        if self.sub == 2 {
            // About measures and paints its own pinned title and scrolling logo.
            return Layout {
                fixed: crate::settings::Settings::about_bar_height(ui, self.inset),
                travel: 0.,
                height_change: 0.,
            };
        }
        if !self.enabled {
            return Layout {
                fixed: self.inset,
                travel: 0.,
                height_change: 0.,
            };
        }
        let (fixed, height_change) = bar_dimensions(
            ui,
            self.title(),
            self.subtitle(),
            self.inset,
            self.glass,
            self.wide,
        );
        // With larger type the compact Settings subtitle can extend below
        // the icon row. This limits the height change, but TopAppBar.kt
        // still sets heightOffsetLimit from the whole large title column.
        let travel = if self.wide || self.subtitle().is_empty() {
            height_change
        } else if self.glass {
            self.glass_bar().title_travel(ui)
        } else {
            TopAppBar::new(self.title())
                .subtitle(self.subtitle())
                .title_travel(ui)
        };
        Layout {
            fixed,
            travel,
            height_change,
        }
    }

    pub(super) fn show(
        self,
        ui: &mut Ui,
        catalog: &mut Pages,
        options: &mut Options,
        content: impl FnOnce(&mut Ui, &mut Pages),
    ) -> bool {
        let view = ui.max_rect();
        let layout = self.layout(ui);
        let key = ui.make_persistent_id(("primary-title", self.page, self.sub));
        let mut motion = ui
            .data(|d| d.get_temp::<TitleMotion>(key))
            .unwrap_or_default();
        let home = self.page == 0 && self.sub == 0;
        // Home also lays out its rows with the last measured glass title
        // padding. Keep the current tick for the title and list travel.
        let offset = motion.offset(ui, layout.travel, self.glass);
        let icons = self.page == 1 && self.sub == 0;
        if icons {
            catalog.icon_viewport(
                view,
                self.inset,
                if self.enabled { layout.height(0.) } else { 0. },
                layout.travel,
            );
        }
        let mut item_sizes = Vec::new();
        let draw = |list: &mut Ui| {
            list.set_width(view.width());
            if self.sub != 2 {
                // egui interprets set_min_height from the cursor, so reserve
                // the viewport before laying out rows, never after them.
                list.set_min_height(view.height() + layout.travel);
                list.add_space(layout.list_padding(offset));
            }
            content(list, catalog);
            if self.sub != 2 {
                if home {
                    item_sizes = crate::home::item_sizes(list);
                }
                // Home measures its last spacer. LicensePage already ends
                // with the 12dp gap after its final dependency card.
                let needs_spacer = item_sizes.is_empty() && self.sub != 3;
                list.add_space(self.bottom + if needs_spacer { 12. } else { 0. });
            }
            TitleMotion::wheel_pending(list)
        };
        let salt = ("content", self.page, self.sub);
        // A keyed replay jump moves only the LazyColumn. Unlike a wheel
        // gesture, it leaves the expanded title and its padding in place.
        let section = home.then(super::bar_snapshots::section::offset).flatten();
        let mut out = if home {
            PrimaryList::Home(
                OverscrollArea::vertical()
                    .id_salt(salt)
                    .scroll_offset(section.unwrap_or(offset))
                    .collapsing_header(layout.travel)
                    // Desktop touch slop is measured in physical pixels.
                    .touch_slop(18. / ui.pixels_per_point())
                    .show(ui, draw),
            )
        } else {
            PrimaryList::Native(
                ScrollArea::vertical()
                    .animated(!icons || ui.style().animation_time > 0.)
                    .id_salt(salt)
                    .vertical_scroll_offset(offset)
                    .min_scrolled_height(0.)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .auto_shrink([false, false])
                    .show(ui, draw),
            )
        };
        // Pan and inertia run before Home layout. Wheel events are consumed
        // after the rows, so only their distance is absent from this paint.
        let (list_offset, offset, stretch) = match &out {
            PrimaryList::Home(list) => {
                let painted = (list.scroll.state.offset.y - list.wheel_delta).max(0.);
                let title = if section.is_some() { 0. } else { painted };
                (painted, title, list.overscroll_offset)
            }
            PrimaryList::Native(list) if icons => (
                offset,
                catalog.icon_jump_header(ui, offset, layout.travel, list),
                0.,
            ),
            PrimaryList::Native(_) => (offset, offset, 0.),
        };
        let visible = layout.height(offset);
        let (opacity, scale, blur) = if icons {
            catalog.icon_header_transition(ui.ctx())
        } else {
            (1., 1., 0.)
        };
        let search_slot = icons.then(|| catalog.icon_search_rect(offset)).flatten();
        let track_top = search_slot.map_or(visible, |slot| slot.bottom() - view.top());
        let mut chrome = ui.new_child(
            UiBuilder::new()
                .id_salt(("primary-header", self.page, self.sub, self.wide))
                .max_rect(view),
        );
        chrome.spacing_mut().item_spacing = Vec2::ZERO;
        if opacity < 1. || scale < 1. {
            chrome.disable();
            chrome.set_opacity(ui.opacity());
        }
        chrome.multiply_opacity(opacity);
        let track = [track_top, self.bottom];
        let title = match &mut out {
            PrimaryList::Home(list) => {
                motion.finish_overscroll(&mut chrome, key, list, list_offset, track, &item_sizes)
            }
            PrimaryList::Native(list) => {
                motion.finish(&mut chrome, key, list, list_offset, track, &item_sizes)
            }
        };
        // Preserve a jump requested by the icon index. Otherwise the title
        // responds to a wheel impulse even before the list is remeasured.
        let offset = if offset == list_offset { title } else { offset };
        let visible = layout.height(offset);
        if !self.enabled || opacity <= 0. {
            return false;
        }

        let rect = Rect::from_min_size(view.min, vec2(view.width(), visible));
        // Include the classic icon search launcher and glass gradient in
        // the painted extent. The list above must still retain its position.
        let search_slot = if offset != list_offset && search_slot.is_some() {
            catalog.icon_search_rect(offset)
        } else {
            search_slot
        };
        let footprint = search_slot.map_or(rect, |slot| rect.union(slot));
        if !header_visible(&chrome, footprint, self.glass, self.blur) {
            return false;
        }
        chrome.interact(
            footprint,
            key.with("shield"),
            Sense::click_and_drag() - Sense::focusable_noninteractive(),
        );
        let back = if self.sub == 2 {
            // About paints the band and title from its measured logo spacer.
            // BackNavigationIcon stays above that layer, in the 52 dp row.
            let (padding, side) = if self.glass {
                (
                    GlassTopAppBar::HORIZONTAL_PADDING,
                    GlassTopAppBar::BUTTON_SIZE,
                )
            } else {
                (16., 40.)
            };
            let inset = padding + side * 0.5;
            let center = pos2(
                if chrome.layout().prefer_right_to_left() {
                    view.right() - inset
                } else {
                    view.left() + inset
                },
                view.top() + self.inset + 26.,
            );
            // Ui::put uses a centered layout that loses the reading direction.
            let mut nav = chrome.new_child(
                UiBuilder::new().max_rect(Rect::from_center_size(center, Vec2::splat(side))),
            );
            if self.glass {
                let alpha = chrome.ctx().animate_bool_with_time(
                    key.with("about.material"),
                    list_offset > 0.,
                    if chrome.style().animation_time > 0. {
                        0.35
                    } else {
                        0.
                    },
                );
                let mut button = miuix::GlassIconButton::new(Symbol::ChevronBackward, "Back")
                    .icon_size(28.)
                    .content_color(Colors::of(&chrome).on_surface)
                    .surface_alpha(alpha);
                if self.blur {
                    button = button.backdrop_texture(egui::TextureId::User(u64::MAX - 1));
                }
                nav.add(button).clicked()
            } else {
                let button = IconButton::symbol(Symbol::Back, "Back")
                    .content_color(Colors::of(&chrome).on_background);
                nav.add(button).clicked()
            }
        } else if self.glass {
            let threshold = if self.page < 2 {
                0.
            } else {
                1. / ui.pixels_per_point()
            };
            let under = list_offset > layout.travel + threshold;
            let bar = glass_scroll(
                glass_material(self.glass_bar(), self.blur),
                offset,
                layout.travel,
                under,
            )
            .overscroll_offset(stretch);
            let mut back = false;
            let layer = (opacity < 1. || scale < 1. || blur > 0.).then(|| {
                chrome.set_opacity(ui.opacity());
                chrome.painter().add(egui::Shape::Noop)
            });
            bar.show(
                &mut chrome,
                |nav| {
                    if self.sub != 0 {
                        back = nav.icon_button(Symbol::ChevronBackward, "Back").clicked();
                    }
                },
                |slot| {
                    if self.sub == 0 && self.page == 0 {
                        let _ = options.glass(slot, self.blur);
                    } else if icons && slot.icon_button(Symbol::Search, "Search icons").clicked() {
                        catalog.toggle_search();
                        slot.ctx().request_repaint();
                    }
                },
            );
            if let Some(slot) = layer {
                // Keep the title's animation ID and the launcher hit target
                // stable throughout entry, cancellation and dismissal.
                let transform = egui::emath::TSTransform {
                    scaling: scale,
                    translation: rect.center().to_vec2() * (1. - scale),
                };
                chrome.ctx().graphics_mut(|g| {
                    let list = g.entry(chrome.layer_id());
                    list.transform_range(slot, list.next_idx(), transform);
                });
                // GlassSearchOverlay.kt uses a physical 50px blur independent
                // of the whole-page fade. Apply opacity once to the group.
                crate::gpu::popup_filter(chrome.painter(), slot, rect, opacity, 50. * blur);
            }
            back
        } else {
            let colors = Colors::of(&chrome);
            let mut bar = TopAppBar::new(self.title())
                .subtitle(self.subtitle())
                .expandable(!self.wide)
                .collapsed_fraction(offset / layout.travel.max(1.));
            if self.sub != 0
                && let Some(start) = self.center_obstruction_start
            {
                bar = bar.center_obstruction_start(start);
            }
            if self.blur {
                bar = bar.backdrop_texture(crate::gpu::NAV_BLUR);
            }
            let (inset, _) =
                chrome.allocate_exact_size(vec2(view.width(), self.inset), Sense::hover());
            chrome.painter().rect_filled(inset, 0., colors.surface);
            let mut back = false;
            bar.show(
                &mut chrome,
                |nav| {
                    if self.sub != 0 {
                        back = nav
                            .add(
                                IconButton::symbol(Symbol::Back, "Back")
                                    .content_color(colors.on_background),
                            )
                            .clicked();
                    }
                },
                |actions| {
                    if self.page == 0 && self.sub == 0 {
                        let _ = options.classic(actions);
                    }
                },
            );
            back
        };
        if search_slot.is_some() {
            catalog.icon_search_bar(&mut chrome, offset);
        }
        back
    }
}
