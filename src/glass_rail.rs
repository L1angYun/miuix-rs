// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 GlassNavigationRail.kt,
// NavigationRailInteraction.kt and NavigationDragTarget.kt.

//! A scrolling glass sidebar that folds into a horizontal label capsule.
//!
//! ```
//! use miuix::{GlassNavigationRail, Symbol};
//! fn destinations(ui: &mut egui::Ui, selected: &mut usize, expanded: &mut bool) {
//!     let icons = [Symbol::HomeScreen, Symbol::Settings];
//!     ui.add(GlassNavigationRail::new(selected, &["Home", "Settings"], &icons)
//!         .expanded(expanded));
//! }
//! ```

use crate::{
    Badge, GlassSurface, Palette, Symbol,
    geometry::{fill_squircle, squircle_points},
    glass::{Badges, nav_content},
};
use egui::{
    Color32, CursorIcon, FontId, Key, Pos2, Rect, Response, Sense, Shape, Stroke, TextureId, Ui,
    Vec2, Widget, WidgetInfo, WidgetType, pos2, vec2,
};

const MARGIN: f32 = GlassNavigationRail::MARGIN;
const HEADER: f32 = 60.;
const FIRST: f32 = 64.;
const PITCH: f32 = 46.;
const ROW: f32 = 42.;
const CAPSULE: f32 = 44.;
const DIVIDER: f32 = 17.;
const BADGE_SPACING: f32 = 4.;
const BADGE_RESERVE: f32 = 32.; // Twice BadgeDefaults.LargeSize, also for dots.

/// The toggle is pinned while the destination column scrolls. When all rows
/// fit, a vertical drag previews a choice. In the capsule, drag horizontally.
/// Selection commits on release. Escape cancels an in-progress gesture.
#[must_use = "Add this rail with ui.add(...)"]
pub struct GlassNavigationRail<'a> {
    selected: &'a mut usize,
    labels: &'a [&'a str],
    icons: &'a [Symbol],
    badges: Badges<'a>,
    expanded: Option<&'a mut bool>,
    texture: Option<TextureId>,
    width: f32,
    toggle: bool,
    primary: usize,
    dynamic: bool,
    overlay: bool,
}

impl<'a> GlassNavigationRail<'a> {
    pub const EXPANDED_WIDTH: f32 = 250.;
    pub const MARGIN: f32 = 12.;

    pub fn new(selected: &'a mut usize, labels: &'a [&'a str], icons: &'a [Symbol]) -> Self {
        Self {
            selected,
            labels,
            icons,
            badges: Badges::default(),
            expanded: None,
            texture: None,
            width: Self::EXPANDED_WIDTH,
            toggle: true,
            primary: labels.len(),
            dynamic: false,
            overlay: false,
        }
    }

    /// Reserve this much horizontal space for the default expanded rail,
    /// including the 12-point margin to either side.
    pub const fn width() -> f32 {
        Self::EXPANDED_WIDTH + 2. * MARGIN
    }

    /// The width reservation for a customized expanded rail.
    pub fn reserved_width(&self) -> f32 {
        self.width + 2. * MARGIN
    }

    pub fn expanded_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.width = width.max(68.);
        }
        self
    }

    /// Bind the toggle to application state. Without this the state is
    /// retained by egui and starts expanded.
    pub fn expanded(mut self, value: &'a mut bool) -> Self {
        self.expanded = Some(value);
        self
    }

    pub fn show_toggle(mut self, enabled: bool) -> Self {
        self.toggle = enabled;
        self
    }

    /// Place the panel over the current available rectangle without advancing
    /// the parent cursor. Render after the page content in a full-size child UI.
    pub fn overlay(mut self, enabled: bool) -> Self {
        self.overlay = enabled;
        self
    }

    /// Destinations from this index onwards appear beneath a divider in
    /// expanded mode only. They share the main selection index.
    pub fn secondary_start(mut self, index: usize) -> Self {
        self.primary = index.max(1).min(self.labels.len());
        self
    }

    /// A primary destination's badge sits beside the caption when collapsed
    /// and moves onto the top end of its icon when expanded.
    pub fn badge(mut self, index: usize, badge: Badge<'a>) -> Self {
        self.badges.set(index, self.labels.len(), badge);
        self
    }

    pub fn backdrop_texture(mut self, id: TextureId) -> Self {
        self.texture = Some(id);
        self
    }

    pub fn dynamic_color(mut self, enabled: bool) -> Self {
        self.dynamic = enabled;
        self
    }
}

fn row_top(index: usize, primary: usize) -> f32 {
    FIRST + index as f32 * PITCH + if index >= primary { DIVIDER } else { 0. }
}

fn content_height(count: usize, primary: usize) -> f32 {
    row_top(count.saturating_sub(1), primary) + ROW + MARGIN
}

