// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ComponentPage.kt and PageUtils.kt (Apache-2.0).

use super::{Destination, NESTED_ROUTE};
use egui::{Id, Rect, ScrollArea, Sense, TextureId, Ui, UiBuilder, Vec2, vec2};
use miuix::{
    Colors, GlassTopAppBar, IconButton, LazyListScrollAdapter, ScrollEndHaptic, Symbol, TopAppBar,
    VerticalScrollAdapter, VerticalScrollBar,
};
use std::time::Duration;

#[cfg(test)]
mod haptic_tests;
#[cfg(test)]
mod input_tests;
mod measure;
#[cfg(test)]
mod tests;
mod wheel;

const WHEEL_SETTLE_DELAY: f64 = 0.18;

#[derive(Clone, Copy, Default)]
pub(crate) struct TitleMotion {
    scroll: f32,
    travel: f32,
    scrolling: bool,
    idle_at: f64,
    snap: Option<(f64, f32)>,
    wheel: wheel::Wheel,
    boundary: ScrollEndHaptic,
    corrected_velocity: f32,
}

// Match egui's 100 ms velocity window, but keep the owned release
// position available separately from any later hover in its input batch.
#[derive(Clone)]
struct DragSamples {
    positions: egui::util::History<f32>,
    stationary: Option<egui::scroll_area::State>,
}

impl Default for DragSamples {
    fn default() -> Self {
        Self {
            positions: egui::util::History::new(2..1000, 0.1),
            stationary: None,
        }
    }
}

