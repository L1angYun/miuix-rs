// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Native adaptation of GlassTopAppBar.kt and the title layout in TopAppBar.kt.
//!
//! Draw the bar after the scroll area in a child UI anchored to the viewport.
//! Reserve [GlassTopAppBar::expanded_height] at the beginning of the list.
//!
//! ```
//! # fn header(ui: &mut egui::Ui, offset: f32, glass: egui::TextureId) {
//! use miuix::{GlassTopAppBar, Symbol};
//! GlassTopAppBar::new("Settings")
//!     .scroll_offset(offset)
//!     .backdrop_texture(glass)
//!     .show(ui, |nav| {
//!         if nav.icon_button(Symbol::ChevronBackward, "Back").clicked() {
//!             // Navigate back.
//!         }
//!     }, |actions| {
//!         actions.icon_button(Symbol::Search, "Search");
//!     });
//! # }
//! ```

pub(crate) mod alignment;
mod paint;
#[cfg(test)]
mod tests;

use crate::{
    GlassBarFilter, GlassIcon, GlassPress, GlassSurface, Palette, appbar::Titles,
    remember_visibility_press_guard, typography::platform_dp,
};
use egui::emath::GuiRounding;
use egui::{
    Align, Align2, Color32, CursorIcon, FontId, Id, Layout, Rect, Response, Sense, Shape, Stroke,
    TextureId, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use std::ops::{Deref, DerefMut};

const ROW: f32 = 52.;
const TITLE_INSET: f32 = 26.;
const GAP: f32 = 12.;
type Alternate<'a> = Box<dyn FnOnce(&mut GlassTopAppBarSlot) + 'a>;
type ProgressiveCapture = fn(&Ui, TextureId, f32) -> egui::PaintCallback;

/// Collapsible glass header. Omit the backdrop to use palette fills and a fading band.
#[must_use = "Call show or show_with_bottom to display the header"]
pub struct GlassTopAppBar<'a> {
    title: &'a str,
    large_title: &'a str,
    subtitle: &'a str,
    expandable: bool,
    top: f32,
    offset: Option<f32>,
    fraction: Option<f32>,
    scrolled: Option<bool>,
    overscroll: f32,
    obstruction: Option<f32>,
    title_alpha: f32,
    title_blur: f32,
    background_alpha: f32,
    band_color: Option<Color32>,
    overhang: f32,
    progressive: bool,
    progressive_texture: Option<TextureId>,
    progressive_capture: Option<ProgressiveCapture>,
    backdrop: Option<TextureId>,
    buttons: Buttons,
    alternate: bool,
    alternate_nav: Option<Alternate<'a>>,
    alternate_actions: Option<Alternate<'a>>,
    id: Option<Id>,
}

#[derive(Clone, Copy)]
struct Buttons {
    size: f32,
    icon_size: f32,
    alpha: f32,
    fill: Option<Color32>,
    surface: GlassSurface,
    filter: Option<GlassBarFilter>,
}

impl<'a> GlassTopAppBar<'a> {
    pub const BUTTON_SIZE: f32 = 44.;
    pub const HORIZONTAL_PADDING: f32 = 12.;
    pub const MIN_TOP_INSET: f32 = 8.;
    pub const BAND_OVERHANG: f32 = 10.;
    pub const PROGRESSIVE_BLUR_RADIUS: f32 = 20.;
    /// Minimum extension below the covered row when progressive blur is available.
    pub const PROGRESSIVE_BLUR_OVERHANG: f32 = 18.;

