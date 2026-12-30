// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from basic/BreadcrumbBar.kt (Apache-2.0).

use super::Indication;
use crate::{
    Colors, Palette, Symbol,
    geometry::{squircle_points_with_extension, squircle_shape},
    typography::{FontWeight, TextStyle, TextStyles},
};
use egui::{
    Align, Color32, CursorIcon, Galley, Id, Key, Layout, Margin, Rect, Response, ScrollArea, Sense,
    Shape, Ui, UiBuilder, Widget, WidgetInfo, WidgetType,
    cache::FramePublisher,
    epaint::{TextureAtlas, mutex::Mutex},
    pos2,
    scroll_area::ScrollBarVisibility,
    text::TextWrapping,
    vec2,
};
use std::sync::{Arc, Weak};

mod state;
pub use state::BreadcrumbBarState;
#[cfg(test)]
mod tests;

const SEPARATOR: f32 = 18.;

/// One path segment with an optional, independent display label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BreadcrumbItem<'a> {
    pub path: &'a str,
    pub text: Option<&'a str>,
}

impl<'a> BreadcrumbItem<'a> {
    pub const fn new(path: &'a str) -> Self {
        Self { path, text: None }
    }

    pub const fn text(mut self, text: &'a str) -> Self {
        self.text = Some(text);
        self
    }

    pub fn label(&self) -> &'a str {
        self.text.unwrap_or(self.path)
    }
}

/// Join the original path segments without substituting display labels.
pub fn join_to_path(items: &[BreadcrumbItem<'_>], separator: &str) -> String {
    let mut result = String::new();
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            result.push_str(separator);
        }
        result.push_str(item.path);
    }
    result
}

/// Foreground, separator and capsule colors from BreadcrumbBarDefaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BreadcrumbBarColors {
    pub color: Color32,
    pub highlight_color: Color32,
    pub disabled_color: Color32,
    pub separator_color: Color32,
    pub background_color: Color32,
    pub highlight_background_color: Color32,
    pub disabled_background_color: Color32,
}

impl BreadcrumbBarColors {
    pub fn of(ui: &Ui) -> Self {
        Self::from(Colors::of(ui))
    }
}

impl From<Colors> for BreadcrumbBarColors {
    fn from(c: Colors) -> Self {
        let dynamic = c.is_dynamic();
        // BreadcrumbBar.kt's copy(alpha = ...) replaces the existing opacity.
        // The fixed dark onBackground is white with alpha 0xe6.
        let foreground = c.on_background.to_opaque();
        Self {
            color: foreground.gamma_multiply(0.55),
            highlight_color: if dynamic {
                c.on_primary_container
            } else {
                c.primary
            },
            disabled_color: c.disabled_on_secondary_variant,
            separator_color: c.on_surface_variant_actions,
            background_color: foreground.gamma_multiply(0.1),
            highlight_background_color: if dynamic {
                c.primary_container
            } else {
                c.primary.to_opaque().gamma_multiply(0.2)
            },
            disabled_background_color: c.disabled_secondary_variant,
        }
    }
}

enum Items<'a> {
    Path(&'a [&'a str]),
    Named(&'a [BreadcrumbItem<'a>]),
}

impl<'a> Items<'a> {
    fn len(&self) -> usize {
        match self {
            Self::Path(path) => path.len(),
            Self::Named(items) => items.len(),
        }
    }

    fn label(&self, index: usize) -> &'a str {
        match self {
            Self::Path(path) => path[index],
            Self::Named(items) => items[index].label(),
        }
    }
}

