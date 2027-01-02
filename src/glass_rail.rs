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
//!     let icons = [Symbol::HomeFill, Symbol::Settings];
//!     ui.add(GlassNavigationRail::new(selected, &["Home", "Settings"], &icons)
//!         .expanded(expanded));
//! }
//! ```

use crate::{
    Badge, GlassPress, Palette, Symbol, fast_out_slow_in as easing,
    geometry::{fill_squircle, squircle_points},
    glass::{Badges, nav_content},
};
use egui::{
    Color32, CursorIcon, Key, Pos2, Rect, Response, Sense, Shape, Stroke, TextureId, Ui, Vec2,
    Widget, WidgetInfo, WidgetType, pos2, response::Flags, vec2,
};

mod interaction;
mod label;
mod panel;
mod resize;
use interaction::{Edge, Gesture, PressTargets};
pub(crate) use panel::Effects as PillEffects;

type IconPainter<'a> = dyn Fn(&egui::Painter, usize, Rect, Color32, bool) + 'a;

const MARGIN: f32 = GlassNavigationRail::MARGIN;
const HEADER: f32 = 60.;
const FIRST: f32 = 64.;
const PITCH: f32 = 46.;
const ROW: f32 = 42.;
const CAPSULE: f32 = GlassNavigationRail::COLLAPSED_HEIGHT;
const DIVIDER: f32 = 17.;
const CONTENT_PADDING: f32 = 12.;
const LABEL_START: f32 = CONTENT_PADDING + 36.;
const LABEL_INSETS: f32 = LABEL_START + CONTENT_PADDING;
const BADGE_SPACING: f32 = 4.;
const BADGE_RESERVE: f32 = 32.; // Twice BadgeDefaults.LargeSize, also for dots.
const TOUCH_SLOP: f32 = 8.;

/// The toggle is pinned while the destination column scrolls. In the
/// capsule, drag horizontally. Expanded vertical drags are for scrolling.
/// Selection commits on release unless the host uses [Self::controlled].
/// Escape cancels an in-progress gesture.
/// An index outside `labels` leaves the rail unselected until a destination
/// is activated. Layout never rewrites the caller's selection.
#[must_use = "Add this rail with ui.add(...)"]
pub struct GlassNavigationRail<'a> {
    id: Option<egui::Id>,
    selected: &'a mut usize,
    selection: crate::navigation::Selection<'a>,
    scroll_offset: Option<&'a mut f32>,
    labels: &'a [&'a str],
    icons: &'a [Symbol],
    paint_icon: Option<Box<IconPainter<'a>>>,
    descriptions: Vec<Option<&'a str>>,
    toggle_descriptions: [&'a str; 2],
    label_style: Option<crate::typography::TextStyle>,
    effects: panel::Effects,
    collapsed_top: f32,
    insets: Insets,
    badges: Badges<'a>,
    expanded: Option<&'a mut bool>,
    texture: Option<TextureId>,
    width: f32,
    toggle: bool,
    primary: usize,
    dynamic: Option<bool>,
    selected_color: Option<Color32>,
    unselected_color: Option<Color32>,
    indicator_color: Option<Color32>,
    indicator_pressed_color: Option<Color32>,
    overlay: bool,
}

#[derive(Default)]
struct Insets {
    start: f32,
    end: f32,
    top: f32,
    bottom: f32,
    disabled: bool,
}

impl<'a> GlassNavigationRail<'a> {
    pub const EXPANDED_WIDTH: f32 = 250.;
    pub const MARGIN: f32 = 12.;
    /// The capsule is the same height as a glass top bar button.
    pub const COLLAPSED_HEIGHT: f32 = crate::GlassTopAppBar::BUTTON_SIZE;
    /// Offset within the top bar's 52-point row after applying safe insets.
    pub const COLLAPSED_TOP: f32 = (52. - Self::COLLAPSED_HEIGHT) * 0.5;
    /// Minimum inset above the built-in top offset.
    pub const MIN_TOP_INSET: f32 = Self::MARGIN - Self::COLLAPSED_TOP;

    pub fn new(selected: &'a mut usize, labels: &'a [&'a str], icons: &'a [Symbol]) -> Self {
        Self {
            id: None,
            selected,
            selection: Default::default(),
            scroll_offset: None,
            labels,
            icons,
            paint_icon: None,
            descriptions: Vec::new(),
            toggle_descriptions: ["Expand navigation rail", "Collapse navigation rail"],
            label_style: None,
            effects: panel::Effects::default(),
            collapsed_top: Self::COLLAPSED_TOP,
            insets: Insets::default(),
            badges: Badges::default(),
            expanded: None,
            texture: None,
            width: Self::EXPANDED_WIDTH,
            toggle: true,
            primary: labels.len(),
            dynamic: None,
            selected_color: None,
            unselected_color: None,
            indicator_color: None,
            indicator_pressed_color: None,
            overlay: false,
        }
    }

    /// Reserve this much horizontal space for the default expanded rail,
    /// including the 12-point margin to either side.
    pub const fn width() -> f32 {
        Self::EXPANDED_WIDTH + 2. * MARGIN
    }

    /// Leading inset for page content alongside a default overlay. The
    /// page already supplies its own gap after the panel.
    pub const fn expanded_inset() -> f32 {
        Self::MARGIN + Self::EXPANDED_WIDTH
    }

    /// Give the rail a stable identifier for its state and layout queries.
    pub fn id(mut self, id: egui::Id) -> Self {
        self.id = Some(id);
        self
    }

    /// Position of the overlay's width tween, from collapsed (0) to expanded
    /// (1). May be queried before painting the rail to inset sibling content.
    pub fn layout_progress(ctx: &egui::Context, id: egui::Id, expanded: bool) -> f32 {
        let Some(mut sample) = ctx.data(|d| d.get_temp::<LayoutSample>(id.with("rail.layout")))
        else {
            return f32::from(expanded);
        };
        // Sample a copy on the same clock as the widget. Never advance the
        // actual spring from a query or consume a second tick during a retry.
        if sample.frame != ctx.cumulative_frame_nr() {
            let dt = if ctx.style().animation_time > 0. {
                ctx.input(|i| i.stable_dt)
            } else {
                f32::INFINITY
            };
            sample.flight.step(expanded, dt);
        }
        sample.flight.morph
    }

    /// Start of the collapsed capsule, in points relative to its viewport.
    /// Returns None before measurement. When read before painting, the first
    /// measurement or a width change relays out the page in the same frame.
    pub fn collapsed_start(ctx: &egui::Context, id: egui::Id) -> Option<f32> {
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| {
            d.insert_temp(id.with("rail.start.read"), frame);
            d.get_temp::<LayoutSample>(id.with("rail.layout"))
                .map(|s| s.start)
        })
    }

    /// Target width of the collapsed capsule in points. Like
    /// [Self::collapsed_start], this is independent of the current morph.
    pub fn collapsed_width(ctx: &egui::Context, id: egui::Id) -> Option<f32> {
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| {
            d.insert_temp(id.with("rail.width.read"), frame);
            d.get_temp::<LayoutSample>(id.with("rail.layout"))
                .map(|s| s.width)
        })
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

    /// Keep the host's selection until it accepts an [Self::on_select] request.
    /// Activation still reports a click, even when the host rejects the request.
    pub fn controlled(mut self, enabled: bool) -> Self {
        self.selection.controlled = enabled;
        self
    }

    /// Report committed activations, including reselections. Secondary rows
    /// use their index in the combined list. The toggle is independent.
    pub fn on_select(mut self, select: impl FnMut(usize) + 'a) -> Self {
        self.selection.on_select = Some(Box::new(select));
        self
    }

