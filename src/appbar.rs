// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Native egui adaptation of Miuix basic/TopAppBar.kt.

mod scroll;
pub use scroll::{TopAppBarScroll, TopAppBarState};

use crate::{
    glass_top_app_bar::alignment,
    typography::{FontWeight, TextStyle, TextStyles, platform_dp},
};
use egui::emath::GuiRounding;
use egui::{
    Align, Color32, Galley, Layout, Rect, Response, Sense, Ui, UiBuilder, WidgetInfo, WidgetType,
    pos2, vec2,
};
use std::sync::{Arc, Weak};

const ROW: f32 = 52.0;
const TITLE_PADDING: f32 = 26.0;
const ICON_PADDING: f32 = 16.0;
const CONTROL_GAP: f32 = 12.0;

#[derive(Clone, Copy)]
struct Padding {
    title: f32,
    gap: f32,
    start: f32,
    end: f32,
}

impl Padding {
    // Compose measures each control's outer padding with its content.
    // Only a completely empty, unpadded slot uses the full title inset.
    fn inset(self, width: f32) -> f32 {
        if width > 0. {
            width + self.gap
        } else {
            self.title
        }
    }
}

// TopAppBar.kt uses independent animateColorAsState tweens for each role.
// The first frame clock sample after a change establishes play time zero.
#[derive(Clone, Copy)]
struct TitleTint {
    from: Color32,
    to: Color32,
    frame: u64,
    start: Option<f64>,
}

impl TitleTint {
    fn still(color: Color32, frame: u64) -> Self {
        Self {
            from: color,
            to: color,
            frame,
            start: None,
        }
    }

    fn sample(&mut self, target: Color32, frame: u64, now: f64, animate: bool) -> Color32 {
        if !animate || frame.wrapping_sub(self.frame) > 1 {
            *self = Self::still(target, frame);
        }
        let value = if self.from == self.to {
            self.to
        } else if self.frame == frame && self.start.is_none() {
            self.from
        } else {
            let elapsed = now - *self.start.get_or_insert(now);
            let t = (elapsed / 0.05).clamp(0., 1.) as f32;
            if t >= 1. {
                self.from = self.to;
                self.to
            } else {
                crate::nav::mix_oklab(self.from, self.to, crate::fast_out_slow_in(t))
            }
        };
        if self.to != target {
            self.from = value;
            self.to = target;
            self.start = None;
        }
        self.frame = frame;
        value
    }
}

/// A large, collapsible page title with optional navigation and action controls.
#[must_use = "Call .show(ui, navigation, actions) to display the bar"]
pub struct TopAppBar<'a> {
    title: &'a str,
    large_title: &'a str,
    subtitle: &'a str,
    fraction: f32,
    expandable: bool,
    obstruction: Option<f32>,
    small: bool,
    backdrop: Option<egui::TextureId>,
    title_padding: f32,
    navigation_padding: Option<f32>,
    action_padding: Option<f32>,
    color: Option<Color32>,
    title_color: Option<Color32>,
    large_title_color: Option<Color32>,
    subtitle_color: Option<Color32>,
}

