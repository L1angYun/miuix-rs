// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/TabRow.kt.
use super::button::surface_bounds;
use super::*;
use crate::typography::{TextStyles, paint_galley, uses_platform_metrics};
use egui::{
    Id, ScrollArea,
    cache::FramePublisher,
    emath::GuiRounding,
    scroll_area::{ScrollBarVisibility, State as ScrollState},
};

#[cfg(test)]
mod tests;

const CONTOUR_PADDING: f32 = 5.;

/// The resting and selected fills and label colors for both tab row styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabRowColors {
    pub background_color: Color32,
    pub content_color: Color32,
    pub selected_background_color: Color32,
    pub selected_content_color: Color32,
}

impl TabRowColors {
    pub fn of(ui: &Ui) -> Self {
        Self::from_scheme(&Colors::of(ui))
    }

    fn from_scheme(colors: &Colors) -> Self {
        Self {
            background_color: colors.surface,
            content_color: colors.on_surface_variant_summary,
            selected_background_color: colors.surface_container,
            selected_content_color: colors.on_background,
        }
    }
}

/// Equal-width tabs that scroll horizontally below their minimum width.
#[must_use = "add these tabs with ui.add(...)"]
pub struct TabRow<'a> {
    selected: &'a mut usize,
    labels: &'a [&'a str],
    on_select: Option<Box<dyn FnMut(usize) + 'a>>,
    width: Option<f32>,
    height: Option<f32>,
    min_tab_width: Option<f32>,
    max_tab_width: Option<f32>,
    spacing: Option<f32>,
    radius: Option<f32>,
    alignment: Align2,
    colors: Option<TabRowColors>,
    contour: bool,
    indication: bool,
}

impl<'a> TabRow<'a> {
    pub fn new(selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self {
            selected,
            labels,
            on_select: None,
            width: None,
            height: None,
            min_tab_width: None,
            max_tab_width: None,
            spacing: None,
            radius: None,
            alignment: Align2::CENTER_CENTER,
            colors: None,
            contour: true,
            indication: false,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Total row height, including the contour's vertical padding.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.is_finite().then_some(height.max(0.));
        self
    }

    /// The width below which tabs start scrolling instead of shrinking.
    pub fn min_tab_width(mut self, width: f32) -> Self {
        self.min_tab_width = width.is_finite().then_some(width.max(0.));
        self
    }

    /// Miuix's preferred upper bound. Tabs still expand past it to fill
    /// spare space when the entire strip fits.
    pub fn max_tab_width(mut self, width: f32) -> Self {
        self.max_tab_width = width.is_finite().then_some(width.max(0.));
        self
    }

    pub fn item_spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing.is_finite().then_some(spacing.max(0.));
        self
    }