    /// Bind the expanded column's scroll offset in points. The header stays
    /// pinned. The bound offset takes precedence over automatic selection
    /// reveal on resize or expansion. Scrolling and keyboard focus update it.
    pub fn scroll_offset(mut self, offset: &'a mut f32) -> Self {
        self.scroll_offset = Some(offset);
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

    /// Localize the action announced while collapsed and expanded, respectively.
    pub fn toggle_descriptions(mut self, expand: &'a str, collapse: &'a str) -> Self {
        self.toggle_descriptions = [expand, collapse];
        self
    }

    /// Override the accessible name independently of the visible label.
    /// Secondary destinations use their index in the combined list.
    pub fn content_description(mut self, index: usize, description: &'a str) -> Self {
        if index < self.labels.len() {
            if index >= self.descriptions.len() {
                self.descriptions.resize(index + 1, None);
            }
            self.descriptions[index] = Some(description);
        }
        self
    }

    /// Replace the symbol list with a custom vector painter. Pass an empty
    /// symbol slice to [Self::new] when all artwork comes from the callback.
    /// The 28-point icon bounds and tint follow the row motion and fades.
    pub fn icon_painter(
        mut self,
        paint: impl Fn(&egui::Painter, usize, Rect, Color32, bool) + 'a,
    ) -> Self {
        self.paint_icon = Some(Box::new(paint));
        self
    }

    /// Size primary capsule slots and paint both groups using this style.
    pub fn label_style(mut self, style: crate::typography::TextStyle) -> Self {
        if style.font_size.is_finite()
            && style.font_size > 0.
            && style.line_height_em.is_none_or(|h| h.is_finite() && h > 0.)
        {
            self.label_style = Some(style);
        }
        self
    }

    /// Top offset within the safe area while collapsed. The expanded panel
    /// keeps its own offset, even when the capsule is shifted.
    pub fn collapsed_top(mut self, points: f32) -> Self {
        if points.is_finite() {
            self.collapsed_top = points;
        }
        self
    }

    /// Disable when an enclosing container already applied the safe area.
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.insets.disabled = !enabled;
        self
    }

    /// The union of system bars, the caption bar and display cutouts.
    pub fn window_insets(mut self, top: f32, bottom: f32) -> Self {
        self.insets.top = crate::navigation::points(top);
        self.insets.bottom = crate::navigation::points(bottom);
        self
    }

    /// Safe area on the logical start and end edges, mirrored for RTL.
    pub fn horizontal_insets(mut self, start: f32, end: f32) -> Self {
        self.insets.start = crate::navigation::points(start);
        self.insets.end = crate::navigation::points(end);
        self
    }

    /// Override the theme's illuminated edge or disable it with `None`.
    pub fn edge_stroke(mut self, stroke: impl Into<Option<crate::EdgeStroke>>) -> Self {
        self.effects.stroke = Some(stroke.into());
        self
    }

    /// Override the floating shadow or disable it with `None`.
    pub fn shadow_style(mut self, shadow: impl Into<Option<crate::GlassShadow>>) -> Self {
        self.effects.shadow = shadow.into();
        self
    }

    /// Fade the glass, edge and shadow without fading the destinations.
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.effects.alpha = alpha.clamp(0., 1.);
        }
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

    /// Override the installed theme’s use of the primary color on the selected item.
    pub fn dynamic_color(mut self, enabled: bool) -> Self {
        self.dynamic = Some(enabled);
        self
    }

    /// Override the icon and label tint for the selected destination.
    pub fn selected_color(mut self, color: Color32) -> Self {
        self.selected_color = Some(color);
        self
    }

    /// Override the icon and label tint for other destinations.
    pub fn unselected_color(mut self, color: Color32) -> Self {
        self.unselected_color = Some(color);
        self
    }

    /// Fill the resting selection indicator in both rail layouts.
    pub fn indicator_color(mut self, color: Color32) -> Self {
        self.indicator_color = Some(color);
        self
    }

    /// Fill the capsule's indicator during a press or horizontal drag.
    pub fn indicator_pressed_color(mut self, color: Color32) -> Self {
        self.indicator_pressed_color = Some(color);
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
    (row, slot_width): (Rect, f32),
    collapsed_lead: f32,
    t: f32,
    label: Vec2,
    (badge, alpha): (Vec2, f32),
    rtl: bool,
    (scale, native, primary): (f32, bool, bool),
) -> (Pos2, Pos2, Rect) {
    let lead = egui::lerp(collapsed_lead..=LABEL_START, t);
    let density = if native { scale } else { 1. };
    let px = |dp: f32| if native { (dp * scale).round() } else { dp };
    let round = |v: f32| if native { (v + 0.5).floor() } else { v };
    let column = if primary {
        px(LABEL_START - CONTENT_PADDING)
    } else {
        // Secondary rows have a measured icon and a separate 8 dp gap.
        px(28.) + px(8.)
    };
    let offset = if native {
        native_content_offset(collapsed_lead, t, primary, scale)
    } else {
        lead - LABEL_START
    };
    let start = round(offset) + px(CONTENT_PADDING);
    let spacing = BADGE_SPACING * density;
    let gap = spacing * alpha;
    let width = px(badge.x);
    let shift = -(width * alpha + gap) * 0.5 * (1. - t);
    // Compose places the inner layout, then the label, then mirrors both.
    // An odd badge reservation must not round in screen coordinates in RTL.
    let label_start = (start + round(column + shift)) / density;
    let text = pos2(
        relative_x(row, label_start + if rtl { label.x } else { 0. }, rtl),
        row.center().y - label.y * 0.5,
    );
    let icon = pos2(relative_x(row, lead - 22., rtl), row.center().y);
    if badge == Vec2::ZERO {
        return (text, icon, Rect::NOTHING);
    }
    let overlap = Badge::overlap(badge, scale);
    // Clamp in the inner layout's coordinates, before adding its separately
    // rounded origin. In particular, 12 dp and 28 dp can both end in .5 px.
    let row_offset = offset + CONTENT_PADDING * density;
    let min = round(spacing - row_offset);
    let max = round(slot_width * density - row_offset - width - spacing).max(min);
    let collapsed = column + px(label.x) + shift + gap - (width - width * alpha) * 0.5;
    let expanded = 28. * density - px(overlap.x);
    let x = start + round(egui::lerp(collapsed..=expanded, t)).clamp(min, max);
    // Keep half-pixel ties until the local placement is rounded. Subtracting
    // absolute dp edges first can move a 1.75x dot up one pixel.
    let height = px(row.height());
    let collapsed_y = (height - px(badge.y)) * 0.5;
    let expanded_y = (height - px(28.)) * 0.5 - px(badge.y) + px(overlap.y);
    let y = egui::lerp(collapsed_y..=expanded_y, t).max(0.);
    let origin = pos2(x / density, round(y) / density);
    (
        text,
        icon,
        relative_rect(row, Rect::from_min_size(origin, badge), rtl),
    )
}

// Compose subtracts measured integer widths before centering. Subtracting
// dp edges first can put a half pixel just below the rounding threshold.
fn centered_inset(outer: f32, inner: f32, native_scale: Option<f32>) -> f32 {
    if let Some(scale) = native_scale {
        let spare = (outer * scale).round() - (inner * scale).round();
        (spare * 0.5).round() / scale
    } else {
        (outer - inner) * 0.5
    }
}

fn native_row_top(row: Rect, height: f32, primary: bool, scale: f32) -> f32 {
    // The primary Layout uses integer division, while the secondary
    // Row uses Alignment.CenterVertically. They differ for odd margins.
    let spare = (row.height() * scale).round() - (height * scale).round();
    let top = if primary {
        (spare * 0.5).floor()
    } else {
        (spare * 0.5).round()
    };
    row.top() + top / scale
}

fn native_content_offset(collapsed_lead: f32, t: f32, primary: bool, scale: f32) -> f32 {
    if !primary || t == 1. {
        return 0.;
    }
    // The animated source and slot starts are floating point pixels. Only
    // round after interpolating their difference, with ties towards +∞.
    let padding = (CONTENT_PADDING * scale).round();
    let column = ((LABEL_START - CONTENT_PADDING) * scale).round();
    let source = collapsed_lead * scale - padding - column;
    source * (1. - t)
}

fn native_content_start(collapsed_lead: f32, t: f32, primary: bool, scale: f32) -> f32 {
    let offset = native_content_offset(collapsed_lead, t, primary, scale);
    (CONTENT_PADDING * scale).round() + (offset + 0.5).floor()
}