impl<'a> TopAppBar<'a> {
    /// Creates a fully expanded bar.
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            large_title: title,
            subtitle: "",
            fraction: 0.0,
            expandable: true,
            obstruction: None,
            small: false,
            backdrop: None,
            title_padding: TITLE_PADDING,
            navigation_padding: None,
            action_padding: None,
            color: None,
            title_color: None,
            large_title_color: None,
            subtitle_color: None,
        }
    }

    /// Overrides the expanded title only.
    pub fn large_title(mut self, title: &'a str) -> Self {
        self.large_title = title;
        self
    }

    /// Adds a secondary line below both titles.
    pub fn subtitle(mut self, subtitle: &'a str) -> Self {
        self.subtitle = subtitle;
        self
    }

    /// Set the exact fill, including its alpha over a host backdrop.
    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    /// Override the compact title independently of the expanded title.
    pub fn title_color(mut self, color: Color32) -> Self {
        self.title_color = Some(color);
        self
    }

    /// Override the expanded title independently of the compact title.
    pub fn large_title_color(mut self, color: Color32) -> Self {
        self.large_title_color = Some(color);
        self
    }

    /// Override the summary text in both title groups.
    pub fn subtitle_color(mut self, color: Color32) -> Self {
        self.subtitle_color = Some(color);
        self
    }

    /// Horizontal inset of the large title and compact title at empty,
    /// unpadded edges. The gap next to a control is capped at 12 points.
    pub fn title_padding(mut self, points: f32) -> Self {
        if points.is_finite() {
            self.title_padding = points.max(0.);
        }
        self
    }

    /// Outer spacing at the logical start of the navigation slot.
    pub fn navigation_icon_padding(mut self, points: f32) -> Self {
        self.navigation_padding = points.is_finite().then_some(points.max(0.));
        self
    }

    /// Outer spacing at the logical end of the actions slot.
    pub fn action_icon_padding(mut self, points: f32) -> Self {
        self.action_padding = points.is_finite().then_some(points.max(0.));
        self
    }

    /// Sets the scroll progress from expanded (0) to collapsed (1).
    pub fn collapsed_fraction(mut self, fraction: f32) -> Self {
        self.fraction = if fraction.is_nan() {
            0.0
        } else {
            fraction.clamp(0.0, 1.0)
        };
        self
    }

    /// Share title travel and settling with a glass bar or a nested scroll host.
    pub fn scroll_state(self, state: &TopAppBarState) -> Self {
        self.collapsed_fraction(state.collapsed_fraction())
    }

    /// Height of the expanded title group, in points. A pinned bar has no travel.
    pub fn title_travel(&self, ui: &Ui) -> f32 {
        let width = ui.available_width().max(0.);
        self.large(ui, width - 2. * self.padding(ui, width).title)
            .as_ref()
            .map_or(0., Titles::height)
    }

    /// Keep the compact title visible with the regular bar's row and bottom
    /// padding when disabled. [Self::small] uses the shorter pinned layout.
    pub fn expandable(mut self, enabled: bool) -> Self {
        self.expandable = enabled;
        self
    }

    /// Distance from the bar's logical start to a cutout or window control.
    /// The compact title and subtitle share the remaining space before it.
    pub fn center_obstruction_start(mut self, points: f32) -> Self {
        self.obstruction = points.is_finite().then_some(points.max(0.));
        self
    }

    /// Use a host-supplied screen-space blur with the example's 80% surface tint.
    pub fn backdrop_texture(mut self, texture: egui::TextureId) -> Self {
        self.backdrop = Some(texture);
        self
    }

    /// Uses the pinned SmallTopAppBar layout, ignoring scroll progress.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Full unscrolled height at the available width, excluding host insets
    /// and bottom content. Assumes empty control slots for the compact subtitle.
    pub fn expanded_height(&self, ui: &Ui) -> f32 {
        let width = ui.available_width().max(0.);
        let padding = self.padding(ui, width);
        let large = self.large(ui, width - 2. * padding.title);
        let leading = padding.inset(padding.start);
        let limit = alignment::obstruction_limit(
            self.obstruction,
            leading,
            padding.gap,
            ui.pixels_per_point(),
        );
        let compact = self.compact(
            ui,
            (width - leading - padding.inset(padding.end)).min(limit),
        );
        self.measured_height(
            ui,
            large.as_ref().map_or(0., Titles::height),
            compact.as_ref(),
        )
    }

    fn large(&self, ui: &Ui, available: f32) -> Option<Titles> {
        if self.small || !self.expandable {
            return None;
        }
        (available > 0.).then(|| {
            Titles::colored(
                ui,
                self.large_title,
                self.subtitle,
                available,
                true,
                self.large_title_color,
                self.subtitle_color,
            )
        })
    }

    fn compact(&self, ui: &Ui, width: f32) -> Option<Titles> {
        (width > 0.).then(|| {
            Titles::colored(
                ui,
                self.title,
                self.subtitle,
                width,
                false,
                self.title_color,
                self.subtitle_color,
            )
        })
    }

    fn row(&self) -> f32 {
        if self.small { 50. } else { ROW }
    }

    fn padding(&self, ui: &Ui, width: f32) -> Padding {
        let edge = |custom: Option<f32>| match custom {
            Some(points) => platform_dp(ui, points).min(width * 0.5),
            None => platform_dp(ui, ICON_PADDING).min(width / 6.),
        };
        Padding {
            title: platform_dp(ui, self.title_padding),
            gap: platform_dp(ui, self.title_padding.min(CONTROL_GAP)),
            start: edge(self.navigation_padding),
            end: edge(self.action_padding),
        }
    }

    fn measured_height(&self, ui: &Ui, expansion: f32, compact: Option<&Titles>) -> f32 {
        let lower = compact.map_or(0., |g| g.compact_top(ui, self.row()) + g.height());
        let row = platform_dp(ui, ROW);
        let padding = platform_dp(ui, if self.subtitle.is_empty() { 4. } else { 8. });
        let height = if self.small {
            row.max(
                lower
                    + if self.subtitle.is_empty() {
                        0.
                    } else {
                        padding
                    },
            )
        } else {
            (row + expansion).max(lower) + padding
        };
        // scope_builder records the child min_rect directly. Snap only the
        // final height, after the physical row and title offsets are resolved.
        height.round_ui()
    }

    /// Each slot runs once. Actions are added from the trailing edge inward.
    /// Pass `|_| {}` for an empty slot.
    pub fn show(
        self,
        ui: &mut Ui,
        navigation: impl FnOnce(&mut Ui),
        actions: impl FnOnce(&mut Ui),
    ) -> Response {
        self.show_impl(ui, navigation, actions, None::<fn(&mut Ui)>)
    }

    /// Measure a bottom slot once, directly below the visible title. The slot
    /// stays pinned when the large title collapses and shares the bar's fill.
    pub fn show_with_bottom(
        self,
        ui: &mut Ui,
        navigation: impl FnOnce(&mut Ui),
        actions: impl FnOnce(&mut Ui),
        bottom: impl FnOnce(&mut Ui),
    ) -> Response {
        self.show_impl(ui, navigation, actions, Some(bottom))
    }

    fn show_impl(
        mut self,
        ui: &mut Ui,
        navigation: impl FnOnce(&mut Ui),
        actions: impl FnOnce(&mut Ui),
        bottom: Option<impl FnOnce(&mut Ui)>,
    ) -> Response {
        // Register the tap consumer before its children so controls retain
        // their own hit targets and uncovered header space blocks the list.
        let rtl = ui.layout().prefer_right_to_left();
        let label = if self.small {
            BarLabel(Some((self.title, "")))
        } else {
            BarLabel::new(
                self.title,
                self.expandable.then_some(self.large_title),
                self.subtitle,
                self.fraction,
                ui.opacity(),
            )
        };
        let builder = UiBuilder::new()
            .id_salt(("top_app_bar", ui.next_auto_id()))
            // Trailing controls pack inward, opposite the reading direction.
            .ui_stack_info(crate::menus::direction_info(rtl))
            .layout(Layout::top_down(if rtl { Align::Max } else { Align::Min }))
            .sense(label.sense(ui));
        let response = ui
            .scope_builder(builder, |ui| {
                let surface = self.resolve_colors(ui);
                self.contents(ui, navigation, actions, bottom, surface);
            })
            .response;
        label.describe(&response);
        response
    }

    fn resolve_colors(&mut self, ui: &Ui) -> Color32 {
        let colors = crate::Colors::of(ui);
        let targets = [
            self.title_color.unwrap_or(colors.on_surface),
            self.large_title_color.unwrap_or(colors.on_surface),
            self.subtitle_color
                .unwrap_or(colors.on_surface_variant_summary),
        ];
        let [title, large, subtitle] = title_colors(
            ui,
            ui.id(),
            targets,
            self.expandable && !self.small,
            !self.subtitle.is_empty(),
        );
        self.title_color = Some(title);
        self.large_title_color = Some(large);
        self.subtitle_color = Some(subtitle);
        self.color.unwrap_or_else(|| {
            if self.backdrop.is_some() {
                colors.surface.gamma_multiply(0.8)
            } else {
                colors.surface
            }
        })
    }

    fn contents(
        &self,
        ui: &mut Ui,
        navigation: impl FnOnce(&mut Ui),
        actions: impl FnOnce(&mut Ui),
        bottom: Option<impl FnOnce(&mut Ui)>,
        surface: Color32,
    ) {
        let width = ui.available_width().max(0.);
        let padding = self.padding(ui, width);
        let large = if self.fraction < 1. {
            self.large(ui, width - 2. * padding.title)
        } else {
            None
        };
        let expansion = large
            .as_ref()
            .map_or(0., |g| g.visible_height(ui, self.fraction));
        let background = ui.painter().add(egui::Shape::Noop);
        let row = Rect::from_min_size(
            ui.available_rect_before_wrap().min,
            vec2(width, platform_dp(ui, self.row())),
        );
        let rtl = ui.layout().prefer_right_to_left();
        let place = |bounds: Rect| {
            if rtl {
                bounds.translate(vec2(2. * (row.center().x - bounds.center().x), 0.))
            } else {
                bounds
            }
        };
        let mut slots = row;
        slots.min.x += padding.start;
        slots.max.x -= padding.end;
        let mut leading = slots;
        leading.max.x = row.center().x;
        let nav = controls(ui, place(leading), rtl, navigation);
        slots.min.x += nav;
        let end = controls(ui, place(slots), !rtl, actions);

        let leading = padding.inset(padding.start + platform_dp(ui, nav));
        let mut bounds = row;
        bounds.min.x += leading;
        bounds.max.x -= padding.inset(padding.end + platform_dp(ui, end));
        let bounds = place(bounds);
        let limit = alignment::obstruction_limit(
            self.obstruction,
            leading,
            padding.gap,
            ui.pixels_per_point(),
        );
        // SmallTopAppBar applies the limit immediately. TopAppBarLayout
        // keeps the old text while its visibility transition runs.
        let obstruction =
            (!self.small).then(|| alignment::Obstruction::measure(ui, bounds.width(), limit));
        let available = bounds
            .width()
            .min(obstruction.map_or(limit, |state| state.width()));
        let compact = self.compact(ui, available);
        if let Some(state) = obstruction {
            state.remember(
                ui,
                compact.as_ref().map_or(0., Titles::width),
                compact.as_ref().is_some_and(Titles::elided),
            );
        }
        let height = self.measured_height(ui, expansion, compact.as_ref());
        let mut bar = Rect::from_min_size(row.min, vec2(width, height)).round_ui();
        if let Some(bottom) = bottom {
            let mut slot = ui.new_child(UiBuilder::new().id_salt("bottom").max_rect(
                Rect::from_min_max(
                    bar.left_bottom(),
                    pos2(bar.right(), bar.bottom().max(ui.max_rect().bottom())),
                ),
            ));
            bottom(&mut slot);
            bar.max.y = (bar.bottom() + slot.min_size().y).round_ui();
        }
        ui.expand_to_include_rect(bar);
        let fill = if let Some(texture) = self.backdrop {
            let uv = egui::emath::RectTransform::from_to(
                ui.ctx().screen_rect(),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            )
            .transform_rect(bar);
            egui::Shape::Vec(vec![
                egui::Shape::image(texture, bar, uv, Color32::WHITE),
                egui::Shape::rect_filled(bar, 0., surface),
            ])
        } else {
            egui::Shape::rect_filled(bar, 0., surface)
        };
        ui.painter().set(background, fill);

        let alpha = if self.small {
            1.
        } else {
            alignment::compact(
                ui,
                ui.id().with("compact"),
                !self.expandable || self.fraction * 3. >= 1.,
            )
        };
        let paint = |group: Titles, bounds: Rect, top: f32, align: f32, alpha: f32| {
            let mut painter = ui.painter_at(bar);
            painter.multiply_opacity(alpha);
            group.lines(ui, bar, bounds, top, align, |line, top| {
                line.paint(ui, &painter, top)
            });
        };
        // Layout continues resolving alignment even when a cutout leaves
        // no room for the title. Restoring the width then animates from start.
        let centered = self.obstruction.is_none()
            && compact
                .as_ref()
                .is_some_and(|group| group.can_center(ui, bar, bounds));
        let align = alignment::position(
            ui,
            ui.id().with(("center", self.small)),
            centered,
            self.small,
        );
        let visibility = obstruction.map_or(1., |state| state.alpha());
        if let Some(group) = compact.filter(|_| alpha > 0. && visibility > 0.001) {
            // graphicsLayer.translationY is specified in physical pixels.
            let top = bar.top()
                + group.compact_top(ui, self.row())
                + 20. * (1. - alpha) / ui.pixels_per_point();
            paint(group, bounds, top, align, alpha * visibility);
        }
        let large_alpha = 1. - 3. * self.fraction;
        if let Some(group) = large.filter(|_| large_alpha > 0.) {
            let top = bar.top() + group.expanded_top(ui, self.fraction);
            paint(
                group,
                bar.shrink2(vec2(padding.title, 0.)),
                top,
                0.,
                large_alpha,
            );
        }
    }
}