impl TitleMotion {
    // MiuixScrollBehavior settles a partial collapse after 180 ms of wheel
    // inactivity or immediately after a drag or fling. Glass content
    // padding reflects the last completed top-bar measurement.
    pub(crate) fn offset(&mut self, ui: &Ui, travel: f32, glass: bool) -> f32 {
        if self.travel != travel {
            // A pinned bar retains only contentOffset. On return it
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
        let previous = self.scroll;
        self.scroll = self.wheel.before(ui, previous, travel, glass);
        // TopAppBar.kt restarts its idle delay on each consumed title
        // displacement, including the final tick of a line-wheel tween.
        // A glass title can move while its list padding is still deferred.
        if self.wheel.padding_pending() || previous.min(travel) != self.scroll.min(travel) {
            self.idle_at = ui.input(|i| i.time) + WHEEL_SETTLE_DELAY;
            self.snap = None;
        }
        if self.scrolling || travel == 0. || self.scroll <= 0. || self.scroll >= travel {
            self.snap = None;
            return self.scroll;
        }
        // TopAppBar.kt ignores the final one percent at either end. There
        // is no idle animation to wake up for in that range.
        if self.snap.is_none() && !(0.01..=0.99).contains(&(self.scroll / travel)) {
            return self.scroll;
        }
        let (now, predicted_dt) = ui.input(|i| (i.time, i.predicted_dt));
        if now < self.idle_at {
            self.snap = None;
            // egui subtracts one predicted frame from delayed requests.
            // Wake at the idle deadline even inside that last frame.
            let prediction = Duration::try_from_secs_f32(predicted_dt).unwrap_or_default();
            ui.ctx().request_repaint_after(
                Duration::from_secs_f64(self.idle_at - now).saturating_add(prediction),
            );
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
    fn record(&mut self, ui: &Ui, offset: f32, wheel: bool, scrolling: bool) {
        if wheel || scrolling || self.scrolling {
            self.idle_at = ui.input(|i| i.time) + if wheel { WHEEL_SETTLE_DELAY } else { 0. };
            self.snap = None;
        }
        self.scroll = offset;
        self.scrolling = scrolling;
    }

    // ScrollArea integrates velocity after laying out its children. Keep
    // that order and use the same friction only for a contaminated release.
    fn kinetic(
        &mut self,
        ui: &Ui,
        out: &mut egui::scroll_area::ScrollAreaOutput<bool>,
        offset: f32,
        dragging: bool,
        wheel: bool,
    ) -> f32 {
        use egui::{Event, PointerButton};
        let area = out.id.with("area");
        if dragging {
            self.corrected_velocity = 0.;
            let (time, y) = ui.input(|i| (i.time, i.pointer.latest_pos().map(|p| p.y)));
            let started = ui.ctx().drag_started_id() == Some(area);
            ui.data_mut(|data| {
                let samples = data.get_temp_mut_or_default::<DragSamples>(area);
                if started {
                    samples.positions.clear();
                    samples.stationary = None;
                }
                if let Some(y) = y {
                    samples.positions.add(time, y);
                }
                if out.state.velocity().y == 0. {
                    samples.stationary = Some(out.state);
                }
            });
            return out.state.velocity().y;
        }
        if wheel || !ui.is_enabled() {
            self.corrected_velocity = 0.;
        }
        if ui.ctx().drag_stopped_id() == Some(area) {
            let (time, up, mut initial, cancelled) = ui.input(|input| {
                let mut events = input.events.iter();
                let up = events.find_map(|event| match event {
                    Event::PointerButton {
                        button: PointerButton::Primary,
                        pressed: false,
                        pos,
                        ..
                    } => Some(pos.y),
                    _ => None,
                });
                let moved_after = events.any(|event| {
                    matches!(event, Event::PointerMoved(_) | Event::PointerButton { .. })
                });
                let cancelled = !input.focused
                    || up.is_none()
                    || input.events.iter().any(|event| {
                        matches!(
                            event,
                            Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            } | Event::WindowFocused(false)
                        )
                    });
                (
                    input.time,
                    up.filter(|_| moved_after),
                    input.pointer.velocity().y,
                    cancelled,
                )
            });
            let samples = ui.data_mut(|data| data.remove_temp::<DragSamples>(area));
            if !wheel && (up.is_some() || cancelled) {
                let mut samples = samples.unwrap_or_default();
                initial = 0.;
                if let Some(y) = up.filter(|y| ui.is_enabled() && !cancelled && y.is_finite()) {
                    samples.positions.add(time, y);
                    if samples.positions.len() >= 3 && samples.positions.duration() > 0.01 {
                        initial = samples.positions.velocity().unwrap_or_default();
                    }
                }
                // egui's kinetic velocity is private. Restore the last
                // non-flinging state to remove both the wrong first step
                // and its stored momentum without touching global input.
                out.state = samples.stationary.unwrap_or_else(|| {
                    // A drag can interrupt a previous fling before egui
                    // clears its velocity. Rebuild the area's hit rectangle.
                    ui.ctx().request_discard("Restore interrupted scroll area");
                    Default::default()
                });
                out.state.offset.y = offset;
                self.corrected_velocity = initial;
                if initial == 0. {
                    out.state.store(ui.ctx(), out.id);
                }
            }
            self.boundary.begin_fling(initial);
        }
        if self.corrected_velocity == 0. {
            return out.state.velocity().y;
        }
        let dt = ui.input(|i| i.stable_dt.clamp(0., 0.1));
        let speed = self.corrected_velocity.abs();
        let velocity = if speed < 20. {
            0.
        } else {
            self.corrected_velocity.signum() * (speed - 1000. * dt).max(0.)
        };
        let next = offset - velocity * dt;
        let max = (out.content_size.y - out.inner_rect.height()).max(0.);
        out.state.offset.y = next.clamp(0., max);
        out.state.store(ui.ctx(), out.id);
        self.corrected_velocity = if out.state.offset.y == next {
            velocity
        } else {
            0.
        };
        if self.corrected_velocity != 0. || out.state.offset.y != offset {
            ui.ctx().request_repaint();
        }
        velocity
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
        let list_drag = ui.ctx().is_being_dragged(out.id.with("area"));
        let first_pass = self.boundary.begin_frame(ui.ctx());
        let velocity = if first_pass {
            self.kinetic(ui, out, offset, list_drag, wheel)
        } else if self.corrected_velocity != 0. {
            self.corrected_velocity
        } else {
            out.state.velocity().y
        };
        let before = out.state.offset.y;
        let title_changed = wheel || self.wheel.padding_pending();
        let extent = out.inner_rect.height();
        out.state.offset.y = self
            .wheel
            .after(ui, wheel, offset, before, self.travel, extent)
            .min((out.content_size.y - extent).max(0.));
        // A wrapped title can exceed Margin's signed-byte range. Inset
        // only the track while retaining the list's full viewport metrics.
        let mut track = out.inner_rect;
        track.min.y += top;
        track.max.y -= bottom;
        let bar = VerticalScrollBar::new();
        let thumb = if !ui.is_rect_visible(track)
            && !ui.ctx().is_being_dragged(out.id.with("miuix-thumb"))
        {
            None
        } else if item_sizes.is_empty() {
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
            }
            thumb
        };
        if before != out.state.offset.y || thumb.as_ref().is_some_and(|r| r.changed()) {
            out.state.store(ui.ctx(), out.id);
        }
        let thumb_drag = thumb.is_some_and(|r| r.dragged() || r.changed());
        let dragging = list_drag || thumb_drag;
        if first_pass && (dragging || wheel || velocity != 0.) {
            // Observe the list itself, before wheel interpolation or thumb
            // correction. A jump, snap or drag alone is never a post-fling.
            if !thumb_drag {
                self.boundary
                    .on_pre_scroll((offset - before) * ui.pixels_per_point());
            }
            if dragging || wheel || !ui.is_enabled() {
                self.corrected_velocity = 0.;
                self.boundary.begin_fling(0.);
            } else {
                // With hidden egui scrollbars the offset is clamped but
                // the remaining finger velocity continues to decay.
                let max = out.content_size.y - extent;
                if max > 0. && ((velocity > 0. && before <= 0.) || (velocity < 0. && before >= max))
                {
                    self.boundary.finish_overscroll(ui.ctx(), out.id, velocity);
                }
            }
        }
        // A drag-only sense can capture a stationary down immediately.
        // Wait for actual vertical displacement before taking over a snap.
        let scrolling =
            velocity != 0. || (dragging && (self.scrolling || out.state.offset.y != offset));
        self.record(ui, out.state.offset.y, wheel, scrolling);
        ui.data_mut(|d| *d.get_temp_mut_or_default::<Self>(key) = self);
        if title_changed {
            out.state.offset.y
        } else {
            offset
        }
    }
}

/// Visible pinned height and extra title travel, including the host's top
/// clearance exactly once. PageUtils.kt uses the regular TopAppBar with
/// expandable=false on wide screens, including its bottom padding.
pub(crate) fn bar_dimensions(
    ui: &Ui,
    title: &str,
    subtitle: &str,
    inset: f32,
    glass: bool,
    wide: bool,
) -> (f32, f32) {
    measure::cached(ui, title, subtitle, inset, glass, wide, || {
        let height = |expandable| {
            if glass {
                GlassTopAppBar::new(title)
                    .subtitle(subtitle)
                    .top_inset(inset)
                    .expandable(expandable)
                    .expanded_height(ui)
            } else {
                inset
                    + TopAppBar::new(title)
                        .subtitle(subtitle)
                        .expandable(expandable)
                        .expanded_height(ui)
            }
        };
        let fixed = height(false);
        let travel = if wide {
            0.
        } else {
            // The library reports egui grid coordinates, but Compose's
            // heightOffsetLimit is the integer height of the large group.
            miuix::typography::platform_dp(ui, (height(true) - fixed).max(0.))
        };
        (fixed, travel)
    })
}

/// Keep the real list offset for the buttons. When all title travel has
/// been consumed, the glass bar can skip measuring its expanded text.
pub(crate) fn glass_scroll(
    bar: GlassTopAppBar<'_>,
    offset: f32,
    travel: f32,
    overlap: bool,
) -> GlassTopAppBar<'_> {
    let bar = bar.scroll_offset(offset).is_content_scrolled(overlap);
    if travel > 0. && offset >= travel {
        bar.collapsed_fraction(1.)
    } else {
        bar
    }
}