fn native_icon_bounds(
    row: Rect,
    collapsed_lead: f32,
    t: f32,
    primary: bool,
    rtl: bool,
    scale: f32,
) -> Rect {
    let start = native_content_start(collapsed_lead, t, primary, scale);
    let size = (28. * scale).round() / scale;
    let top = native_row_top(row, size, primary, scale);
    let left = relative_x(row, start / scale + if rtl { size } else { 0. }, rtl);
    Rect::from_min_size(pos2(left, top), Vec2::splat(size))
}

// Secondary destinations retain their full icon column even while only part
// of the row is visible. Primary labels start in the *original* slot, not
// in the rectangle that is already halfway to the expanded width.
fn label_geometry(
    slot: f32,
    label: f32,
    item: f32,
    t: f32,
    primary: bool,
    native_scale: Option<f32>,
) -> (f32, f32) {
    let expanded = (item - LABEL_INSETS).max(1.);
    if !primary {
        return (LABEL_START, expanded);
    }
    let source = label.min(slot);
    let minimum = if label > slot {
        source.min(expanded)
    } else {
        expanded
    };
    (
        centered_inset(slot, source, native_scale),
        egui::lerp(source..=expanded, t).max(minimum).max(1.),
    )
}

fn secondary_alpha(t: f32) -> f32 {
    ((t - 0.35) / 0.65).clamp(0., 1.)
}

fn divider_bounds(
    panel: Rect,
    (primary, start, slot_width): (usize, f32, f32),
    item_width: f32,
    scroll: f32,
    t: f32,
    rtl: bool,
    snap: impl Fn(f32) -> f32,
) -> Rect {
    let x = egui::lerp(start + CONTENT_PADDING..=MARGIN + CONTENT_PADDING, t);
    let width = egui::lerp(
        (slot_width - 2. * CONTENT_PADDING).max(0.)..=(item_width - 2. * CONTENT_PADDING).max(0.),
        t,
    );
    let y = egui::lerp(
        CAPSULE * 0.5..=FIRST + PITCH * primary as f32 + (DIVIDER - 0.5) * 0.5 - scroll,
        t,
    );
    relative_rect(
        panel,
        Rect::from_min_size(pos2(snap(x), snap(y)), vec2(snap(width), 0.5)),
        rtl,
    )
}

// Keep only scalar measurements. Font atlas UVs, galleys, and the labels
// themselves stay owned by the renderer and caller.
#[derive(Clone, Default)]
struct RailMeasurements {
    key: Option<egui::Id>,
    faces: Vec<std::sync::Weak<egui::epaint::text::FontData>>,
    widths: Vec<f32>,
    badge_visible: Vec<bool>,
    badge_alpha: Vec<f32>,
    slots: Vec<f32>,
    resize: resize::Capsule,
    viewport: f32,
    toggle: bool,
}

impl RailMeasurements {
    fn measure(
        &mut self,
        ui: &Ui,
        labels: &[&str],
        font: &egui::FontId,
        style: crate::typography::TextStyle,
        native: bool,
    ) -> bool {
        use std::sync::{Arc, Weak};

        let scale = ui.pixels_per_point();
        let key = egui::Id::new((
            labels,
            font,
            style.line_height_em.map(f32::to_bits),
            scale.to_bits(),
            native,
        ));
        // set_fonts can replace a face while reusing the same family name.
        // Compare the whole fallback chain once, outside the per-label loop.
        let unchanged = ui.fonts(|fonts| {
            let lock = fonts.lock();
            let defs = lock.fonts.definitions();
            let family = defs
                .families
                .get(&font.family)
                .into_iter()
                .flatten()
                .filter_map(|name| defs.font_data.get(name));
            if self.key == Some(key)
                && self
                    .faces
                    .iter()
                    .map(Weak::as_ptr)
                    .eq(family.clone().map(Arc::as_ptr))
            {
                return true;
            }
            self.faces.clear();
            self.faces.extend(family.map(Arc::downgrade));
            false
        });
        if unchanged {
            return false;
        }
        self.key = Some(key);
        if labels.len() < self.widths.len() {
            // A smaller destination list should not retain the old buffers.
            self.widths = Vec::new();
            self.badge_visible = Vec::new();
            self.badge_alpha = Vec::new();
            self.slots = Vec::new();
        }
        self.widths.clear();
        self.widths.extend(labels.iter().map(|label| {
            if label.is_empty() {
                return 0.;
            }
            if native {
                if let Some(width) = style.single_line_width(ui, label) {
                    return width;
                }
                let mut job = style.layout_job(ui, label, Color32::PLACEHOLDER, f32::INFINITY);
                job.round_output_to_gui = false;
                // TextMeasurer rounds up in physical pixels.
                return (ui.painter().layout_job(job).size().x * scale).ceil() / scale;
            }
            ui.painter()
                .layout_no_wrap((*label).into(), font.clone(), Color32::WHITE)
                .size()
                .x
                .ceil()
        }));
        true
    }
}

fn capsule_size(widths: impl Iterator<Item = f32>, viewport: f32, toggle: bool) -> (f32, f32, f32) {
    let start = 8. + if toggle { CAPSULE } else { 0. };
    let total: f32 = widths.map(|w| w + 34.).sum();
    let chrome = start + 3.;
    let width = (total + chrome)
        .min((viewport - 162.).max(192.))
        .min(viewport);
    let ratio = ((width - chrome) / total.max(1.)).clamp(0., 1.);
    (width, start, ratio)
}