fn relative_x(row: Rect, distance: f32, rtl: bool) -> f32 {
    if rtl {
        row.right() - distance
    } else {
        row.left() + distance
    }
}

fn relative_rect(panel: Rect, local: Rect, rtl: bool) -> Rect {
    let start = if rtl { local.right() } else { local.left() };
    Rect::from_min_size(
        pos2(relative_x(panel, start, rtl), panel.top() + local.top()),
        local.size(),
    )
}

// The badge is centered with its caption in a collapsed slot. As the
// icon column emerges, transfer the badge to the icon's upper end.
fn row_content(
    row: Rect,
    t: f32,
    label: Vec2,
    badge: Vec2,
    alpha: f32,
    rtl: bool,
) -> (Pos2, Pos2, Rect) {
    let lead = egui::lerp(((row.width() - label.x) * 0.5)..=48., t);
    let label_start = lead - (badge.x + BADGE_SPACING) * alpha * 0.5 * (1. - t);
    let text = pos2(
        relative_x(row, label_start + if rtl { label.x } else { 0. }, rtl),
        row.center().y - label.y * 0.5,
    );
    let icon = pos2(relative_x(row, lead - 22., rtl), row.center().y);
    let overlap = Badges::overlap(badge.x);
    let collapsed = label_start + label.x + BADGE_SPACING * alpha - badge.x * (1. - alpha) * 0.5;
    let expanded = lead - 8. - overlap.x;
    let x = egui::lerp(collapsed..=expanded, t).clamp(
        BADGE_SPACING,
        (row.width() - badge.x - BADGE_SPACING).max(BADGE_SPACING),
    );
    let y = egui::lerp(
        ((row.height() - badge.y) * 0.5)..=((row.height() - 28.) * 0.5 - badge.y + overlap.y),
        t,
    )
    .max(0.);
    (
        text,
        icon,
        relative_rect(row, Rect::from_min_size(pos2(x, y), badge), rtl),
    )
}

// Start edges plus the final end edge. The leading action is a separate slot.
fn collapsed_slots(widths: &[f32], viewport: f32, toggle: bool) -> (f32, Vec<f32>) {
    let start = 8. + if toggle { CAPSULE } else { 0. };
    let total: f32 = widths.iter().map(|w| w + 34.).sum();
    let chrome = start + 3.;
    let width = (total + chrome)
        .min((viewport - 162.).max(192.))
        .min(viewport);
    let ratio = ((width - chrome) / total.max(1.)).clamp(0., 1.);
    let mut x = start.min(width);
    let mut slots = Vec::with_capacity(widths.len() + 1);
    slots.push(x);
    for label in widths {
        x += (label + 34.) * ratio;
        slots.push(x);
    }
    (width, slots)
}

fn slot_at(slots: &[f32], x: f32) -> usize {
    slots
        .partition_point(|edge| *edge <= x)
        .saturating_sub(1)
        .min(slots.len() - 2)
}

fn drag_width(slots: &[f32], x: f32) -> f32 {
    let mut previous = slots[1] - slots[0];
    let mut center = slots[0] + previous * 0.5;
    for pair in slots.windows(2).skip(1) {
        let width = pair[1] - pair[0];
        let next = pair[0] + width * 0.5;
        if x <= next {
            return egui::lerp(
                previous..=width,
                ((x - center) / (next - center).max(1.)).clamp(0., 1.),
            );
        }
        previous = width;
        center = next;
    }
    previous
}

#[derive(Clone, Copy, Default)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    fn at(value: f32) -> Self {
        Self {
            value,
            velocity: 0.,
        }
    }

    fn step(&mut self, target: f32, frequency: f32, damping: f32, dt: f32) -> bool {
        if self.value == target && self.velocity == 0. {
            return false;
        }
        if dt.is_infinite() {
            *self = Self::at(target);
            return false;
        }
        let x = self.value - target;
        let v = self.velocity;
        let decay = damping * frequency;
        let w = frequency * (1. - damping * damping).max(0.).sqrt();
        let (sin, cos) = (w * dt).sin_cos();
        let s = if w > 0. { sin / w } else { dt };
        let e = (-decay * dt).exp();
        self.value = target + e * (x * cos + (v + decay * x) * s);
        self.velocity = e * (v * cos - (frequency * frequency * x + decay * v) * s);
        if (self.value - target).abs() < 0.001 && self.velocity.abs() < frequency * 0.001 {
            *self = Self::at(target);
            return false;
        }
        true
    }
}

