// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/TabRow.kt.
use super::button::surface_bounds;
use super::*;
use egui::{ScrollArea, emath::GuiRounding, scroll_area::ScrollBarVisibility};

#[cfg(test)]
mod tests;

/// Equal-width tabs that scroll horizontally below their minimum width.
#[must_use = "add these tabs with ui.add(...)"]
pub struct TabRow<'a> {
    selected: &'a mut usize,
    labels: &'a [&'a str],
    width: Option<f32>,
    contour: bool,
    indication: bool,
}

impl<'a> TabRow<'a> {
    pub fn new(selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self {
            selected,
            labels,
            width: None,
            contour: true,
            indication: false,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Use the larger, unframed style.
    pub fn plain(mut self) -> Self {
        self.contour = false;
        self
    }

    /// Show a hover and press overlay. As in Miuix, it is off by default.
    pub fn indication(mut self, enabled: bool) -> Self {
        self.indication = enabled;
        self
    }

    /// Whether this row needs horizontal scrolling in the available space.
    /// Nested pagers can reserve the returned response's visible bounds.
    pub fn is_scrollable(&self, ui: &Ui) -> bool {
        !self.labels.is_empty() && self.metrics(ui).max_scroll() > 0.
    }

    fn metrics(&self, ui: &Ui) -> Metrics {
        let density = ui.pixels_per_point();
        let (minimum, inset, gap, height, radius) = if self.contour {
            (62_f32, 5_f32, 5_f32, 45., 8.)
        } else {
            (76_f32, 0_f32, 9_f32, 42., 12.)
        };
        let count = self.labels.len().max(1);
        let width = width_or(self.width, ui.available_width())
            .min(ui.available_width())
            .max(1.);
        let inset = inset.round_to_pixels(density).min(width * 0.1);
        let ideal_gap = gap;
        let gap = gap.round_to_pixels(density);
        let view_width = width - 2. * inset;
        // calculateTabWidth also returns the ideal width above maxWidth when
        // all tabs fit. Only the minimum forces a horizontal scroll range.
        let ideal = (view_width - (count - 1) as f32 * gap) / count as f32;
        let platform = crate::typography::uses_platform_metrics(ui);
        let item = if platform {
            let natural = (view_width - (count - 1) as f32 * ideal_gap) / count as f32;
            natural.max(minimum).round_to_pixels(density)
        } else if ideal < minimum {
            minimum.round_to_pixels(density)
        } else {
            ideal
        };
        Metrics {
            count,
            width,
            height: crate::typography::platform_dp(ui, height),
            inset,
            gap,
            radius,
            item,
            rtl: ui.layout().prefer_right_to_left(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Metrics {
    count: usize,
    width: f32,
    height: f32,
    inset: f32,
    gap: f32,
    radius: f32,
    item: f32,
    rtl: bool,
}
impl Metrics {
    fn extent(self) -> f32 {
        self.count as f32 * self.item + (self.count - 1) as f32 * self.gap
    }
    fn max_scroll(self) -> f32 {
        let extra = self.extent() - (self.width - 2. * self.inset);
        if extra > 0.001 { extra } else { 0. }
    }
    fn left(self, index: f32) -> f32 {
        let i = if self.rtl {
            (self.count - 1) as f32 - index
        } else {
            index
        };
        i * (self.item + self.gap)
    }
    fn centered(self, index: usize) -> f32 {
        let x = self.left(index.min(self.count - 1) as f32);
        (x + (self.item - self.width) * 0.5 + self.inset).clamp(0., self.max_scroll())
    }
}

#[derive(Clone, Copy)]
struct Travel {
    from: f32,
    start: f64,
}

#[derive(Clone, Copy)]
struct State {
    layout: Metrics,
    selected: usize,
    offset: f32,
    travel: Option<Travel>,
    indicator: f32,
    slide: Option<Travel>,
}
impl State {
    fn new(layout: Metrics, selected: usize) -> Self {
        Self {
            layout,
            selected,
            offset: layout.centered(selected),
            travel: None,
            indicator: selected as f32,
            slide: None,
        }
    }

    fn update(&mut self, ui: &Ui, selected: usize, now: f64) {
        if selected != self.selected {
            self.slide = Some(Travel {
                from: self.indicator,
                start: now,
            });
            self.travel = Some(Travel {
                from: self.offset,
                start: now,
            });
            self.selected = selected;
        }
        let animate = ui.style().animation_time > 0.;
        if let Some(slide) = self.slide {
            let t = ((now - slide.start) / 0.2).clamp(0., 1.) as f32;
            if self.layout.inset == 0. || !animate || t >= 1. {
                self.indicator = selected as f32;
                self.slide = None;
            } else {
                self.indicator = egui::lerp(slide.from..=selected as f32, t);
                ui.ctx().request_repaint();
            }
        }
        if let Some(travel) = self.travel {
            let target = self.layout.centered(selected);
            let t = (now - travel.start).max(0.) as f32 * 1500_f32.sqrt();
            let remaining = (travel.from - target) * (1. + t) * (-t).exp();
            if !animate || remaining.abs() * ui.pixels_per_point() <= 0.5 {
                self.offset = target;
                self.travel = None;
            } else {
                self.offset = target + remaining;
                ui.ctx().request_repaint();
            }
        }
    }
}

fn tab_key(ui: &Ui, tab: &Response, index: usize, layout: Metrics) -> Option<usize> {
    if !tab.enabled() || !tab.has_focus() {
        return None;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            tab.id,
            EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            },
        )
    });
    let count = layout.count;
    let (back, forward) = if layout.rtl {
        (Key::ArrowRight, Key::ArrowLeft)
    } else {
        (Key::ArrowLeft, Key::ArrowRight)
    };
    ui.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, back) {
            Some((index + count - 1) % count)
        } else if i.consume_key(Modifiers::NONE, forward) {
            Some((index + 1) % count)
        } else if i.consume_key(Modifiers::NONE, Key::Home) {
            Some(0)
        } else if i.consume_key(Modifiers::NONE, Key::End) {
            Some(count - 1)
        } else {
            None
        }
    })
}