// Start edges plus the final end edge. The leading action is a separate slot.
fn collapsed_slots(
    widths: impl ExactSizeIterator<Item = f32> + Clone,
    viewport: f32,
    toggle: bool,
    snap: impl Fn(f32) -> f32,
    slots: &mut Vec<f32>,
) -> f32 {
    let (width, start, ratio) = capsule_size(widths.clone(), viewport, toggle);
    let mut x = snap(start.min(width));
    slots.clear();
    slots.reserve(widths.len() + 1);
    slots.push(x);
    for label in widths {
        x += snap((label + 34.) * ratio);
        slots.push(x);
    }
    width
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

#[derive(Clone, Copy)]
struct LayoutSample {
    frame: u64,
    flight: Flight,
    start: f32,
    width: f32,
}

// The panel and primary icons use different tween durations. Retarget from
// the displayed values: easing a reversed linear clock jumps for this curve.
#[derive(Clone, Copy)]
struct Flight {
    expanded: bool,
    elapsed: f32,
    from: [f32; 3],
    morph: f32,
    icons: f32,
    start: Spring,
}

impl Flight {
    fn at(expanded: bool) -> Self {
        let value = f32::from(expanded);
        Self {
            expanded,
            elapsed: 0.30,
            from: [value; 3],
            morph: value,
            icons: value,
            start: Spring::at(value),
        }
    }

    fn step(&mut self, expanded: bool, dt: f32) -> bool {
        if !dt.is_finite() {
            *self = Self::at(expanded);
            return false;
        }
        if self.expanded != expanded {
            self.expanded = expanded;
            self.elapsed = 0.;
            self.from = [self.morph, self.icons, self.start.value];
            return true;
        }
        self.elapsed = (self.elapsed + dt).min(0.30);
        let [morph, icons, start] = self.from;
        let target = f32::from(expanded);
        let fraction = easing(self.elapsed / 0.30);
        let icon_time = if expanded { 0.20 } else { 0.12 };
        self.morph = egui::lerp(morph..=target, fraction);
        self.icons = egui::lerp(icons..=target, easing((self.elapsed / icon_time).min(1.)));
        let mut moving = self.elapsed < 0.30;
        if expanded {
            let x = egui::lerp(start..=1., fraction);
            if dt > 0. {
                self.start.velocity = if moving {
                    (x - self.start.value) / dt
                } else {
                    0.
                };
            }
            self.start.value = x;
        } else {
            moving |= self.start.step(0., 200_f32.sqrt(), 0.8, dt);
        }
        moving
    }
}

impl Widget for GlassNavigationRail<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let count = self.labels.len();
        if count == 0 {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        let available = ui.available_rect_before_wrap();
        let outer = available.intersect(ui.ctx().screen_rect());
        if !outer.is_positive() {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        let id = self
            .id
            .unwrap_or_else(|| ui.next_auto_id().with("glass_rail"));
        let animate = ui.style().animation_time > 0.;
        let rtl = ui.layout().prefer_right_to_left();
        let style = self
            .label_style
            .unwrap_or_else(|| crate::typography::TextStyles::of(ui).body1);
        let native = crate::typography::uses_platform_metrics(ui);
        let font = style.font_id(ui);
        let scale = ui.pixels_per_point();
        let native_scale = native.then_some(scale);
        let snap = |dp: f32| {
            if native {
                (dp * scale).round() / scale
            } else {
                dp
            }
        };
        let (start_inset, end_inset, top_inset, bottom_inset) = if self.insets.disabled {
            (0., 0., 0., MARGIN)
        } else {
            (
                snap(self.insets.start),
                snap(self.insets.end),
                self.insets.top.max(Self::MIN_TOP_INSET),
                self.insets.bottom.max(MARGIN),
            )
        };
        let mut viewport = outer;
        viewport.min.x += if rtl { end_inset } else { start_inset };
        viewport.max.x -= if rtl { start_inset } else { end_inset };
        if !viewport.is_positive() {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        // Reuse a single set of measurement buffers through scrolling and
        // relayout. The panel width and badge fades don't change glyph widths.
        let mut previous = ui.data_mut(|d| d.get_temp_mut_or_default::<Option<State>>(id).take());
        let mut measurements = previous
            .as_mut()
            .map(|s| std::mem::take(&mut s.measurements))
            .unwrap_or_default();
        let frame = ui.ctx().cumulative_frame_nr();
        let now = ui.input(|i| i.time);
        let resumed = previous
            .as_ref()
            .is_some_and(|s| frame.wrapping_sub(s.frame) > 1);
        let mut resize_slots =
            measurements.measure(ui, &self.labels[..self.primary], &font, style, native)
                || measurements.viewport != viewport.width()
                || measurements.toggle != self.toggle
                || resumed
                || (!animate && measurements.resize.moving(now));
        let label_widths = &measurements.widths;
        let initialized = measurements.badge_alpha.len();
        measurements.badge_alpha.resize(self.primary, 0.);
        measurements.badge_visible.resize(self.primary, false);
        for (index, alpha) in measurements.badge_alpha.iter_mut().enumerate() {
            let visible = self.badges.get(index).is_some();
            resize_slots |= measurements.badge_visible[index] != visible;
            measurements.badge_visible[index] = visible;
            // Register each initial value, then sample only changing badges.
            // egui bounds the resumed animation's first step by stable_dt.
            if index >= initialized || *alpha != f32::from(visible) {
                *alpha = ui.ctx().animate_bool_with_time_and_easing(
                    id.with(("badge", index)),
                    visible,
                    if animate { 0.30 } else { 0. },
                    easing,
                );
            }
        }
        let badge_alpha = &measurements.badge_alpha;
        // Geometry follows the new badge reservation independently of its
        // opacity. Don't restart a width tween on every frame of a fade.
        if resize_slots {
            measurements.viewport = viewport.width();
            measurements.toggle = self.toggle;
            let widths = label_widths
                .iter()
                .zip(&measurements.badge_visible)
                .map(|(label, &visible)| label + BADGE_RESERVE * f32::from(visible));
            let width = collapsed_slots(
                widths,
                viewport.width(),
                self.toggle,
                snap,
                &mut measurements.slots,
            );
            measurements.resize.update(
                ((viewport.width() - width) * 0.5, width),
                &measurements.slots,
                label_widths,
                (scale, native),
                now,
                animate && !resumed,
            );
        }
        let capsule = &measurements.resize;
        let resizing = capsule.moving(now);
        let (collapsed_start, collapsed_w) = capsule.panel(now);
        let slots = &measurements.slots;
        let displayed_slot = |i: usize| {
            if resizing {
                capsule.slot(i, now)
            } else {
                (slots[i], slots[i + 1] - slots[i])
            }
        };
        let mut selected = (*self.selected < count).then_some(*self.selected);
        let mut state = previous.unwrap_or_else(|| {
            State::new(
                self.expanded.as_deref().copied().unwrap_or(true),
                selected,
                count,
                self.primary,
                slots,
            )
        });
        if let Some(expanded) = self.expanded.as_deref() {
            state.expanded = *expanded;
        }
        let structure_changed = state.reconcile(count, self.primary, slots);
        // Badges borrow their text for one frame. Keep an owned copy through
        // the outgoing fade, including when the row scrolls out of view.
        for (i, &alpha) in badge_alpha.iter().enumerate() {
            if let Some(badge) = self.badges.get(i) {
                state.badge_style[i] = badge.style();
                if state.badge_text[i].as_deref() != badge.text() {
                    state.badge_text[i] = badge.text().map(Into::into);
                }
            } else if alpha <= 0. {
                state.badge_text[i] = None;
            }
        }
        let expanded = state.expanded;
        let fresh = state.frame != frame;
        let dt = if fresh { ui.input(|i| i.stable_dt) } else { 0. };
        let spring_dt = if animate { dt } else { f32::INFINITY };
        let target = f32::from(expanded);
        let expanding = expanded && !state.flight.expanded;
        let mut moving = state.flight.step(expanded, spring_dt);
        let morph = state.flight.morph;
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
        let expanded_top = top_inset + Self::COLLAPSED_TOP;
        let panel_h = (h - (expanded_top + bottom_inset)).max(CAPSULE);
        let panel_w = self.width.min((viewport.width() - 2. * MARGIN).max(1.));
        let item_width = (panel_w - 2. * MARGIN).max(0.);
        let width = egui::lerp(collapsed_w..=panel_w, morph);
        let height = egui::lerp(CAPSULE..=panel_h, state.height.value).max(CAPSULE);
        if self.id.is_some() {
            // The host's title follows the target obstruction, independently
            // of the capsule's animated width while badges appear or fade.
            let (start, target_width) = capsule.target();
            let start = start_inset + start;
            let remeasure = ui.data_mut(|d| {
                let key = id.with("rail.layout");
                let previous = d.get_temp::<LayoutSample>(key);
                let read_start = d.get_temp::<u64>(id.with("rail.start.read")) == Some(frame);
                let read_width = d.get_temp::<u64>(id.with("rail.width.read")) == Some(frame);
                let changed = read_start && previous.is_none_or(|s| s.start != start)
                    || read_width && previous.is_none_or(|s| s.width != target_width);
                d.insert_temp(
                    key,
                    LayoutSample {
                        frame,
                        flight: state.flight,
                        start,
                        width: target_width,
                    },
                );
                changed
            });
            if remeasure {
                ui.ctx().request_discard("Miuix rail capsule geometry");
            }
        }
        let x = egui::lerp(collapsed_start..=MARGIN, state.flight.start.value);
        // Only the top follows the same clock as the width. Panel height
        // has its own spring and always targets the expanded safe area.
        let top = expanded_top + (self.collapsed_top - Self::COLLAPSED_TOP) * (1. - morph);
        let panel = relative_rect(
            viewport,
            Rect::from_min_size(pos2(snap(x), snap(top)), vec2(snap(width), snap(height))),
            rtl,
        );
        let mut response = if self.overlay {
            ui.skip_ahead_auto_ids(1);
            ui.interact(panel, id.with("overlay"), Sense::hover())
        } else {
            let allocation = if expanded && morph == 1. {
                vec2(
                    (self.reserved_width() + start_inset + end_inset).min(outer.width()),
                    h,
                )
            } else {
                vec2(outer.width(), (height + top + bottom_inset).clamp(0., h))
            };
            ui.allocate_response(allocation, Sense::hover())
        };
        let reserved = response.rect;
        let p = Palette::of(ui);
        let dynamic = self
            .dynamic
            .unwrap_or_else(|| crate::Colors::of(ui).is_dynamic());
        let contour = ui.is_rect_visible(panel).then(|| {
            panel::paint(
                ui,
                panel,
                egui::lerp(22.0..=20.0, morph),
                rtl,
                p,
                self.texture,
                self.effects,
            )
        });
        let panel_bg = ui.painter().add(Shape::Noop);

        let body = Rect::from_min_max(panel.min + vec2(0., HEADER * morph), panel.max);
        let max_scroll = (content_height(count, self.primary) - panel_h).max(0.);
        let settled = expanded && morph == 1. && state.rows.iter().all(|s| s.value == 1.);
        // Hidden capsule transitions can be sampled on the next collapse.
        moving |= resizing && !settled;
        let visible_count = if expanded {
            (self.primary..count)
                .rfind(|&i| secondary_alpha(state.row_fraction(i, self.primary)) > 0.)
                .map_or(self.primary, |i| i + 1)
        } else {
            self.primary
        };
        let focused = ui.memory(|m| m.focused());
        let focus = focused.and_then(|owner| (0..visible_count).find(|&i| owner == id.with(i)));
        let focused_control =
            focused.filter(|&owner| focus.is_some() || (self.toggle && owner == id.with("toggle")));
        let resize = panel_h != state.panel_height || structure_changed || expanding;
        state.panel_height = panel_h;
        if let Some(&offset) = self.scroll_offset.as_deref() {
            let offset = crate::navigation::points(offset).min(max_scroll);
            // Reading back our own last write must preserve a live drag or
            // fling. An explicit host jump supersedes that old velocity.
            if offset != state.offset {
                state.offset = offset;
                state.speed = 0.;
                state.scrolling = false;
            }
        } else if expanded
            && (resize || state.last_selected != selected)
            && let Some(index) = if resize { focus.or(selected) } else { selected }
        {
            state.reveal(index, self.primary, panel_h, max_scroll);
        }
        state.last_selected = selected;
        if settled && fresh {
            state.scroll(ui, body, id.with("scroll"), max_scroll, dt);
        }
        let drag_rows = !expanded || max_scroll == 0.;
        let (cancel, escape, press, down) = ui.input(|i| {
            (
                !i.focused
                    || (i.pointer.primary_down() && !i.pointer.has_pointer())
                    || i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::WindowFocused(false))),
                i.key_pressed(Key::Escape),
                i.pointer.primary_pressed()
                    || i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Touch {
                                phase: egui::TouchPhase::Start,
                                ..
                            }
                        )
                    }),
                i.pointer.primary_down(),
            )
        });
        // Removing the panel disposes its recognizer, even if the same id
        // returns later. Keep the retained expansion and scroll state.
        if resumed {
            state.drag = None;
            state.key = None;
            state.cancelled = true;
        }
        let cancel = cancel
            || !ui.is_enabled()
            || !ui.memory(|m| m.allows_interaction(ui.layer_id()))
            || state
                .drag
                .is_some_and(|d| d.invalidated(rtl, scale, slots[0]));
        if press {
            state.cancelled = false;
        }
        // When a new press shares the frame with Escape, navigation_events
        // handles the cancellation in order, before or after the new down.
        if (cancel || (escape && !press)) && (state.drag.is_some() || down) {
            state.cancelled = true;
        }
        // Move focus and reveal it before making any hit or paint rectangles.
        if cancel || escape || focused_control != state.key.map(|(owner, _)| owner) {
            state.key = None;
        }
        if let Some(from) = focus
            && !cancel
            && !escape
            && fresh
        {
            let (prev, next) = if expanded {
                (Key::ArrowUp, Key::ArrowDown)
            } else if rtl {
                (Key::ArrowRight, Key::ArrowLeft)
            } else {
                (Key::ArrowLeft, Key::ArrowRight)
            };
            let target = ui.input(|input| {
                if input.key_pressed(Key::Home) {
                    Some(0)
                } else if input.key_pressed(Key::End) {
                    Some(visible_count - 1)
                } else if input.key_pressed(prev) {
                    Some(from.saturating_sub(1))
                } else if input.key_pressed(next) {
                    Some((from + 1).min(visible_count - 1))
                } else {
                    None
                }
            });
            if let Some(index) = target {
                if index != from {
                    state.key = None;
                    ui.memory_mut(|m| m.request_focus(id.with(index)));
                }
                if expanded {
                    state.reveal(index, self.primary, panel_h, max_scroll);
                }
            }
        }
        if let Some(offset) = self.scroll_offset.as_deref_mut() {
            *offset = state.offset;
        }
        // Input preceded this frame's animation step. Resolve a new down
        // against the rows that were actually on screen when it happened.
        let targets = (fresh && press && !cancel).then(|| PressTargets::read(ui, id, self.primary));
        // Only an in-flight gesture needs a dense array of primary slots.
        // Keep ordinary painting and hit testing proportional to visible rows.
        let tracking = fresh && (targets.is_some() || state.drag.is_some());
        let mut rows = Vec::with_capacity(if tracking { self.primary } else { 0 });
        let mut activations = Vec::new();
        let clip = ui.clip_rect();
        ui.shrink_clip_rect(body);
        let body_clip = ui.clip_rect();
        let show_rows = ui.is_visible() && body_clip.is_positive();
        #[cfg(feature = "accesskit")]
        let list = if show_rows {
            crate::navigation::accessibility::TabList::new(
                ui,
                response.id,
                body,
                expanded,
                visible_count,
            )
        } else {
            None
        };
        let capacity = if !show_rows {
            0
        } else if settled {
            count.min((body_clip.height() / PITCH).ceil() as usize + 1)
        } else {
            count
        };
        let mut hits = Vec::with_capacity(capacity);
        for i in 0..count {
            if !show_rows && (!tracking || i >= self.primary) {
                break;
            }
            let t = state.row_fraction(i, self.primary);
            if i >= self.primary && secondary_alpha(t) == 0. {
                continue;
            }
            let tab = i.min(self.primary - 1);
            let (start, width) = displayed_slot(tab);
            let from = Rect::from_min_size(pos2(start, 3.), vec2(width, 38.));
            let to = Rect::from_min_size(
                pos2(MARGIN, row_top(i, self.primary) - state.offset),
                vec2(item_width, ROW),
            );
            let local = from.lerp_towards(&to, t);
            let row = relative_rect(
                panel,
                Rect::from_min_size(
                    pos2(snap(local.left()), snap(local.top())),
                    vec2(snap(local.width()), snap(local.height())),
                ),
                rtl,
            );
            if tracking && i < self.primary {
                rows.push(row);
            }
            if settled && !tracking && row.top() >= body_clip.bottom() {
                break;
            }
            if !show_rows || !row.intersect(body_clip).is_positive() {
                continue;
            }
            if i >= visible_count {
                // Secondary rows fade out after they stop accepting input.
                hits.push((i, (row, local.width()), None));
                continue;
            }
            let sense = if !ui.is_enabled() {
                Sense::hover()
            } else if drag_rows {
                Sense::click_and_drag()
            } else {
                Sense::click()
            };
            // Keep the full slot for normalized hit distances, and the
            // clipped interact_rect to exclude the pinned header.
            #[cfg(feature = "accesskit")]
            if let Some(list) = &list {
                list.reserve(ui.ctx(), id.with(i), i);
            }
            let mut hit = ui
                .interact(row, id.with(i), sense)
                .on_hover_cursor(CursorIcon::PointingHand);
            if hit.enabled() && !cancel && !escape {
                #[cfg(feature = "accesskit")]
                if fresh {
                    crate::navigation::accessibility::clicks(ui, &mut hit, |order| {
                        activations.push((order, i));
                    });
                }
                if hit.has_focus() {
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            hit.id,
                            egui::EventFilter {
                                horizontal_arrows: !expanded,
                                vertical_arrows: expanded,
                                ..Default::default()
                            },
                        )
                    });
                    if let Some(order) = state.key_release(ui, &mut hit)
                        && fresh
                    {
                        activations.push((order, i));
                    }
                }
                // Primary rows share a recognizer. Secondary rows use the
                // native pointer release in the same ordered input batch.
                if fresh
                    && (hit.flags.contains(Flags::FAKE_PRIMARY_CLICKED)
                        || (i >= self.primary && !state.cancelled && hit.clicked()))
                {
                    activations.push((crate::navigation::release_order(ui), i));
                }
            }
            hits.push((i, (row, local.width()), Some(hit)));
        }
        ui.set_clip_rect(clip);
        if cancel || state.cancelled {
            state.drag = None;
        } else if tracking {
            activations.extend(state.gestures(ui, targets.as_ref(), slots, &rows, rtl));
        }
        if state.drag.is_none() && state.other_touches.capacity() != 0 {
            state.other_touches = Vec::new();
        }
        if fresh {
            // Keep repeated activations and the order supplied by the host.
            // A repeated layout reuses feedback without firing callbacks.
            activations.sort_unstable_by_key(|&(order, _)| order);
            let mut changed = false;
            state.activation = None;
            for &(_, index) in &activations {
                if self.selection.activate(index, self.selected) {
                    selected = Some(index);
                    changed = true;
                }
                state.activation = Some((index, changed));
            }
        } else if state.activation.is_some() {
            // The host may have scrolled the activated row out of view.
            response.flags.insert(Flags::FAKE_PRIMARY_CLICKED);
        }
        if let Some((_, true)) = state.activation {
            response.mark_changed();
            ui.ctx().request_repaint();
        }
        if let Some(index) = selected.filter(|&index| index < self.primary) {
            state.last_primary = index;
        }
        // Expanded presses use a row indication. Only the collapsed capsule
        // moves its selection indicator before the user lifts their finger.
        let horizontal_drag = state.drag.filter(|d| d.horizontal);
        let active = horizontal_drag.map(|drag| drag.index).or(selected);
        let tab = active
            .filter(|&i| i < self.primary)
            .unwrap_or(state.last_primary);
        let aim = horizontal_drag.map_or([slots[tab], slots[tab + 1]], |d| d.edges);
        let fraction = active.map_or(1., |i| state.row_fraction(i, self.primary));
        moving |= state.step_indicator(aim, horizontal_drag, fraction < 1., spring_dt, now);
        let painter = ui.painter_at(body);
        if let Some(active) = active {
            let held = horizontal_drag.is_some();
            let period = if held { 0.15 } else { 0.30 };
            let scale = if held {
                crate::glass_press_scale(38., 1.)
            } else {
                1.
            };
            moving |= state
                .scale
                .step(scale, std::f32::consts::TAU / period, 0.99, spring_dt);
            let (damping, period) = if held { (1., 0.20) } else { (0.95, 0.35) };
            moving |= state.fill.step(
                f32::from(held),
                std::f32::consts::TAU / period,
                damping,
                spring_dt,
            );
            let start = state.indicator[0]
                .value()
                .clamp(slots[0], slots[self.primary]);
            let end = state.indicator[1].value().clamp(start, slots[self.primary]);
            let collapsed = Rect::from_min_max(pos2(start, 3.), pos2(end, 41.));
            let column = Rect::from_min_size(
                pos2(MARGIN, row_top(active, self.primary) - state.offset),
                vec2(item_width, ROW),
            );
            let local = collapsed.lerp_towards(&column, fraction);
            let chip = relative_rect(
                panel,
                Rect::from_min_size(
                    pos2(snap(local.left()), snap(local.top())),
                    vec2(snap(local.width()), snap(local.height())),
                ),
                rtl,
            );
            let pressed = state.fill.value.clamp(0., 1.);
            let chip = Rect::from_center_size(chip.center(), chip.size() * state.scale.value);
            let tint = if dynamic {
                p.primary
            } else if p.dark {
                Color32::WHITE
            } else {
                Color32::BLACK
            };
            let (rest, held) = if p.dark { (0.12, 0.26) } else { (0.06, 0.16) };
            let fill = if self.indicator_color.is_none() && self.indicator_pressed_color.is_none() {
                tint.gamma_multiply(egui::lerp(rest..=held, pressed))
            } else {
                crate::nav::mix_oklab(
                    self.indicator_color
                        .unwrap_or_else(|| tint.gamma_multiply(rest)),
                    self.indicator_pressed_color
                        .unwrap_or_else(|| tint.gamma_multiply(held)),
                    pressed,
                )
            };
            fill_squircle(&painter, chip, chip.height() / 2., fill);
        } else {
            state.scale = Spring::at(1.);
            state.fill = Spring::at(0.);
        }

        if self.primary < count {
            let t = state.rows[self.primary].value.clamp(0., 1.);
            let (start, width) = displayed_slot(self.primary - 1);
            let divider = divider_bounds(
                panel,
                (self.primary, start, width),
                item_width,
                state.offset,
                t,
                rtl,
                snap,
            );
            let alpha = secondary_alpha(t);
            if alpha > 0. && divider.is_positive() && divider.intersects(painter.clip_rect()) {
                let stroke = Stroke::new(0.5_f32, p.divider.gamma_multiply(alpha));
                if native {
                    // Compose rounds the canvas origin, then strokes at half
                    // thickness. A LineSegment would snap the center again.
                    painter.add(Shape::line(
                        vec![divider.left_center(), divider.right_center()],
                        stroke,
                    ));
                } else {
                    painter.hline(divider.x_range(), divider.center().y, stroke);
                }
            }
        }
        let selected_color =
            self.selected_color
                .unwrap_or(if dynamic { p.primary } else { p.on_surface });
        let unselected_color = self.unselected_color.unwrap_or(p.on_surface);
        let atlas = std::cell::OnceCell::new();
        for (i, (row, slot_width), hit) in hits {
            let selected = selected == Some(i)
                || (!expanded
                    && selected.is_some_and(|index| index >= self.primary)
                    && i == state.last_primary);
            let t = state.row_fraction(i, self.primary);
            let primary = i < self.primary;
            let visibility = if primary { 1. } else { secondary_alpha(t) };
            if let Some(mut hit) = hit {
                if state.activation.is_some_and(|(index, _)| index == i)
                    || activations.iter().any(|&(_, index)| index == i)
                {
                    if !hit.clicked() {
                        hit.flags.insert(Flags::FAKE_PRIMARY_CLICKED);
                    }
                } else {
                    hit.flags
                        .remove(Flags::CLICKED | Flags::FAKE_PRIMARY_CLICKED);
                }
                if primary {
                    hit.flags.remove(Flags::LONG_TOUCHED);
                }
                hit.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::RadioButton,
                        hit.enabled(),
                        selected,
                        crate::navigation::destination_name(
                            self.descriptions.get(i).copied().flatten(),
                            self.labels[i],
                            self.icons.get(i).map_or("", |icon| icon.name()),
                        ),
                    )
                });
                #[cfg(feature = "accesskit")]
                if let Some(list) = &list {
                    list.finish(&hit, selected);
                }
                let held = if primary {
                    state.drag.is_some_and(|g| !g.horizontal && g.index == i)
                } else {
                    hit.is_pointer_button_down_on()
                };
                if hit.enabled() && (held || expanded && hit.hovered()) {
                    let alpha = if held { 0.1 } else { 0.05 };
                    fill_squircle(
                        &painter,
                        row,
                        ROW / 2.,
                        p.on_surface.gamma_multiply(alpha * visibility),
                    );
                }
                if hit.has_focus() && !hit.hovered() {
                    let path = squircle_points(row.shrink(1.), ROW / 2.);
                    if path.len() >= 3 {
                        painter.add(Shape::closed_line(path, Stroke::new(1_f32, p.primary)));
                    }
                }
                response |= hit;
            }
            let show_icon = (!primary || state.flight.icons > 0.)
                && (self.paint_icon.is_some() || i < self.icons.len());
            let badge_visibility = badge_alpha.get(i).copied().unwrap_or(0.);
            if self.labels[i].is_empty() && !show_icon && badge_visibility == 0. {
                continue;
            }
            let tween = |name, enabled| {
                ui.ctx().animate_bool_with_time_and_easing(
                    id.with((name, i)),
                    enabled,
                    if animate { 0.15 } else { 0. },
                    nav_content,
                )
            };
            let tint = if selected_color != unselected_color {
                crate::nav::mix_oklab(unselected_color, selected_color, tween("tint", selected))
            } else {
                unselected_color
            };
            let press = if primary {
                tween("row-press", horizontal_drag.is_some_and(|g| g.index == i))
            } else {
                0.
            };
            let opacity = visibility * (1. - 0.4 * press);
            let color = tint.gamma_multiply(opacity);
            let badge = (badge_visibility > 0.).then(|| {
                state.badge_text[i]
                    .as_deref()
                    .map_or_else(Badge::dot, Badge::new)
                    .styled(state.badge_style[i])
                    .prepare(ui)
            });
            let badge_size = badge.as_ref().map_or(Vec2::ZERO, |badge| badge.size);
            let slot = i.min(self.primary - 1);
            let (collapsed_lead, text_w, available) = if primary && (native || (resizing && t < 1.))
            {
                capsule.label(slot, item_width, t, now)
            } else {
                let (lead, width) = label_geometry(
                    slots[slot + 1] - slots[slot],
                    label_widths[slot],
                    item_width,
                    t,
                    primary,
                    native_scale,
                );
                (lead, width, width)
            };
            let row_bg = painter.add(Shape::Noop);
            let row_painter = painter.with_clip_rect(row);
            let text = (!self.labels[i].is_empty()).then(|| {
                let atlas = native.then(|| atlas.get_or_init(|| ui.fonts(|f| f.texture_atlas())));
                label::Label::layout(ui, self.labels[i], text_w, &font, style, color, atlas)
            });
            let (mut at, icon_center, bounds) = row_content(
                (row, slot_width),
                collapsed_lead,
                t,
                text.as_ref().map_or(Vec2::ZERO, |text| {
                    let mut size = text.galley.size();
                    if native && primary {
                        // The RTL origin and attached badge use the measured
                        // label box, not the fractional width of the glyphs.
                        size.x = label_widths[slot].min(available);
                    }
                    size
                }),
                (badge_size, badge_visibility),
                rtl,
                (scale, native, primary),
            );
            if show_icon {
                let icon_rect = if native {
                    native_icon_bounds(row, collapsed_lead, t, primary, rtl, scale)
                } else {
                    Rect::from_center_size(icon_center, Vec2::splat(28.))
                };
                let tint = if primary {
                    color.gamma_multiply(state.flight.icons)
                } else {
                    color
                };
                if let Some(paint) = &self.paint_icon {
                    if row_painter.clip_rect().intersect(icon_rect).is_positive() {
                        paint(&row_painter, i, icon_rect, tint, selected);
                    }
                } else {
                    self.icons[i].paint(&row_painter, icon_rect, tint);
                }
            }
            if let Some(text) = text {
                if let Some((line_height, offset)) = text.baseline {
                    at.y = native_row_top(row, line_height, primary, scale);
                    at += offset;
                }
                crate::typography::paint_galley(&row_painter, at, text.galley, color);
            }
            if let Some(badge) = badge {
                let original_alpha = ui.opacity();
                let clip = ui.clip_rect();
                ui.shrink_clip_rect(row_painter.clip_rect());
                ui.multiply_opacity(opacity * badge_visibility);
                badge.paint(ui, bounds);
                ui.set_opacity(original_alpha);
                ui.set_clip_rect(clip);
            }
            crate::material::clip::children(
                ui,
                row_bg,
                row,
                &squircle_points(row, row.height() * 0.5),
                false,
            );
        }
        if self.toggle {
            // The header Box centers the hit target, which itself centers
            // the icon. Each placement rounds independently in pixels.
            let size = if expanded { CAPSULE } else { 38. };
            let inset = centered_inset(CAPSULE, size, native_scale);
            let origin = pos2(snap(6. + 10. * morph) + inset, snap(12. * morph) + inset);
            let button = relative_rect(
                panel,
                Rect::from_min_size(origin, Vec2::splat(snap(size))),
                rtl,
            );
            let area = button.intersect(panel);
            let mut toggle = ui
                .interact(
                    area,
                    id.with("toggle"),
                    crate::actions::icon_button_sense(ui),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if cancel || escape {
                toggle
                    .flags
                    .remove(Flags::FAKE_PRIMARY_CLICKED | Flags::CLICKED);
            } else if toggle.enabled()
                && toggle.has_focus()
                && state.key_release(ui, &mut toggle).is_some()
            {
                toggle.flags.insert(Flags::FAKE_PRIMARY_CLICKED);
            }
            if state.cancelled {
                toggle.flags.remove(Flags::CLICKED);
            }
            toggle.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    toggle.enabled(),
                    self.toggle_descriptions[usize::from(expanded)],
                )
            });
            let glyph = Rect::from_min_size(
                button.min + Vec2::splat(centered_inset(size, 28., native_scale)),
                Vec2::splat(snap(28.)),
            );
            let painter = ui.painter_at(panel);
            if expanded
                && toggle.enabled()
                && (toggle.hovered() || toggle.has_focus() || toggle.is_pointer_button_down_on())
            {
                let alpha = if toggle.is_pointer_button_down_on() {
                    0.14
                } else {
                    0.07
                };
                fill_squircle(&painter, area, 22., p.on_surface.gamma_multiply(alpha));
            }
            let press = GlassPress::new().enabled(!expanded).progress(ui, &toggle);
            let content = 1. - 0.4 * press;
            moving |= state
                .toggle
                .step(target, std::f32::consts::TAU / 0.3, 1., spring_dt);
            let top = state.toggle.value.clamp(0., 1.);
            if top > 0. {
                Symbol::TopNavigation.paint(
                    &painter,
                    glyph,
                    p.on_surface.gamma_multiply(top * content),
                );
            }
            if top < 1. {
                Symbol::SidebarExpand.paint(
                    &painter,
                    glyph,
                    p.on_surface.gamma_multiply((1. - top) * content),
                );
            }
            if fresh && toggle.clicked() {
                state.expanded = !expanded;
                if let Some(value) = self.expanded.as_deref_mut() {
                    *value = state.expanded;
                }
                ui.ctx().request_repaint();
            }
            response |= toggle;
        }

        crate::material::clip::children(
            ui,
            panel_bg,
            panel,
            contour.as_deref().map_or(&[][..], Vec::as_slice),
            false,
        );
        if moving {
            ui.ctx().request_repaint();
        }
        state.frame = frame;
        state.measurements = measurements;
        ui.data_mut(|d| *d.get_temp_mut_or_default::<Option<State>>(id) = Some(state));
        response.with_new_rect(reserved)
    }
}