impl Widget for GlassNavigationRail<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let count = self.labels.len();
        if count == 0 {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        let available = ui.available_rect_before_wrap();
        let viewport = available.intersect(ui.ctx().screen_rect());
        if !viewport.is_positive() {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        let id = ui.next_auto_id().with(("glass_rail", count, self.primary));
        let animate = ui.style().animation_time > 0.;
        let rtl = ui.layout().prefer_right_to_left();
        let font = FontId::proportional(16.);
        let badge_alpha: Vec<_> = (0..self.primary)
            .map(|index| {
                ui.ctx().animate_bool_with_time_and_easing(
                    id.with(("badge", index)),
                    self.badges.get(index).is_some(),
                    if animate { 0.30 } else { 0. },
                    easing,
                )
            })
            .collect();
        let widths: Vec<_> = self.labels[..self.primary]
            .iter()
            .enumerate()
            .map(|(index, label)| {
                ui.painter()
                    .layout_no_wrap((*label).into(), font.clone(), Color32::WHITE)
                    .size()
                    .x
                    .ceil()
                    + BADGE_RESERVE * badge_alpha[index]
            })
            .collect();
        let (collapsed_w, slots) = collapsed_slots(&widths, viewport.width(), self.toggle);
        let mut selected = (*self.selected).min(count - 1);
        let mut state = ui.data(|d| d.get_temp::<State>(id)).unwrap_or_else(|| {
            State::new(
                self.expanded.as_deref().copied().unwrap_or(true),
                selected,
                count,
                self.primary,
                &slots,
            )
        });
        if let Some(expanded) = self.expanded.as_deref() {
            state.expanded = *expanded;
        }
        // Badges borrow their text for one frame. Keep an owned copy through
        // the outgoing fade, including when the row scrolls out of view.
        for (i, &alpha) in badge_alpha.iter().enumerate() {
            if let Some(badge) = self.badges.get(i) {
                if state.badge_text[i].as_deref() != badge.text() {
                    state.badge_text[i] = badge.text().map(Into::into);
                }
            } else if alpha <= 0. {
                state.badge_text[i] = None;
            }
        }
        let expanded = state.expanded;
        let frame = ui.ctx().cumulative_frame_nr();
        let fresh = state.frame != frame;
        let dt = if fresh { ui.input(|i| i.stable_dt) } else { 0. };
        let spring_dt = if animate { dt } else { f32::INFINITY };
        let target = f32::from(expanded);
        let tween = |name, duration| {
            ui.ctx().animate_bool_with_time_and_easing(
                id.with(name),
                expanded,
                if animate { duration } else { 0. },
                easing,
            )
        };
        let morph = tween("morph", 0.30);
        let icon_alpha = tween("icons", if expanded { 0.20 } else { 0.12 });
        let mut moving = false;
        if expanded {
            state.start = Spring::at(morph);
        } else {
            moving |= state.start.step(0., 200_f32.sqrt(), 0.8, spring_dt);
        }
        let (speed, damping) = if expanded {
            (220_f32.sqrt(), 0.83)
        } else {
            (21.5, 0.97)
        };
        moving |= state.height.step(target, speed, damping, spring_dt);
        for (i, row) in state.rows.iter_mut().enumerate() {
            let speed = if expanded { 26.75 } else { 21.5 };
            moving |= row.step(target, speed / (1. + 0.03 * i as f32), 0.97, spring_dt);
        }
        let h = if viewport.height() < 68. {
            (ui.clip_rect().bottom() - viewport.top()).max(viewport.height())
        } else {
            viewport.height()
        };
        let panel_h = (h - 2. * MARGIN).max(CAPSULE);
        let panel_w = self.width.min((viewport.width() - 2. * MARGIN).max(1.));
        let width = egui::lerp(collapsed_w..=panel_w, morph);
        let height = egui::lerp(CAPSULE..=panel_h, state.height.value).max(CAPSULE);
        let x = egui::lerp(
            (viewport.width() - collapsed_w) * 0.5..=MARGIN,
            state.start.value,
        );
        let panel = relative_rect(
            viewport,
            Rect::from_min_size(pos2(x, MARGIN), vec2(width, height)),
            rtl,
        );
        let mut response = if self.overlay {
            ui.skip_ahead_auto_ids(1);
            ui.interact(panel, id.with("overlay"), Sense::hover())
        } else {
            let allocation = if expanded && morph == 1. {
                vec2(self.reserved_width().min(viewport.width()), h)
            } else {
                vec2(viewport.width(), (height + 2. * MARGIN).min(h))
            };
            ui.allocate_response(allocation, Sense::hover())
        };
        let reserved = response.rect;
        let p = Palette::of(ui);
        let mut surface = GlassSurface::new().corner_radius(egui::lerp(22.0..=20.0, morph));
        if let Some(texture) = self.texture {
            surface = surface.backdrop_texture(texture);
        }
        surface.paint(ui, panel);
        if self.toggle {
            let center = pos2(
                relative_x(panel, 28. + 10. * morph, rtl),
                panel.top() + 22. + 12. * morph,
            );
            let area =
                Rect::from_center_size(center, Vec2::splat(38. + 6. * morph)).intersect(panel);
            let toggle = ui
                .interact(area, id.with("toggle"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            toggle.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    toggle.enabled(),
                    if expanded {
                        "Collapse navigation rail"
                    } else {
                        "Expand navigation rail"
                    },
                )
            });
            let glyph = Rect::from_center_size(center, Vec2::splat(28.));
            let painter = ui.painter_at(panel);
            if toggle.hovered() || toggle.has_focus() || toggle.is_pointer_button_down_on() {
                let alpha = if toggle.is_pointer_button_down_on() {
                    0.14
                } else {
                    0.07
                };
                fill_squircle(&painter, area, 22., p.on_surface.gamma_multiply(alpha));
            }
            if morph > 0. {
                Symbol::TopNavigation.paint(&painter, glyph, p.on_surface.gamma_multiply(morph));
            }
            if morph < 1. {
                Symbol::SidebarExpand.paint(
                    &painter,
                    glyph,
                    p.on_surface.gamma_multiply(1. - morph),
                );
            }
            if toggle.clicked() {
                state.expanded = !expanded;
                if let Some(value) = self.expanded.as_deref_mut() {
                    *value = state.expanded;
                }
                ui.ctx().request_repaint();
            }
            response |= toggle;
        }

        let body = Rect::from_min_max(panel.min + vec2(0., HEADER * morph), panel.max);
        let max_scroll = (content_height(count, self.primary) - panel_h).max(0.);
        let settled = expanded && morph == 1. && state.rows.iter().all(|s| s.value == 1.);
        if expanded && (state.last_selected != selected || state.frame == u64::MAX) {
            state.reveal(selected, self.primary, panel_h, max_scroll);
        }
        if settled && fresh {
            state.scroll(ui, body, id.with("scroll"), max_scroll, dt);
        }
        let mut rows = Vec::with_capacity(count);
        let mut hits = Vec::with_capacity(count);
        let visible_count = if expanded { count } else { self.primary };
        let drag_rows = !expanded || max_scroll == 0.;
        let (key_press, key_release, cancel, press, down, release, origin, pointer) =
            ui.input(|i| {
                (
                    i.key_pressed(Key::Space) || i.key_pressed(Key::Enter),
                    i.key_released(Key::Space) || i.key_released(Key::Enter),
                    i.key_pressed(Key::Escape)
                        || !i.focused
                        || i.events.iter().any(|e| {
                            matches!(
                                e,
                                egui::Event::Touch {
                                    phase: egui::TouchPhase::Cancel,
                                    ..
                                }
                            )
                        }),
                    i.pointer.primary_pressed(),
                    i.pointer.primary_down(),
                    i.pointer.primary_released(),
                    i.pointer.press_origin(),
                    i.pointer.interact_pos(),
                )
            });
        if press {
            state.cancelled = false;
        }
        if cancel && (state.drag.is_some() || down) {
            state.cancelled = true;
        }
        let mut focus = None;
        let mut captured = false;
        for i in 0..count {
            let t = state.rows[i].value.clamp(0., 1.);
            let tab = i.min(self.primary - 1);
            let from = Rect::from_min_max(pos2(slots[tab], 3.), pos2(slots[tab + 1], 41.));
            let to = Rect::from_min_size(
                pos2(MARGIN, row_top(i, self.primary) - state.offset),
                vec2((panel_w - 2. * MARGIN).max(0.), ROW),
            );
            let row = relative_rect(panel, from.lerp_towards(&to, t), rtl);
            rows.push(row);
            let clipped = row.intersect(body);
            if !clipped.is_positive() || i >= visible_count {
                hits.push(None);
                continue;
            }
            let sense = if drag_rows {
                Sense::click_and_drag()
            } else {
                Sense::click()
            };
            let hit = ui
                .interact(clipped, id.with(i), sense)
                .on_hover_cursor(CursorIcon::PointingHand);
            if hit.enabled() && !cancel {
                if hit.has_focus() {
                    focus = ui.input(|input| {
                        if input.key_pressed(Key::Home) {
                            Some(0)
                        } else if input.key_pressed(Key::End) {
                            Some(visible_count - 1)
                        } else if input.key_pressed(if expanded {
                            Key::ArrowUp
                        } else if rtl {
                            Key::ArrowRight
                        } else {
                            Key::ArrowLeft
                        }) {
                            Some(i.saturating_sub(1))
                        } else if input.key_pressed(if expanded {
                            Key::ArrowDown
                        } else if rtl {
                            Key::ArrowLeft
                        } else {
                            Key::ArrowRight
                        }) {
                            Some((i + 1).min(visible_count - 1))
                        } else {
                            None
                        }
                    });
                }
                if (hit.clicked() && !key_press && !state.cancelled && state.drag.is_none())
                    || (hit.has_focus() && key_release)
                {
                    selected = i;
                }
                if drag_rows && hit.is_pointer_button_down_on() && down {
                    captured = true;
                    if press
                        && state.drag.is_none()
                        && let Some(start) = origin
                    {
                        let local = if rtl {
                            row.right() - start.x
                        } else {
                            start.x - row.left()
                        };
                        let grab = (local / row.width().max(1.)).clamp(0., 1.)
                            * (slots[tab + 1] - slots[tab]);
                        state.drag = Some(Gesture {
                            origin: start,
                            horizontal: !expanded,
                            index: i,
                            last_x: start.x,
                            grab,
                            position: slots[tab] + grab,
                            edges: [slots[tab], slots[tab + 1]],
                            follow: false,
                        });
                    }
                }
            }
            hits.push(Some(hit));
        }
        if let Some(index) = focus {
            selected = index;
            ui.memory_mut(|m| m.request_focus(id.with(index)));
        }
        if !ui.is_enabled() || cancel || state.cancelled || (!captured && !release) {
            state.drag = None;
        } else if let (Some(mut drag), Some(pos)) = (state.drag, pointer) {
            let delta = pos - drag.origin;
            if (drag.horizontal && delta.y.abs() > 8. && delta.y.abs() > delta.x.abs())
                || (!drag.horizontal && delta.x.abs() > 8. && delta.x.abs() > delta.y.abs())
            {
                state.drag = None;
                state.cancelled = true;
            } else {
                if drag.horizontal {
                    // Integrate physical motion in the original slot's frame.
                    // The row itself can move under a stationary press when
                    // another badge appears or the panel finishes collapsing.
                    let scale = (slots[drag.index + 1] - slots[drag.index])
                        / rows[drag.index].width().max(1.);
                    let dx = (pos.x - drag.last_x) * scale * if rtl { -1. } else { 1. };
                    drag.position += dx;
                    if delta.x.abs() > 8. && dx != 0. {
                        let x = drag.position;
                        let index = slot_at(&slots, x);
                        let w = drag_width(&slots, x);
                        let min = slots[0] - 3.;
                        let left = (x - drag.grab).clamp(min, (collapsed_w - w).max(min));
                        let right = left + w;
                        drag.follow = index == drag.index;
                        let trail = if drag.follow {
                            (dx.abs() * 4.).min(60. / ui.pixels_per_point())
                        } else {
                            0.
                        };
                        drag.edges = [
                            if dx > 0. && right < collapsed_w {
                                left - trail
                            } else {
                                left
                            },
                            if dx < 0. && left > min {
                                right + trail
                            } else {
                                right
                            },
                        ];
                        drag.index = index;
                    }
                    drag.last_x = pos.x;
                } else if let Some(index) = rows.iter().position(|r| r.contains(pos)) {
                    drag.index = index;
                }
                if release {
                    selected = drag.index;
                    state.drag = None;
                } else {
                    state.drag = Some(drag);
                }
            }
        }
        if ui.is_enabled() && *self.selected != selected {
            *self.selected = selected;
            response.mark_changed();
            if expanded {
                state.reveal(selected, self.primary, panel_h, max_scroll);
            }
            ui.ctx().request_repaint();
        }
        state.last_selected = selected;
        if selected < self.primary {
            state.last_primary = selected;
        }
        // Expanded presses use a row indication. Only the collapsed capsule
        // moves its selection indicator before the user lifts their finger.
        let horizontal_drag = state.drag.filter(|d| d.horizontal);
        let active = horizontal_drag.map_or(selected, |drag| drag.index);
        let tab = if active < self.primary {
            active
        } else {
            state.last_primary
        };
        let aim = horizontal_drag.map_or([slots[tab], slots[tab + 1]], |d| d.edges);
        for (i, edge) in state.indicator.iter_mut().enumerate() {
            let lead = (aim[i] > edge.value) == (i == 1);
            let (damping, period) = if state.drag.is_some_and(|d| d.follow) {
                (1., 0.15)
            } else if lead {
                (0.7, 0.4)
            } else {
                (0.75, 0.5)
            };
            moving |= edge.step(aim[i], std::f32::consts::TAU / period, damping, spring_dt);
        }
        moving |= state
            .y
            .step(row_top(active, self.primary), 24., 0.88, spring_dt);
        let fraction = state.rows[active].value.clamp(0., 1.);
        let start = state.indicator[0]
            .value
            .clamp(slots[0], slots[self.primary]);
        let end = state.indicator[1].value.clamp(start, slots[self.primary]);
        let collapsed = Rect::from_min_max(pos2(start, 3.), pos2(end, 41.));
        let column = Rect::from_min_size(
            pos2(MARGIN, state.y.value - state.offset),
            vec2((panel_w - 2. * MARGIN).max(0.), ROW),
        );
        let chip = relative_rect(panel, collapsed.lerp_towards(&column, fraction), rtl);
        let pressed = ui.ctx().animate_bool_with_time(
            id.with("press"),
            horizontal_drag.is_some(),
            if animate { 0.15 } else { 0. },
        );
        let chip = Rect::from_center_size(chip.center(), chip.size() * (1. - 0.1 * pressed));
        let tint = if self.dynamic {
            p.primary
        } else if p.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let alpha = if p.dark {
            0.12 + 0.14 * pressed
        } else {
            0.06 + 0.1 * pressed
        };
        let painter = ui.painter_at(body);
        fill_squircle(
            &painter,
            chip,
            chip.height() / 2.,
            tint.gamma_multiply(alpha),
        );

        if self.primary < count && morph > 0.35 {
            let y =
                panel.top() + FIRST + PITCH * self.primary as f32 + DIVIDER * 0.5 - state.offset;
            if width > 48. {
                painter.hline(
                    panel.left() + 24. ..=panel.right() - 24.,
                    y,
                    Stroke::new(0.5_f32, p.divider.gamma_multiply((morph - 0.35) / 0.65)),
                );
            }
        }
        for (i, (row, hit)) in rows.into_iter().zip(hits).enumerate() {
            let selected =
                i == selected || (!expanded && selected >= self.primary && i == state.last_primary);
            let t = state.rows[i].value.clamp(0., 1.);
            let visibility = if i < self.primary {
                1.
            } else {
                ((t - 0.35) / 0.65).clamp(0., 1.)
            };
            if visibility == 0. || !row.intersects(body) || !row.is_positive() {
                continue;
            }
            if let Some(hit) = hit {
                hit.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::RadioButton,
                        hit.enabled(),
                        selected,
                        self.labels[i],
                    )
                });
                if expanded && hit.hovered() && hit.enabled() {
                    let alpha = if hit.is_pointer_button_down_on() {
                        0.1
                    } else {
                        0.05
                    };
                    fill_squircle(&painter, row, ROW / 2., p.on_surface.gamma_multiply(alpha));
                }
                if hit.has_focus() && !hit.hovered() {
                    let path = squircle_points(row.shrink(1.), ROW / 2.);
                    if path.len() >= 3 {
                        painter.add(Shape::closed_line(path, Stroke::new(1_f32, p.primary)));
                    }
                }
                response |= hit;
            }
            let tween = |name, enabled| {
                ui.ctx().animate_bool_with_time_and_easing(
                    id.with((name, i)),
                    enabled,
                    if animate { 0.15 } else { 0. },
                    nav_content,
                )
            };
            let tint = if self.dynamic {
                p.on_surface
                    .lerp_to_gamma(p.primary, tween("tint", selected))
            } else {
                p.on_surface
            };
            let press = tween("row-press", horizontal_drag.is_some_and(|g| g.index == i));
            let opacity = visibility * (1. - 0.4 * press);
            let color = tint.gamma_multiply(opacity);
            let badge_visibility = badge_alpha.get(i).copied().unwrap_or(0.);
            let badge = (badge_visibility > 0.).then(|| {
                state.badge_text[i]
                    .as_deref()
                    .map_or_else(Badge::dot, Badge::new)
            });
            let badge_size = badge.map_or(Vec2::ZERO, |badge| badge.size(ui));
            let badge_space = (badge_size.x + 2. * BADGE_SPACING) * (1. - t) * badge_visibility;
            let text_w = (row.width() - 60. * t - badge_space).max(1.);
            let row_painter = painter.with_clip_rect(row);
            let mut job = egui::text::LayoutJob::simple_singleline(
                self.labels[i].into(),
                font.clone(),
                color,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
            let text = row_painter.layout_job(job);
            let (at, icon_center, bounds) =
                row_content(row, t, text.size(), badge_size, badge_visibility, rtl);
            if let Some(icon) = self.icons.get(i)
                && icon_alpha > 0.
            {
                icon.paint(
                    &row_painter,
                    Rect::from_center_size(icon_center, Vec2::splat(28.)),
                    color.gamma_multiply(icon_alpha),
                );
            }
            row_painter.galley(at, text, color);
            if let Some(badge) = badge {
                let original_alpha = ui.opacity();
                let clip = ui.clip_rect();
                ui.shrink_clip_rect(row_painter.clip_rect());
                ui.multiply_opacity(opacity * badge_visibility);
                badge.paint(ui, bounds);
                ui.set_opacity(original_alpha);
                ui.set_clip_rect(clip);
            }
        }
        if moving {
            ui.ctx().request_repaint();
        }
        state.frame = frame;
        ui.data_mut(|d| d.insert_temp(id, state));
        response.with_new_rect(reserved)
    }
}

