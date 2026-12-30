// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ComponentPage.kt and PageUtils.kt (Apache-2.0).

use super::{Destination, NESTED_ROUTE};
use egui::{Id, Rect, ScrollArea, Sense, TextureId, Ui, UiBuilder, Vec2, vec2};
use miuix::appbar::{TopAppBarScroll, TopAppBarState};
use miuix::{
    Colors, GlassTopAppBar, IconButton, LazyListScrollAdapter, LineWheel, ScrollEndHaptic, Symbol,
    TopAppBar, VerticalScrollAdapter, VerticalScrollBar,
};

#[cfg(test)]
mod haptic_tests;
#[cfg(test)]
mod input_tests;
mod measure;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default)]
pub(crate) struct TitleMotion {
    state: TopAppBarState,
    wheel: LineWheel,
    boundary: ScrollEndHaptic,
    corrected_velocity: f32,
    // scrollToItem moves just the list. Keep its displacement out of the
    // combined title range until the next gesture finishes collapsing it.
    list_only: f32,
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
    // Read after nested controls. A smoothed point event can still move
    // the title after its raw packet is gone. finish() checks that this
    // viewport actually spent the remaining delta before arming a snap.
    pub(crate) fn wheel_pending(ui: &Ui) -> bool {
        ui.input(|i| i.smooth_scroll_delta.y != 0.)
    }

    // MiuixScrollBehavior settles a partial collapse after 180 ms of wheel
    // inactivity or immediately after a drag or fling. A host measuring
    // the list first supplies the last completed title padding.
    pub(crate) fn offset(&mut self, ui: &Ui, travel: f32, defer_padding: bool) -> f32 {
        self.state.set_travel(travel);
        let previous = self.state.scroll_offset() + self.list_only;
        let travel = travel + self.list_only;
        let next = self.wheel.before(ui, previous, travel, defer_padding);
        // Include the last line-wheel tick, even while glass padding waits
        // for the next measure. The clock itself belongs to the library.
        let logical = self.wheel.pending_offset().unwrap_or(next);
        if self.wheel.padding_pending() || previous.min(travel) != logical.min(travel) {
            // An extra layout may still see the old, fully expanded padding.
            // Only the logical partial title can arm its idle timer.
            self.record_position(ui, logical, TopAppBarScroll::Wheel);
            return next;
        }
        if previous != next {
            self.record_position(ui, next, TopAppBarScroll::Idle);
        }
        self.state.advance(ui) + self.list_only
    }

    fn record_position(&mut self, ui: &Ui, offset: f32, input: TopAppBarScroll) {
        if self.list_only > 0. {
            // Downward motion returns the body to its start first. Upward
            // motion consumes the title before advancing the list again.
            let title = self.state.scroll_offset();
            let previous = title + self.list_only;
            self.list_only = self.list_only.min((offset - title).max(0.));
            // onPostScroll only re-arms the wheel timer when heightOffset
            // changes. Returning through the body leaves that clock alone.
            if input == TopAppBarScroll::Wheel
                && title < self.state.travel()
                && offset >= title
                && offset < previous
            {
                return;
            }
            // Pinning the bar sets travel to zero. It does not turn a
            // programmatic list position into nested scrolling.
            if offset > self.list_only && offset - self.list_only >= self.state.travel() {
                self.list_only = 0.;
            }
        }
        self.state.record(ui, self.title_at(offset), input);
    }

    fn stop_for_jump(&mut self) {
        // ScrollArea cancels its own inertia when applying a target.
        // Cancel our repaired release and pending line motion as well.
        self.corrected_velocity = 0.;
        self.boundary.begin_fling(0.);
        self.wheel.stop_for_jump();
    }

    fn position_list(&mut self, target: f32) {
        self.stop_for_jump();
        let title = -self.state.height_offset();
        if title < self.state.travel()
            || (self.state.travel() == 0. && self.state.content_offset() == 0.)
        {
            self.list_only = (target - title).max(0.);
        }
    }

    fn title_at(&self, offset: f32) -> f32 {
        (offset - self.list_only).max(0.)
    }