#[derive(Clone)]
struct State {
    measurements: RailMeasurements,
    expanded: bool,
    last_primary: usize,
    last_selected: Option<usize>,
    frame: u64,
    panel_height: f32,
    key: Option<(egui::Id, Key)>,
    activation: Option<(usize, bool)>,
    rows: Vec<Spring>,
    badge_text: Vec<Option<std::sync::Arc<str>>>,
    badge_style: Vec<crate::surfaces::BadgeStyle>,
    height: Spring,
    flight: Flight,
    toggle: Spring,
    indicator: [Edge; 2],
    hidden_indicator_time: Option<f64>,
    scale: Spring,
    fill: Spring,
    offset: f32,
    speed: f32,
    scrolling: bool,
    drag: Option<Gesture>,
    other_touches: Vec<interaction::Contact>,
    cancelled: bool,
}

impl State {
    fn new(
        expanded: bool,
        selected: Option<usize>,
        count: usize,
        primary: usize,
        slots: &[f32],
    ) -> Self {
        let fraction = Spring::at(f32::from(expanded));
        let main = selected.filter(|&index| index < primary).unwrap_or(0);
        Self {
            measurements: RailMeasurements::default(),
            expanded,
            last_primary: main,
            last_selected: selected,
            frame: u64::MAX,
            panel_height: 0.,
            key: None,
            activation: None,
            rows: vec![fraction; count + usize::from(primary < count)],
            badge_text: vec![None; primary],
            badge_style: vec![Default::default(); primary],
            height: fraction,
            flight: Flight::at(expanded),
            toggle: fraction,
            indicator: [Edge::at(slots[main]), Edge::at(slots[main + 1])],
            hidden_indicator_time: None,
            scale: Spring::at(1.),
            fill: Spring::at(0.),
            offset: 0.,
            speed: 0.,
            scrolling: false,
            drag: None,
            other_touches: Vec::new(),
            cancelled: false,
        }
    }