pub(crate) fn header_visible(ui: &Ui, mut bounds: Rect, glass: bool, blur: bool) -> bool {
    if glass {
        bounds.max.y += if blur {
            GlassTopAppBar::PROGRESSIVE_BLUR_OVERHANG
        } else {
            GlassTopAppBar::BAND_OVERHANG
        };
    }
    ui.is_visible() && ui.clip_rect().intersect(bounds).is_positive()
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
        let motion_key = ui.make_persistent_id(("title-motion", route));
        let mut motion = ui
            .data(|d| d.get_temp::<TitleMotion>(motion_key))
            .unwrap_or_default();
        let offset = motion.offset(ui, travel, self.glass);
        let height = |offset: f32| fixed + (travel - offset).max(0.);
        let bounds = |offset| Rect::from_min_size(view.min, vec2(view.width(), height(offset)));
        let focus_key = ui.make_persistent_id(("component-back", self.glass, wide));
        if self.enabled
            && ui.is_enabled()
            && header_visible(ui, bounds(offset), self.glass, self.blur)
            && let Some(id) = ui.data(|d| d.get_temp::<Id>(focus_key))
        {
            // The header paints last, but Back remains first in Tab order.
            ui.memory_mut(|m| m.interested_in_focus(id, ui.layer_id()));
        }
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
        let offset = motion.finish(
            ui,
            motion_key,
            &mut out,
            offset,
            [height(offset) + extra, if navigation { 12. } else { 0. }],
            &[],
        );
        if !self.enabled || !header_visible(ui, bounds(offset), self.glass, self.blur) {
            return false;
        }
        let mut header = ui.new_child(
            UiBuilder::new()
                .id_salt(("component-header", wide))
                .max_rect(view),
        );
        header.spacing_mut().item_spacing = Vec2::ZERO;
        // Cover both click and drag targets behind the material. Wheel
        // scrolling remains available and Back paints above this shield.
        header.interact(
            bounds(offset),
            header.id().with("cover"),
            Sense::click_and_drag() - Sense::focusable_noninteractive(),
        );
        let mut back = None;
        if self.glass {
            let mut bar = GlassTopAppBar::new(title).expandable(!wide);
            if let Some(x) = self.obstruction {
                bar = bar.center_obstruction_start(x);
            }
            let bar = glass_material(bar, self.blur);
            // ComponentPage uses canScrollBackward; Navigation uses the
            // scroll behavior's one-physical-pixel overlap threshold.
            let threshold = if navigation {
                1. / ui.pixels_per_point()
            } else {
                0.
            };
            glass_scroll(bar, offset, travel, offset > travel + threshold).show(
                &mut header,
                |nav| back = Some(nav.icon_button(Symbol::ChevronBackward, "Back")),
                |_| {},
            );
        } else {
            let colors = Colors::of(&header);
            let mut classic = TopAppBar::new(title)
                .expandable(!wide)
                .collapsed_fraction(offset / travel.max(1.));
            if let Some(x) = self.obstruction {
                classic = classic.center_obstruction_start(x);
            }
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
            ui.data_mut(|d| *d.get_temp_mut_or_insert_with(focus_key, || hit.id) = hit.id);
            hit.clicked()
        })
    }
}