// Keep one screen-reader stop across the title transition. Switching at the
// large title's fade boundary avoids reading both layers during a reversal.
pub(crate) struct BarLabel<'a>(Option<(&'a str, &'a str)>);

impl<'a> BarLabel<'a> {
    pub(crate) fn new(
        compact: &'a str,
        large: Option<&'a str>,
        subtitle: &'a str,
        fraction: f32,
        opacity: f32,
    ) -> Self {
        let title = large.filter(|_| fraction * 3. < 1.).unwrap_or(compact);
        let visible = opacity > 0. && (!title.is_empty() || !subtitle.is_empty());
        Self(visible.then_some((title, subtitle)))
    }

    pub(crate) fn sense(&self, ui: &Ui) -> Sense {
        // Even a hidden title must keep the bar's pointer barrier behind its controls.
        if self.0.is_some() && ui.memory(|m| m.options.screen_reader) {
            Sense::click()
        } else {
            Sense::click() - Sense::focusable_noninteractive()
        }
    }

    pub(crate) fn describe(&self, response: &Response) {
        if let Some((title, subtitle)) = self.0 {
            response.widget_info(|| WidgetInfo {
                enabled: response.enabled(),
                label: Some(match (title, subtitle) {
                    ("", text) | (text, "") => text.to_owned(),
                    _ => format!("{title}, {subtitle}"),
                }),
                ..WidgetInfo::new(WidgetType::Label)
            });
        }
    }
}

