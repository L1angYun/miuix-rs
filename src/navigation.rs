// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Native adaptation of basic/NavigationBar.kt, basic/NavigationRail.kt and
//! internal/NavigationBarInsets.kt. Sizes are in egui logical points.
//!
//! The returned response changes when the selected index changes. The rail's
//! optional expansion toggle updates its own state independently of selection.

use crate::{Badge, Palette, Symbol, geometry::fill_squircle, typography::TextStyle};
use egui::{
    Align, Align2, Color32, CursorIcon, FontId, Id, Key, Painter, Rect, Response, Sense, Ui,
    UiBuilder, Vec2, Widget, WidgetInfo, WidgetType, pos2, vec2,
};

mod bars;
mod blur_shadow;
#[cfg(test)]
mod desktop_tests;
mod measure;
pub(crate) use bars::{centered, docked_slot as weighted_slot};
pub(crate) use measure::column_width;
mod rail;
#[cfg(test)]
mod regression;

const DIVIDER: f32 = 0.75;
const RAIL_PADDING: f32 = 24.;
const FLOATING_HEIGHT: f32 = 52.;

/// Vertical navigation with an 80-point column and a trailing divider.
pub type NavigationRail<'a> = Navigation<'a, true>;

/// Docked horizontal navigation that defaults to the available width.
pub type NavigationBar<'a> = Navigation<'a, false>;

/// Centered, icon-only navigation with a 21-point desktop bottom gap.
pub type FloatingNavigationBar<'a> = Navigation<'a, false, true>;

/// Label visibility for a docked navigation bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavigationBarDisplayMode {
    #[default]
    IconAndText,
    IconOnly,
    IconWithSelectedLabel,
}

type IconPainter<'a> = dyn Fn(&Painter, usize, Rect, Color32, bool) + 'a;

#[derive(Clone, Copy, Default)]
struct Item<'a> {
    disabled: bool,
    badge: Option<Badge<'a>>,
    colors: Option<[Color32; 2]>,
}

#[derive(Default)]
pub(crate) struct Insets {
    pub(crate) start: f32,
    pub(crate) end: f32,
    top: f32,
    pub(crate) bottom: f32,
    pub(crate) caption: f32,
    pub(crate) screen_radius: f32,
    pub(crate) disabled: bool,
}

pub(crate) fn points(value: f32) -> f32 {
    if value.is_finite() { value.max(0.) } else { 0. }
}

/// Shared implementation of the navigation widgets.
#[must_use = "Add this widget to a Ui with ui.add(...)"]
pub struct Navigation<'a, const VERTICAL: bool, const FLOATING: bool = false> {
    selected: &'a mut usize,
    labels: &'a [&'a str],
    icons: &'a [&'a str],
    paint_icon: Option<Box<IconPainter<'a>>>,
    options: Vec<Item<'a>>,
    width: Option<f32>,
    divider: bool,
    mode: NavigationBarDisplayMode,
    color: Option<Color32>,
    font_scale: f32,
    insets: Insets,
    bar: bars::Options,
    rail: rail::Options<'a>,
}

impl<'a, const V: bool, const F: bool> Navigation<'a, V, F> {
    /// Empty lists preserve the selection. Enabled widgets clamp stale indices.
    pub fn new(selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self {
            selected,
            labels,
            icons: &[],
            paint_icon: None,
            options: Vec::new(),
            width: None,
            divider: !F,
            mode: NavigationBarDisplayMode::default(),
            color: None,
            font_scale: 1.,
            insets: Insets::default(),
            bar: bars::Options::default(),
            rail: rail::Options::default(),
        }
    }

    /// Set the total width, including any divider. Invalid values restore the default.
    pub fn width(mut self, width: f32) -> Self {
        self.width = (width.is_finite() && width > 0.).then_some(width);
        self
    }