fn easing(x: f32) -> f32 {
    // CubicBezier(0.4, 0, 0.2, 1).
    if x <= 0. || x >= 1. {
        return x;
    }
    let mut t = x;
    for _ in 0..5 {
        t = (t - (t * (1.2 + t * (-1.8 + 1.6 * t)) - x) / (1.2 + t * (-3.6 + 4.8 * t)))
            .clamp(0., 1.);
    }
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy)]
struct Gesture {
    origin: Pos2,
    horizontal: bool,
    index: usize,
    grab: f32,
    position: f32,
    last_x: f32,
    edges: [f32; 2],
    follow: bool,
}

#[derive(Clone)]
struct State {
    expanded: bool,
    last_primary: usize,
    last_selected: usize,
    frame: u64,
    rows: Vec<Spring>,
    badge_text: Vec<Option<std::sync::Arc<str>>>,
    height: Spring,
    start: Spring,
    indicator: [Spring; 2],
    y: Spring,
    offset: f32,
    speed: f32,
    drag: Option<Gesture>,
    cancelled: bool,
}

impl State {
    fn new(expanded: bool, selected: usize, count: usize, primary: usize, slots: &[f32]) -> Self {
        let fraction = Spring::at(f32::from(expanded));
        let main = if selected < primary { selected } else { 0 };
        Self {
            expanded,
            last_primary: main,
            last_selected: selected,
            frame: u64::MAX,
            rows: vec![fraction; count],
            badge_text: vec![None; primary],
            height: fraction,
            start: fraction,
            indicator: [Spring::at(slots[main]), Spring::at(slots[main + 1])],
            y: Spring::at(row_top(selected, primary)),
            offset: 0.,
            speed: 0.,
            drag: None,
            cancelled: false,
        }
    }