/// A scrollable path. Every segment, including the last, can be activated.
/// A click, Enter or Space writes its zero-based index into `request`.
/// The highlighted location is controlled separately by the caller.
///
/// ```
/// # fn example(ui: &mut egui::Ui, current: &mut usize) {
/// use miuix::actions::{BreadcrumbBar, BreadcrumbItem, join_to_path};
/// let path = [BreadcrumbItem::new("/storage/emulated/0").text("Internal storage"),
///             BreadcrumbItem::new("DataBackup"), BreadcrumbItem::new("apps")];
/// let mut request = None;
/// ui.add(BreadcrumbBar::from_items(&path, &mut request).highlight_index(*current));
/// if let Some(index) = request {
///     *current = index;
///     ui.label(join_to_path(&path[..=index], "/"));
/// }
/// # }
/// ```
#[must_use = "Add this widget with ui.add(...)"]
pub struct BreadcrumbBar<'a> {
    items: Items<'a>,
    request: &'a mut Option<usize>,
    highlight: Option<usize>,
    enabled: bool,
    indication: bool,
    indication_style: Option<crate::MiuixIndication>,
    colors: Option<BreadcrumbBarColors>,
    margin: Margin,
    max_width: f32,
    id: Option<Id>,
    state: Option<&'a mut BreadcrumbBarState>,
}

impl<'a> BreadcrumbBar<'a> {
    pub const ITEM_HEIGHT: f32 = 32.;
    pub const ITEM_HORIZONTAL_PADDING: f32 = 10.;
    pub const ITEM_MAX_WIDTH: f32 = 160.;
    pub const INSIDE_MARGIN: Margin = Margin::symmetric(12, 8);

    pub fn new(path: &'a [&'a str], request: &'a mut Option<usize>) -> Self {
        Self::build(Items::Path(path), request)
    }

    pub fn from_items(items: &'a [BreadcrumbItem<'a>], request: &'a mut Option<usize>) -> Self {
        Self::build(Items::Named(items), request)
    }

    fn build(items: Items<'a>, request: &'a mut Option<usize>) -> Self {
        Self {
            highlight: items.len().checked_sub(1),
            items,
            request,
            enabled: true,
            indication: true,
            indication_style: None,
            colors: None,
            margin: Self::INSIDE_MARGIN,
            max_width: Self::ITEM_MAX_WIDTH,
            id: None,
            state: None,
        }
    }

    /// Defaults to the final segment. A negative or out-of-range index
    /// disables both highlighting and automatic centering.
    pub fn highlight_index(mut self, index: impl TryInto<usize>) -> Self {
        self.highlight = index.try_into().ok().filter(|&i| i < self.items.len());
        self
    }

    /// Disable segment activation while preserving horizontal scrolling.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Toggle the press, hover and focus indication independently of its style.
    pub fn indication(mut self, enabled: bool) -> Self {
        self.indication = enabled;
        self
    }

    /// Override each segment's tint. Pass `None` to follow the local theme.
    /// [Self::indication] controls visibility and defaults to true.
    pub fn indication_style(mut self, style: impl Into<Option<crate::MiuixIndication>>) -> Self {
        self.indication_style = style.into();
        self
    }

    pub fn colors(mut self, colors: BreadcrumbBarColors) -> Self {
        self.colors = Some(colors);
        self
    }

    pub fn inside_margin(mut self, margin: Margin) -> Self {
        self.margin = margin;
        self
    }

    pub fn item_max_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.max_width = width.max(0.);
        }
        self
    }

    pub fn id_salt(mut self, id: impl std::hash::Hash) -> Self {
        self.id = Some(Id::new(id));
        self
    }

    /// Hoist the logical scroll position across widget recreation.
    pub fn list_state(mut self, state: &'a mut BreadcrumbBarState) -> Self {
        self.state = Some(state);
        self
    }
}

struct Segment {
    start: f32,
    width: f32,
    end: f32,
    ink: Color32,
    fill: Color32,
    style: TextStyle,
    label: Arc<Galley>,
}

#[derive(Clone, Copy, PartialEq)]
struct SegmentStyle {
    normal: TextStyle,
    highlight: Option<usize>,
    max_width: f32,
    enabled: bool,
    colors: BreadcrumbBarColors,
    density: f32,
    platform: bool,
}