    /// Missing or blank glyphs fall back to text-only destinations.
    pub fn icons(mut self, icons: &'a [&'a str]) -> Self {
        self.icons = icons;
        self
    }

    /// Paint vector icons in place of glyphs. The callback receives the painter,
    /// destination index, icon bounds, state tint and selection flag.
    pub fn icon_painter(
        mut self,
        paint: impl Fn(&Painter, usize, Rect, Color32, bool) + 'a,
    ) -> Self {
        self.paint_icon = Some(Box::new(paint));
        self
    }

    /// Paint Miuix symbols at their native navigation sizes.
    pub fn symbols(self, symbols: &'a [Symbol]) -> Self {
        self.icon_painter(move |painter, index, rect, tint, _| {
            if let Some(icon) = symbols.get(index) {
                icon.paint(painter, rect, tint);
            }
        })
    }

    /// Toggle the top divider, trailing rail divider or floating outline.
    pub fn show_divider(mut self, show: bool) -> Self {
        self.divider = show;
        self
    }

    /// Override the theme surface.
    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    /// Scale captions and bar badge text independently of icon sizes.
    pub fn font_scale(mut self, scale: f32) -> Self {
        if scale.is_finite() && scale > 0. {
            self.font_scale = scale;
        }
        self
    }

    /// Turn off when an enclosing container already handles system padding.
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.insets.disabled = !enabled;
        self
    }

    /// Supply the union of the navigation bar and display cutout insets.
    /// The rail uses only the start edge.
    pub fn horizontal_insets(mut self, start: f32, end: f32) -> Self {
        self.insets.start = points(start);
        self.insets.end = points(end);
        self
    }

    /// Supply a host system inset. Desktop defaults to zero.
    pub fn bottom_inset(mut self, value: f32) -> Self {
        if value.is_finite() {
            self.insets.bottom = points(value);
        }
        self
    }

    fn options_mut(&mut self, index: usize) -> Option<&mut Item<'a>> {
        if index >= self.labels.len() {
            return None;
        }
        if self.options.len() <= index {
            self.options.resize(index + 1, Item::default());
        }
        self.options.get_mut(index)
    }

    /// Disabled destinations retain their selection and normal resting colors.
    pub fn item_enabled(mut self, index: usize, enabled: bool) -> Self {
        if let Some(item) = self.options_mut(index) {
            item.disabled = !enabled;
        }
        self
    }

    /// Anchor a badge to the icon without affecting tab size or hit testing.
    pub fn badge(mut self, index: usize, badge: Badge<'a>) -> Self {
        if let Some(item) = self.options_mut(index) {
            item.badge = Some(badge);
        }
        self
    }

    fn item(&self, index: usize) -> Item<'a> {
        self.options.get(index).copied().unwrap_or_default()
    }

    fn glyph(&self, index: usize) -> &str {
        self.icons.get(index).copied().unwrap_or("").trim()
    }

    fn has_icon(&self, index: usize) -> bool {
        self.paint_icon.is_some() || !self.glyph(index).is_empty()
    }

    fn divider_size(&self) -> f32 {
        if self.divider { DIVIDER } else { 0. }
    }

    fn paint_icon(&self, ui: &mut Ui, tab: &Tab, bounds: Rect, tint: Color32) {
        let painter = ui.painter_at(tab.hit.rect);
        let side = bounds.width().min(bounds.height());
        if side > 0. {
            let ink = Rect::from_center_size(bounds.center(), Vec2::splat(side));
            if let Some(draw) = &self.paint_icon {
                draw(&painter, tab.index, ink, tint, tab.selected);
            } else {
                painter.text(
                    ink.center(),
                    Align2::CENTER_CENTER,
                    self.glyph(tab.index),
                    FontId::proportional(side),
                    tint,
                );
            }
        }
        if let Some(badge) = self.item(tab.index).badge {
            badge.overlay(ui, bounds, self.font_scale, 1., true, Some(tab.hit.rect));
        }
    }

    // Register the entire group before painting to avoid one-frame double
    // selection. egui maps its mutually exclusive choice roles to AccessKit.
    fn tabs(&mut self, ui: &mut Ui, response: &mut Response, rects: &[Rect]) -> Vec<Tab> {
        let mut active = (*self.selected).min(self.labels.len() - 1);
        let mut tabs = Vec::with_capacity(rects.len());
        response.widget_info(|| WidgetInfo::new(WidgetType::RadioGroup));
        for (index, &rect) in rects.iter().enumerate() {
            let id = response.id.with(index);
            let mut hit = if self.item(index).disabled {
                ui.new_child(UiBuilder::new().disabled().max_rect(rect))
                    .interact(rect, id, Sense::click())
            } else {
                ui.interact(rect, id, Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
            };
            let (pressed, activated) = activation(ui, &mut hit);
            if activated {
                active = index;
            }
            tabs.push(Tab {
                index,
                hit,
                pressed,
                selected: false,
            });
        }
        if ui.is_enabled() && *self.selected != active {
            *self.selected = active;
            response.mark_changed();
            ui.ctx().request_repaint();
        }
        move_focus(ui, &tabs, V);
        for tab in &mut tabs {
            tab.selected = tab.index == active;
            tab.hit.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    tab.hit.enabled(),
                    tab.selected,
                    self.labels[tab.index],
                )
            });
            *response |= tab.hit.clone();
        }
        tabs
    }
}

