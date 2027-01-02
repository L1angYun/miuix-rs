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

#[cfg(feature = "accesskit")]
pub(crate) mod accessibility;
mod bars;
mod blur_shadow;
#[cfg(test)]
mod desktop_tests;
mod interaction;
mod measure;
pub use bars::NavigationBarInsets;
pub(crate) use bars::{centered, docked_slot as weighted_slot};
pub(crate) use measure::{column_width, reflow_caption};
mod rail;
pub use rail::{NavigationRailState, NavigationRailValue};
#[cfg(test)]
mod regression;

const DIVIDER: f32 = crate::Divider::THICKNESS;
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

impl NavigationBarDisplayMode {
    const TAG: &'static str = "miuix.navigation.display_mode";

    /// The nearest docked navigation mode, or [Self::IconAndText] outside a bar.
    /// Nested layouts inherit it. A nested docked bar provides its own mode.
    pub fn of(ui: &Ui) -> Self {
        ui.stack()
            .iter()
            .find_map(|node| node.tags().get_downcast::<Self>(Self::TAG))
            .copied()
            .unwrap_or_default()
    }

    fn attach(self, mut builder: UiBuilder) -> UiBuilder {
        builder.ui_stack_info = builder.ui_stack_info.with_tag_value(Self::TAG, self);
        builder
    }

    /// Supply a mode to a custom subtree without changing the enclosing bar.
    /// As in Miuix, this does not change the default mode of another bar.
    pub fn scope<R>(
        self,
        ui: &mut Ui,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> egui::InnerResponse<R> {
        ui.scope_builder(self.attach(UiBuilder::new()), content)
    }
}

type IconPainter<'a> = dyn Fn(&Painter, usize, Rect, Color32, bool) + 'a;
type IconContent<'a> = dyn Fn(&mut Ui, usize, Color32, bool) + 'a;

enum Icons<'a> {
    Symbols(&'a [Symbol]),
    Custom(Box<IconPainter<'a>>),
    Content(Box<IconContent<'a>>),
}

#[derive(Clone, Copy, Default)]
struct Item<'a> {
    disabled: bool,
    description: Option<&'a str>,
    badge: Option<Badge<'a>>,
    colors: Option<[Color32; 2]>,
}

pub(crate) fn destination_name<'a>(
    description: Option<&'a str>,
    label: &'a str,
    icon: &'a str,
) -> &'a str {
    description
        .filter(|name| !name.trim().is_empty())
        .or_else(|| (!label.trim().is_empty()).then_some(label))
        .unwrap_or(icon)
}

pub(crate) fn release_order(ui: &Ui) -> usize {
    ui.input(|input| {
        input
            .events
            .iter()
            .rposition(|event| {
                matches!(
                    event,
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        ..
                    }
                )
            })
            .unwrap_or(usize::MAX)
    })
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

/// Selection policy shared by navigation bars and both rail materials.
/// Input ownership and layout retries are resolved before dispatch.
#[derive(Default)]
pub(crate) struct Selection<'a> {
    pub(crate) controlled: bool,
    pub(crate) on_select: Option<Box<dyn FnMut(usize) + 'a>>,
}

impl Selection<'_> {
    pub(crate) fn activate(&mut self, index: usize, active: &mut usize) -> bool {
        let changed = !self.controlled && *active != index;
        if changed {
            *active = index;
        }
        if let Some(select) = &mut self.on_select {
            select(index);
        }
        changed
    }
}

/// Shared implementation of the navigation widgets.
#[must_use = "Add this widget to a Ui with ui.add(...)"]
pub struct Navigation<'a, const VERTICAL: bool, const FLOATING: bool = false> {
    selected: &'a mut usize,
    labels: &'a [&'a str],
    icons: &'a [&'a str],
    paint_icon: Option<Icons<'a>>,
    options: Vec<Item<'a>>,
    width: Option<f32>,
    divider: bool,
    mode: NavigationBarDisplayMode,
    color: Option<Color32>,
    font_scale: f32,
    insets: Insets,
    selection: Selection<'a>,
    bar: bars::Options,
    rail: rail::Options<'a>,
}