    fn record(&mut self, ui: &Ui, offset: f32, wheel: bool, scrolling: bool) {
        let input = if scrolling {
            TopAppBarScroll::Active
        } else if wheel {
            TopAppBarScroll::Wheel
        } else {
            TopAppBarScroll::Idle
        };
        self.record_position(ui, offset, input);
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
            let started = ui.ctx().drag_started_id() == Some(area);
            let (time, y, down) = ui.input(|i| {
                let p = &i.pointer;
                let down = if started && p.primary_pressed() {
                    p.press_origin().map(|origin| (origin.y, p.delta().y))
                } else {
                    None
                };
                (i.time, p.latest_pos().map(|p| p.y), down)
            });
            // ScrollArea's drag-only response starts on DOWN and applies
            // the whole frame delta, including any hover before the press.
            // Recompute from the press, even if that delta hit a boundary.
            if let (Some(y), Some((origin, delta))) = (y, down)
                && !out.inner
                && ui.is_enabled()
                && y - origin != delta
            {
                let max = (out.content_size.y - out.inner_rect.height()).max(0.);
                if out.state.offset.y == (offset - delta).clamp(0., max) {
                    out.state.offset.y = (offset - (y - origin)).clamp(0., max);
                    out.state.store(ui.ctx(), out.id);
                }
            }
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

    // Both hosts share wheel timing, deferred title padding and the lazy
    // scrollbar. Only native ScrollArea needs the kinetic release repair.
    fn update_list(
        &mut self,
        ui: &mut Ui,
        out: &mut egui::scroll_area::ScrollAreaOutput<bool>,
        offset: f32,
        [top, bottom]: [f32; 2],
        item_sizes: &[f32],
        wheel: bool,
    ) -> bool {
        let before = out.state.offset.y;
        let extent = out.inner_rect.height();
        out.state.offset.y = self
            .wheel
            .after(
                ui,
                wheel,
                offset,
                before,
                self.state.travel() + self.list_only,
                extent,
            )
            .min((out.content_size.y - extent).max(0.));
        // A wrapped title can exceed Margin's signed-byte range. Inset
        // only the track while retaining the list's full viewport metrics.
        let mut track = out.inner_rect;
        track.min.y += top;
        track.max.y -= bottom;
        let bar = VerticalScrollBar::new().track_padding_f32(egui::epaint::MarginF32 {
            top,
            bottom,
            ..Default::default()
        });
        let thumb = if !ui.is_rect_visible(track)
            && !ui.ctx().is_being_dragged(out.id.with("miuix-thumb"))
        {
            None
        } else if item_sizes.is_empty() {
            bar.attach_adapter(
                ui,
                out.id,
                out.inner_rect,
                &mut VerticalScrollAdapter::new(
                    &mut out.state.offset.y,
                    out.content_size.y,
                    extent,
                ),
            )
        } else {
            // A LazyColumn reports only its own travel. The title is part
            // of the content padding and consumes a separate scroll range.
            let old = (offset - self.state.travel()).max(0.);
            let mut list = old;
            let thumb = bar.attach_adapter(
                ui,
                out.id,
                out.inner_rect,
                &mut LazyListScrollAdapter::new(&mut list, extent, item_sizes)
                    .content_padding(top, bottom)
                    .pixels_per_point(ui.pixels_per_point()),
            );
            if old != list {
                out.state.offset.y = if list * ui.pixels_per_point() <= 0.5 {
                    0.
                } else {
                    self.state.travel() + list
                };
            }
            thumb
        };
        if before != out.state.offset.y || thumb.as_ref().is_some_and(|r| r.changed()) {
            out.state.store(ui.ctx(), out.id);
        }
        thumb.is_some_and(|r| r.dragged() || r.changed())
    }

    pub(crate) fn finish_overscroll(
        mut self,
        ui: &mut Ui,
        key: Id,
        out: &mut miuix::OverscrollAreaOutput<bool>,
        offset: f32,
        padding: [f32; 2],
        item_sizes: &[f32],
    ) -> f32 {
        // OverscrollArea applies drag and fling before layout and owns its
        // haptics. The supplied offset is the actual position of those rows.
        let wheel = out.wheel_delta != 0.;
        let changed = wheel || self.wheel.padding_pending();
        let thumb = self.update_list(ui, &mut out.scroll, offset, padding, item_sizes, wheel);
        let next = out.scroll.state.offset.y;
        out.scrolling |= thumb;
        self.state.record_overscroll(ui, out);
        ui.data_mut(|d| *d.get_temp_mut_or_default::<Self>(key) = self);
        if changed { next } else { offset }
    }

    pub(crate) fn finish(
        mut self,
        ui: &mut Ui,
        key: Id,
        out: &mut egui::scroll_area::ScrollAreaOutput<bool>,
        offset: f32,
        padding: [f32; 2],
        item_sizes: &[f32],
    ) -> f32 {
        let wheel = out.inner
            && out.state.offset.y != offset
            && ui.input(|i| i.smooth_scroll_delta.y == 0.);
        let painted_title = self.title_at(offset);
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
        let thumb_drag = self.update_list(ui, out, offset, padding, item_sizes, wheel);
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
        let scrolling = velocity != 0.
            || (dragging && (self.state.is_scrolling() || out.state.offset.y != offset));
        if thumb_drag {
            self.list_only = 0.;
        }
        self.record(ui, out.state.offset.y, wheel, scrolling);
        ui.data_mut(|d| *d.get_temp_mut_or_default::<Self>(key) = self);
        if title_changed {
            self.title_at(out.state.offset.y)
        } else {
            painted_title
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
    bar.scroll_state(&TopAppBarState::from_scroll_offset(travel, offset))
        .is_content_scrolled(overlap)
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

#[derive(Clone, Copy)]
pub(crate) struct Header {
    pub(crate) bar_top: f32,
    obstruction: Option<f32>,
    pub(crate) enabled: bool,
    pub(crate) glass: bool,
    blur: bool,
}

impl Header {
    pub(super) fn new(page: &Destination) -> Self {
        Self {
            bar_top: page.bar_top,
            obstruction: page.title_obstruction,
            enabled: page.show_top_app_bar,
            glass: page.glass_top,
            blur: page.blur,
        }
    }

    pub(crate) fn unobstructed(enabled: bool, glass: bool, blur: bool) -> Self {
        Self {
            bar_top: GlassTopAppBar::MIN_TOP_INSET,
            obstruction: None,
            enabled,
            glass,
            blur,
        }
    }

    // Pages with their own scroll state still use the same AdaptiveTopAppBar
    // as ComponentPage, including the collapsed sidebar's title clearance.
    pub(crate) fn dimensions(&self, ui: &Ui, title: &str, wide: bool) -> (f32, f32) {
        if self.enabled {
            bar_dimensions(ui, title, "", self.bar_top, self.glass, wide)
        } else {
            (0., 0.)
        }
    }

    pub(crate) fn glass_bar<'a>(&self, title: &'a str, wide: bool) -> GlassTopAppBar<'a> {
        let mut bar = GlassTopAppBar::new(title)
            .top_inset(self.bar_top)
            .expandable(!wide);
        if let Some(x) = self.obstruction {
            bar = bar.center_obstruction_start(x);
        }
        glass_material(bar, self.blur)
    }

    pub(crate) fn classic_bar<'a>(&self, title: &'a str, wide: bool) -> TopAppBar<'a> {
        let mut bar = TopAppBar::new(title).expandable(!wide);
        if let Some(x) = self.obstruction {
            bar = bar.center_obstruction_start(x);
        }
        if self.blur {
            bar = bar.backdrop_texture(crate::gpu::NAV_BLUR);
        }
        bar
    }