// Each bar keeps just its last path. The atlas guard prevents reusing glyph
// UVs after font replacement, even at the same density and with the same text.
#[derive(Clone)]
struct CachedPath {
    atlas: Weak<Mutex<TextureAtlas>>,
    style: SegmentStyle,
    segments: Arc<[Segment]>,
}

type Paths = FramePublisher<Id, CachedPath>;

impl BreadcrumbBar<'_> {
    fn layout(&self, ui: &Ui, enabled: bool, colors: BreadcrumbBarColors) -> Arc<[Segment]> {
        // BreadcrumbBar.kt overrides only fontSize and fontWeight on Text.
        // The line height still comes from the enclosing main text style.
        let styles = TextStyles::of(ui);
        let normal = TextStyle {
            font_size: styles.body2.font_size,
            font_weight: FontWeight::Normal,
            ..styles.main
        };
        let style = SegmentStyle {
            normal,
            highlight: self.highlight,
            max_width: self.max_width,
            enabled,
            colors,
            density: ui.pixels_per_point(),
            platform: crate::typography::uses_platform_metrics(ui),
        };
        let id = self
            .id
            .map_or(ui.next_auto_id(), |id| ui.make_persistent_id(id));
        let atlas = ui.fonts(|fonts| fonts.texture_atlas());
        // Scroll, RTL, margins and the outer viewport only place segments.
        // Compare display labels directly, including the elided suffix.
        let hit = ui.memory_mut(|memory| {
            let paths = memory.caches.cache::<Paths>();
            let path = paths.get(&id)?;
            if path.style != style
                || !std::ptr::eq(path.atlas.as_ptr(), Arc::as_ptr(&atlas))
                || path.segments.len() != self.items.len()
                || path
                    .segments
                    .iter()
                    .enumerate()
                    .any(|(i, s)| s.label.text() != self.items.label(i))
            {
                return None;
            }
            let path = path.clone();
            let items = path.segments.clone();
            paths.set(id, path);
            Some(items)
        });
        if let Some(items) = hit {
            return items;
        }
        let mut x = 0.;
        let padding = 2. * Self::ITEM_HORIZONTAL_PADDING;
        let available = (self.max_width - padding).max(0.);
        let items: Arc<[Segment]> = (0..self.items.len())
            .map(|index| {
                let highlighted = self.highlight == Some(index);
                let style = if highlighted { normal.medium() } else { normal };
                let (ink, fill) = if !enabled {
                    (colors.disabled_color, colors.disabled_background_color)
                } else if highlighted {
                    (colors.highlight_color, colors.highlight_background_color)
                } else {
                    (colors.color, colors.background_color)
                };
                let mut job = style.layout_job(ui, self.items.label(index), ink, available);
                job.wrap = TextWrapping::truncate_at_width(available);
                let label = ui.painter().layout_job(job);
                let start = x;
                let width = (label.size().x + padding).min(self.max_width);
                x += width
                    + if index + 1 == self.items.len() {
                        0.
                    } else {
                        SEPARATOR
                    };
                Segment {
                    start,
                    width,
                    end: x,
                    ink,
                    fill,
                    style,
                    label,
                }
            })
            .collect();
        ui.memory_mut(|memory| {
            let path = CachedPath {
                atlas: Arc::downgrade(&atlas),
                style,
                segments: items.clone(),
            };
            memory.caches.cache::<Paths>().set(id, path);
        });
        items
    }
}

// Commands are in logical path order. Only the horizontal arrow direction is
// affected by the layout, as Home and End always refer to the path endpoints.
fn keyboard_target(ui: &Ui, id: Id, count: usize, rtl: bool) -> Option<usize> {
    let focused = ui.memory(|m| m.focused())?;
    let current = (0..count).find(|&i| focused == id.with(i))?;
    let (target, endpoint) = ui.input_mut(|i| {
        let mut key = |k| i.consume_key(egui::Modifiers::NONE, k);
        if key(Key::Home) {
            Some((0, true))
        } else if key(Key::End) {
            Some((count - 1, true))
        } else if key(if rtl { Key::ArrowRight } else { Key::ArrowLeft }) {
            Some((current.saturating_sub(1), false))
        } else if key(if rtl { Key::ArrowLeft } else { Key::ArrowRight }) {
            Some(((current + 1).min(count - 1), false))
        } else {
            None
        }
    })?;
    // Arrow navigation resolves from the actual item rectangles at the
    // end of the egui pass. Also requesting focus would skip one item.
    if endpoint {
        ui.memory_mut(|m| m.request_focus(id.with(target)));
    }
    Some(target)
}