    /// Without a scroll source the expanded title and full material are both visible.
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            large_title: title,
            subtitle: "",
            expandable: true,
            top: Self::MIN_TOP_INSET,
            offset: None,
            fraction: None,
            scrolled: None,
            overscroll: 0.,
            obstruction: None,
            title_alpha: 1.,
            title_blur: 8.,
            background_alpha: 1.,
            band_color: None,
            overhang: Self::BAND_OVERHANG,
            progressive: false,
            progressive_texture: None,
            progressive_capture: None,
            backdrop: None,
            buttons: Buttons {
                size: Self::BUTTON_SIZE,
                icon_size: 28.,
                alpha: 1.,
                fill: None,
                surface: GlassSurface::new().corner_radius(f32::INFINITY),
                filter: None,
            },
            alternate: true,
            alternate_nav: None,
            alternate_actions: None,
            id: None,
        }
    }

    pub fn id_salt(mut self, id: impl std::hash::Hash) -> Self {
        self.id = Some(Id::new(id));
        self
    }

    pub fn large_title(mut self, title: &'a str) -> Self {
        self.large_title = title;
        self
    }

    pub fn subtitle(mut self, text: &'a str) -> Self {
        self.subtitle = text;
        self
    }

    /// Pin the compact title with `false`, leaving the scroll source untouched.
    pub fn expandable(mut self, enabled: bool) -> Self {
        self.expandable = enabled;
        self
    }

    /// Total inset above the controls, including space for desktop window chrome.
    pub fn top_inset(mut self, points: f32) -> Self {
        self.top = points.max(0.);
        self
    }

    /// Pass egui's positive `ScrollAreaOutput::state.offset.y` in points.
    pub fn scroll_offset(mut self, points: f32) -> Self {
        self.offset = Some(points.max(0.));
        self
    }

    /// Override title collapse independently of the actual list overlap.
    pub fn collapsed_fraction(mut self, fraction: f32) -> Self {
        self.fraction = Some(unit(fraction));
        self
    }

    /// Override list overlap, e.g. for a hero section above the list.
    pub fn is_content_scrolled(mut self, scrolled: bool) -> Self {
        self.scrolled = Some(scrolled);
        self
    }

    /// Signed elastic displacement, negative for an upward pull on short content.
    pub fn overscroll_offset(mut self, displacement: f32) -> Self {
        self.overscroll = displacement;
        self
    }

    /// Distance from the header's logical start to a cutout or window control.
    pub fn center_obstruction_start(mut self, points: f32) -> Self {
        self.obstruction = points.is_finite().then_some(points.max(0.));
        self
    }

    pub fn title_alpha(mut self, alpha: f32) -> Self {
        self.title_alpha = unit(alpha);
        self
    }

    pub fn title_blur_radius(mut self, radius: f32) -> Self {
        self.title_blur = radius.max(0.);
        self
    }

    pub fn background_alpha(mut self, alpha: f32) -> Self {
        self.background_alpha = unit(alpha);
        self
    }

    pub fn band_color(mut self, color: Color32) -> Self {
        self.band_color = Some(color);
        self
    }

    pub fn band_overhang(mut self, points: f32) -> Self {
        self.overhang = points.max(0.);
        self
    }

    /// Screen-space glass sampled by the floating controls.
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.backdrop = Some(texture);
        self.buttons.surface = self.buttons.surface.backdrop_texture(texture);
        self
    }

    /// Enables a progressive band. If only uniform glass is supplied its opacity
    /// tapers toward the lower edge. Without glass the regular gradient is used.
    pub fn progressive_blur(mut self, enabled: bool) -> Self {
        self.progressive = enabled;
        self
    }

    /// A dedicated top-to-bottom progressive texture from the host. Also enables the band.
    pub fn progressive_texture(mut self, texture: TextureId) -> Self {
        self.progressive_texture = Some(texture);
        self.progressive = true;
        self
    }

    /// Prepare the host's [Self::progressive_texture] directly before the visible
    /// band, including while fading out. The final argument is the fraction
    /// covered by bottom content. The bar sets the returned callback's rectangle
    /// to the measured band, including its overhang.
    pub fn progressive_capture(
        mut self,
        capture: fn(&Ui, TextureId, f32) -> egui::PaintCallback,
    ) -> Self {
        self.progressive_capture = Some(capture);
        self
    }

    /// Optional isolated foreground blur for entering and exiting controls and titles.
    pub fn foreground_filter(mut self, filter: GlassBarFilter) -> Self {
        self.buttons.filter = Some(filter);
        self
    }

    pub fn button_size(mut self, size: f32) -> Self {
        self.buttons.size = size.max(0.);
        self
    }

    pub fn icon_size(mut self, size: f32) -> Self {
        self.buttons.icon_size = size.max(0.);
        self
    }

    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.buttons.alpha = unit(alpha);
        self
    }

    pub fn fill(mut self, fill: Color32) -> Self {
        self.buttons.fill = Some(fill);
        self
    }

    pub fn stroke(mut self, enabled: bool) -> Self {
        self.buttons.surface = self.buttons.surface.stroke(enabled);
        self
    }

    pub fn shadow(mut self, enabled: bool) -> Self {
        self.buttons.surface = self.buttons.surface.shadow(enabled);
        self
    }

    /// Keep supplying both slots during the transition so the exiting controls
    /// can be painted without retaining stale event handlers between frames.
    pub fn show_alternate_buttons(mut self, visible: bool) -> Self {
        self.alternate = visible;
        self
    }

    pub fn alternate_navigation_icon(
        mut self,
        draw: impl FnOnce(&mut GlassTopAppBarSlot) + 'a,
    ) -> Self {
        self.alternate_nav = Some(Box::new(draw));
        self
    }

    /// Pass `|_| {}` to remove the trailing actions in the alternate state.
    pub fn alternate_actions(mut self, draw: impl FnOnce(&mut GlassTopAppBarSlot) + 'a) -> Self {
        self.alternate_actions = Some(Box::new(draw));
        self
    }

    /// Height reserved in an unscrolled list, excluding any bottom content.
    /// Assumes empty control slots when measuring a wrapped compact subtitle.
    pub fn expanded_height(&self, ui: &Ui) -> f32 {
        let large = self.large(ui);
        let width = ui.available_width();
        let scale = ui.pixels_per_point();
        let padding = Self::HORIZONTAL_PADDING
            .round_to_pixels(scale)
            .min(width / 6.);
        let gap = GAP.round_to_pixels(scale);
        let inset = padding + gap;
        let limit = alignment::obstruction_limit(self.obstruction, inset, gap, scale);
        let remaining = (width - 2. * inset).min(limit);
        let compact_extra = if remaining > 0. {
            let group = Titles::layout(ui, self.title, self.subtitle, remaining, false);
            self.compact_extra(ui, &group)
        } else {
            0.
        };
        let expansion = large.as_ref().map_or(0., Titles::height);
        (self.fixed_height(ui) + expansion.max(compact_extra)).round_ui()
    }

    fn compact_extra(&self, ui: &Ui, group: &Titles) -> f32 {
        group.compact_top(ui, ROW) + group.height() - platform_dp(ui, ROW)
    }

    fn fixed_height(&self, ui: &Ui) -> f32 {
        self.top + platform_dp(ui, ROW) + self.bottom_padding(ui)
    }

    fn bottom_padding(&self, ui: &Ui) -> f32 {
        platform_dp(ui, if self.subtitle.is_empty() { 4. } else { 8. })
    }

    fn floating(&self, expansion: f32, density: f32) -> bool {
        // Only list movement after title collapse contributes to contentOffset.
        // Both thresholds in GlassTopAppBar.kt are one physical pixel.
        self.overscroll * density < -1.
            || self.scrolled.unwrap_or_else(|| {
                self.offset.map_or_else(
                    || self.fraction.is_none_or(|f| f > 0.),
                    |offset| offset > expansion + 1. / density,
                )
            })
    }

    /// Navigation starts at the leading edge. Actions start at the trailing edge.
    pub fn show(
        self,
        ui: &mut Ui,
        navigation: impl FnOnce(&mut GlassTopAppBarSlot),
        actions: impl FnOnce(&mut GlassTopAppBarSlot),
    ) -> Response {
        self.show_with_bottom(ui, navigation, actions, |_| {})
    }

    /// The bottom slot is measured once and pinned below the visible title.
    /// Its full height participates in the background band in the same frame.
    pub fn show_with_bottom(
        mut self,
        ui: &mut Ui,
        navigation: impl FnOnce(&mut GlassTopAppBarSlot),
        actions: impl FnOnce(&mut GlassTopAppBarSlot),
        bottom: impl FnOnce(&mut Ui),
    ) -> Response {
        let key = self.id.unwrap_or_else(|| ui.next_auto_id());
        let rtl = ui.layout().prefer_right_to_left();
        let builder = UiBuilder::new()
            .id_salt(("glass_top_app_bar", key))
            .layout(Layout::top_down(if rtl { Align::Max } else { Align::Min }))
            .sense(Sense::click());
        let result = ui.scope_builder(builder, |ui| {
            let id = ui.id();
            let start = ui.available_rect_before_wrap().min;
            let width = ui.available_width().max(0.);
            // An explicit full collapse needs neither a large galley nor its
            // metrics unless list overlap is still derived from scroll_offset.
            let full =
                self.fraction == Some(1.) && (self.offset.is_none() || self.scrolled.is_some());
            let large = if full { None } else { self.large(ui) };
            let expansion = large.as_ref().map_or(0., Titles::height);
            let fraction = self
                .fraction
                .unwrap_or_else(|| unit(self.offset.unwrap_or(0.) / expansion.max(1.)));
            let visible = large
                .as_ref()
                .map_or(0., |g| g.visible_height(ui, fraction));
            let height = self.fixed_height(ui) + visible;
            let rect = Rect::from_min_size(start, vec2(width, height)).round_ui();
            let floating = self.floating(expansion, ui.pixels_per_point());
            let animate = ui.style().animation_time > 0.;
            let fade = |name, time| {
                ui.ctx().animate_bool_with_time(
                    id.with(name),
                    floating,
                    if animate { time } else { 0. },
                )
            };
            let mask = fade("mask", 0.1);
            let material = fade("material", 0.35);
            let collapsible = self.expandable && (self.offset.is_some() || self.fraction.is_some());
            let band_alpha = self.background_alpha * if collapsible { fraction } else { mask };
            // Reserve the layer before controls so glass samples the finished band.
            let capture = self
                .progressive_capture
                .zip(self.progressive_texture)
                .filter(|_| {
                    self.progressive && band_alpha > 0.001 && ui.ctx().screen_rect().is_positive()
                })
                .map(|(capture, texture)| (ui.painter().add(Shape::Noop), capture, texture));
            let background = ui.painter().add(Shape::Noop);
            let mut buttons = self.buttons;
            if self.progressive
                && self.backdrop.is_none()
                && let Some(texture) = self.progressive_texture
            {
                buttons.surface = buttons.surface.backdrop_texture(texture);
            }
            buttons.alpha *= material;
            let density = ui.pixels_per_point();
            let px = |points: f32| (points * density).round() / density;
            let padding = px(Self::HORIZONTAL_PADDING).min(width / 6.);
            let row = Rect::from_min_size(start + vec2(0., self.top), vec2(width, px(ROW)));
            // Measure in logical start/end coordinates, then place each slot
            // relative to the header (which may be inset from the viewport).
            let place = |bounds: Rect| {
                if rtl {
                    bounds.translate(vec2(2. * (row.center().x - bounds.center().x), 0.))
                } else {
                    bounds
                }
            };
            let mut controls = row.shrink2(vec2(padding, 0.));
            let mut leading = controls;
            leading.max.x = row.center().x;
            let nav = buttons.slot(
                ui,
                place(leading),
                false,
                self.alternate,
                self.alternate_nav.take(),
                navigation,
            );
            controls.min.x += nav;
            let end = buttons.slot(
                ui,
                place(controls),
                true,
                self.alternate,
                self.alternate_actions.take(),
                actions,
            );
            // TopAppBarLayout measures the padding on the slot's Box even
            // when its content is empty. The title gap is additional.
            let gap = px(GAP);
            let inset = |w: f32| padding + px(w) + gap;
            let leading = inset(nav);
            let mut bounds = rect;
            bounds.min.x += leading;
            bounds.max.x -= inset(end);
            let limit = alignment::obstruction_limit(self.obstruction, leading, gap, density);
            // A wrapped compact subtitle may extend the initial rectangle.
            // The bottom slot and the enclosing Ui must share a grid edge.
            let rect = self
                .titles(ui, rect, place(bounds), limit, large, fraction)
                .round_ui();
            let height = rect.height();
            let mut bottom_ui = ui.new_child(UiBuilder::new().id_salt("bottom").max_rect(
                Rect::from_min_max(
                    rect.left_bottom(),
                    pos2(rect.right(), rect.bottom().max(ui.max_rect().bottom())),
                ),
            ));
            bottom(&mut bottom_ui);
            let extra = bottom_ui.min_size().y;
            let total = Rect::from_min_size(start, vec2(width, height + extra)).round_ui();
            ui.expand_to_include_rect(total);
            if band_alpha > 0.001 {
                let covered = if collapsible {
                    (height - expansion * (1. - fraction)).max(ROW)
                } else {
                    height
                } + extra;
                let band = self.band_rect(ui, total, covered);
                if !ui.is_rect_visible(band) {
                    return;
                }
                if let Some((index, capture, texture)) = capture {
                    let start = (extra / band.height()).clamp(0., 0.95);
                    let mut callback = capture(ui, texture, start);
                    callback.rect = band;
                    ui.painter().set(index, Shape::Callback(callback));
                }
                let shape = self.band(ui, total, covered, extra, band_alpha);
                ui.painter().set(background, shape);
            }
        });
        let response = result.response;
        response
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, response.enabled(), self.title));
        response
    }
}