struct Tab {
    index: usize,
    hit: Response,
    pressed: bool,
    selected: bool,
}

impl Tab {
    fn focus(&self, ui: &Ui, rect: Rect) {
        if self.hit.enabled() && self.hit.has_focus() {
            ui.painter_at(self.hit.rect).rect_stroke(
                rect.shrink(2.),
                12.,
                (1.5, Palette::of(ui).primary),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// Capture padding, separators and disabled destinations without making the
/// background a separate keyboard stop or reporting it as a tab click.
fn consume_background(ui: &Ui, id: Id, rect: Rect) {
    let _ = ui.interact(
        rect,
        id.with("surface"),
        Sense::click() - Sense::focusable_noninteractive(),
    );
}

fn activation(ui: &Ui, hit: &mut Response) -> (bool, bool) {
    use egui::response::Flags;
    let id = hit.id.with("key");
    let pointer_id = hit.id.with("press-origin");
    let focused = hit.has_focus();
    let cancelled = ui.input(|input| {
        !input.focused
            || input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Touch {
                        phase: egui::TouchPhase::Cancel,
                        ..
                    }
                )
            })
    });
    if !hit.enabled() || cancelled {
        hit.flags
            .remove(Flags::FAKE_PRIMARY_CLICKED | Flags::CLICKED);
        ui.data_mut(|data| {
            data.remove::<Key>(id);
            data.remove::<egui::Pos2>(pointer_id);
        });
        return (false, false);
    }
    // Keep a key press with its original focus owner. egui treats every
    // auto-repeat as a fresh synthetic click, even after focus has moved.
    let previous = ui.data(|data| data.get_temp::<Key>(id));
    let mut held = previous.filter(|_| focused);
    let mut key_down = false;
    let mut key_up = false;
    if focused {
        ui.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key: key @ (Key::Enter | Key::Space),
                    pressed,
                    repeat,
                    ..
                } = event
                {
                    if *pressed {
                        key_down = true;
                        if !repeat && held.is_none() {
                            held = Some(*key);
                        }
                    } else if held == Some(*key) {
                        held = None;
                        key_up = true;
                    }
                }
            }
        });
    }
    if previous != held {
        ui.data_mut(|data| match held {
            Some(key) => data.insert_temp(id, key),
            None => data.remove::<Key>(id),
        });
    }
    let (pointer_down, pointer_press, pointer_up, pointer) = ui.input(|input| {
        (
            input.pointer.primary_down(),
            input.pointer.primary_pressed(),
            input.pointer.primary_released(),
            input.pointer.interact_pos(),
        )
    });
    let inside = hit.contains_pointer()
        && hit
            .interact_pointer_pos()
            .is_none_or(|at| hit.interact_rect.contains(at));
    // egui times out a stationary click. Retain the initial target until
    // release unless scrolling, movement or leaving the tab cancels it.
    let stationary = ui.data_mut(|data| {
        if pointer_press
            && hit.is_pointer_button_down_on()
            && let Some(at) = pointer
        {
            data.insert_temp(pointer_id, at);
        }
        let stationary = inside
            && data
                .get_temp::<egui::Pos2>(pointer_id)
                .zip(pointer)
                .is_some_and(|(origin, at)| origin.distance(at) <= 6.);
        if !stationary || !pointer_down {
            data.remove::<egui::Pos2>(pointer_id);
        }
        stationary
    });
    let pressed = held.is_some() || (pointer_down && stationary);
    // egui synthesizes a click on key down. Compose commits on matching
    // key up. Allow synthetic accessibility clicks that have no pointer.
    if key_down {
        hit.flags.remove(Flags::FAKE_PRIMARY_CLICKED);
    }
    if key_up || (pointer_up && stationary && !hit.clicked() && ui.ctx().dragged_id().is_none()) {
        hit.flags.insert(Flags::FAKE_PRIMARY_CLICKED);
    }
    // egui may still report a click after a touch cancel or a short
    // excursion over the item edge. Only a same-pass down/up can click
    // without a retained press.
    if (pointer_up && !pointer_press && !stationary) || !inside {
        hit.flags.remove(Flags::CLICKED);
    }
    (pressed, hit.clicked())
}