impl Segment {
    fn paint(
        &self,
        ui: &Ui,
        hit: &Response,
        indication: bool,
        style: Option<crate::MiuixIndication>,
    ) {
        let rect = hit.rect;
        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return;
        }
        let radius = rect.height() / 2.;
        let mut bg = ui.painter().add(squircle_shape(rect, radius, self.fill));
        // MiuixIndication draws its tint before drawContent. Keep the
        // capsule native and clip only the label, even at full press alpha.
        if indication {
            let tint = Indication::overlay_with_style(ui, hit, false, Palette::of(ui), style);
            if tint.a() > 0 {
                let painter = ui.painter_at(rect);
                bg = if rect.width() == rect.height() {
                    painter.circle_filled(rect.center(), radius, tint)
                } else {
                    painter.rect_filled(rect, radius.min(rect.width() / 2.), tint)
                };
            }
        }
        let pos =
            rect.center() - self.label.size() * 0.5 + self.style.galley_offset(ui, &self.label);
        ui.painter().galley(pos, self.label.clone(), self.ink);
        // Width caps smaller than the ellipsis or unusually large fonts
        // must not paint through the capsule's circular clip.
        let clip = squircle_points_with_extension(rect, radius, 1.);
        crate::material::clip::children(ui, bg, rect, &clip, false);
        super::paint_face(
            ui,
            hit,
            rect,
            radius,
            Color32::TRANSPARENT,
            self.ink,
            Color32::TRANSPARENT,
        );
    }
}

fn separator(ui: &Ui, rect: Rect, rtl: bool, ink: Color32) {
    let x = if rtl {
        rect.left() - SEPARATOR / 2.
    } else {
        rect.right() + SEPARATOR / 2.
    };
    let icon = Rect::from_center_size(pos2(x, rect.center().y), vec2(12., 32.));
    if !ui.is_rect_visible(icon) {
        return;
    }
    let layer = ui.layer_id();
    let start = rtl.then(|| ui.ctx().graphics_mut(|g| g.entry(layer).next_idx()));
    Symbol::Next.paint(ui.painter(), icon, ink);
    if let Some(index) = start {
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(layer);
            if index.0 < list.next_idx().0 {
                list.mutate_shape(index, |command| {
                    if let Shape::Mesh(mesh) = &mut command.shape {
                        for v in &mut Arc::make_mut(mesh).vertices {
                            v.uv.x = 1. - v.uv.x;
                        }
                    }
                });
            }
        });
    }
}

