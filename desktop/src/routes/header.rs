// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ComponentPage.kt and PageUtils.kt (Apache-2.0).

use super::{Destination, NESTED_ROUTE};
use egui::{Id, Rect, ScrollArea, Sense, TextureId, Ui, UiBuilder, Vec2, vec2};
use miuix::{
    Colors, GlassTopAppBar, IconButton, LazyListScrollAdapter, Symbol, TopAppBar,
    VerticalScrollAdapter, VerticalScrollBar,
};
use std::time::Duration;

#[cfg(test)]
mod tests;
mod wheel;

#[derive(Clone, Copy, Default)]
pub(crate) struct TitleMotion {
    scroll: f32,
    travel: f32,
    scrolling: bool,
    idle_at: f64,
    snap: Option<(f64, f32)>,
    wheel: wheel::Wheel,
}

impl TitleMotion {
    // MiuixScrollBehavior settles a partial collapse after 180 ms of wheel
    // inactivity or immediately after a drag or fling. Glass content
    // padding reflects the last completed top-bar measurement.
    pub(crate) fn offset(&mut self, ui: &Ui, travel: f32, glass: bool) -> f32 {
        if self.travel != travel {
            // A pinned small bar retains only contentOffset. On return it
            // expands when the list is at the top (TopAppBar.kt). A title
            // wrapping within the same layout keeps its absolute offset.
            self.scroll = if self.scroll > self.travel {
                self.scroll - self.travel + travel
            } else {
                self.scroll.min(travel)
            };
            self.travel = travel;
            self.snap = None;
        }
        self.scroll = self.wheel.before(ui, self.scroll, travel, glass);
        let now = ui.input(|i| i.time);
        if self.scrolling || travel == 0. || self.scroll <= 0. || self.scroll >= travel {
            self.snap = None;
            return self.scroll;
        }
        if now < self.idle_at {
            self.snap = None;
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(self.idle_at - now));
            return self.scroll;
        }
        if self.snap.is_none() && !(0.01..=0.99).contains(&(self.scroll / travel)) {
            return self.scroll;
        }
        let (start, from) = *self.snap.get_or_insert((now, self.scroll));
        let target = if from < travel * 0.5 { 0. } else { travel };
        // Critically damped spring, stiffness 2500, initial velocity zero.
        let t = 50. * (now - start) as f32;
        let position = target + (from - target) * (1. + t) * (-t).exp();
        if ui.style().animation_time == 0.
            || (position - target).abs() * ui.pixels_per_point() < 0.01
        {
            self.snap = None;
            target
        } else {
            ui.ctx().request_repaint();
            position
        }
    }

    // Only a wheel event consumed by this list or an actual drag of this
    // viewport can reschedule settling. Other controls share the same input.
    fn record(&mut self, now: f64, offset: f32, wheel: bool, scrolling: bool) {
        if wheel || scrolling || self.scrolling {
            self.idle_at = now + if wheel { 0.18 } else { 0. };
            self.snap = None;
        }
        self.scroll = offset;
        self.scrolling = scrolling;
    }

    pub(crate) fn finish(
        mut self,
        ui: &mut Ui,
        key: Id,
        out: &mut egui::scroll_area::ScrollAreaOutput<bool>,
        offset: f32,
        [top, bottom]: [f32; 2],
        item_sizes: &[f32],
    ) -> f32 {
        let wheel = out.inner
            && out.state.offset.y != offset
            && ui.input(|i| i.smooth_scroll_delta.y == 0.);
        let before = out.state.offset.y;
        let title_changed = wheel || self.wheel.padding_pending();
        let extent = out.inner_rect.height();
        out.state.offset.y = self
            .wheel
            .after(ui, wheel, offset, before, self.travel, extent)
            .min((out.content_size.y - extent).max(0.));
        if before != out.state.offset.y {
            out.state.store(ui.ctx(), out.id);
        }
        // A wrapped title can exceed Margin's signed-byte range. Inset
        // only the track while retaining the list's full viewport metrics.
        let mut track = out.inner_rect;
        track.min.y += top;
        track.max.y -= bottom;
        let bar = VerticalScrollBar::new();
        let thumb = if item_sizes.is_empty() {
            bar.attach_adapter(
                ui,
                out.id,
                track,
                &mut VerticalScrollAdapter::new(
                    &mut out.state.offset.y,
                    out.content_size.y,
                    extent,
                ),
            )
        } else {
            // A LazyColumn reports only its own travel. The title is part
            // of the content padding and consumes a separate scroll range.
            let old = (offset - self.travel).max(0.);
            let mut list = old;
            let thumb = bar.attach_adapter(
                ui,
                out.id,
                track,
                &mut LazyListScrollAdapter::new(&mut list, extent, item_sizes)
                    .content_padding(top, bottom)
                    .pixels_per_point(ui.pixels_per_point()),
            );
            if old != list {
                out.state.offset.y = if list * ui.pixels_per_point() <= 0.5 {
                    0.
                } else {
                    self.travel + list
                };
                out.state.store(ui.ctx(), out.id);
            }
            thumb
        };
        if thumb.as_ref().is_some_and(|r| r.changed()) {
            out.state.store(ui.ctx(), out.id);
        }
        let dragging = ui.ctx().is_being_dragged(out.id.with("area"))
            || thumb.is_some_and(|r| r.dragged() || r.changed());
        // A drag-only sense can capture a stationary down immediately.
        // Wait for actual vertical displacement before taking over a snap.
        let scrolling = out.state.velocity().y != 0.
            || (dragging && (self.scrolling || out.state.offset.y != offset));
        self.record(ui.input(|i| i.time), out.state.offset.y, wheel, scrolling);
        ui.data_mut(|d| d.insert_temp(key, self));
        if title_changed {
            out.state.offset.y
        } else {
            offset
        }
    }
}