    // A focused toggle and a destination both commit on matching key-up.
    // Keep accessibility clicks, but suppress egui's key-down and auto-repeat clicks.
    fn key_release(&mut self, ui: &Ui, hit: &mut Response) -> Option<usize> {
        ui.input(|input| {
            let mut released = None;
            for (order, event) in input.events.iter().enumerate() {
                if let egui::Event::Key {
                    key: key @ (Key::Enter | Key::Space),
                    pressed,
                    repeat,
                    ..
                } = event
                {
                    if *pressed {
                        hit.flags.remove(Flags::FAKE_PRIMARY_CLICKED);
                        if !repeat && self.key.is_none() {
                            self.key = Some((hit.id, *key));
                        }
                    } else if self.key == Some((hit.id, *key)) {
                        self.key = None;
                        released = Some(order);
                    }
                }
            }
            released
        })
    }

    fn reconcile(&mut self, count: usize, primary: usize, slots: &[f32]) -> bool {
        let row_count = count + usize::from(primary < count);
        let primary_changed = primary != self.badge_text.len();
        if self.rows.len() == row_count && !primary_changed {
            return false;
        }
        // Kotlin remembers row springs by count but keeps expansion,
        // the last valid primary and the existing scroll offset.
        self.rows = vec![Spring::at(f32::from(self.expanded)); row_count];
        self.badge_text.resize(primary, None);
        self.badge_style.resize(primary, Default::default());
        if self.last_primary >= primary {
            self.last_primary = 0;
        }
        if primary_changed {
            if self.drag.take().is_some() {
                self.cancelled = true;
            }
            let tab = self.last_primary;
            self.indicator = [Edge::at(slots[tab]), Edge::at(slots[tab + 1])];
            self.hidden_indicator_time = None;
        }
        true
    }