    fn reveal(&mut self, index: usize, primary: usize, panel_h: f32, max: f32) {
        let y = row_top(index, primary);
        self.offset = self
            .offset
            .max(y + ROW + 4. - panel_h)
            .min(y - FIRST)
            .clamp(0., max);
        self.speed = 0.;
    }

    fn scroll(&mut self, ui: &Ui, rect: Rect, id: egui::Id, max: f32, dt: f32) {
        self.offset = self.offset.clamp(0., max);
        if max <= 0. || !ui.is_enabled() {
            self.speed = 0.;
            return;
        }
        let drag = ui.interact(rect, id, Sense::drag());
        let wheel = if ui.rect_contains_pointer(rect) {
            ui.input_mut(|input| {
                let delta = input.smooth_scroll_delta.y;
                let new = (self.offset - delta).clamp(0., max);
                input.smooth_scroll_delta.y -= self.offset - new;
                new - self.offset
            })
        } else {
            0.
        };
        if drag.dragged() {
            self.offset -= drag.drag_delta().y;
            self.speed = 0.;
        } else if wheel != 0. {
            self.offset += wheel;
            self.speed = 0.;
        } else {
            if drag.drag_stopped() {
                self.speed = -ui.input(|i| i.pointer.velocity().y);
            }
            self.offset += self.speed * dt;
            self.speed *= (-8. * dt).exp();
            if self.speed.abs() < 1. || self.offset <= 0. || self.offset >= max {
                self.speed = 0.;
            }
        }
        self.offset = self.offset.clamp(0., max);
        if self.speed != 0. {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    #[test]
    fn badge_moves_from_a_centered_label_group_to_the_icon_end() {
        let row = Rect::from_min_size(pos2(30., 20.), vec2(180., ROW));
        let text = vec2(60., 18.);
        for rtl in [false, true] {
            for size in [Vec2::splat(6.), Vec2::splat(16.)] {
                let (start, _, collapsed) = row_content(row, 0., text, size, 1., rtl);
                let label = Rect::from_min_size(start, text);
                let group = label.union(collapsed);
                assert_eq!(group.center(), row.center());
                assert_eq!(label.center().y, collapsed.center().y);
                if rtl {
                    assert_eq!(collapsed.right() + 4., label.left());
                } else {
                    assert_eq!(label.right() + 4., collapsed.left());
                }
                let (_, at, expanded) = row_content(row, 1., text, size, 1., rtl);
                let icon = Rect::from_center_size(at, Vec2::splat(28.));
                let overlap = if size.x > 6. { 12. } else { 6. };
                assert_eq!(
                    expanded.top(),
                    icon.top() - if size.x > 6. { 2. } else { 0. }
                );
                assert_eq!(
                    if rtl {
                        expanded.right() - icon.left()
                    } else {
                        icon.right() - expanded.left()
                    },
                    overlap
                );
                let (_, _, fading) = row_content(row, 1., text, size, 0.5, rtl);
                assert_eq!(expanded, fading);
            }
        }
    }

    #[test]
    fn disappearing_count_keeps_its_text_and_anchor_until_the_fade_ends() {
        let ctx = egui::Context::default();
        let mut selected = 0;
        let mut run = |visible| {
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 480.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.style_mut().animation_time = 0.3;
                            let mut rail = GlassNavigationRail::new(
                                &mut selected,
                                &["Home", "Library"],
                                &[Symbol::HomeScreen, Symbol::Book],
                            );
                            if visible {
                                rail = rail.badge(0, Badge::new("8"));
                            }
                            ui.add(rail);
                        });
                },
            );
            output
                .shapes
                .into_iter()
                .find_map(|entry| match entry.shape {
                    Shape::Text(text) if text.galley.job.text == "8" => Some(text.pos),
                    _ => None,
                })
        };
        let anchor = run(true).unwrap();
        for _ in 0..5 {
            assert_eq!(run(false), Some(anchor));
        }
        for _ in 0..24 {
            run(false);
        }
        assert_eq!(run(false), None);
    }

    #[test]
    fn adding_a_badge_under_a_held_press_does_not_retarget_the_tap() {
        let ctx = egui::Context::default();
        let mut selected = 0;
        let mut expanded = false;
        let mut run = |events, badge| {
            let mut result = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 480.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.style_mut().animation_time = 0.;
                            let mut rail =
                                GlassNavigationRail::new(&mut selected, &["One", "One"], &[])
                                    .expanded(&mut expanded)
                                    .show_toggle(false)
                                    .overlay(true);
                            if badge {
                                rail = rail.badge(0, Badge::new("8"));
                            }
                            let response = ui.add(rail);
                            result = Some((response.rect, selected));
                        });
                },
            );
            result.unwrap()
        };
        let (plain, _) = run(vec![], false);
        let pos = plain.center() + vec2(4., 0.);
        let press = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        run(vec![Event::PointerMoved(pos), press(true)], false);
        let (badged, current) = run(vec![], true);
        assert_eq!(badged.width(), plain.width() + 32.);
        assert_eq!(badged.center(), plain.center());
        assert_eq!(current, 0);
        assert_eq!(run(vec![press(false)], true).1, 1);
    }

    #[test]
    fn column_and_capsule_match_the_rail_insets() {
        assert_eq!(GlassNavigationRail::width(), 274.);
        assert_eq!(content_height(3, 3), 210.);
        assert_eq!(content_height(3, 2), 227.);
        let (width, slots) = collapsed_slots(&[60., 100., 40.], 960., true);
        assert_eq!(width, 357.);
        assert_eq!(slots, [52., 146., 280., 354.]);
        assert_eq!(slot_at(&slots, 146.), 1);
        assert_eq!(slot_at(&slots, 380.), 2);
        let (width, slots) = collapsed_slots(&[60., 100., 40.], 400., false);
        assert_eq!(width, 238.);
        assert!((slots[3] - 235.).abs() < 0.001);
    }

    #[test]
    fn reveal_scrolls_under_the_fixed_header_and_across_the_divider() {
        let (_, slots) = collapsed_slots(&[30.; 4], 720., true);
        let mut state = State::new(true, 0, 8, 4, &slots);
        let panel = 200.;
        let limit = content_height(8, 4) - panel;
        state.reveal(7, 4, panel, limit);
        assert_eq!(row_top(7, 4) + ROW - state.offset, panel - 4.);
        state.reveal(1, 4, panel, limit);
        assert_eq!(row_top(1, 4) - state.offset, FIRST);
        state.reveal(0, 4, panel, limit);
        assert_eq!(state.offset, 0.);
    }

    #[test]
    fn dragging_previews_then_commits_or_cancels() {
        let ctx = egui::Context::default();
        let mut selected = 0;
        let mut frame = |events| {
            let mut result = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.style_mut().animation_time = 0.;
                            let r = ui.add(GlassNavigationRail::new(
                                &mut selected,
                                &["A", "B", "C"],
                                &[],
                            ));
                            assert_eq!(r.rect.width(), GlassNavigationRail::width());
                            result = Some((selected, r.changed()));
                        });
                },
            );
            result.unwrap()
        };
        let first = pos2(90., MARGIN + FIRST + ROW / 2.);
        let last = first + vec2(0., 2. * PITCH);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        frame(vec![]);
        frame(vec![Event::PointerMoved(first), button(first, true)]);
        assert_eq!(frame(vec![Event::PointerMoved(last)]), (0, false));
        assert_eq!(frame(vec![button(last, false)]), (2, true));
        frame(vec![Event::PointerMoved(first), button(first, true)]);
        frame(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(frame(vec![button(first, false)]), (2, false));
        frame(vec![button(first, true)]);
        assert_eq!(frame(vec![button(first, false)]), (0, true));
    }
}