fn move_focus(ui: &Ui, tabs: &[Tab], vertical: bool) {
    let Some(current) = tabs.iter().find(|t| t.hit.enabled() && t.hit.has_focus()) else {
        return;
    };
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            current.hit.id,
            egui::EventFilter {
                horizontal_arrows: !vertical,
                vertical_arrows: vertical,
                ..Default::default()
            },
        )
    });
    let (prev, next) = if vertical {
        (Key::ArrowUp, Key::ArrowDown)
    } else if ui.layout().prefer_right_to_left() {
        (Key::ArrowRight, Key::ArrowLeft)
    } else {
        (Key::ArrowLeft, Key::ArrowRight)
    };
    let target = ui.input(|input| {
        if input.key_pressed(Key::Home) {
            tabs.iter().find(|t| t.hit.enabled())
        } else if input.key_pressed(Key::End) {
            tabs.iter().rev().find(|t| t.hit.enabled())
        } else if input.key_pressed(prev) {
            tabs[..current.index].iter().rev().find(|t| t.hit.enabled())
        } else if input.key_pressed(next) {
            tabs[current.index + 1..].iter().find(|t| t.hit.enabled())
        } else {
            None
        }
    });
    if let Some(target) = target {
        target.hit.request_focus();
        if vertical {
            target.hit.scroll_to_me(None);
        }
    }
}

// Keep the actual shaped rows for both measurement and painting. Centered
// galleys can have a negative x origin, especially for wrapped CJK captions.
struct Caption {
    galley: std::sync::Arc<egui::Galley>,
    offset: Vec2,
    synthesize_bold: bool,
    platform: bool,
}

impl Caption {
    fn new(ui: &Ui, label: &str, size: f32, width: f32, bold: bool, single: bool) -> Self {
        Self::layout(
            ui,
            label,
            TextStyle::new(size).line_height(14. / 12.),
            width,
            bold,
            single,
        )
    }

    fn layout(
        ui: &Ui,
        label: &str,
        mut style: TextStyle,
        width: f32,
        bold: bool,
        single: bool,
    ) -> Self {
        let platform =
            style.line_height_em.is_none() && crate::typography::uses_platform_metrics(ui);
        if bold {
            style = style.bold();
        }
        let mut job = style.layout_job(ui, label, Color32::PLACEHOLDER, width.max(1.));
        if single {
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            job.break_on_newline = false;
        } else {
            job.halign = Align::Center;
        }
        let galley = ui.painter().layout_job(job);
        let synthesize_bold = bold
            && galley
                .job
                .sections
                .first()
                .is_some_and(|s| s.format.font_id.family == egui::FontFamily::Proportional);
        let mut offset = style.galley_offset(ui, &galley);
        if platform && !galley.elided && galley.rows.len() == 1 {
            // Column positions the whole Text composable at an integer
            // pixel before TextAlign.Center centers its fractional ink.
            let extra = (width - column_width(ui, &galley)).max(0.);
            offset.x += centered(extra, ui.pixels_per_point()) - extra * 0.5;
        }
        Self {
            offset,
            galley,
            synthesize_bold,
            platform,
        }
    }

    fn size(&self) -> Vec2 {
        self.galley.size()
    }

    fn paint(&self, painter: &Painter, center: egui::Pos2, color: Color32) {
        let at = center - self.galley.rect.center().to_vec2() + self.offset;
        if self.platform
            && let Some(row) = self.galley.rows.first()
            && let Some(first) = row.glyphs.first()
            && crate::typography::mask::platform_label(
                painter,
                &self.galley,
                pos2(center.x + self.offset.x, at.y + row.pos.y + first.pos.y),
                color,
            )
        {
            return;
        }
        if self.synthesize_bold && color.a() > 0 {
            // Preserve effective alpha when the host has no bold face.
            let alpha = color.a() as f32 / 255.;
            let ink = color.gamma_multiply(1. / (1. + (1. - alpha).sqrt()));
            let delta = vec2(0.25, 0.);
            painter.galley_with_override_text_color(at - delta, self.galley.clone(), ink);
            painter.galley_with_override_text_color(at + delta, self.galley.clone(), ink);
            return;
        }
        painter.galley_with_override_text_color(at, self.galley.clone(), color);
    }
}

impl<const V: bool, const F: bool> Widget for Navigation<'_, V, F> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        if self.labels.is_empty() {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        if V {
            self.show_rail(ui)
        } else {
            self.show_bar(ui)
        }
    }
}

fn content_color(base: Color32, selected: bool, pressed: bool) -> Color32 {
    base.gamma_multiply(match (selected, pressed) {
        (true, false) => 1.,
        (true, true) => 0.5,
        (false, false) => 0.4,
        (false, true) => 0.6,
    })
}

use crate::fast_out_slow_in;