impl Widget for TabRow<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        if self.labels.is_empty() {
            return ui.allocate_response(egui::Vec2::ZERO, Sense::hover());
        }
        let layout = self.metrics(ui);
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(layout.width, layout.height), Sense::hover());
        let id = response.id;
        let view = rect.shrink(layout.inset);
        let platform = crate::typography::uses_platform_metrics(ui);
        let density = ui.pixels_per_point();
        let surface = surface_bounds(rect, density, platform);
        let paint = Colors::of(ui);
        if self.contour {
            fill_squircle(
                ui.painter(),
                surface,
                layout.radius + layout.inset,
                paint.surface,
            );
        } else {
            ui.painter().rect_filled(surface, 0., paint.surface);
        }
        let now = ui.input(|i| i.time);
        let old = ui
            .data(|d| d.get_temp::<State>(id))
            .filter(|s| s.layout == layout);
        let mut state = old.unwrap_or_else(|| State::new(layout, *self.selected));
        state.update(ui, *self.selected, now);
        let mut row = ui.new_child(
            UiBuilder::new()
                .id_salt(id)
                .max_rect(view)
                .layout(Layout::top_down(Align::Min)),
        );
        row.shrink_clip_rect(view);
        row.style_mut().always_scroll_the_only_direction = false;
        let previous = *self.selected;
        let offset = state.offset;
        let scrollable = layout.max_scroll() > 0.;
        let mut draw = |list: &mut Ui| {
            let (area, _) =
                list.allocate_exact_size(vec2(layout.extent(), view.height()), Sense::hover());
            let segment = |index: f32| {
                Rect::from_min_size(
                    area.min + vec2(layout.left(index), 0.),
                    vec2(layout.item, view.height()),
                )
            };
            // Align the stationary edges before adding the indicator's fractional
            // travel. A scrolling row owns its horizontal position throughout.
            let strip = surface_bounds(area, density, platform);
            let painted = |mut bounds: Rect| {
                if platform {
                    bounds.min.y = strip.top();
                    bounds.max.y = strip.bottom();
                    if !scrollable {
                        bounds = bounds.translate(vec2(strip.left() - area.left(), 0.));
                    }
                }
                bounds
            };
            let mut tabs = Vec::with_capacity(layout.count);
            for index in 0..layout.count {
                let tab = list.interact(segment(index as f32), id.with(index), Sense::click());
                if tab.clicked() {
                    *self.selected = index;
                } else if let Some(next) = tab_key(list, &tab, index, layout) {
                    *self.selected = next;
                    list.memory_mut(|m| m.request_focus(id.with(next)));
                }
                tabs.push(tab);
            }
            if *self.selected != previous {
                response.mark_changed();
                state.update(list, *self.selected, now);
                list.ctx().request_repaint();
            }
            if *self.selected < layout.count {
                fill_squircle(
                    list.painter(),
                    painted(segment(state.indicator)),
                    layout.radius,
                    paint.surface_container,
                );
            }
            for (index, (mut tab, &label)) in tabs.into_iter().zip(self.labels).enumerate() {
                let selected = index == *self.selected;
                tab.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        tab.enabled(),
                        selected,
                        label,
                    )
                });
                let bounds = painted(tab.rect);
                if !self.contour && !selected {
                    outline(
                        list,
                        bounds.shrink(0.5),
                        layout.radius,
                        Stroke::new(1_f32, paint.outline),
                    );
                }
                if self.indication {
                    paint_feedback(list, &tab, bounds, layout.radius);
                }
                focus_ring(list, &tab, bounds, layout.radius);
                let color = if !tab.enabled() {
                    paint.disabled_on_surface
                } else if selected {
                    paint.on_background
                } else {
                    paint.on_surface_variant_summary
                };
                let style = TextStyle::new(if self.contour { 14. } else { 16. });
                let style = if selected { style.bold() } else { style };
                let content = if self.contour {
                    tab.rect
                } else {
                    tab.rect.shrink2(vec2(12., 0.))
                };
                let elided = if platform {
                    measured_label(list, content, label, style, color)
                } else {
                    line(
                        list,
                        content,
                        label,
                        style.font_id(list),
                        color,
                        Align2::CENTER_CENTER,
                    )
                };
                if elided {
                    tab = tab.on_hover_text(label);
                }
                response |= tab.on_hover_cursor(CursorIcon::PointingHand);
            }
        };
        if scrollable {
            // ScrollArea normally learns its overflow after the first paint.
            // Register the surface in time for an immediate first-frame drag.
            if old.is_none() {
                let scroll_id = row.make_persistent_id(egui::Id::new("strip"));
                egui::scroll_area::State::default().store(ui.ctx(), scroll_id);
                row.interact(view, scroll_id.with("area"), Sense::drag());
            }
            let out = ScrollArea::horizontal()
                .id_salt("strip")
                .min_scrolled_width(0.)
                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                .auto_shrink([false, false])
                .horizontal_scroll_offset(offset)
                .show(&mut row, draw);
            if *self.selected == previous {
                if (out.state.offset.x - offset).abs() > 0.01 {
                    state.travel = None;
                }
                state.offset = out.state.offset.x.clamp(0., layout.max_scroll());
            }
            if ui.is_enabled() && ui.input(|i| i.key_pressed(Key::Tab) && !i.modifiers.shift) {
                ui.memory_mut(|m| {
                    if m.has_focus(out.id.with("area")) {
                        m.request_focus(id.with((*self.selected).min(layout.count - 1)));
                    }
                });
            }
        } else {
            draw(&mut row);
        }
        ui.data_mut(|d| d.insert_temp(id, state));
        response.rect = rect;
        response.interact_rect = rect.intersect(ui.clip_rect());
        response
    }
}