fn unit(x: f32) -> f32 {
    if x.is_nan() { 0. } else { x.clamp(0., 1.) }
}

/// A row of header controls. Ordinary egui widgets can be added via the inner
/// UI. [Self::icon_button] also inherits the header's floating material and motion.
pub struct GlassTopAppBarSlot {
    ui: Ui,
    buttons: Buttons,
    progress: f32,
}

impl Deref for GlassTopAppBarSlot {
    type Target = Ui;
    fn deref(&self) -> &Ui {
        &self.ui
    }
}

impl DerefMut for GlassTopAppBarSlot {
    fn deref_mut(&mut self) -> &mut Ui {
        &mut self.ui
    }
}

impl Buttons {
    fn slot(
        self,
        ui: &mut Ui,
        rect: Rect,
        end: bool,
        alternate: bool,
        replacement: Option<Alternate<'_>>,
        regular: impl FnOnce(&mut GlassTopAppBarSlot),
    ) -> f32 {
        let key = ui.id().with(("controls", end));
        let replaced = alternate && replacement.is_some();
        let swap = paint::spring(ui, key, replaced, 0.3);
        let layout = if end != ui.layout().prefer_right_to_left() {
            Layout::right_to_left(Align::Center)
        } else {
            Layout::left_to_right(Align::Center)
        };
        let mut row = |alt: bool| {
            let id = key.with(alt);
            let visible = alt == replaced;
            let progress = if alt { swap } else { 1. - swap };
            let guard = remember_visibility_press_guard(ui, id, visible);
            if progress <= 0. {
                ui.skip_ahead_auto_ids(1);
                return None;
            }
            let mut child =
                ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect).layout(layout));
            if !guard.allows_press() {
                child.disable();
            }
            child.set_opacity(ui.opacity() * progress);
            child.spacing_mut().item_spacing.x = 8.;
            Some(GlassTopAppBarSlot {
                ui: child,
                buttons: self,
                progress,
            })
        };
        let mut normal = row(false);
        let mut other = row(true);
        // The outgoing slot keeps its edge anchor, contributes no measured
        // width, cannot take focus, and is painted behind the incoming controls.
        if replaced {
            if let Some(slot) = normal.as_mut() {
                regular(slot);
            }
            if let (Some(slot), Some(draw)) = (other.as_mut(), replacement) {
                draw(slot);
            }
        } else {
            if let (Some(slot), Some(draw)) = (other.as_mut(), replacement) {
                draw(slot);
            }
            if let Some(slot) = normal.as_mut() {
                regular(slot);
            }
        }
        let active = if replaced { other } else { normal };
        active.map_or(0., |slot| slot.min_size().x.min(rect.width()))
    }
}