    fn row_fraction(&self, index: usize, primary: usize) -> f32 {
        // The divider flies on its own spring between the two sections.
        self.rows[index + usize::from(index >= primary)]
            .value
            .clamp(0., 1.)
    }

    fn step_indicator(
        &mut self,
        aim: [f32; 2],
        drag: Option<Gesture>,
        visible: bool,
        dt: f32,
        now: f64,
    ) -> bool {
        // The expanded indicator uses the row bounds exclusively. Don't
        // wake an idle window for its hidden capsule springs. On the next
        // frame, integrate the idle interval before applying any new target.
        let idle = self
            .hidden_indicator_time
            .take()
            .map_or(0., |last| (now - last) as f32 - dt);
        let mut moving = false;
        for (i, edge) in self.indicator.iter_mut().enumerate() {
            if idle > 0. {
                edge.advance(idle);
            }
            moving |= edge.step(aim[i], i == 1, drag, dt);
        }
        if moving && !visible {
            self.hidden_indicator_time = Some(now);
        }
        moving && visible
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

    fn wheel_over_column(ui: &Ui, hit: &Response) -> bool {
        let Some(pos) = ui.input(|i| {
            i.pointer
                .interact_pos()
                .filter(|_| i.smooth_scroll_delta.y != 0.)
        }) else {
            return false;
        };
        let layer = hit.layer_id;
        let local = ui
            .ctx()
            .layer_transform_from_global(layer)
            .unwrap_or_default()
            * pos;
        // Widget hits can include the interaction radius and last frame's
        // bounds. Keep the header and clipped rows out of wheel input.
        if !hit.interact_rect.is_positive() || !hit.interact_rect.contains(local) {
            return false;
        }
        ui.memory(|memory| {
            let top = memory.layer_id_at(pos);
            // A floating Ui can be on its own layer without an egui Area.
            // In that case the area lookup returns the page below the rail.
            // Use the column's actual hit, respecting dialogs and popups.
            top == Some(layer)
                || (hit.contains_pointer()
                    && memory.area_rect(layer.id).is_none()
                    && memory.allows_interaction(layer)
                    && top.is_none_or(|under| {
                        under.order < layer.order
                            || memory.areas().parent_layer(layer) == Some(under)
                    }))
        })
    }

    fn scroll(&mut self, ui: &Ui, rect: Rect, id: egui::Id, max: f32, dt: f32) {
        self.offset = self.offset.clamp(0., max);
        if max <= 0. || !ui.is_enabled() {
            self.speed = 0.;
            self.scrolling = false;
            return;
        }
        // Scrolling is not an extra tab stop before the first destination.
        let drag = ui.interact(rect, id, Sense::DRAG);
        let wheel = if Self::wheel_over_column(ui, &drag) {
            ui.input_mut(|input| {
                let delta = input.smooth_scroll_delta.y;
                let new = (self.offset - delta).clamp(0., max);
                input.smooth_scroll_delta.y -= self.offset - new;
                new - self.offset
            })
        } else {
            0.
        };
        if drag.dragged_by(egui::PointerButton::Primary) {
            // Sense::DRAG is active immediately. The frame's pointer delta
            // can include motion made *before* down. Start at the actual
            // press and leave small tap movements to the row recognizer.
            if drag.drag_started() {
                self.scrolling = false;
            }
            if self.scrolling {
                self.offset -= drag.drag_delta().y;
            } else if let Some((origin, pos)) =
                ui.input(|i| i.pointer.press_origin().zip(i.pointer.interact_pos()))
            {
                let scale = ui
                    .ctx()
                    .layer_transform_from_global(ui.layer_id())
                    .unwrap_or_default()
                    .scaling;
                let movement = (pos.y - origin.y) * scale;
                if movement.abs() > TOUCH_SLOP {
                    self.offset -= movement - TOUCH_SLOP.copysign(movement);
                    self.scrolling = true;
                }
            }
            self.speed = 0.;
        } else if wheel != 0. {
            self.offset += wheel;
            self.speed = 0.;
        } else {
            if self.scrolling && drag.drag_stopped_by(egui::PointerButton::Primary) {
                self.speed = -ui.input(|i| i.pointer.velocity().y);
            }
            self.scrolling = false;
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
mod custom_tests;

#[cfg(test)]
mod motion_tests;

#[cfg(test)]
mod layout_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    #[test]
    fn badge_moves_from_a_centered_label_group_to_the_icon_end() {
        let row = Rect::from_min_size(pos2(30., 20.), vec2(180., ROW));
        let slot = (row, row.width());
        let text = vec2(60., 18.);
        for rtl in [false, true] {
            for size in [Vec2::splat(6.), Vec2::splat(16.)] {
                let lead = (row.width() - text.x) * 0.5;
                let (start, _, collapsed) =
                    row_content(slot, lead, 0., text, (size, 1.), rtl, (1., false, true));
                let label = Rect::from_min_size(start, text);
                let group = label.union(collapsed);
                assert_eq!(group.center(), row.center());
                assert_eq!(label.center().y, collapsed.center().y);
                if rtl {
                    assert_eq!(collapsed.right() + 4., label.left());
                } else {
                    assert_eq!(label.right() + 4., collapsed.left());
                }
                let (_, at, expanded) =
                    row_content(slot, lead, 1., text, (size, 1.), rtl, (1., false, true));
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
                let (_, _, fading) =
                    row_content(slot, lead, 1., text, (size, 0.5), rtl, (1., false, true));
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
                                &[Symbol::HomeFill, Symbol::Book],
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
        let mut slots = Vec::new();
        let width = collapsed_slots([60., 100., 40.].into_iter(), 960., true, |v| v, &mut slots);
        assert_eq!(width, 357.);
        assert_eq!(slots, [52., 146., 280., 354.]);
        assert_eq!(slot_at(&slots, 146.), 1);
        assert_eq!(slot_at(&slots, 380.), 2);
        let width = collapsed_slots([60., 100., 40.].into_iter(), 400., false, |v| v, &mut slots);
        assert_eq!(width, 238.);
        assert!((slots[3] - 235.).abs() < 0.001);
    }

    #[test]
    fn reveal_scrolls_under_the_fixed_header_and_across_the_divider() {
        let mut slots = Vec::new();
        collapsed_slots([30.; 4].into_iter(), 720., true, |v| v, &mut slots);
        let mut state = State::new(true, Some(0), 8, 4, &slots);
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
    fn expanded_vertical_swipes_do_not_retarget_a_press() {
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
        assert_eq!(frame(vec![button(last, false)]), (0, false));
        frame(vec![Event::PointerMoved(last), button(last, true)]);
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