    /// The title consumes the first part of the list's scroll range. Place
    /// the backdrop after the list, so it sees rows passing underneath it.
    pub(super) fn show(
        self,
        ui: &mut Ui,
        route: &str,
        title: &str,
        content: impl FnOnce(&mut Ui) -> Option<egui::Align>,
    ) -> bool {
        let view = ui.available_rect_before_wrap();
        let wide = crate::demo::Demo::is_wide_screen(ui.ctx());
        let (fixed, travel) = self.dimensions(ui, title, wide);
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
        let title_offset = motion.title_at(offset);
        let height = |offset: f32| fixed + (travel - offset).max(0.);
        let bounds = |offset| Rect::from_min_size(view.min, vec2(view.width(), height(offset)));
        let focus_key = ui.make_persistent_id(("component-back", self.glass, wide));
        if self.enabled
            && ui.is_enabled()
            && header_visible(ui, bounds(title_offset), self.glass, self.blur)
            && let Some(id) = ui.data(|d| d.get_temp::<Id>(focus_key))
        {
            // The header paints last, but Back remains first in Tab order.
            ui.memory_mut(|m| m.interested_in_focus(id, ui.layer_id()));
        }
        let redirect = ui.style().always_scroll_the_only_direction;
        let vertical_delta = |ui: &Ui| {
            let delta = ui.input(|i| i.smooth_scroll_delta);
            if redirect { delta.x + delta.y } else { delta.y }
        };
        let mut pending = 0.;
        let mut page_edge = None;
        let mut out = ScrollArea::vertical()
            .id_salt(route)
            .vertical_scroll_offset(offset)
            .min_scrolled_height(0.)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                // Reserve a minimum extent at the origin. Setting it at the
                // end would append another screenful to a long list.
                ui.set_min_height(view.height() + travel);
                ui.add_space(fixed + travel);
                page_edge = content(ui);
                // Nested widgets have already seen this event. ScrollArea
                // consumes the remaining wheel delta after this closure.
                pending = vertical_delta(ui);
                pending != 0.
            });
        // egui applies a pending scroll_to_rect target before the wheel.
        // Only subtract a delta this viewport actually consumed. A sibling's
        // wheel event or pointer release must not hide a programmatic jump.
        let wheel = if out.inner && vertical_delta(ui) == 0. {
            pending
        } else {
            0.
        };
        out.inner = wheel != 0.;
        let area = out.id.with("area");
        let offset = if let Some(edge) = page_edge {
            // Home/End reaches the same combined position as scrolling to
            // the boundary. scroll_to_rect alone moves only the LazyColumn.
            // egui applies even a zero-duration target on the next pass.
            let extent = (out.content_size.y - out.inner_rect.height()).max(0.);
            let target = edge.to_factor() * extent;
            motion.stop_for_jump();
            motion.list_only = 0.;
            motion.state.jump_to(target);
            out.inner = false;
            out.state.offset.y = target;
            out.state.store(ui.ctx(), out.id);
            ui.ctx().request_repaint();
            target
        } else if out.state.offset.y > (offset - wheel).max(0.)
            && out.state.velocity().y == 0.
            && !ui.ctx().is_being_dragged(area)
            && ui.ctx().drag_stopped_id() != Some(area)
        {
            // Rebase both the list and the painted title on the same origin.
            // Only the real wheel tick may consume additional title travel.
            let target = out.state.offset.y + wheel;
            motion.position_list(target);
            target
        } else {
            offset
        };
        let offset = motion.finish(
            ui,
            motion_key,
            &mut out,
            offset,
            [
                height(title_offset) + extra,
                if navigation { 12. } else { 0. },
            ],
            &[],
        );
        // Rows already painted in this pass still have their old origin.
        let offset = if page_edge.is_some() {
            title_offset
        } else {
            offset
        };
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
            let bar = self.glass_bar(title, wide);
            // ComponentPage uses canScrollBackward; Navigation uses the
            // scroll behavior's one-physical-pixel overlap threshold.
            let threshold = if navigation {
                1. / ui.pixels_per_point()
            } else {
                0.
            };
            let overlap = out.state.offset.y > offset.min(travel) + threshold;
            glass_scroll(bar, offset, travel, overlap).show(
                &mut header,
                |nav| back = Some(nav.icon_button(Symbol::ChevronBackward, "Back")),
                |_| {},
            );
        } else {
            let colors = Colors::of(&header);
            let classic = self
                .classic_bar(title, wide)
                .scroll_state(&TopAppBarState::from_scroll_offset(travel, offset));
            let (inset, _) =
                header.allocate_exact_size(vec2(view.width(), self.bar_top), Sense::hover());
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