fn controls(ui: &mut Ui, rect: Rect, rtl: bool, add: impl FnOnce(&mut Ui)) -> f32 {
    let layout = if rtl {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let mut slot = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    slot.shrink_clip_rect(rect);
    slot.spacing_mut().item_spacing.x = 0.;
    add(&mut slot);
    slot.min_size().x.min(rect.width())
}

// Ordinary and transparent headers both delegate their three text roles to
// TopAppBarLayout. Keep the same animation clock for both implementations.
pub(crate) fn title_colors(
    ui: &Ui,
    id: egui::Id,
    targets: [Color32; 3],
    large: bool,
    subtitle: bool,
) -> [Color32; 3] {
    let frame = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    let animate = ui.style().animation_time > 0.;
    let enabled = [animate, animate && large, animate && subtitle];
    let key = id.with("title-colors");
    let (values, active) = ui.data_mut(|data| {
        let state =
            data.get_temp_mut_or_insert_with(key, || targets.map(|c| TitleTint::still(c, frame)));
        let values = std::array::from_fn(|i| state[i].sample(targets[i], frame, now, enabled[i]));
        (values, state.iter().any(|tint| tint.from != tint.to))
    });
    if active {
        ui.ctx().request_repaint();
    }
    values
}

/// Both variants share TopAppBarLayout's independent title and subtitle metrics.
#[derive(Clone)]
pub(crate) struct Titles {
    title: TitleLine,
    subtitle: Option<TitleLine>,
    pub(crate) pixel_snap: bool,
}

#[derive(Clone)]
pub(crate) struct TitleLine {
    galley: Arc<Galley>,
    style: TextStyle,
    width: f32,
    height: f32,
    overflow: bool,
}

// Reuse the shaped title and the host's measured advances while the header
// moves. A scroll offset changes placement, never the text constraints.
// Drop entries after a pass without use. Replacing egui's font atlas also
// invalidates the retained glyph UVs, even when family names are unchanged.
#[derive(Default)]
struct TitleCache {
    atlas: Weak<egui::epaint::mutex::Mutex<egui::epaint::TextureAtlas>>,
    entries: egui::IdMap<(Titles, bool)>,
}

impl egui::cache::CacheTrait for TitleCache {
    fn update(&mut self) {
        self.entries.retain(|_, (_, used)| std::mem::take(used));
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn can_center(bar: i32, width: i32, start: i32, end: i32) -> bool {
    let left = (bar - width) / 2;
    left >= start && left + width <= end
}

fn expanded_title_top(height: f32, fraction: f32, scale: Option<f32>) -> f32 {
    let offset = -height * fraction;
    let Some(scale) = scale else {
        return ROW + offset;
    };
    // TopAppBar.kt rounds the signed scroll offset separately from the row.
    // Ties go towards positive infinity, even when the galley lost a fraction
    // of a pixel to egui's layout grid.
    ((ROW * scale).round() + (offset * scale + 0.5).floor()) / scale
}

impl Titles {
    pub(crate) fn layout(ui: &Ui, title: &str, subtitle: &str, width: f32, large: bool) -> Self {
        Self::colored(ui, title, subtitle, width, large, None, None)
    }

    pub(crate) fn colored(
        ui: &Ui,
        title: &str,
        subtitle: &str,
        width: f32,
        large: bool,
        title_color: Option<Color32>,
        subtitle_color: Option<Color32>,
    ) -> Self {
        let styles = TextStyles::of(ui);
        let (title_color, subtitle_color) = match (title_color, subtitle_color) {
            (Some(title), Some(subtitle)) => (title, subtitle),
            _ => {
                let colors = crate::Colors::of(ui);
                (
                    title_color.unwrap_or(colors.on_surface),
                    subtitle_color.unwrap_or(colors.on_surface_variant_summary),
                )
            }
        };
        let pixel_snap = crate::typography::uses_platform_metrics(ui);
        let scale = ui.pixels_per_point();
        let rtl = ui.layout().prefer_right_to_left();
        // TopAppBar.kt takes just the title sizes from the theme and applies
        // explicit weights. Both subtitles take the entire body2 style.
        let style = if large {
            TextStyle::new(styles.title1.font_size)
        } else {
            TextStyle::new(styles.title3.font_size).medium()
        };
        let key = egui::Id::new((
            title,
            large,
            width.to_bits(),
            scale.to_bits(),
            pixel_snap,
            rtl,
            style.font_size.to_bits(),
            title_color,
            (!subtitle.is_empty()).then_some((
                subtitle,
                subtitle_color,
                styles.body2.font_size.to_bits(),
                styles.body2.font_weight,
                styles.body2.line_height_em.map(f32::to_bits),
            )),
        ));
        let atlas = ui.fonts(|fonts| fonts.texture_atlas());
        let hit = ui.memory_mut(|memory| {
            let cache = memory.caches.cache::<TitleCache>();
            if !std::ptr::eq(cache.atlas.as_ptr(), Arc::as_ptr(&atlas)) {
                cache.entries.clear();
                cache.atlas = Arc::downgrade(&atlas);
            }
            let (group, used) = cache.entries.get_mut(&key)?;
            *used = true;
            Some(group.clone())
        });
        if let Some(group) = hit {
            return group;
        }
        let measure_width = pixel_snap && (!large || rtl);
        let line = |text: &str, style: TextStyle, color, wrap| {
            let mut galley = crate::typography::app_bar_line(ui, text, style, color, width, wrap);
            let mut measured = if measure_width && !galley.elided && galley.rows.len() == 1 {
                style.single_line_width(ui, text)
            } else {
                None
            };
            // The complete title can pass egui's half-point tolerance even
            // when it exceeds the available physical pixels. In that case
            // we need both the marker and the overflow flag for alignment.
            if !wrap
                && !galley.elided
                && measured.map_or_else(
                    || {
                        // Without a shaped width, egui can still leave one
                        // oversized glyph on the first and only row.
                        galley.size().x > width
                            && matches!(galley.rows.as_slice(), [row] if row.glyphs.len() == 1)
                    },
                    |w| (w * scale).round() > (width * scale).round(),
                )
                && let Some(truncated) = crate::typography::fit_title_ellipsis(ui, &galley, width)
            {
                galley = truncated;
                measured = None;
            }
            // The two Text placeables have independent integer heights. Restore
            // them before interpolation so egui's logical grid cannot move the
            // collapse boundary or the subtitle by one physical pixel.
            let height = galley.size().y;
            TitleLine {
                overflow: galley.size().x > width,
                width: measured.unwrap_or_else(|| galley.size().x).min(width),
                height: if pixel_snap {
                    (height * scale).round() / scale
                } else {
                    height
                },
                style,
                galley,
            }
        };
        let group = Self {
            title: line(title, style, title_color, large),
            pixel_snap,
            subtitle: (!subtitle.is_empty())
                .then(|| line(subtitle, styles.body2, subtitle_color, true)),
        };
        ui.memory_mut(|memory| {
            memory
                .caches
                .cache::<TitleCache>()
                .entries
                .insert(key, (group.clone(), true));
        });
        group
    }

    pub(crate) fn elided(&self) -> bool {
        self.title.galley.elided
    }

    pub(crate) fn width(&self) -> f32 {
        self.title
            .width
            .max(self.subtitle.as_ref().map_or(0., |s| s.width))
    }

    pub(crate) fn height(&self) -> f32 {
        self.title.height + self.subtitle.as_ref().map_or(0., |s| s.height)
    }

    pub(crate) fn visible_height(&self, ui: &Ui, fraction: f32) -> f32 {
        let height = self.height();
        if self.pixel_snap {
            // Compose interpolates an integer expansion. Subtract the travel
            // in physical pixels before converting the result back to points.
            let scale = ui.pixels_per_point();
            ((height * scale).round() - height * fraction * scale).round() / scale
        } else {
            height * (1. - fraction)
        }
    }

    pub(crate) fn can_center(&self, ui: &Ui, bar: Rect, bounds: Rect) -> bool {
        let scale = ui.pixels_per_point();
        let px = |n: f32| (n * scale).round() as i32;
        can_center(
            px(bar.width()),
            px(self.width()),
            px(bounds.left() - bar.left()),
            px(bounds.right() - bar.left()),
        )
    }

    pub(crate) fn compact_top(&self, ui: &Ui, row: f32) -> f32 {
        let scale = ui.pixels_per_point();
        let half = |n: f32| (n * scale).round() as i32 / 2;
        (half(row) - half(self.height())) as f32 / scale
    }

    pub(crate) fn expanded_top(&self, ui: &Ui, fraction: f32) -> f32 {
        let scale = self.pixel_snap.then(|| ui.pixels_per_point());
        expanded_title_top(self.height(), fraction, scale)
    }

    pub(crate) fn lines(
        self,
        ui: &Ui,
        bar: Rect,
        bounds: Rect,
        mut y: f32,
        alignment: f32,
        mut draw: impl FnMut(TitleLine, egui::Pos2),
    ) {
        let scale = ui.pixels_per_point();
        let px = |n: f32| (n * scale).round() as i32;
        let group = px(self.width());
        let center = (px(bar.width()) - group) / 2;
        for line in std::iter::once(self.title).chain(self.subtitle) {
            let rtl = ui.layout().prefer_right_to_left();
            let edge = if rtl { bounds.right() } else { bounds.left() };
            let offset = if rtl { line.width } else { 0. };
            let start = px(edge - bar.left()) as f32;
            // Compose places the group, then centers each line within it.
            let stop = center + (group - px(line.width)) / 2 + px(offset);
            let x = if self.pixel_snap {
                bar.left() + egui::lerp(start..=stop as f32, alignment).round() / scale - offset
            } else {
                // Preserve the exact center of a fractional fallback galley.
                egui::lerp(edge - offset..=bar.center().x - line.width * 0.5, alignment)
            };
            let top = pos2(x, y);
            y += line.height;
            draw(line, top);
        }
    }
}

impl TitleLine {
    pub(crate) fn paint(&self, ui: &Ui, painter: &egui::Painter, top: egui::Pos2) {
        crate::typography::MeshLabels::paint_title(painter, &self.galley, || {
            self.paint_line(ui, painter, top)
        });
    }

    fn paint_line(&self, ui: &Ui, painter: &egui::Painter, top: egui::Pos2) {
        let line = &self.galley;
        // BasicText clips overflow to its own measured width inside the
        // bar viewport. egui keeps at least one glyph (or the ellipsis)
        // even when that glyph alone exceeds the space between controls.
        let clipped;
        let painter = if self.overflow {
            clipped = painter.with_clip_rect(Rect::from_x_y_ranges(
                top.x..=top.x + self.width,
                painter.clip_rect().y_range(),
            ));
            &clipped
        } else {
            painter
        };
        let origin = top
            + vec2(
                -line.rect.left(),
                crate::typography::app_bar_baseline(ui, line, self.style),
            );
        if self.style.font_weight == FontWeight::Medium
            && crate::typography::uses_platform_metrics(ui)
            && let Some(section) = line.job.sections.first()
            && section.format.font_id.family == FontWeight::Medium.family()
            && let Some(row) = line.rows.first()
            && let Some(first) = row.glyphs.first()
            && crate::typography::mask::platform_title(
                painter,
                line,
                pos2(top.x, origin.y + row.pos.y + first.pos.y),
                section.format.color,
            )
        {
            return;
        }
        if !crate::typography::mask::heading(painter, line, top) {
            painter.galley(origin, line.clone(), Color32::WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_insets_and_colors_follow_the_logical_edges_and_title_role() {
        for rtl in [false, true] {
            for variant in 0..3 {
                let ctx = egui::Context::default();
                ctx.style_mut(|s| s.animation_time = 0.);
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360., 300.))),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.with_layout(
                                Layout::top_down(if rtl { Align::Max } else { Align::Min }),
                                |ui| {
                                    let bar = TopAppBar::new("Short")
                                        .large_title("Full")
                                        .subtitle("Hint")
                                        .color(Color32::YELLOW)
                                        .title_color(Color32::RED)
                                        .large_title_color(Color32::BLUE)
                                        .subtitle_color(Color32::GREEN)
                                        .title_padding(8.)
                                        .navigation_icon_padding(23.)
                                        .action_icon_padding(7.)
                                        .center_obstruction_start(220.);
                                    let bar = match variant {
                                        0 => bar,
                                        1 => bar.collapsed_fraction(1.),
                                        _ => bar.small(),
                                    };
                                    bar.show(
                                        ui,
                                        |ui| {
                                            let r = ui.allocate_space(vec2(20., 20.)).1;
                                            assert_eq!(
                                                if rtl { 360. - r.right() } else { r.left() },
                                                23.
                                            );
                                        },
                                        |ui| {
                                            let r = ui.allocate_space(vec2(24., 20.)).1;
                                            assert_eq!(
                                                if rtl { r.left() } else { 360. - r.right() },
                                                7.
                                            );
                                        },
                                    );
                                },
                            );
                        });
                });
                assert!(out.shapes.iter().any(
                    |s| matches!(&s.shape, egui::Shape::Rect(rect) if rect.fill == Color32::YELLOW)
                ));
                let mut texts = 0;
                for s in out.shapes {
                    if let egui::Shape::Text(t) = s.shape {
                        let rect = t.galley.rect.translate(t.pos.to_vec2());
                        let inset = if rtl {
                            360. - rect.right()
                        } else {
                            rect.left()
                        };
                        let expected = if variant == 0 { 8. } else { 23. + 20. + 8. };
                        assert!((inset - expected).abs() < 0.1);
                        let color = match t.galley.text() {
                            "Hint" => Color32::GREEN,
                            "Full" if variant == 0 => Color32::BLUE,
                            "Short" if variant != 0 => Color32::RED,
                            name => panic!("unexpected title {name}"),
                        };
                        assert_eq!(t.galley.job.sections[0].format.color, color);
                        texts += 1;
                    }
                }
                assert_eq!(texts, 2);
            }
        }
    }

    #[test]
    fn empty_unpadded_controls_reserve_title_padding_and_clip_wrapped_subtitles() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(220.);
                let bar = TopAppBar::new("Short")
                    .subtitle("A long summary for this title in a narrow window")
                    .small()
                    .title_padding(40.)
                    .navigation_icon_padding(0.)
                    .action_icon_padding(0.);
                let padding = bar.padding(ui, 220.);
                assert_eq!(padding.inset(0.), 40.);
                assert_eq!(padding.inset(20.), 32.);
                let measured = bar.expanded_height(ui);
                let rendered = bar.show(ui, |_| {}, |_| {});
                assert_eq!(measured, rendered.rect.height());
                assert!(measured > ROW);
            });
        });
    }

    #[test]
    fn tint_retargets_from_the_current_color_and_respects_reduced_motion() {
        let mut tint = TitleTint::still(Color32::BLUE, 0);
        assert_eq!(tint.sample(Color32::RED, 1, 1., true), Color32::BLUE);
        assert_eq!(tint.sample(Color32::RED, 2, 1.1, true), Color32::BLUE);
        let midway = tint.sample(Color32::GREEN, 3, 1.125, true);
        assert_ne!(midway, Color32::RED);
        assert_ne!(midway, Color32::BLUE);
        assert_eq!(tint.sample(Color32::GREEN, 3, 1.125, true), midway);
        assert_eq!(tint.sample(Color32::GREEN, 4, 1.14, true), midway);
        assert_eq!(tint.sample(Color32::GREEN, 5, 1.19, true), Color32::GREEN);
        assert_eq!(tint.sample(Color32::WHITE, 6, 1.2, false), Color32::WHITE);
    }

    #[test]
    fn title_measurements_follow_font_atlas_and_drop_after_an_unused_pass() {
        let ctx = egui::Context::default();
        let measure = |width| {
            let mut title = None;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let group = Titles::layout(ui, "Some title", "Sub", width, false);
                    title = Some(group.title.galley);
                });
            });
            title.unwrap()
        };
        let first = measure(320.);
        assert!(Arc::ptr_eq(&first, &measure(320.)));
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            FontWeight::Medium.family(),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        let changed = measure(320.);
        assert!(!Arc::ptr_eq(&first, &changed));
        assert_eq!(
            changed.job.sections[0].format.font_id.family,
            FontWeight::Medium.family()
        );
        assert!(measure(25.).elided);
        let _ = ctx.run(Default::default(), |_| {});
        assert!(ctx.memory_mut(|m| m.caches.cache::<TitleCache>().entries.is_empty()));
    }

    #[test]
    fn expanded_title_rounds_the_signed_offset_independently_of_the_galley_grid() {
        let scale = 1.75_f32;
        let height = (74. / scale).round_ui();
        assert!(height * scale < 74.);
        for (scroll, offset_px) in [(0., 0.), (2., -3.), (5.99, -10.), (6., -10.), (6.01, -11.)] {
            let fraction = scroll / height;
            let top = expanded_title_top(height, fraction, Some(scale));
            assert!((top * scale - (91. + offset_px)).abs() < 1e-4);
            let fallback = expanded_title_top(height, fraction, None);
            assert!((fallback - (ROW - scroll)).abs() < 1e-4);
        }
        // The 71.5 px row and -5.5 px translation round to 72 and -5.
        let top = expanded_title_top(32., 0.125, Some(1.375));
        assert!((top * 1.375 - 67.).abs() < 1e-4);
    }

    #[test]
    fn compact_wrapped_and_subtitle_heights_match_their_rendered_bounds() {
        for density in [1., 1.25, 1.75, 2.] {
            let ctx = egui::Context::default();
            let mut fonts = egui::FontDefinitions::default();
            fonts.families.insert(
                crate::typography::FontWeight::Normal.family(),
                fonts.families[&egui::FontFamily::Proportional].clone(),
            );
            ctx.set_fonts(fonts);
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        ui.set_width(296.);
                        for subtitle in ["", "Version 1"] {
                            for small in [false, true] {
                                let bar = TopAppBar::new("Wrapped title in a narrow window")
                                    .subtitle(subtitle);
                                let bar = if small { bar.small() } else { bar };
                                let measured = bar.expanded_height(ui);
                                let response = bar.show(ui, |_| {}, |_| {});
                                assert_eq!(response.rect, response.rect.round_ui());
                                assert!((response.rect.height() - measured).abs() < 0.02);
                            }
                            let glass = crate::GlassTopAppBar::new("Home")
                                .top_inset(80. / 1.75)
                                .subtitle(subtitle);
                            let expected = glass.expanded_height(ui);
                            let response = glass.show(ui, |_| {}, |_| {});
                            assert_eq!(response.rect, response.rect.round_ui());
                            assert!((response.rect.height() - expected).abs() < 0.02);
                        }
                    });
            });
            assert!(
                !out.shapes.iter().any(
                    |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Unaligned")
                )
            );
        }
    }

    #[test]
    fn center_only_when_both_edges_clear_the_controls() {
        assert!(can_center(320, 104, 68, 212));
        // Integer division places an odd-width group half a pixel to the left.
        assert!(can_center(320, 105, 68, 212));
        assert!(!can_center(320, 106, 68, 212));
        assert!(!can_center(320, 105, 108, 252));
    }

    #[test]
    fn compact_bars_share_the_obstruction_cutoff_and_center_when_unobstructed() {
        for small in [false, true] {
            let ctx = egui::Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let width = 4096.;
            let sample = |edge: Option<f32>| {
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 500.))),
                    ..Default::default()
                };
                let output = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let mut bar = TopAppBar::new("Secondary Page Title").subtitle("Info");
                            bar = if small {
                                bar.small()
                            } else {
                                bar.expandable(false)
                            };
                            if let Some(x) = edge {
                                bar = bar.center_obstruction_start(x);
                            }
                            bar.show(
                                ui,
                                |ui| {
                                    ui.allocate_space(vec2(40., 40.));
                                },
                                |_| {},
                            );
                        });
                });
                output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(t) => {
                            Some((t.galley.rect.translate(t.pos.to_vec2()), t.galley.elided))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let start = ICON_PADDING + 40. + CONTROL_GAP;
            let cutoff = start + CONTROL_GAP + 48.;
            let tight = sample(Some(cutoff));
            assert_eq!(tight.len(), 2);
            assert!(tight[0].1);
            for (rect, _) in tight {
                assert!((rect.left() - start).abs() < 0.1);
                assert!(rect.right() <= cutoff - CONTROL_GAP + 1.);
            }
            assert!(sample(Some(cutoff - 1.)).is_empty());
            let wide = sample(None);
            assert_eq!(wide.len(), 2);
            for (rect, elided) in wide {
                assert!(!elided);
                assert!((rect.center().x - width * 0.5).abs() < 0.1);
            }
        }
    }

    #[test]
    fn regular_pinned_and_small_bars_reserve_bottom_content_once() {
        let _ = egui::Context::default().run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for (bar, expected) in [
                    (TopAppBar::new("Page").small(), 52.),
                    (TopAppBar::new("Page").expandable(false), 56.),
                    (TopAppBar::new("Page").collapsed_fraction(1.), 56.),
                ] {
                    let mut bottom = Rect::NOTHING;
                    let response = bar.show_with_bottom(
                        ui,
                        |_| {},
                        |_| {},
                        |ui| {
                            bottom = ui.allocate_space(vec2(180., 44.)).1;
                        },
                    );
                    assert_eq!(bottom.top() - response.rect.top(), expected);
                    assert_eq!(bottom.bottom(), response.rect.bottom());
                    assert_eq!(response.rect.height(), expected + 44.);
                }
            });
        });
    }

    #[test]
    fn regular_bar_absorbs_taps_without_stealing_a_navigation_click() {
        let ctx = egui::Context::default();
        let draw = |events| {
            let mut clicked = (false, false);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 500.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        clicked.0 = ui
                            .interact(ui.max_rect(), ui.id().with("under"), Sense::click())
                            .clicked();
                        TopAppBar::new("Page").small().show(
                            ui,
                            |ui| {
                                clicked.1 = ui
                                    .allocate_exact_size(vec2(40., 40.), Sense::click())
                                    .1
                                    .clicked();
                            },
                            |_| {},
                        );
                    });
            });
            clicked
        };
        draw(vec![]);
        for (x, nav) in [(200., false), (36., true)] {
            let pos = pos2(x, 25.);
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(vec![egui::Event::PointerMoved(pos), button(true)]);
            assert_eq!(draw(vec![button(false)]), (false, nav));
        }
    }

    #[test]
    fn platform_large_type_and_wrapped_subtitle_share_the_physical_collapse_distance() {
        let scale = 1.75_f32;
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            FontWeight::Normal.family(),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        crate::typography::set_platform_metrics(&ctx, true);
        let mut raw = egui::RawInput::default();
        raw.viewports
            .get_mut(&raw.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let styles = TextStyles {
                    title1: TextStyle::new(46.),
                    title3: TextStyle::new(29.),
                    body2: TextStyle::new(21.).line_height(1.4),
                    ..Default::default()
                };
                styles.scope(ui, |ui| {
                    let large = "Large\nTitle";
                    let subtitle = "Two\nlines";
                    let group = Titles::layout(ui, large, subtitle, 500., true);
                    assert!(group.pixel_snap);
                    for line in [&group.title, group.subtitle.as_ref().unwrap()] {
                        let px = line.height * scale;
                        assert!((px - px.round()).abs() < 0.001);
                    }
                    let scroll = 6.;
                    let expected = (ROW * scale).round()
                        + (group.height() * scale).round()
                        + (-scroll * scale + 0.5).floor()
                        + (8. * scale).round();
                    let plain = TopAppBar::new("Page")
                        .large_title(large)
                        .subtitle(subtitle)
                        .collapsed_fraction(scroll / group.height())
                        .show(ui, |_| {}, |_| {});
                    let glass = crate::GlassTopAppBar::new("Page")
                        .large_title(large)
                        .subtitle(subtitle)
                        .top_inset(0.)
                        .title_blur_radius(0.)
                        .scroll_offset(scroll)
                        .show(ui, |_| {}, |_| {});
                    for rect in [plain.rect, glass.rect] {
                        assert_eq!((rect.height() * scale).round(), expected);
                    }
                });
            });
        });
    }

    #[test]
    fn measures_empty_slots_and_reserves_the_large_titles_height() {
        let _ = egui::Context::default().run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(320.0);
                let mut height = |bar: TopAppBar<'_>| bar.show(ui, |_| {}, |_| {}).rect.height();
                let expanded = height(TopAppBar::new("Settings"));
                let half = height(TopAppBar::new("Settings").collapsed_fraction(0.5));
                let compact = height(TopAppBar::new("Settings").collapsed_fraction(2.0));
                assert!(expanded > half && half > compact);
                assert!((half - (expanded + compact) / 2.0).abs() < 0.1);
                assert_eq!(compact, 56.0);
                assert_eq!(height(TopAppBar::new("Settings").small()), 52.0);
                assert_eq!(
                    height(
                        TopAppBar::new("Settings")
                            .subtitle("Account")
                            .collapsed_fraction(1.0)
                    ),
                    60.0
                );
            });
        });
    }

    #[test]
    fn short_overflow_keeps_a_single_cached_marker_and_the_source_title() {
        for platform in [false, true] {
            let ctx = egui::Context::default();
            if platform {
                let mut defs = egui::FontDefinitions::default();
                defs.families
                    .insert(FontWeight::Normal.family(), vec!["Hack".into()]);
                ctx.set_fonts(defs);
                crate::typography::set_platform_metrics(&ctx, true);
            }
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for align in [Align::Min, Align::Max] {
                        ui.with_layout(Layout::top_down(align), |ui| {
                            for title in ["W", "Б", "WWWW"] {
                                let narrow = Titles::layout(ui, title, "", 1., false);
                                let line = &narrow.title.galley;
                                assert!(narrow.elided() && narrow.title.overflow);
                                assert_eq!(line.text(), title);
                                assert_eq!(line.rows[0].text(), "…");
                                let again = Titles::layout(ui, title, "", 1., false);
                                assert!(Arc::ptr_eq(line, &again.title.galley));
                                assert!(!Titles::layout(ui, title, "", 400., false).elided());
                            }
                        });
                    }
                });
            });
        }
    }

    #[test]
    fn compact_title_elides_when_the_whole_run_exceeds_the_slot_by_one_pixel() {
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        defs.families
            .insert(FontWeight::Normal.family(), vec!["Hack".into()]);
        ctx.set_fonts(defs);
        crate::typography::set_platform_metrics(&ctx, true);
        for scale in [1., 1.25, 2.25] {
            let mut raw = egui::RawInput::default();
            raw.viewports
                .get_mut(&raw.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let style = TextStyle::new(20.).medium();
                    let title = "MMMMMM";
                    let fit = style.single_line_width(ui, title).unwrap();
                    assert!(!Titles::layout(ui, title, "", fit, false).elided());
                    let width = fit - 1. / scale;
                    let group = Titles::layout(ui, title, "", width, false);
                    assert!(group.elided());
                    assert_eq!(group.title.galley.text(), title);
                    assert_eq!(group.title.galley.job.wrap.max_width, width);
                    let visible = group.title.galley.rows[0].text();
                    assert_eq!(visible, "MMMM…");
                    assert!(style.single_line_width(ui, &visible).unwrap() <= width);
                });
            });
        }
    }

    #[test]
    fn oversize_ellipsis_and_subtitle_glyphs_stay_between_both_control_slots() {
        let title = "Wide heading · 标题 · عنوان";
        let subtitle = "W字";
        for rtl in [false, true] {
            for variant in 0..3 {
                let ctx = egui::Context::default();
                ctx.style_mut(|s| s.animation_time = 0.);
                // Exactly one point remains between the back button,
                // two actions and their title gaps in each bar.
                let width = if variant == 2 { 189. } else { 177. };
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 300.))),
                    ..Default::default()
                };
                let (mut back, mut inner) = (Rect::NOTHING, Rect::NOTHING);
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.with_layout(
                                Layout::top_down(if rtl { Align::Max } else { Align::Min }),
                                |ui| {
                                    if variant == 2 {
                                        crate::GlassTopAppBar::new(title)
                                            .subtitle(subtitle)
                                            .expandable(false)
                                            .show(
                                                ui,
                                                |slot| {
                                                    back = slot
                                                        .icon_button(
                                                            crate::Symbol::ChevronBackward,
                                                            "Back",
                                                        )
                                                        .rect
                                                },
                                                |slot| {
                                                    slot.icon_button(crate::Symbol::More, "More");
                                                    inner = slot
                                                        .icon_button(
                                                            crate::Symbol::Search,
                                                            "Search",
                                                        )
                                                        .rect;
                                                },
                                            );
                                    } else {
                                        let bar = TopAppBar::new(title)
                                            .subtitle(subtitle)
                                            .expandable(false);
                                        let bar = if variant == 1 { bar.small() } else { bar };
                                        bar.show(
                                            ui,
                                            |slot| {
                                                back = slot
                                                    .add(crate::IconButton::new("<", "Back"))
                                                    .rect
                                            },
                                            |slot| {
                                                slot.add(crate::IconButton::new("+", "More"));
                                                inner = slot
                                                    .add(crate::IconButton::new("*", "Search"))
                                                    .rect;
                                            },
                                        );
                                    }
                                },
                            );
                        });
                });
                let (left, right) = if rtl { (inner, back) } else { (back, inner) };
                let start = left.right() + CONTROL_GAP;
                let end = right.left() - CONTROL_GAP;
                assert_eq!(end - start, 1.);
                let mut count = 0;
                for item in out.shapes {
                    if let egui::Shape::Text(t) = item.shape
                        && [title, subtitle].contains(&t.galley.text())
                    {
                        assert!(t.galley.size().x > end - start);
                        assert_eq!(t.galley.elided, t.galley.text() == title);
                        assert_eq!(item.clip_rect.left(), start);
                        assert_eq!(item.clip_rect.right(), end);
                        count += 1;
                    }
                }
                assert_eq!(count, 2);
            }
        }
    }

    #[test]
    fn narrow_bar_keeps_both_slots_separate() {
        let _ = egui::Context::default().run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(64.0);
                let mut left = Rect::NOTHING;
                let mut right = Rect::NOTHING;
                let bar = TopAppBar::new("A long title")
                    .subtitle("Subtitle")
                    .small()
                    .show(
                        ui,
                        |ui| left = ui.add(crate::IconButton::new("<", "Back")).rect,
                        |ui| right = ui.add(crate::IconButton::new("+", "Add")).rect,
                    );
                assert!(bar.rect.contains_rect(left) && bar.rect.contains_rect(right));
                assert!(left.right() <= right.left() + 0.01);
            });
        });
    }

    #[test]
    fn title_roles_take_themed_sizes_weights_wrapping_and_summary_color() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        for face in [FontWeight::Normal, FontWeight::Medium, FontWeight::Semibold] {
            fonts.families.insert(
                face.family(),
                fonts.families[&egui::FontFamily::Proportional].clone(),
            );
        }
        ctx.set_fonts(fonts);
        let mut colors = crate::Colors::fixed(false);
        colors.on_surface_variant_summary = Color32::RED;
        colors.apply(&ctx);
        let styles = TextStyles {
            title1: TextStyle::new(34.).bold(),
            title3: TextStyle::new(19.).bold(),
            body2: TextStyle::new(16.).semibold().line_height(1.5),
            ..Default::default()
        };
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                styles.scope(ui, |ui| {
                    for large in [true, false] {
                        let group = Titles::layout(ui, "Long heading", "One\nTwo", 66., large);
                        let title = &group.title.galley;
                        let expected = if large {
                            (34., FontWeight::Normal)
                        } else {
                            (19., FontWeight::Medium)
                        };
                        assert_eq!(
                            title.job.sections[0].format.font_id,
                            egui::FontId::new(expected.0, expected.1.family())
                        );
                        assert_eq!(title.elided, !large);
                        assert_eq!(title.rows.len() > 1, large);
                        let subtitle = &group.subtitle.unwrap().galley;
                        assert_eq!(subtitle.rows.len(), 2);
                        let format = &subtitle.job.sections[0].format;
                        assert_eq!(format.color, Color32::RED);
                        assert_eq!(
                            format.font_id,
                            egui::FontId::new(16., FontWeight::Semibold.family())
                        );
                        assert_eq!(format.line_height, Some(24.));
                    }
                });
            });
        });
    }

    #[test]
    fn compact_title_crosses_the_threshold_on_its_own_clock_at_any_density() {
        for glass in [true, false] {
            for scale in [1., 1.75, 2.] {
                let ctx = egui::Context::default();
                let sample = |frame: u32, fraction| {
                    let mut raw = egui::RawInput {
                        time: Some(frame as f64 / 60.),
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 600.))),
                        ..Default::default()
                    };
                    raw.viewports
                        .get_mut(&raw.viewport_id)
                        .unwrap()
                        .native_pixels_per_point = Some(scale);
                    let output = ctx.run(raw, |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                if glass {
                                    crate::GlassTopAppBar::new("Title")
                                        .large_title("Expanded")
                                        .title_blur_radius(0.)
                                        .top_inset(0.)
                                        .collapsed_fraction(fraction)
                                        .show(ui, |_| {}, |_| {});
                                } else {
                                    TopAppBar::new("Title")
                                        .large_title("Expanded")
                                        .collapsed_fraction(fraction)
                                        .show(ui, |_| {}, |_| {});
                                }
                            });
                    });
                    output.shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == "Title" => {
                            Some((t.pos, t.fallback_color.a() as f32 / 255.))
                        }
                        _ => None,
                    })
                };
                for f in 0..5 {
                    assert!(sample(f, 0.32).is_none());
                }
                assert!(sample(5, 1. / 3.).is_none());
                assert!(sample(6, 1.).is_none());
                let first = sample(7, 1.).unwrap();
                let early = sample(9, 1.).unwrap();
                let middle = sample(16, 1.).unwrap();
                let boundary = sample(22, 1.).unwrap();
                let settled = sample(64, 1.).unwrap();
                assert!(early.0.x < middle.0.x && middle.0.x < settled.0.x);
                // At 60 Hz, 16 frames become 266 ms. The remaining 0.5002 px
                // rounds down if evaluated at the untruncated frame time.
                assert_eq!(((boundary.0.y - settled.0.y) * scale).round(), 1.);
                for ((origin, alpha), millis) in
                    [(first, 16.), (early, 50.), (middle, 166.), (boundary, 266.)]
                {
                    let phase = std::f32::consts::TAU * millis / 1e3 / 0.3;
                    let rest = (1. + phase) * (-phase).exp();
                    assert!((alpha - (1. - rest)).abs() < 0.005);
                    assert!(((origin.y - settled.0.y) * scale - 20. * rest).abs() < 0.02);
                }
                assert_eq!(sample(65, 0.).unwrap(), settled);
                assert_eq!(sample(66, 0.).unwrap(), settled);
                let hiding = sample(69, 0.).unwrap();
                assert!(hiding.1 < settled.1 && hiding.0.y > settled.0.y);
                assert!(sample(125, 0.).is_none());
            }
        }
    }
}