#[cfg(test)]
mod tests {
    use super::*;

    fn with_ui(mut test: impl FnMut(&mut Ui)) {
        let context = egui::Context::default();
        let _ = context.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| test(ui));
        });
    }

    #[test]
    fn empty_navigation_preserves_selection() {
        with_ui(|ui| {
            let mut selected = 7;
            let rail = ui.add(NavigationRail::new(&mut selected, &[]));
            let bar = ui.add(NavigationBar::new(&mut selected, &[]));

            assert_eq!(selected, 7);
            assert!(!rail.changed());
            assert!(!bar.changed());
        });
    }

    #[test]
    fn short_icon_list_and_stale_selection_are_safe() {
        with_ui(|ui| {
            let mut selected = usize::MAX;
            let labels = ["Title", "Second"];
            let response = ui.add(
                NavigationBar::new(&mut selected, &labels)
                    .icons(&["★"])
                    .width(240.0),
            );

            assert_eq!(selected, 1);
            assert!(response.changed());
            assert!((response.rect.width() - 240.0).abs() < 0.01);
        });
    }

    #[test]
    fn bar_opacities_multiply_the_base_alpha() {
        let base = Color32::from_white_alpha(200);
        assert_eq!(content_color(base, true, false), base);
        assert_eq!(content_color(base, true, true).a(), 100);
        assert_eq!(content_color(base, false, false).a(), 80);
        assert_eq!(content_color(base, false, true).a(), 120);
        assert!((fast_out_slow_in(0.5) - 0.7756).abs() < 0.001);
    }

    #[test]
    fn docked_modes_reserve_a_constant_row() {
        use NavigationBarDisplayMode::*;
        for (mode, offsets) in [
            (IconAndText, [8., 8.]),
            (IconWithSelectedLabel, [8., 15.]),
            (IconOnly, [15., 15.]),
        ] {
            with_ui(|ui| {
                let mut selected = 0;
                let top = ui.next_widget_position().y;
                let base = Palette::of(ui).on_surface_container;
                let response = ui.add(
                    NavigationBar::new(&mut selected, &["A", "B"])
                        .width(240.)
                        .mode(mode)
                        .show_divider(false)
                        .icon_painter(|_, index, rect, tint, active| {
                            assert_eq!(active, index == 0);
                            assert_eq!(tint, content_color(base, active, false));
                            assert_eq!(rect.size(), Vec2::splat(26.));
                            assert_eq!(rect.top() - top, offsets[index]);
                        }),
                );
                assert_eq!(response.rect.height(), 56.);
            });
        }
    }

    #[test]
    fn floating_bar_centers_icons_and_reserves_optional_gap() {
        with_ui(|ui| {
            let mut selected = 0;
            let labels = ["A", "B", "C"];
            let center = ui.next_widget_position().x + 160.;
            let response = ui.add(
                FloatingNavigationBar::new(&mut selected, &labels)
                    .width(320.)
                    .icon_painter(|_, index, rect, _, _| {
                        assert_eq!(rect.size(), Vec2::splat(28.));
                        assert_eq!(rect.center().x, center + (index as f32 - 1.) * 60.);
                    }),
            );
            assert_eq!(response.rect.height(), 73.);
            let tight = ui.add(
                FloatingNavigationBar::new(&mut selected, &labels)
                    .icons(&["A", "B", "C"])
                    .default_window_insets_padding(false),
            );
            assert_eq!(tight.rect.height(), 52.);
        });
    }

    #[test]
    fn rail_keeps_the_same_icon_baseline_when_expanded() {
        for expanded in [false, true] {
            with_ui(|ui| {
                let mut selected = 0;
                let corner = ui.next_widget_position();
                let response = ui.add(
                    NavigationRail::new(&mut selected, &["A"])
                        .expanded(expanded)
                        .show_divider(false)
                        .icon_painter(|_, _, rect, _, _| {
                            let center = rect.center() - corner;
                            assert_eq!(center.x, 40.);
                            assert_eq!(center.y, if expanded { 52. } else { 54. });
                        }),
                );
                assert_eq!(response.rect.width(), if expanded { 240. } else { 80. });
            });
        }
    }

    #[test]
    fn disabled_rail_preserves_selection() {
        with_ui(|ui| {
            let mut selected = 9;
            let response = ui.add_enabled(
                false,
                NavigationRail::new(&mut selected, &["Title"])
                    .icons(&["", "Extra"])
                    .width(72.0),
            );

            assert_eq!(selected, 9);
            assert!(!response.enabled());
            assert!(!response.changed());
        });
    }
}