impl<'a, const V: bool, const F: bool> Navigation<'a, V, F> {
    /// Empty lists preserve the selection. By default enabled widgets clamp
    /// stale indices. [Self::controlled] leaves the supplied value unchanged.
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
            selection: Selection::default(),
            bar: bars::Options::default(),
            rail: rail::Options::default(),
        }
    }

    /// Notify the host on every activation, including a tap on the active
    /// destination. Programmatic selection changes do not invoke this callback.
    pub fn on_select(mut self, select: impl FnMut(usize) + 'a) -> Self {
        self.selection.on_select = Some(Box::new(select));
        self
    }

    /// Leave selection to the host. Activations still trigger [Self::on_select]
    /// and report a click, but never write or clamp the supplied index.
    /// An index outside `labels` (e.g. `usize::MAX`) leaves every destination
    /// unselected until the host supplies a valid index.
    pub fn controlled(mut self, enabled: bool) -> Self {
        self.selection.controlled = enabled;
        self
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
        self.paint_icon = Some(Icons::Custom(Box::new(paint)));
        self
    }

    /// Paint Miuix symbols at their native navigation sizes. Bottom bars
    /// show a text label for destinations beyond the supplied symbol list.
    pub fn symbols(mut self, symbols: &'a [Symbol]) -> Self {
        self.paint_icon = Some(Icons::Symbols(symbols));
        self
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

    /// Name a destination independently of its visible caption. Supply a
    /// localized name for custom-painted icons with empty captions.
    pub fn content_description(mut self, index: usize, description: &'a str) -> Self {
        if let Some(item) = self.options_mut(index) {
            item.description = Some(description);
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

    // Use the same index for caption measurement, painting and tab semantics.
    fn effective_selection(&self) -> usize {
        if self.selection.controlled {
            *self.selected
        } else {
            (*self.selected).min(self.labels.len() - 1)
        }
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

    fn paint_icon(&self, ui: &mut Ui, tab: &Tab, bounds: Rect, tint: Color32, badge_bounds: Rect) {
        let side = bounds.width().min(bounds.height());
        if side > 0. {
            let ink = Rect::from_center_size(bounds.center(), Vec2::splat(side));
            let painter = ui.painter_at(tab.hit.rect);
            if painter.clip_rect().intersect(ink).is_positive() {
                match &self.paint_icon {
                    Some(Icons::Custom(draw)) => draw(&painter, tab.index, ink, tint, tab.selected),
                    Some(Icons::Content(content)) => {
                        let builder = UiBuilder::new()
                            .id_salt(tab.hit.id.with("icon"))
                            .max_rect(ink);
                        let mut child = ui.new_child(builder);
                        child.shrink_clip_rect(ink);
                        if !tab.hit.enabled() && child.is_enabled() {
                            child.disable();
                            // Disabled destinations retain their normal resting colors.
                            child.set_opacity(ui.opacity());
                        }
                        content(&mut child, tab.index, tint, tab.selected);
                    }
                    Some(Icons::Symbols(symbols)) => {
                        if let Some(icon) = symbols.get(tab.index) {
                            icon.paint(&painter, ink, tint);
                        }
                    }
                    None => {
                        painter.text(
                            ink.center(),
                            Align2::CENTER_CENTER,
                            self.glyph(tab.index),
                            FontId::proportional(side),
                            tint,
                        );
                    }
                }
            }
        }
        // A badge can remain visible just beyond its icon.
        if let Some(badge) = self.item(tab.index).badge {
            // Badge.kt provides the physical right ruler, then placeRelative
            // mirrors it about the BadgedBox anchor in RTL. A docked icon
            // centered in an odd remainder has one more pixel on its left.
            // Apply this as a placement limit only, preserving the item clip.
            let badge = if !V && !F && crate::controls::reading_rtl(ui) {
                let mut rulers = badge_bounds;
                rulers.min.x = bounds.left() - (badge_bounds.right() - bounds.right());
                badge.within(rulers)
            } else {
                badge
            };
            badge.overlay(
                ui,
                bounds,
                self.font_scale,
                1.,
                self.bar.squircle,
                Some(badge_bounds),
            );
        }
    }

    // Register the entire group before painting to avoid one-frame double
    // selection. The final selection is announced after activation.
    fn tabs(
        &mut self,
        ui: &mut Ui,
        response: &mut Response,
        rects: impl ExactSizeIterator<Item = Rect>,
    ) -> Vec<Tab> {
        let mut active = self.effective_selection();
        let mut tabs = Vec::with_capacity(rects.len());
        response.widget_info(|| WidgetInfo::new(WidgetType::RadioGroup));
        #[cfg(feature = "accesskit")]
        let list = accessibility::TabList::new(
            ui,
            response.id,
            if V { response.rect } else { ui.max_rect() },
            V,
            rects.len(),
        );
        for (index, rect) in rects.enumerate() {
            let id = response.id.with(index);
            let concealed = !V && !ui.clip_rect().intersect(rect).is_positive();
            #[cfg(feature = "accesskit")]
            if !concealed && let Some(list) = &list {
                list.reserve(ui.ctx(), id, index);
            }
            let hit = if concealed {
                // Keep the destination's animation id, but surrender focus
                // while a reveal hides it. Rails can scroll into view.
                ui.interact(rect, id, Sense::hover())
            } else if self.item(index).disabled {
                if !V && !F {
                    // There is no parent row gesture behind docked items.
                    consume_background(ui, id, rect);
                }
                ui.new_child(UiBuilder::new().disabled().max_rect(rect))
                    .interact(rect, id, Sense::hover())
            } else {
                ui.interact(rect, id, crate::actions::icon_button_sense(ui))
                    .on_hover_cursor(CursorIcon::PointingHand)
            };
            tabs.push(Tab {
                index,
                hit,
                pressed: false,
                selected: false,
            });
        }
        self.selection
            .activate_tabs(ui, response, &mut tabs, &mut active);
        if ui.is_enabled() && !self.selection.controlled && *self.selected != active {
            *self.selected = active;
            response.mark_changed();
            ui.ctx().request_repaint();
        }
        move_focus(ui, &tabs, V);
        for tab in &mut tabs {
            tab.selected = tab.index == active;
            // Only a concealed destination loses its announcement. A visible
            // disabled item still exposes its name, role and selection.
            if !V && !tab.hit.interact_rect.is_positive() {
                continue;
            }
            tab.hit.widget_info(|| {
                let index = tab.index;
                let icon = match &self.paint_icon {
                    Some(Icons::Symbols(icons)) => icons.get(index).map_or("", |icon| icon.name()),
                    _ => self.glyph(index),
                };
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    tab.hit.enabled(),
                    tab.selected,
                    destination_name(self.item(index).description, self.labels[index], icon),
                )
            });
            #[cfg(feature = "accesskit")]
            if let Some(list) = &list {
                list.finish(&tab.hit, tab.selected);
            }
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
    fn focusable(&self) -> bool {
        self.hit.enabled() && self.hit.sense.is_focusable()
    }

    fn focus(&self, ui: &Ui, rect: Rect) {
        if self.focusable() && self.hit.has_focus() {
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

fn move_focus(ui: &Ui, tabs: &[Tab], vertical: bool) {
    // No destination can own the keyboard when the host has no focus.
    // Query the row once instead of locking input and memory for each tab.
    let Some(focused) = ui.memory(|m| m.focused()) else {
        return;
    };
    let Some(current) = tabs.iter().find(|t| t.focusable() && t.hit.id == focused) else {
        return;
    };
    if !ui.input(|i| i.focused) {
        return;
    }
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
            tabs.iter().find(|t| t.focusable())
        } else if input.key_pressed(Key::End) {
            tabs.iter().rev().find(|t| t.focusable())
        } else if input.key_pressed(prev) {
            tabs[..current.index].iter().rev().find(|t| t.focusable())
        } else if input.key_pressed(next) {
            tabs[current.index + 1..].iter().find(|t| t.focusable())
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
    fn needs_synthetic_bold(ui: &Ui, family: &egui::FontFamily) -> bool {
        use crate::typography::FontWeight;

        if *family == egui::FontFamily::Proportional || *family == FontWeight::Normal.family() {
            return true;
        }
        // A host with only the Medium file may register it for both weights.
        // Keep an actual heavier face when the two stacks differ.
        *family == FontWeight::Medium.family()
            && ui.fonts(|fonts| {
                let lock = fonts.lock();
                let stacks = &lock.fonts.definitions().families;
                let primary =
                    |face: &egui::FontFamily| stacks.get(face).and_then(|stack| stack.first());
                primary(family) == primary(&FontWeight::Normal.family())
            })
    }

    fn rail_style(ui: &Ui, size: f32) -> TextStyle {
        let mut style = TextStyle::new(size).medium();
        if !crate::typography::uses_platform_metrics(ui) {
            style = style.line_height(14. / 12.);
        }
        style
    }

    fn layout(
        ui: &Ui,
        label: &str,
        mut style: TextStyle,
        width: f32,
        bold: bool,
        single: bool,
    ) -> Self {
        // Both navigation styles supply explicit leading outside desktop mode.
        let platform = style.line_height_em.is_none();
        if bold {
            style = style.bold();
        }
        let (galley, offset) = style.layout_caption(ui, label, width, single);
        let synthesize_bold = bold
            && galley
                .job
                .sections
                .first()
                .is_some_and(|s| Self::needs_synthetic_bold(ui, &s.format.font_id.family));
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
        if color == Color32::TRANSPARENT || !painter.clip_rect().is_positive() {
            return;
        }
        let at = center - self.galley.rect.center().to_vec2() + self.offset;
        if self.platform
            && !self.synthesize_bold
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
        // Captions use PLACEHOLDER for every section. This also lets
        // supported single-line fallback runs share the desktop glyph atlas.
        crate::typography::paint_galley(painter, at, self.galley.clone(), color);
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
    fn caption_origin_matches_independent_baseline_after_density_and_mode_changes() {
        let context = crate::typography::test_metrics_context(true);
        for (density, platform) in [(1.75, true), (2., false), (1.25, true)] {
            context.set_pixels_per_point(density);
            crate::typography::set_platform_metrics(&context, platform);
            let _ = context.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(crate::typography::uses_platform_metrics(ui), platform);
                    for (label, width, single) in [
                        ("TextStyle", 82.285_71, false),
                        ("Long destination", 32., true),
                        ("\nA 🐾 label", 42., false),
                        ("", 0., false),
                    ] {
                        for style in [TextStyle::new(12.), TextStyle::new(14.).line_height(1.2)] {
                            for bold in [false, true] {
                                let caption =
                                    Caption::layout(ui, label, style, width, bold, single);
                                let style = if bold { style.bold() } else { style };
                                assert_eq!(
                                    caption.offset,
                                    style.galley_offset(ui, &caption.galley)
                                );
                            }
                        }
                    }
                });
            });
        }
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