    /// Radius of a tab. The contour adds its padding to the outer radius.
    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.radius = radius.is_finite().then_some(radius.max(0.));
        self
    }

    /// Alignment within each tab. Horizontal Min and Max follow reading order.
    pub fn content_alignment(mut self, alignment: Align2) -> Self {
        self.alignment = alignment;
        self
    }

    pub fn colors(mut self, colors: TabRowColors) -> Self {
        self.colors = Some(colors);
        self
    }

    /// Called for each activation, including a click on the current tab.
    /// The response reports a change only when the selected index changes.
    pub fn on_select(mut self, select: impl FnMut(usize) + 'a) -> Self {
        self.on_select = Some(Box::new(select));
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
        if self.labels.is_empty() {
            return false;
        }
        let layout = self.metrics(ui);
        layout.item > 0. && layout.height > 2. * layout.inset && layout.max_scroll() > 0.
    }

    fn metrics(&self, ui: &Ui) -> Metrics {
        let density = ui.pixels_per_point();
        let (min, max, inset, gap, height, radius) = if self.contour {
            (62., 84., CONTOUR_PADDING, 5., 45., 8.)
        } else {
            (76., 98., 0_f32, 9., 42., 12.)
        };
        let minimum = self.min_tab_width.unwrap_or(min);
        let maximum = self.max_tab_width.unwrap_or(max).max(minimum);
        let platform = uses_platform_metrics(ui);
        let height = self.height.unwrap_or(height);
        let height = if platform {
            height.round_to_pixels(density)
        } else {
            height
        };
        let count = self.labels.len().max(1);
        let width = width_or(self.width, ui.available_width())
            .min(ui.available_width())
            .max(1.);
        let inset = inset.round_to_pixels(density).min(width.min(height) * 0.5);
        let spacing = self.spacing.unwrap_or(gap);
        let gap = spacing.round_to_pixels(density);
        let view_width = width - 2. * inset;
        // Compose measures with unrounded spacing, then LazyRow places
        // items using the individually rounded gap.
        let scale = if platform { density } else { 1. };
        let available = if platform {
            (view_width * density).round()
        } else {
            view_width
        };
        let total_gap = (count - 1) as f32 * if platform { spacing * scale } else { gap };
        let ideal = (available - total_gap) / count as f32;
        let item = if ideal < minimum * scale {
            minimum.round_to_pixels(density)
        } else {
            // calculateTabWidth allows the ideal width above maxWidth
            // when there is still room after all items reach the maximum.
            let maximum = maximum * scale;
            let width = if ideal > maximum && maximum * count as f32 + total_gap >= available {
                maximum
            } else {
                ideal
            };
            if platform {
                width.round() / scale
            } else {
                width
            }
        };
        Metrics {
            count,
            width,
            height,
            inset,
            gap,
            spacing,
            minimum,
            maximum,
            density,
            platform,
            radius: self.radius.unwrap_or(radius),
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
    spacing: f32,
    minimum: f32,
    maximum: f32,
    density: f32,
    platform: bool,
    radius: f32,
    item: f32,
    rtl: bool,
}
impl Metrics {
    fn same_config(self, other: Self) -> bool {
        self.count == other.count
            && self.spacing == other.spacing
            && self.minimum == other.minimum
            && self.maximum == other.maximum
            && self.radius == other.radius
            && self.inset == other.inset
            && self.density == other.density
            && self.platform == other.platform
            && self.rtl == other.rtl
    }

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
        let spare = self.width - 2. * self.inset - self.item;
        let margin = if self.platform {
            // centerOffset uses integer division, relative to the start edge.
            ((spare * self.density).round() * 0.5).trunc() / self.density
        } else {
            spare * 0.5
        };
        let x = index.min(self.count - 1) as f32 * (self.item + self.gap);
        let max_scroll = self.max_scroll();
        let logical = (x - margin).clamp(0., max_scroll);
        if self.rtl {
            max_scroll - logical
        } else {
            logical
        }
    }

    fn visible(self, area: Rect, clip: Rect) -> std::ops::Range<usize> {
        let clip = area.intersect(clip);
        let step = self.item + self.gap;
        if !clip.is_positive() || self.item <= 0. || !step.is_finite() {
            return 0..0;
        }
        let first = (((clip.left() - area.left()) / step).floor() as usize).min(self.count);
        let end = (((clip.right() - area.left()) / step).ceil() as usize).min(self.count);
        if self.rtl {
            self.count - end..self.count - first
        } else {
            first..end
        }
    }

    fn indicator_left(self, area: Rect, view: Rect, position: f32) -> f32 {
        if !self.platform {
            return area.left() + self.left(position);
        }
        let scroll = if self.rtl {
            area.right() - view.right()
        } else {
            view.left() - area.left()
        }
        .max(0.);
        let step = self.item + self.gap;
        let first = (scroll / step).floor();
        // TabRowConfig subtracts the first visible item's index before
        // applying fractional spacing. IntOffset rounds the result once.
        let anchor = |index: f32| {
            let distance = (index - first) * (self.item + self.spacing) - (scroll - first * step);
            (distance * self.density + 0.5).floor() / self.density
        };
        // Keep native subpixel motion between the two aligned destinations.
        let distance = egui::lerp(
            anchor(position.floor())..=anchor(position.ceil()),
            position.fract(),
        );
        if self.rtl {
            view.right().round_to_pixels(self.density) - distance - self.item
        } else {
            view.left().round_to_pixels(self.density) + distance
        }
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
    focus: Option<usize>,
    scroll: Option<ScrollState>,
}
impl State {
    fn load(ctx: &egui::Context, id: Id) -> Option<Self> {
        ctx.memory_mut(|m| {
            m.caches
                .cache::<FramePublisher<Id, Self>>()
                .get(&id)
                .copied()
        })
    }

    fn store(self, ctx: &egui::Context, id: Id) {
        ctx.memory_mut(|m| m.caches.cache::<FramePublisher<Id, Self>>().set(id, self));
    }

    fn new(layout: Metrics, selected: usize) -> Self {
        Self {
            layout,
            selected,
            offset: layout.centered(selected),
            travel: None,
            indicator: selected as f32,
            slide: None,
            focus: None,
            scroll: None,
        }
    }

    fn resize(&mut self, layout: Metrics, selected: usize) {
        if self.layout.width != layout.width {
            // Width is measured on every layout. Changing it must not restart
            // a contour slide, whose progress is expressed in tab positions.
            self.offset = if self.travel.is_some() {
                self.offset.min(layout.max_scroll())
            } else {
                // A responsive layout may change the selection and width
                // together. Center the current input on the first resized pass.
                layout.centered(selected)
            };
            self.scroll = None;
        }
        self.layout = layout;
    }

    fn update(&mut self, ui: &Ui, selected: usize, now: f64) {
        if selected != self.selected {
            if self.selected < self.layout.count && selected < self.layout.count {
                self.slide = Some(Travel {
                    from: self.indicator,
                    start: now,
                });
            } else {
                self.indicator = selected as f32;
                self.slide = None;
            }
            self.scroll = None;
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
                self.offset = (target + remaining).clamp(0., self.layout.max_scroll());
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

fn aligned_label(
    ui: &Ui,
    rect: Rect,
    label: &str,
    style: TextStyle,
    color: Color32,
    alignment: Align2,
) -> bool {
    if alignment == Align2::CENTER_CENTER {
        return measured_label(ui, rect, label, style, color);
    }
    let mut job = style.layout_job(ui, label, color, rect.width());
    job.wrap = TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    let elided = galley.elided;
    let scale = ui.pixels_per_point();
    let width = if elided {
        None
    } else {
        style.single_line_width(ui, label)
    }
    .unwrap_or_else(|| (galley.size().x * scale - 0.001).ceil() / scale);
    // Box alignment uses the measured pixel size; preserve the platform
    // baseline and atlas path even for non-centered content.
    let offset = |align: Align, outer: f32, inner: f32| {
        let spare = (outer * scale).round() - (inner * scale).round();
        (spare * align.to_factor() + 0.5).floor() / scale
    };
    let origin = rect.min
        + vec2(
            offset(alignment.x(), rect.width(), width),
            offset(alignment.y(), rect.height(), galley.size().y),
        )
        + style.galley_offset(ui, &galley);
    paint_galley(&ui.painter_at(rect), origin, galley, color);
    elided
}

impl Widget for TabRow<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        if self.labels.is_empty() {
            return ui.allocate_response(egui::Vec2::ZERO, Sense::hover());
        }
        let layout = self.metrics(ui);
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(layout.width, layout.height), Sense::hover());
        let id = response.id;
        let view = rect.shrink(layout.inset);
        let old = State::load(ui.ctx(), id).filter(|s| s.layout.same_config(layout));
        if !ui.is_rect_visible(rect)
            || !view.is_positive()
            || layout.item <= 0.
            || !layout.extent().is_finite()
        {
            // Preserve a manually scrolled position while a parent list
            // clips the row, without running hidden animation or layout.
            if let Some(mut state) = old {
                state.resize(layout, *self.selected);
                if state.selected != *self.selected
                    || state.travel.is_some()
                    || state.slide.is_some()
                {
                    state = State::new(layout, *self.selected);
                }
                state.scroll = None;
                state.store(ui.ctx(), id);
            }
            ui.skip_ahead_auto_ids(1);
            return response;
        }
        let platform = layout.platform;
        let density = layout.density;
        let surface = surface_bounds(rect, density, platform);
        let paint = Colors::of(ui);
        let colors = self
            .colors
            .unwrap_or_else(|| TabRowColors::from_scheme(&paint));
        if self.contour {
            fill_squircle(
                ui.painter(),
                surface,
                layout.radius + CONTOUR_PADDING,
                colors.background_color,
            );
        } else {
            ui.painter()
                .rect_filled(surface, 0., colors.background_color);
        }
        let now = ui.input(|i| i.time);
        let mut state = old.unwrap_or_else(|| State::new(layout, *self.selected));
        state.resize(layout, *self.selected);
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
        let scroll = state.scroll.take();
        let scrollable = layout.max_scroll() > 0.;
        let scroll_id = scrollable.then(|| row.make_persistent_id(Id::new("strip")));
        let mut draw = |list: &mut Ui| {
            let (mut area, _) =
                list.allocate_exact_size(vec2(layout.extent(), view.height()), Sense::hover());
            if layout.rtl && !scrollable {
                area = area.translate(vec2(view.right() - area.right(), 0.));
            }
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
            let clip = list.clip_rect();
            let visible = layout.visible(area, clip);
            // The drag area registers before the tabs. Redirect its focus
            // before publishing widget info, while gained_focus is still true.
            if let Some(scroll_id) = scroll_id
                && list.is_enabled()
                && list.input(|i| i.key_pressed(Key::Tab) && !i.modifiers.shift)
            {
                list.memory_mut(|m| {
                    if m.has_focus(scroll_id.with("area")) {
                        let index = (*self.selected).min(layout.count - 1);
                        state.focus = Some(index);
                        m.request_focus(id.with(index));
                    }
                });
            }
            // Keep just one extra interaction alive while the viewport is
            // travelling to a keyboard destination (e.g. Home or End).
            let focused = list.memory(|m| m.focused());
            let keep = state
                .focus
                .take()
                .filter(|&i| !visible.contains(&i) && focused == Some(id.with(i)));
            let mut tabs = Vec::with_capacity(visible.len() + usize::from(keep.is_some()));
            for index in visible.chain(keep) {
                let bounds = segment(index as f32);
                let in_view = bounds.intersect(clip).is_positive();
                if !in_view && focused != Some(id.with(index)) {
                    continue;
                }
                let tab = list.interact(bounds, id.with(index), Sense::click());
                if tab.has_focus() {
                    state.focus = Some(index);
                }
                let activation = if tab.clicked() {
                    Some(index)
                } else {
                    let next = tab_key(list, &tab, index, layout);
                    if let Some(next) = next {
                        state.focus = Some(next);
                        list.memory_mut(|m| m.request_focus(id.with(next)));
                    }
                    next
                };
                if let Some(next) = activation {
                    *self.selected = next;
                    if let Some(select) = &mut self.on_select {
                        select(next);
                    }
                }
                tabs.push((index, tab));
            }
            // Home, End or an arrow may have just moved focus beyond the
            // measured range. Waiting for the next frame loses FocusGained.
            if let Some(index) = state.focus
                && focused != Some(id.with(index))
                && !tabs.iter().any(|(i, _)| *i == index)
            {
                let tab = list.interact(segment(index as f32), id.with(index), Sense::click());
                tabs.push((index, tab));
            }
            if *self.selected != previous {
                response.mark_changed();
                state.update(list, *self.selected, now);
                list.ctx().request_repaint();
            }
            if *self.selected < layout.count {
                let left = layout.indicator_left(area, view, state.indicator);
                let indicator = Rect::from_min_size(
                    egui::pos2(left, strip.top()),
                    vec2(layout.item, strip.height()),
                );
                if indicator.intersects(clip) {
                    fill_squircle(
                        list.painter(),
                        indicator,
                        layout.radius,
                        colors.selected_background_color,
                    );
                }
            }
            let styles = TextStyles::of(list);
            let size = if self.contour {
                styles.body2.font_size
            } else {
                styles.body1.font_size
            };
            let alignment = if layout.rtl {
                self.alignment.flip_x()
            } else {
                self.alignment
            };
            let padding = if self.contour {
                0.
            } else if platform {
                12_f32.round_to_pixels(density)
            } else {
                12.
            };
            for (index, mut tab) in tabs {
                let label = self.labels[index];
                let selected = index == *self.selected;
                tab.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        tab.enabled(),
                        selected,
                        label,
                    )
                });
                if !tab.interact_rect.is_positive() {
                    response |= tab;
                    continue;
                }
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
                    colors.selected_content_color
                } else {
                    colors.content_color
                };
                let style = TextStyle::new(size);
                let style = if selected { style.bold() } else { style };
                let content = tab.rect.shrink2(vec2(padding, 0.));
                let elided = if !content.intersect(clip).is_positive() {
                    !content.is_positive()
                } else if platform {
                    aligned_label(list, content, label, style, color, alignment)
                } else {
                    line(list, content, label, style.font_id(list), color, alignment)
                };
                if elided {
                    tab = tab.on_hover_text(label);
                }
                response |= tab.on_hover_cursor(CursorIcon::PointingHand);
            }
        };
        if let Some(scroll_id) = scroll_id {
            // ScrollArea normally learns its overflow after the first paint.
            // Register the surface in time for an immediate first-frame drag.
            if let Some(scroll) = scroll {
                scroll.store(ui.ctx(), scroll_id);
            } else {
                row.interact(view, scroll_id.with("area"), Sense::drag());
            }
            let out = ScrollArea::horizontal()
                .id_salt("strip")
                .min_scrolled_width(0.)
                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                .auto_shrink([false, false])
                .horizontal_scroll_offset(offset)
                .show(&mut row, draw);
            // Keep the private ScrollArea's inertia in the same short-lived
            // frame cache as the row, not one persistent record per past id.
            ui.data_mut(|d| d.remove::<ScrollState>(out.id));
            if *self.selected == previous {
                if (out.state.offset.x - offset).abs() > 0.01 {
                    state.travel = None;
                }
                state.offset = out.state.offset.x.clamp(0., layout.max_scroll());
                state.scroll = Some(out.state);
            }
        } else {
            draw(&mut row);
        }
        state.store(ui.ctx(), id);
        response.rect = rect;
        response.interact_rect = rect.intersect(ui.clip_rect());
        response
    }
}