/// Visible pinned height and extra title travel, including the host's top
/// clearance exactly once. The small classic bar has its own pinned layout.
pub(crate) fn bar_dimensions(
    ui: &Ui,
    title: &str,
    subtitle: &str,
    inset: f32,
    glass: bool,
    wide: bool,
) -> (f32, f32) {
    let classic = || TopAppBar::new(title).subtitle(subtitle);
    if wide && !glass {
        return (inset + classic().small().expanded_height(ui), 0.);
    }
    let glass_bar = || {
        GlassTopAppBar::new(title)
            .subtitle(subtitle)
            .top_inset(inset)
    };
    // Expandable Classic and Glass share TopAppBarLayout's fixed row.
    let fixed = glass_bar().expandable(false).expanded_height(ui);
    let expanded = if wide {
        fixed
    } else if glass {
        glass_bar().expanded_height(ui)
    } else {
        inset + classic().expanded_height(ui)
    };
    (fixed, (expanded - fixed).max(0.))
}

pub(crate) fn glass_material(bar: GlassTopAppBar<'_>, blur: bool) -> GlassTopAppBar<'_> {
    if !blur {
        return bar;
    }
    let texture = TextureId::User(u64::MAX - 3);
    bar.backdrop_texture(TextureId::User(u64::MAX - 1))
        .progressive_texture(texture)
        // Capture the measured band, including the bottom slot and exit fade.
        .progressive_capture(|ui, texture, start| egui::PaintCallback {
            rect: Rect::NOTHING,
            callback: std::sync::Arc::new(crate::effects::Preview {
                config: crate::effects::Config {
                    radius: GlassTopAppBar::PROGRESSIVE_BLUR_RADIUS,
                    direction: 0,
                    start,
                    ..Default::default()
                },
                blend: 0,
                texture,
                dark: ui.visuals().dark_mode,
            }),
        })
        .progressive_blur(true)
        .foreground_filter(crate::gpu::bar_filter)
}

pub(super) struct Header {
    obstruction: Option<f32>,
    enabled: bool,
    glass: bool,
    blur: bool,
}

impl Header {
    pub(super) fn new(page: &Destination) -> Self {
        Self {
            obstruction: page.title_obstruction,
            enabled: page.show_top_app_bar,
            glass: page.glass_top,
            blur: page.blur,
        }
    }

    /// The title consumes the first part of the list's scroll range. Place
    /// the backdrop after the list, so it sees rows passing underneath it.
    pub(super) fn show(
        self,
        ui: &mut Ui,
        route: &str,
        title: &str,
        content: impl FnOnce(&mut Ui),
    ) -> bool {
        let view = ui.available_rect_before_wrap();
        let size = ui.ctx().screen_rect().size();
        let wide = size.x >= 840. || (size.x >= 600. && size.y < 1.2 * size.x);
        let (fixed, travel) = if self.enabled {
            bar_dimensions(
                ui,
                title,
                "",
                GlassTopAppBar::MIN_TOP_INSET,
                self.glass,
                wide,
            )
        } else {
            (0., 0.)
        };
        let navigation = matches!(route, NESTED_ROUTE | "Navigation test" | "Expansion detail");
        // These sections supply their own 12-point leading margin. The
        // scrollbar must respect it too, without adding it to the list twice.
        let extra = if route.ends_with("Blur")
            || matches!(route, "ColorPicker" | "ColorPalette" | "NumberPicker")
        {
            12.
        } else {
            0.
        };
        let focus_key = ui.make_persistent_id(("component-back", self.glass));
        if self.enabled
            && ui.is_enabled()
            && let Some(id) = ui.data(|d| d.get_temp::<Id>(focus_key))
        {
            // The header paints last, but Back remains first in Tab order.
            ui.memory_mut(|m| m.interested_in_focus(id, ui.layer_id()));
        }
        let motion_key = ui.make_persistent_id(("title-motion", route));
        let mut motion = ui
            .data(|d| d.get_temp::<TitleMotion>(motion_key))
            .unwrap_or_default();
        let offset = motion.offset(ui, travel, self.glass);
        let mut out = ScrollArea::vertical()
            .id_salt(route)
            .vertical_scroll_offset(offset)
            .min_scrolled_height(0.)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(fixed + travel);
                content(ui);
                // A short list can collapse the title without scrolling the
                // content past the compact header.
                ui.set_min_height(view.height() + travel);
                // Nested widgets have already seen this event. ScrollArea
                // consumes the remaining wheel delta after this closure.
                ui.input(|i| i.raw_scroll_delta.y != 0. && i.smooth_scroll_delta.y != 0.)
            });
        let height = |offset: f32| fixed + (travel - offset).max(0.);
        let offset = motion.finish(
            ui,
            motion_key,
            &mut out,
            offset,
            [height(offset) + extra, if navigation { 12. } else { 0. }],
            &[],
        );
        if !self.enabled {
            return false;
        }
        let mut header = ui.new_child(UiBuilder::new().id_salt("component-header").max_rect(view));
        header.spacing_mut().item_spacing = Vec2::ZERO;
        // Cover both click and drag targets behind the material. Wheel
        // scrolling remains available and Back paints above this shield.
        header.interact(
            Rect::from_min_size(view.min, vec2(view.width(), height(offset))),
            header.id().with("cover"),
            Sense::click_and_drag() - Sense::focusable_noninteractive(),
        );
        let colors = Colors::of(&header);
        let mut back = None;
        if self.glass {
            let mut bar = GlassTopAppBar::new(title).expandable(!wide);
            if let Some(x) = self.obstruction {
                bar = bar.center_obstruction_start(x);
            }
            let bar = glass_material(bar, self.blur);
            // ComponentPage uses canScrollBackward; Navigation uses the
            // scroll behavior's one-point threshold after title collapse.
            bar.scroll_offset(offset)
                .is_content_scrolled(offset > travel + f32::from(navigation))
                .show(
                    &mut header,
                    |nav| back = Some(nav.icon_button(Symbol::ChevronBackward, "Back")),
                    |_| {},
                );
        } else {
            let mut classic = TopAppBar::new(title);
            classic = if wide {
                classic.small()
            } else {
                classic.collapsed_fraction(offset / travel.max(1.))
            };
            if self.blur {
                classic = classic.backdrop_texture(crate::gpu::NAV_BLUR);
            }
            let (inset, _) = header.allocate_exact_size(
                vec2(view.width(), GlassTopAppBar::MIN_TOP_INSET),
                Sense::hover(),
            );
            header.painter().rect_filled(inset, 0., colors.surface);
            classic.show(
                &mut header,
                |ui| {
                    back = Some(
                        ui.add(
                            IconButton::symbol(Symbol::Back, "Back")
                                .content_color(colors.on_background),
                        ),
                    )
                },
                |_| {},
            );
        }
        back.is_some_and(|hit| {
            ui.data_mut(|d| d.insert_temp(focus_key, hit.id));
            hit.clicked()
        })
    }
}