impl GlassTopAppBarSlot {
    pub fn icon_button<'a>(&mut self, icon: impl Into<GlassIcon<'a>>, label: &str) -> Response {
        let buttons = self.buttons;
        let side = buttons.size.min(self.ui.available_width()).max(0.);
        let (rect, response) = self
            .ui
            .allocate_exact_size(Vec2::splat(side), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, response.enabled(), label));
        if !response.enabled() {
            response.surrender_focus();
        }
        if side < 2. || !self.ui.is_rect_visible(rect) {
            return response;
        }
        let p = Palette::of(&self.ui);
        let scale = 0.6 + 0.4 * self.progress;
        let face = Rect::from_center_size(rect.center(), rect.size() * scale);
        let pressed = GlassPress::new().progress(&self.ui, &response);
        let filter = buttons.filter.filter(|_| self.progress < 1.);
        let layer = filter.map(|_| self.ui.painter().add(Shape::Noop));
        let opacity = self.ui.opacity();
        if filter.is_some() {
            self.ui.set_opacity(1.);
        }
        buttons
            .surface
            .fill(buttons.fill.unwrap_or(p.surface_container_high))
            .surface_alpha(buttons.alpha)
            .paint(&self.ui, face);
        if pressed > 0. {
            let tint = if p.dark {
                Color32::from_white_alpha(36)
            } else {
                Color32::from_black_alpha(26)
            };
            crate::geometry::fill_squircle(
                self.ui.painter(),
                face,
                face.width() / 2.,
                tint.gamma_multiply(pressed),
            );
        }
        let size = buttons.icon_size.min(side) * scale;
        let ink = p.on_surface.gamma_multiply(1. - 0.4 * pressed);
        let painter = self.ui.painter_at(face);
        let area = Rect::from_center_size(face.center(), Vec2::splat(size));
        match icon.into() {
            GlassIcon::Symbol(symbol) => symbol.paint(&painter, area, ink),
            GlassIcon::Glyph(text) => {
                painter.text(
                    face.center(),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(size),
                    ink,
                );
            }
        }
        if response.has_focus() && response.enabled() {
            self.ui.painter().circle_stroke(
                face.center(),
                face.width() / 2. + 2.,
                Stroke::new(1.5_f32, p.primary),
            );
        }
        if let (Some(filter), Some(layer)) = (filter, layer) {
            self.ui.set_opacity(opacity / self.progress);
            filter(&self.ui, layer, face, self.progress);
            self.ui.set_opacity(opacity);
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}