impl Widget for BreadcrumbBar<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let rtl = ui.layout().prefer_right_to_left();
        let enabled = self.enabled && crate::nav::paint_enabled(ui);
        let colors = self.colors.unwrap_or_else(|| BreadcrumbBarColors::of(ui));
        let items = self.layout(ui, enabled, colors);
        let total = items.last().map_or(0., |s| s.end);
        let margin = self.margin.sum();
        let width = if ui.available_width().is_finite() {
            ui.available_width()
        } else {
            total + margin.x
        };
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, Self::ITEM_HEIGHT + margin.y), Sense::hover());
        let view = rect - self.margin;
        if !view.is_positive() {
            return response;
        }
        let id = self
            .id
            .map_or(response.id, |i| ui.make_persistent_id(i))
            .with("breadcrumb");
        let mut state = self
            .state
            .as_deref()
            .copied()
            .or_else(|| ui.data(|d| d.get_temp(id)))
            .unwrap_or_default();
        let interactive = self.enabled && ui.is_enabled();
        let focus = if interactive {
            keyboard_target(ui, id, items.len(), rtl)
        } else {
            None
        };
        let had_range = state.max_offset() > 0.;
        let reset = state.prepare(ui, &items, view.width(), self.highlight, focus);
        let rebound = state.rebound(ui, id, reset);
        let mut row = ui.new_child(
            UiBuilder::new()
                .id_salt(id)
                .max_rect(view)
                .layout(Layout::top_down(Align::Min)),
        );
        row.shrink_clip_rect(view);
        row.style_mut().always_scroll_the_only_direction = false;
        let scroll_id = row.make_persistent_id(Id::new("row"));
        let has_range = state.max_offset() > 0.;
        if reset || had_range != has_range {
            // Stop an earlier fling when the caller requests a new highlight.
            egui::scroll_area::State::default().store(ui.ctx(), scroll_id);
        }
        if has_range
            && (reset
                || !had_range
                || egui::scroll_area::State::load(ui.ctx(), scroll_id).is_none())
        {
            // ScrollArea learns that its content overflows only at the end
            // of the first pass. Register its drag surface now so that a
            // press delivered immediately after first paint can scroll.
            row.interact(view, scroll_id.with("area"), Sense::drag());
        }
        let clip = response.interact_rect;
        let out = ScrollArea::horizontal()
            .id_salt("row")
            .min_scrolled_width(0.)
            .scroll_source(if has_range {
                egui::scroll_area::ScrollSource::default()
            } else {
                egui::scroll_area::ScrollSource::NONE
            })
            .horizontal_scroll_offset(state.physical(rtl))
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(&mut row, |list| {
                if !self.enabled {
                    // Disable only the buttons. The parent scroller stays interactive.
                    let opacity = list.opacity();
                    list.disable();
                    list.set_opacity(opacity);
                }
                let extent = total.max(view.width());
                let start = list.next_widget_position().x + rebound;
                list.allocate_space(vec2(extent, Self::ITEM_HEIGHT));
                for (i, item) in items.iter().enumerate() {
                    let x = start
                        + if rtl {
                            extent - item.start - item.width
                        } else {
                            item.start
                        };
                    let face = Rect::from_min_size(
                        pos2(x, view.top()),
                        vec2(item.width, Self::ITEM_HEIGHT),
                    );
                    let mut hit = list
                        .interact(face, id.with(i), super::icon_button_sense(list))
                        .on_hover_cursor(CursorIcon::PointingHand);
                    crate::controls::cancel_press(list, &mut hit);
                    hit.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, hit.enabled(), self.items.label(i))
                    });
                    if hit.has_focus() && list.input(|i| i.key_pressed(Key::Tab)) {
                        hit.scroll_to_me(Some(Align::Center));
                    }
                    if hit.clicked() {
                        *self.request = Some(i);
                    }
                    item.paint(list, &hit, self.indication, self.indication_style);
                    if i + 1 < items.len() {
                        separator(
                            list,
                            face,
                            rtl,
                            if enabled {
                                colors.separator_color
                            } else {
                                colors.disabled_color
                            },
                        );
                    }
                    response = response.union(hit);
                }
            });
        if interactive
            && !items.is_empty()
            && ui.memory(|m| m.has_focus(out.id.with("area")))
            && ui.input(|i| i.key_pressed(Key::Tab) && !i.modifiers.shift)
        {
            // egui adds a focusable drag surface ahead of overflowing content.
            let index = items
                .iter()
                .position(|s| s.start + s.width > state.offset())
                .unwrap_or(0);
            ui.memory_mut(|m| m.request_focus(id.with(index)));
        }
        state.record(ui, out.id, out.state.offset.x, rtl);
        if let Some(external) = self.state {
            *external = state;
        } else {
            ui.data_mut(|d| d.insert_temp(id, state));
        }
        response.rect = rect;
        response.interact_rect = clip;
        response
    }
}
