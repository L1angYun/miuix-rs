// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    GlassShape,
    geometry::{DEFAULT_EXTENSION, fill_squircle_with_corners},
};
use egui::{TextureId, cache::FramePublisher, emath::GuiRounding, response::Flags};
use std::cell::OnceCell;

#[derive(Clone, Copy)]
enum BarBackdrop {
    Raw(TextureId),
    Material(TextureId),
}

pub(super) struct Options {
    align: Align,
    outside: f32,
    radius: f32,
    shadow: bool,
    pub(super) squircle: bool,
    inherit_squircle: bool,
    colors: Option<[Color32; 2]>,
    blur: Option<BarBackdrop>,
    bottom_cutout: f32,
    caption_motion: OnceCell<Id>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            align: Align::Center,
            outside: 36.,
            radius: 50.,
            shadow: true,
            squircle: true,
            inherit_squircle: true,
            colors: None,
            blur: None,
            bottom_cutout: 0.,
            caption_motion: OnceCell::new(),
        }
    }
}

impl Navigation<'_, false> {
    /// Defaults to showing both the icon and label.
    pub fn mode(mut self, mode: NavigationBarDisplayMode) -> Self {
        self.mode = mode;
        self
    }
}

impl Navigation<'_, false, true> {
    /// Align the floating surface to the start, center or end of the safe area.
    pub fn horizontal_alignment(mut self, alignment: Align) -> Self {
        self.bar.align = alignment;
        self
    }

    /// Extra margin on the aligned edge. Centered bars ignore this setting.
    pub fn horizontal_outside_padding(mut self, padding: f32) -> Self {
        self.bar.outside = points(padding);
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.bar.radius = points(radius);
        self
    }

    /// Any positive elevation enables the original 10-point, 20% shadow.
    pub fn shadow_elevation(mut self, elevation: f32) -> Self {
        self.bar.shadow = elevation > 0.;
        self
    }
}

impl<'a, const F: bool> Navigation<'a, false, F> {
    /// Draw non-interactive content inside each visible icon slot. Receives
    /// the slot UI, destination index, tint and selected flag. The bar still
    /// handles badges, captions, pointer input and keyboard selection.
    /// Docked slots provide [NavigationBarDisplayMode::of] automatically.
    /// Floating slots leave the ambient mode untouched, as in Miuix.
    ///
    /// ```
    /// # fn footer(ui: &mut egui::Ui, page: &mut usize) {
    /// use miuix::{NavigationBar, NavigationBarDisplayMode as Mode};
    /// ui.add(NavigationBar::new(page, &["Home", "Files"])
    ///     .mode(Mode::IconOnly)
    ///     .icon_content(|ui, index, tint, _| {
    ///         let radius = if Mode::of(ui) == Mode::IconOnly { 10. } else { 8. };
    ///         let center = ui.max_rect().center();
    ///         if index == 0 {
    ///             ui.painter().circle_filled(center, radius, tint);
    ///         } else {
    ///             ui.painter().circle_stroke(center, radius, (2., tint));
    ///         }
    ///     }));
    /// # }
    /// ```
    pub fn icon_content(mut self, content: impl Fn(&mut Ui, usize, Color32, bool) + 'a) -> Self {
        self.paint_icon = Some(Icons::Content(Box::new(content)));
        self
    }

    /// Override the inherited [crate::Squircle] for the floating surface and
    /// navigation badges. Disable for circular corners with the same radii.
    /// An explicit [Badge::squircle_enabled] takes precedence.
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.bar.inherit_squircle = false;
        self.bar.squircle = enabled;
        self
    }

    /// Current height including wrapped captions, divider and animated safe area.
    /// Call before allocating a pager or any other content above this bar.
    /// Use `.width(...)` if the host reserves a narrower viewport.
    pub fn height(&self, ui: &Ui) -> f32 {
        if self.labels.is_empty() {
            return 0.;
        }
        let layout = self.measure_bar(ui, true);
        layout.top + layout.row + layout.padding.bottom
    }

    /// Supply a screen-space blurred texture without any material tint. The
    /// official example blends in 80% surface or 60% floating surface.
    /// A transparent background leaves this theme tint intact. Other explicit
    /// colors customize the tint as well as the fallback fill.
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.bar.blur = Some(BarBackdrop::Raw(texture));
        self
    }

    /// Supply a screen-space backdrop that already includes the surface tint.
    /// The Skiko pipeline blends at the last blur level, then upscales and
    /// dithers. Keep the edge stroke and shadow above the finished result.
    pub fn material_texture(mut self, texture: TextureId) -> Self {
        self.bar.blur = Some(BarBackdrop::Material(texture));
        self
    }

    /// Radius of the host screen corners used to derive minimum bottom padding.
    pub fn screen_corner_radius(mut self, radius: f32) -> Self {
        self.insets.screen_radius = points(radius);
        self
    }

    /// Bottom display cutout in points. The largest of this, the system
    /// navigation inset and the animated caption inset wins. Leave at zero
    /// if the host has already combined its system insets.
    pub fn bottom_cutout_inset(mut self, value: f32) -> Self {
        self.bar.bottom_cutout = points(value);
        self
    }

    /// The gap below the row, already included in [Self::height]. Hosts can
    /// use it to align overlay content without measuring any icons or labels.
    /// Returns zero for an empty bar or caller-managed insets.
    pub fn bottom_padding(&self, ui: &Ui) -> f32 {
        if self.labels.is_empty() {
            return 0.;
        }
        self.bar_padding(ui).bottom
    }

    /// A separately animated caption inset. The larger system inset wins.
    pub fn caption_inset(mut self, value: f32) -> Self {
        self.insets.caption = points(value);
        self
    }

    /// Base tints, before the selected and pressed alpha factors are applied.
    pub fn colors(mut self, unselected: Color32, selected: Color32) -> Self {
        self.bar.colors = Some([unselected, selected]);
        self
    }

    pub fn item_colors(mut self, index: usize, unselected: Color32, selected: Color32) -> Self {
        if let Some(item) = self.options_mut(index) {
            item.colors = Some([unselected, selected]);
        }
        self
    }
}

/// Host-provided insets in logical points, usable without a navigation widget.
///
/// Use one stable [Id] for the same inset source across frames, layout queries
/// and [NavigationBar::window_insets]. Each independent source needs its own ID.
/// Only the caption animates. The default floating gap is 21 points rounded to
/// physical pixels. If the host receives integer pixels, divide by
/// [Ui::pixels_per_point] before constructing these inputs.
///
/// ```
/// # fn layout(ui: &mut egui::Ui, system: f32, cutout: f32, caption: f32) {
/// use miuix::NavigationBarInsets;
///
/// let insets = NavigationBarInsets {
///     bottom: system,
///     bottom_cutout: cutout,
///     caption,
///     screen_corner_radius: 50.,
///     ..Default::default()
/// };
/// let id = ui.make_persistent_id("footer");
/// insets.with_bottom_padding(ui, id, |ui| {
///     ui.label("Custom footer");
/// });
/// # }
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NavigationBarInsets {
    /// Combined navigation and cutout inset on the logical start side.
    pub start: f32,
    /// Combined navigation and cutout inset on the logical end side.
    pub end: f32,
    /// System navigation inset at the bottom.
    pub bottom: f32,
    /// Bottom display cutout. Takes the maximum with the other bottom insets.
    pub bottom_cutout: f32,
    /// Window caption at the bottom, animated over 300 ms.
    pub caption: f32,
    /// Physical screen corner radius. Zero means unknown.
    pub screen_corner_radius: f32,
    /// The parent already handles all system padding, including minimum gaps.
    pub disabled: bool,
}

impl NavigationBarInsets {
    fn values(self) -> Insets {
        Insets {
            start: points(self.start),
            end: points(self.end),
            bottom: points(self.bottom),
            caption: points(self.caption),
            screen_radius: points(self.screen_corner_radius),
            disabled: self.disabled,
            ..Default::default()
        }
    }

    fn caption_id(id: Id) -> Id {
        id.with("navigation-bar-caption-inset")
    }

    /// Gap below a custom floating surface, snapped to physical pixels.
    pub fn floating_bottom_padding(self, ui: &Ui, id: Id) -> f32 {
        self.values()
            .floating_bottom_padding(ui, Self::caption_id(id), points(self.bottom_cutout))
    }

    /// Lay out a custom footer with the floating bar's bottom gap.
    ///
    /// Reserves the gap before measuring the content, including in bottom-up
    /// layouts. The response covers both the content and the gap, up to the
    /// available height. The child keeps its width and receives no side insets.
    /// Set [disabled](Self::disabled) if the parent already supplies the gap.
    /// Built-in navigation bars already include their own padding.
    pub fn with_bottom_padding<R>(
        self,
        ui: &mut Ui,
        id: Id,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> egui::InnerResponse<R> {
        // An unpadded sibling must leave the shared caption tween alone.
        let gap = if self.disabled {
            0.
        } else {
            self.floating_bottom_padding(ui, id)
        };
        let available = ui.available_rect_before_wrap();
        let mut bounds = available;
        bounds.max.y = (bounds.max.y - gap).max(bounds.min.y);
        let mut child = ui.new_child(UiBuilder::new().max_rect(bounds));
        let inner = content(&mut child);
        let mut outer = child.min_rect();
        if !self.disabled {
            // egui children may request more than their available height.
            outer.min.y = outer.min.y.clamp(available.top(), available.bottom());
            outer.max.y = (outer.max.y + gap).clamp(outer.min.y, available.bottom());
        }
        egui::InnerResponse::new(inner, ui.allocate_rect(outer, Sense::hover()))
    }

    /// Gap below a docked row. Excludes the row's own height and label padding.
    pub fn docked_bottom_padding(self, ui: &Ui, id: Id) -> f32 {
        self.values()
            .padding(ui, false, Self::caption_id(id), points(self.bottom_cutout))
            .bottom
    }
}

impl<const F: bool> Navigation<'_, false, F> {
    /// Replace all host insets and share the [NavigationBarInsets] caption
    /// animation with other readers of this ID. The returned bar height
    /// already includes the gap, so do not reserve it again.
    pub fn window_insets(mut self, id: Id, insets: NavigationBarInsets) -> Self {
        self.insets = insets.values();
        self.bar.bottom_cutout = points(insets.bottom_cutout);
        self.bar.caption_motion = OnceCell::from(NavigationBarInsets::caption_id(id));
        self
    }
}

#[derive(Debug, PartialEq)]
struct Padding {
    bottom: f32,
    label: f32,
    minimum_height: f32,
}

impl Insets {
    /// Share the floating bar's caption tween, safe-area union and screen
    /// corner minimum with GlassNavigationBar. The latter keeps the cutout
    /// separate from the navigation inset for its iOS-specific policy.
    pub(crate) fn floating_bottom_padding(&self, ui: &Ui, caption_id: Id, cutout: f32) -> f32 {
        self.padding(ui, true, caption_id, cutout).bottom
    }

    fn padding(&self, ui: &Ui, floating: bool, caption_id: Id, cutout: f32) -> Padding {
        if self.disabled {
            // The caption animation leaves composition with the insets.
            ui.memory_mut(|m| m.caches.cache::<BarTweens>().0.remove(&caption_id));
            return Padding {
                bottom: 0.,
                label: 0.,
                minimum_height: 56.,
            };
        }
        let ppp = ui.pixels_per_point();
        let caption = BarTween::animated(
            ui,
            caption_id,
            self.caption.round_to_pixels(ppp),
            TweenSource::CaptionInset,
        );
        // WindowInsets reports integer pixels. Compose rounds the animated
        // caption before taking the union, then subtracts a pixel threshold.
        let inset_px = (self.bottom.max(cutout).max(caption) * ppp).round() as i32;
        let minimum = if floating {
            if self.screen_radius > 0. {
                (self.screen_radius * 0.38).clamp(12., 28.)
            } else {
                21.
            }
        } else {
            (self.screen_radius * 0.25).min(21.)
        };
        let bottom = (inset_px as f32 / ppp).max(minimum.round_to_pixels(ppp));
        // Subtract before converting to dp. Converting the operands first
        // can put the unselected icon just below a half-pixel boundary.
        let compact_px = (inset_px - (21. * ppp).round() as i32).max(0);
        let compact = (compact_px as f32 / ppp).min(8.);
        Padding {
            bottom,
            label: (8. - bottom).max(0.).round_to_pixels(ppp),
            minimum_height: 56. - compact,
        }
    }
}

// Caption insets, icon placement and label alpha each have their own 300 ms
// tween. Restart from the actual intermediate value when a target changes.
#[derive(Clone, Copy)]
struct BarTween {
    from: f32,
    to: f32,
    start: f64,
    last_frame: u64,
    waiting_for_frame: bool,
    used: bool,
}

// Keep only bars measured in this pass. Pages with changing auto IDs can
// otherwise leave a caption tween and two entries per tab in Memory::data.
#[derive(Default)]
struct BarTweens(egui::IdMap<BarTween>);

impl egui::cache::CacheTrait for BarTweens {
    fn update(&mut self) {
        self.0.retain(|_, motion| std::mem::take(&mut motion.used));
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[derive(Clone, Copy)]
enum TweenSource {
    CaptionInset,
    Item { visible: bool },
}

impl BarTween {
    fn at(self, now: f64) -> f32 {
        if self.from == self.to {
            return self.to;
        }
        let t = (((now - self.start) / 0.3) as f32).clamp(0., 1.);
        egui::lerp(self.from..=self.to, fast_out_slow_in(t))
    }

    fn animated(ui: &Ui, id: Id, target: f32, source: TweenSource) -> f32 {
        let repaint = !matches!(source, TweenSource::Item { visible: false });
        let now = ui.input(|i| i.time);
        let frame = ui.ctx().cumulative_frame_nr();
        let reduced = ui.style().animation_time <= 0.;
        let value = ui.memory_mut(|memory| {
            let tweens = memory.caches.cache::<BarTweens>();
            let initial = Self {
                from: target,
                to: target,
                start: now,
                last_frame: frame,
                waiting_for_frame: false,
                used: true,
            };
            let motion = tweens.0.entry(id).or_insert(initial);
            // A tab that left composition no longer owns its slot's tween.
            // Repeated measurement passes in one frame still share it.
            if reduced
                || !now.is_finite()
                || !motion.start.is_finite()
                || frame.saturating_sub(motion.last_frame) > 1
            {
                *motion = initial;
            } else if motion.to != target {
                *motion = Self {
                    from: if motion.waiting_for_frame {
                        motion.from
                    } else {
                        motion.at(now)
                    },
                    // animate*AsState receives the target during composition. Its
                    // first sample is the next frame, even on high-refresh panels.
                    // A fully clipped item cannot request that extra frame.
                    waiting_for_frame: matches!(source, TweenSource::Item { visible: true }),
                    ..initial
                };
            } else if motion.waiting_for_frame && frame != motion.last_frame {
                motion.start = now;
                motion.waiting_for_frame = false;
            }
            motion.last_frame = frame;
            motion.used = true;
            let value = motion.at(now);
            if value == target {
                motion.from = target;
            }
            value
        });
        if repaint && value != target {
            ui.ctx().request_repaint();
        }
        value
    }
}

struct FloatingLayout {
    start: f32,
    width: f32,
    inset: f32,
    gap: f32,
    item: f32,
}

impl FloatingLayout {
    // Non-weighted Row children are measured in order. Earlier destinations
    // keep their preferred sizes, and the last child gets the remaining width.
    fn slot(&self, index: usize, ppp: f32) -> (f32, f32) {
        let inner = (self.width - 2. * self.inset).max(0.);
        let offset = ((self.item + self.gap) * index as f32).min(inner);
        (
            self.start + self.inset + offset,
            // Compose measures the remaining width in whole pixels. A tiny
            // positive subtraction residue would otherwise create a tab stop.
            self.item.min((inner - offset).round_to_pixels(ppp)),
        )
    }
}

#[derive(Clone, Copy)]
struct Feedback {
    frame: u64,
    changed: bool,
}

impl Selection<'_> {
    pub(super) fn activate_tabs(
        &mut self,
        ui: &Ui,
        response: &mut Response,
        tabs: &mut [Tab],
        active: &mut usize,
    ) {
        let mut events = Vec::new();
        let input = interaction::Input::read_taps(
            ui,
            response.id,
            tabs.iter().map(|tab| &tab.hit),
            Some(&mut events),
        );
        for tab in tabs {
            tab.pressed =
                input.update_with(ui, &mut tab.hit, |order| events.push((order, tab.index)));
        }
        // A bold label can wrap and request a second measurement pass. Keep
        // the visible click and change flags without notifying the host twice.
        type Clicks = FramePublisher<Id, Feedback>;
        if ui.ctx().current_pass_index() > 0 {
            let frame = ui.ctx().cumulative_frame_nr();
            ui.memory_mut(|m| {
                let clicks = m.caches.cache::<Clicks>();
                if let Some(feedback) = clicks.get(&response.id).copied()
                    && feedback.frame == frame
                {
                    response.flags.insert(Flags::FAKE_PRIMARY_CLICKED);
                    if feedback.changed {
                        response.mark_changed();
                    }
                    clicks.set(response.id, feedback);
                }
            });
            return;
        }
        if events.is_empty() {
            return;
        }
        // Pointer and keyboard releases can be interleaved between redraws.
        events.sort_unstable_by_key(|&(order, _)| order);
        for (_, index) in events {
            if self.activate(index, active) {
                response.mark_changed();
            }
        }
        let feedback = Feedback {
            frame: ui.ctx().cumulative_frame_nr(),
            changed: response.changed(),
        };
        ui.memory_mut(|m| m.caches.cache::<Clicks>().set(response.id, feedback));
    }
}

impl Options {
    fn floating(
        &self,
        width: f32,
        count: f32,
        divider: f32,
        ppp: f32,
        rtl: bool,
    ) -> FloatingLayout {
        // Column padding is applied before the Row measures its fixed gutters,
        // spacing, and icon padding. Centered bars have no outside padding.
        let outside = if self.align == Align::Center {
            0.
        } else {
            self.outside.round_to_pixels(ppp).min(width)
        };
        let gap = 12.0_f32.round_to_pixels(ppp);
        let item = 28.0_f32.round_to_pixels(ppp) + 2. * 10.0_f32.round_to_pixels(ppp);
        let natural = count * (item + gap) + gap + 2. * divider;
        let width_limit = width - outside;
        let width = width_limit.min(natural);
        let free = width_limit - width;
        let start = match self.align {
            Align::Min => outside,
            Align::Center => {
                // Column centers the row from the physical left. Only the
                // logical start changes sides when the spare pixel is odd.
                let left = centered(free, ppp).min(free);
                if rtl { free - left } else { left }
            }
            Align::Max => free,
        };
        FloatingLayout {
            start,
            width,
            inset: (gap + divider).min(width * 0.5),
            gap,
            item,
        }
    }
}

// Compose places each child on the physical pixel grid. Round the available
// space before halving it, so an odd pixel always rounds toward the end.
pub(crate) fn centered(space: f32, ppp: f32) -> f32 {
    ((space * ppp).round() * 0.5).round() / ppp
}

// Row.weight(1f) rounds each share, then gives the first children one
// extra or one fewer pixel until the sum matches the measured row.
pub(crate) fn docked_slot(usable: f32, count: f32, index: usize, ppp: f32) -> (f32, f32) {
    let width = (usable * ppp).round();
    let share = (width / count).round();
    let remainder = width - share * count;
    let edge = |i: usize| {
        let i = i as f32;
        i * share + remainder.signum() * remainder.abs().min(i)
    };
    let left = edge(index);
    (left / ppp, (edge(index + 1) - left) / ppp)
}

struct BarLayout {
    rtl: bool,
    width: f32,
    usable: f32,
    start: f32,
    top: f32,
    row: f32,
    padding: Padding,
    floating: FloatingLayout,
    // Icon-only rows have a uniform height. Generate their slots directly
    // during hit registration without a parallel allocation for captions.
    cells: Vec<BarCell>,
}

struct BarCell {
    // Keep the constraint itself. Subtracting a distant cell's physical
    // edges can lose a fraction of a pixel at noninteger display scales.
    slot: (f32, f32),
    height: f32,
    icon: bool,
    caption: Option<Caption>,
}

// A host can reserve height and then build a second widget for the actual
// draw. Move the shaped captions between these calls, even across child Uis.
// Drop unused measurements at the end of this pass so atlas UVs cannot go stale.
#[derive(Default)]
struct Measurement {
    cells: Vec<BarCell>,
    selected: usize,
    font_scale: f32,
    floating: bool,
    platform: bool,
}

impl egui::cache::CacheTrait for Measurement {
    fn update(&mut self) {
        self.cells.clear();
    }

    fn len(&self) -> usize {
        self.cells.len()
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl<const V: bool, const F: bool> Navigation<'_, V, F> {
    fn bar_caption(
        &self,
        ui: &Ui,
        index: usize,
        width: f32,
        selected: bool,
        icon: bool,
        platform: bool,
    ) -> Caption {
        let size = if icon { 12. } else { 14. } * self.font_scale;
        // NavigationBarItem specifies font size and weight but no fixed
        // leading. Desktop therefore includes the actual face's descent.
        let mut style = TextStyle::new(size);
        if !platform {
            style = style.line_height(14. / 12.);
        }
        // GalleyCache rounds widths to whole points, then LayoutJob adds
        // half a point of wrap tolerance. A half-point slot is represented
        // exactly by the lower integer. Rounding up would admit two extra
        // physical pixels at 2x. Keep the actual column width for alignment.
        let wrap = if !F && width.fract() == 0.5 {
            width.floor()
        } else {
            width
        };
        let mut caption = Caption::layout(ui, self.labels[index], style, wrap, selected, F);
        if !F && let Some(line) = reflow_caption(ui, &caption.galley, width) {
            caption.galley = line;
            let style = if selected { style.bold() } else { style };
            caption.offset = style.galley_offset(ui, &caption.galley);
        }
        if caption.platform && !caption.galley.elided && caption.galley.rows.len() == 1 {
            // Column positions the whole Text composable at an integer
            // pixel before TextAlign.Center centers its fractional ink.
            let extra = (width - column_width(ui, &caption.galley)).max(0.);
            caption.offset.x += centered(extra, ui.pixels_per_point()) - extra * 0.5;
        }
        caption
    }

    fn bar_surface(&self, ui: &Ui, rect: Rect, id: Id, bottom: f32) {
        let divider = self.bar_divider(ui);
        let radius = if F { self.bar.radius } else { 0. };
        let extension = if self.bar.squircle {
            DEFAULT_EXTENSION
        } else {
            1.
        };
        let solid = |bounds, color| {
            fill_squircle_with_corners(ui.painter(), bounds, [radius; 4], extension, color);
        };
        let inner = if F { rect.shrink(divider) } else { rect };
        // Compose installs the gesture consumer inside the floating row's
        // horizontal padding, after the optional divider. On docked bars
        // only the bottom spacer consumes taps outside the destinations.
        let hit = if F {
            inner.shrink2(vec2(12.0_f32.round_to_pixels(ui.pixels_per_point()), 0.))
        } else {
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - bottom), rect.max)
        };
        if hit.is_positive() {
            consume_background(ui, id, hit);
        }
        if !ui.is_rect_visible(rect) {
            // While the bar slides out, its drop shadow can still be visible.
            if F && self.bar.shadow {
                blur_shadow::paint(ui, inner, radius, extension, self.bar.blur.is_some());
            }
            return;
        }
        let p = Palette::of(ui);
        if F && self.bar.blur.is_none() {
            if self.divider {
                solid(rect, p.divider);
            }
            if self.bar.shadow {
                blur_shadow::paint(ui, inner, radius, extension, false);
            }
        }
        let default = if F {
            p.surface_container
        } else {
            p.page_surface
        };
        let fill = self.color.unwrap_or(default);
        if let Some(backdrop) = self.bar.blur {
            let shape = GlassShape::new(radius).extension(extension);
            let surface = crate::GlassSurface::new()
                .shape(shape)
                .shadow(false)
                .edge_stroke(F.then(|| crate::EdgeStroke::bloom_middle(p.dark)))
                .fill(fill);
            // AppContent blends its tint inside textureBlur. Only a raw
            // backdrop needs a separate layer. Both paths add the edge last.
            let surface = match backdrop {
                BarBackdrop::Raw(texture) => {
                    let tint = self
                        .color
                        .filter(|color| *color != Color32::TRANSPARENT)
                        .unwrap_or_else(|| default.to_opaque())
                        .gamma_multiply(if F { 0.6 } else { 0.8 });
                    surface
                        .material([crate::GlassColorLayer::SrcOver(tint)])
                        .backdrop_texture(texture)
                }
                BarBackdrop::Material(texture) => surface.backdrop_texture(texture),
            };
            // The bar has resolved the corner preference for the whole
            // silhouette. Do not reapply an enclosing circular scope to
            // just the texture and rim after an explicit override.
            if inner.is_positive() && ui.is_rect_visible(inner) {
                ui.painter().add(surface.popup_face(ui.painter(), p, inner));
            }
            if F && self.bar.shadow {
                blur_shadow::paint(ui, inner, radius, extension, true);
            }
            if F && self.divider {
                let path = shape.contour(rect, false);
                let line = egui::epaint::PathStroke::new(divider, p.divider).inside();
                ui.painter().add(egui::Shape::closed_line(path, line));
            }
        } else if F {
            solid(inner, fill);
        } else {
            ui.painter().rect_filled(rect, 0., fill);
        }
        if !F && self.divider {
            crate::Divider::horizontal().paint(&ui.painter_at(rect), rect, p.divider);
        }
    }

    fn bar_divider(&self, ui: &Ui) -> f32 {
        self.divider_size().round_to_pixels(ui.pixels_per_point())
    }

    fn bar_padding(&self, ui: &Ui) -> Padding {
        // Hosts may reserve space and add other widgets before painting.
        // Share the first measurement's tween even if the auto ID moves.
        let caption_id = *self
            .bar
            .caption_motion
            .get_or_init(|| ui.auto_id_with(("caption-inset", F)));
        self.insets
            .padding(ui, F, caption_id, self.bar.bottom_cutout)
    }

    fn measure_bar(&self, ui: &Ui, height_only: bool) -> BarLayout {
        let count = self.labels.len() as f32;
        let available = ui.available_width();
        let width = self.width.unwrap_or_else(|| {
            // Only an unbounded or intrinsic sizing pass needs a fallback.
            // A collapsed host must not create off-screen destinations.
            if available.is_finite() && (available > 0. || !ui.is_sizing_pass()) {
                available.max(0.)
            } else {
                72. * count
            }
        });
        let padding = self.bar_padding(ui);
        let ppp = ui.pixels_per_point();
        let width = width.round_to_pixels(ppp);
        let (start, end) = if self.insets.disabled {
            (0., 0.)
        } else {
            (
                self.insets.start.round_to_pixels(ppp).min(width),
                self.insets.end.round_to_pixels(ppp),
            )
        };
        let usable = (width - start - end).max(0.);
        let divider = self.bar_divider(ui);
        let rtl = crate::controls::reading_rtl(ui);
        let floating = self.bar.floating(usable, count, divider, ppp, rtl);
        let icon_and_padding = 8.0_f32.round_to_pixels(ppp) + 26.0_f32.round_to_pixels(ppp);
        let minimum = padding.minimum_height.round_to_pixels(ppp);
        let selected = self.effective_selection();
        let mut row = if F {
            FLOATING_HEIGHT
                .round_to_pixels(ppp)
                .max(floating.item + 2. * divider)
        } else {
            minimum
        };
        // A short symbol list must not create invisible, clickable cells.
        // Keep the constant-time path for a complete vector icon set.
        let vectors = match &self.paint_icon {
            Some(Icons::Symbols(symbols)) => Some(symbols.len()),
            Some(Icons::Custom(_) | Icons::Content(_)) => Some(self.labels.len()),
            None => None,
        };
        let fixed = (F || self.mode == NavigationBarDisplayMode::IconOnly)
            && vectors.map_or_else(
                || (0..self.labels.len()).all(|i| self.has_icon(i)),
                |len| len >= self.labels.len(),
            );
        let platform = !fixed && crate::typography::uses_platform_metrics(ui);
        let mut cells = if fixed {
            Vec::new()
        } else {
            ui.memory_mut(|memory| {
                let last = memory.caches.cache::<Measurement>();
                if last.selected == selected
                    && last.font_scale == self.font_scale
                    && last.floating == F
                    && last.platform == platform
                {
                    std::mem::take(&mut last.cells)
                } else {
                    Vec::new()
                }
            })
        };
        let len = if fixed { 0 } else { self.labels.len() };
        cells.truncate(len);
        cells.reserve(len - cells.len());
        for i in 0..len {
            let slot = if F {
                floating.slot(i, ppp)
            } else {
                docked_slot(usable, count, i, ppp)
            };
            let icon = vectors.map_or_else(|| self.has_icon(i), |len| i < len);
            let show_text = !(icon && (F || self.mode == NavigationBarDisplayMode::IconOnly));
            let text = show_text.then(|| {
                cells
                    .get_mut(i)
                    .filter(|c| c.icon == icon && c.slot.1 == slot.1)
                    .and_then(|c| c.caption.take())
                    .filter(|c| {
                        c.galley.pixels_per_point == ppp && c.galley.text() == self.labels[i]
                    })
                    .unwrap_or_else(|| {
                        self.bar_caption(ui, i, slot.1, i == selected, icon, platform)
                    })
            });
            let text_height = text
                .as_ref()
                .map_or(0., |c| c.size().y.round_to_pixels(ppp));
            let height = if F {
                text_height.max(floating.item)
            } else if icon && text.is_some() {
                minimum.max(icon_and_padding + text_height + padding.label)
            } else {
                minimum.max(text_height)
            };
            row = row.max(height + if F { 2. * divider } else { 0. });
            let cell = BarCell {
                slot,
                height,
                icon,
                caption: text,
            };
            if let Some(old) = cells.get_mut(i) {
                *old = cell;
            } else {
                cells.push(cell);
            }
        }
        if height_only && !cells.is_empty() {
            ui.memory_mut(|memory| {
                *memory.caches.cache::<Measurement>() = Measurement {
                    cells: std::mem::take(&mut cells),
                    selected,
                    font_scale: self.font_scale,
                    floating: F,
                    platform,
                };
            });
        }
        let top = if F { 0. } else { divider };
        BarLayout {
            rtl,
            width,
            usable,
            start,
            top,
            cells,
            row,
            padding,
            floating,
        }
    }

    pub(super) fn show_bar(&mut self, ui: &mut Ui) -> Response {
        if self.bar.inherit_squircle {
            self.bar.squircle = crate::Squircle::of(ui).enabled();
        }
        let BarLayout {
            rtl,
            width,
            usable,
            start,
            top,
            mut cells,
            row,
            padding,
            floating,
        } = self.measure_bar(ui, false);
        let selected = self.effective_selection();
        let ppp = ui.pixels_per_point();
        let size = vec2(width, top + row + padding.bottom);
        let (allocated, mut response) = ui.allocate_exact_size(size, Sense::hover());
        // egui rounds the allocation in points. Place the surface, hit
        // targets and their contents from one physical origin on desktop.
        let platform = crate::typography::uses_platform_metrics(ui);
        let rect = if platform {
            Rect::from_min_size(allocated.min.round_to_pixels(ppp), size)
        } else {
            allocated
        };
        let x = |offset| {
            if rtl {
                rect.right() - start - offset
            } else {
                rect.left() + start + offset
            }
        };
        let y = rect.top() + top + row * 0.5;
        let bounds = if F {
            Rect::from_center_size(
                pos2(x(floating.start + floating.width * 0.5), y),
                vec2(floating.width, row),
            )
        } else {
            rect
        };
        let bounds = if platform {
            bounds.round_to_pixels(ppp)
        } else {
            bounds
        };
        if bounds.is_positive() {
            self.bar_surface(ui, bounds, response.id, padding.bottom);
        }
        let count = self.labels.len();
        let rects = (0..count).map(|i| {
            let (slot, height) = if let Some(item) = cells.get(i) {
                (item.slot, item.height)
            } else if F {
                (floating.slot(i, ppp), floating.item)
            } else {
                (docked_slot(usable, count as f32, i, ppp), row)
            };
            let cell = Rect::from_min_size(pos2(slot.0, 0.), vec2(slot.1, height));
            let left = x(if rtl { cell.right() } else { cell.left() });
            let item_top = rect.top() + top + centered(row - cell.height(), ppp);
            Rect::from_min_size(pos2(left, item_top), cell.size())
        });
        let base = Palette::of(ui).on_surface_container;
        let mut builder = UiBuilder::new().id_salt(response.id).max_rect(bounds);
        // An action slot may pack its children against the reading direction.
        // Keep badges, keyboard traversal and custom icons in the row's order.
        if rtl != ui.layout().prefer_right_to_left() {
            builder = builder.layout(if rtl {
                egui::Layout::right_to_left(Align::Center)
            } else {
                egui::Layout::left_to_right(Align::Center)
            });
        }
        // NavigationBar.kt provides LocalNavigationBarDisplayMode only to
        // the docked row. Painter-only paths have no child UI to query it.
        if !F && matches!(self.paint_icon, Some(Icons::Content(_))) {
            builder = self.mode.attach(builder);
        }
        let mut group = ui.new_child(builder);
        let ui = &mut group;
        let tabs = self.tabs(ui, &mut response, rects);
        let focused = ui.memory(|m| m.focused());
        // Dispose old selected-label animations in one pass, including
        // destinations that switched from an icon to a text-only label.
        let animated = !F && self.mode == NavigationBarDisplayMode::IconWithSelectedLabel;
        if !F && (!animated || cells.iter().any(|c| !c.icon)) {
            ui.memory_mut(|memory| {
                let tweens = memory.caches.cache::<BarTweens>();
                if tweens.0.is_empty() {
                    return;
                }
                for tab in &tabs {
                    if !animated || cells.get(tab.index).is_some_and(|c| !c.icon) {
                        tweens.0.remove(&tab.hit.id.with("label"));
                        tweens.0.remove(&tab.hit.id.with("icon-top"));
                    }
                }
            });
        }
        for tab in tabs {
            let cell = tab.hit.rect;
            let visible = ui.is_visible() && tab.hit.interact_rect.is_positive();
            let i = tab.index;
            let icon = cells.get(i).is_none_or(|c| c.icon);
            let mut caption = cells.get_mut(i).and_then(|c| c.caption.as_mut());
            let (alpha, icon_top) = if icon && animated {
                let top = if tab.selected {
                    8.
                } else {
                    (padding.minimum_height - 26.) * 0.5
                };
                (
                    BarTween::animated(
                        ui,
                        tab.hit.id.with("label"),
                        f32::from(tab.selected),
                        TweenSource::Item { visible },
                    ),
                    BarTween::animated(
                        ui,
                        tab.hit.id.with("icon-top"),
                        top,
                        TweenSource::Item { visible },
                    )
                    .round_to_pixels(ppp),
                )
            } else {
                (1., 8.0_f32.round_to_pixels(ppp))
            };
            // Keep selection, wrapping and tween ownership live outside the
            // reveal clip. Only submit shapes for destinations it exposes.
            if tab.selected != (i == selected)
                && let Some(old) = caption.as_deref_mut()
            {
                let changed =
                    self.bar_caption(ui, i, cell.width(), tab.selected, icon, old.platform);
                if changed.size().y != old.size().y {
                    ui.ctx()
                        .request_discard("Navigation label wrapped after selection");
                }
                *old = changed;
            }
            if !visible {
                continue;
            }
            let colors = self.item(i).colors.or(self.bar.colors).unwrap_or([base; 2]);
            let tint = content_color(colors[tab.selected as usize], tab.selected, tab.pressed);
            if icon {
                // The selected-label mode reserves a fixed 8-point layout
                // slot even while its icon moves over an invisible label.
                // Constrain each axis separately. The image aspect-fits
                // this anchor, while BadgedBox uses its full measured height.
                let height = if F { 28.0_f32 } else { 26.0_f32 }.round_to_pixels(ppp);
                let available = if F {
                    (cell.width() - 2. * 10.0_f32.round_to_pixels(ppp)).max(0.)
                } else {
                    cell.width()
                };
                let width = height.min(available);
                let offset = if caption.is_some() {
                    icon_top
                } else {
                    centered(cell.height() - height, ppp)
                };
                let origin = cell.min + vec2(centered(cell.width() - width, ppp), offset);
                let bounds = Rect::from_min_size(origin, vec2(width, height));
                self.paint_icon(ui, &tab, bounds, tint, cell);
            }
            if let Some(caption) = caption
                && alpha > 0.
            {
                let center = if icon {
                    let reserved = 8.0_f32.round_to_pixels(ppp) + 26.0_f32.round_to_pixels(ppp);
                    pos2(
                        cell.center().x,
                        cell.top() + reserved + caption.size().y * 0.5,
                    )
                } else {
                    cell.center()
                };
                caption.paint(&ui.painter_at(cell), center, tint.gamma_multiply(alpha));
            }
            if focused == Some(tab.hit.id) {
                tab.focus(ui, cell);
            }
        }
        response.with_new_rect(allocated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Frame, RawInput};
    use std::cell::Cell;

    fn frame(ctx: &Context, time: f64, mut draw: impl FnMut(&mut Ui)) {
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| draw(ui));
            },
        );
    }

    #[test]
    fn corner_scope_reaches_both_badges_and_flat_or_textured_floating_faces() {
        use egui::Shape;

        let ctx = Context::default();
        let draw = |scope: bool, forced: Option<bool>, textured: bool| {
            let out = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    crate::Squircle::new(scope).scope(ui, |ui| {
                        let mut page = 0;
                        let mut dock = NavigationBar::new(&mut page, &["A", "B"])
                            .width(320.)
                            .icons(&["A", "B"])
                            .badge(0, Badge::new("1234").container_color(Color32::BLUE));
                        if let Some(value) = forced {
                            dock = dock.squircle_enabled(value);
                        }
                        ui.add(dock);
                        let mut floating = FloatingNavigationBar::new(&mut page, &["A", "B"])
                            .width(320.)
                            .corner_radius(12.)
                            .color(Color32::RED)
                            .icons(&["A", "B"])
                            .badge(0, Badge::new("1234").container_color(Color32::GREEN));
                        if let Some(value) = forced {
                            floating = floating.squircle_enabled(value);
                        }
                        if textured {
                            floating = floating.backdrop_texture(TextureId::User(59));
                        }
                        ui.add(floating);
                    });
                });
            });
            let face = if textured {
                Color32::RED.gamma_multiply(0.6)
            } else {
                Color32::RED
            };
            [Color32::BLUE, Color32::GREEN, face].map(|fill| {
                out.shapes
                    .iter()
                    .find_map(|entry| match &entry.shape {
                        Shape::Path(p) if p.fill == fill => Some(p.points.clone()),
                        Shape::Vec(parts) => parts.iter().find_map(|part| match part {
                            Shape::Path(p) if p.fill == fill => Some(p.points.clone()),
                            _ => None,
                        }),
                        _ => None,
                    })
                    .expect("navigation contour")
            })
        };
        for textured in [false, true] {
            let round = draw(false, None, textured);
            let smooth = draw(true, None, textured);
            assert_eq!(round, draw(true, Some(false), textured));
            assert_eq!(smooth, draw(false, Some(true), textured));
            for (a, b) in round.iter().zip(&smooth) {
                assert_eq!(Rect::from_points(a), Rect::from_points(b));
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn height_pass_reuses_matching_cells_and_rechecks_width_text_and_weight() {
        let ctx = Context::default();
        frame(&ctx, 0., |ui| {
            let mut selected = 0;
            let height = NavigationBar::new(&mut selected, &["A", "B"])
                .icons(&["x", "y"])
                .width(280.)
                .height(ui);
            let measured = ui.memory_mut(|m| m.caches.cache::<Measurement>().cells.as_ptr());
            let second = NavigationBar::new(&mut selected, &["A", "B"])
                .icons(&["x", "y"])
                .width(280.);
            let layout = second.measure_bar(ui, false);
            assert_eq!(layout.cells.as_ptr(), measured);
            assert_eq!(layout.row + layout.padding.bottom + layout.top, height);
            assert!(ui.memory_mut(|m| m.caches.cache::<Measurement>().cells.is_empty()));

            let _ = second.height(ui);
            drop(second);
            let replaced = NavigationBar::new(&mut selected, &["A", "different"])
                .icons(&["x", "y"])
                .width(280.)
                .measure_bar(ui, false);
            assert_eq!(
                replaced.cells[1].caption.as_ref().unwrap().galley.text(),
                "different"
            );
            let labels = ["A", "Many words in a very narrow slot"];
            let _ = NavigationBar::new(&mut selected, &labels)
                .width(700.)
                .height(ui);
            let narrow = NavigationBar::new(&mut selected, &labels)
                .width(110.)
                .measure_bar(ui, false);
            assert!(narrow.cells[1].caption.as_ref().unwrap().galley.rows.len() > 1);
            let _ = NavigationBar::new(&mut selected, &labels)
                .width(110.)
                .height(ui);
            selected = 1;
            let flipped = NavigationBar::new(&mut selected, &labels)
                .width(110.)
                .measure_bar(ui, false);
            assert!(flipped.cells[1].caption.as_ref().unwrap().synthesize_bold);
            assert!(!flipped.cells[0].caption.as_ref().unwrap().synthesize_bold);
            let _ = NavigationBar::new(&mut selected, &labels).height(ui);
        });
        frame(&ctx, 0.1, |ui| {
            assert!(ui.memory_mut(|m| m.caches.cache::<Measurement>().cells.is_empty()));
        });
    }

    #[test]
    fn controlled_missing_route_drops_the_cached_bold_label_and_hides_its_caption() {
        frame(&Context::default(), 0., |ui| {
            let labels = ["Home", "Settings"];
            let mut selected = 1;
            let mode = NavigationBarDisplayMode::IconWithSelectedLabel;
            let _ = NavigationBar::new(&mut selected, &labels)
                .icons(&["A", "B"])
                .mode(mode)
                .height(ui);
            selected = labels.len();
            let bar = NavigationBar::new(&mut selected, &labels)
                .icons(&["A", "B"])
                .controlled(true)
                .mode(mode);
            let height = bar.height(ui);
            ui.memory_mut(|m| {
                let cache = m.caches.cache::<Measurement>();
                assert!(!cache.cells[1].caption.as_ref().unwrap().synthesize_bold);
            });
            let response = ui.add(bar);
            assert_eq!(response.rect.height(), height);
            let label = response.id.with(1_usize).with("label");
            assert_eq!(
                ui.memory_mut(|m| m.caches.cache::<BarTweens>().0[&label].at(0.)),
                0.
            );
        });
    }

    #[test]
    fn narrow_docked_columns_wrap_at_the_pixel_limit_in_both_directions() {
        let ctx = crate::typography::test_metrics_context(true);
        ctx.set_pixels_per_point(3.);
        frame(&ctx, 0., |ui| {
            for scale in [1., 2.] {
                let mut selected = 0;
                let labels = ["推荐图集"; 5];
                let probe = NavigationBar::new(&mut selected, &labels)
                    .font_scale(scale)
                    .bar_caption(ui, 1, 256., false, true, true);
                let slot_px = (probe.galley.rows[0].size.x * 3.).round() - 1.;
                for align in [Align::Min, Align::Max] {
                    let child =
                        ui.new_child(UiBuilder::new().layout(egui::Layout::top_down(align)));
                    for count in 3..=5 {
                        let labels = ["推荐图集推荐图集"; 5];
                        let layout = NavigationBar::new(&mut selected, &labels[..count])
                            .font_scale(scale)
                            .mode(NavigationBarDisplayMode::IconWithSelectedLabel)
                            .width(slot_px * count as f32 / 3.)
                            .icon_painter(|_, _, _, _, _| {})
                            .measure_bar(&child, false);
                        assert_eq!(layout.rtl, align == Align::Max);
                        let item = &layout.cells[1];
                        assert_eq!((item.slot.1 * 3.).round(), slot_px);
                        let text = &item.caption.as_ref().unwrap().galley;
                        assert!(!text.elided);
                        assert_eq!(text.rows.len(), 3);
                        assert_eq!(text.rows[0].glyphs.len(), 3);
                    }
                }
            }
        });
    }

    #[test]
    fn odd_pixel_columns_wrap_large_cjk_labels_without_resizing_the_icons() {
        for platform in [false, true] {
            let ctx = crate::typography::test_metrics_context(platform);
            ctx.set_pixels_per_point(2.);
            frame(&ctx, 0., |ui| {
                assert_eq!(ui.pixels_per_point(), 2.);
                let labels = ["A", "推荐图集推荐图集"];
                let mut selected = 0;
                let probe = NavigationBar::new(&mut selected, &labels)
                    .font_scale(2.)
                    .bar_caption(ui, 1, 512., false, true, platform);
                // Choose the last odd physical pixel before glyph four
                // fits, even if the test host only has fallback glyphs.
                let fourth = probe.galley.rows[0].glyphs[3].max_x();
                let slot = (fourth - 0.5).ceil() - 0.5;
                assert!(slot < fourth && fourth <= slot + 1.);
                for mode in [
                    NavigationBarDisplayMode::IconAndText,
                    NavigationBarDisplayMode::IconWithSelectedLabel,
                ] {
                    let mut show = |width: f32, count: usize| {
                        let icons = Cell::new(0);
                        let bar = NavigationBar::new(&mut selected, &labels)
                            .font_scale(2.)
                            .mode(mode)
                            .width(2. * width)
                            .icon_painter(|_, _, bounds, _, _| {
                                assert_eq!(bounds.size(), Vec2::splat(26.));
                                icons.set(icons.get() + 1);
                            });
                        let height = bar.height(ui);
                        ui.memory_mut(|m| {
                            let cells = &m.caches.cache::<Measurement>().cells;
                            let text = &cells[1].caption.as_ref().unwrap().galley;
                            assert_eq!(text.rows[0].glyphs.len(), count);
                            assert_eq!(text.rows.iter().map(|r| r.glyphs.len()).sum::<usize>(), 8);
                            assert!(!text.elided);
                        });
                        assert_eq!(ui.add(bar).rect.height(), height);
                        assert_eq!(icons.get(), 2);
                        height
                    };
                    let wrapped = show(slot, 3);
                    assert!(show(slot + 1., 4) < wrapped);
                }
                let icons = Cell::new(0);
                let bar = FloatingNavigationBar::new(&mut selected, &labels)
                    .font_scale(2.)
                    .width(160.)
                    .default_window_insets_padding(false)
                    .icon_painter(|_, _, bounds, _, _| {
                        assert_eq!(bounds.size(), Vec2::splat(28.));
                        icons.set(icons.get() + 1);
                    });
                assert_eq!(bar.height(ui), 52.);
                assert_eq!(ui.add(bar).rect.height(), 52.);
                assert_eq!(icons.get(), 2);
            });
        }
    }

    #[test]
    fn icon_only_measurement_does_not_build_destination_rows() {
        let ctx = Context::default();
        frame(&ctx, 0., |ui| {
            let mut selected = 0;
            let bar = FloatingNavigationBar::new(&mut selected, &["A", "B"])
                .symbols(&[Symbol::Sidebar; 2]);
            assert_eq!(bar.height(ui), ui.add(bar).rect.height());
            let bar = NavigationBar::new(&mut selected, &["A", "B"])
                .icons(&["x", "y"])
                .mode(NavigationBarDisplayMode::IconOnly);
            assert_eq!(bar.height(ui), ui.add(bar).rect.height());
            assert!(ui.memory_mut(|m| m.caches.cache::<Measurement>().cells.is_empty()));
        });
    }

    #[test]
    fn short_symbol_lists_keep_a_visible_label_in_icon_only_rows() {
        frame(&Context::default(), 0., |ui| {
            let mut selected = 0;
            let docked = NavigationBar::new(&mut selected, &["A", "More"])
                .mode(NavigationBarDisplayMode::IconOnly)
                .symbols(&[Symbol::Sidebar])
                .measure_bar(ui, false);
            let floating = FloatingNavigationBar::new(&mut selected, &["A", "More"])
                .symbols(&[Symbol::Sidebar])
                .measure_bar(ui, false);
            for layout in [docked, floating] {
                assert!(layout.cells[0].icon);
                assert!(layout.cells[0].caption.is_none());
                assert!(!layout.cells[1].icon);
                assert_eq!(
                    layout.cells[1].caption.as_ref().unwrap().galley.text(),
                    "More"
                );
            }
        });
    }

    #[test]
    fn changing_bar_ids_evicts_insets_and_selected_label_tweens() {
        let ctx = Context::default();
        for index in 0..40 {
            frame(&ctx, f64::from(index) / 60., |ui| {
                ui.push_id(index, |ui| {
                    let mut selected = 0;
                    ui.add(
                        NavigationBar::new(&mut selected, &["A", "B"])
                            .mode(NavigationBarDisplayMode::IconWithSelectedLabel)
                            .icons(&["A", "B"]),
                    );
                    ui.add(
                        FloatingNavigationBar::new(&mut selected, &["A", "B"]).icons(&["A", "B"]),
                    );
                });
            });
            // Two caption insets and two pairs of label and icon motions.
            assert_eq!(ctx.memory_mut(|m| m.caches.cache::<BarTweens>().0.len()), 6);
        }
        frame(&ctx, 1., |_| {});
        assert!(ctx.memory_mut(|m| m.caches.cache::<BarTweens>().0.is_empty()));
    }

    #[test]
    fn exhausted_floating_slots_do_not_leave_fractional_hit_targets() {
        // Both rows fit all preceding items and gaps exactly in physical pixels.
        for (ppp, width_px, count) in [(1.25, 334., 5usize), (1.75, 572., 6)] {
            let ctx = Context::default();
            ctx.set_pixels_per_point(ppp);
            frame(&ctx, 0., |ui| {
                let labels = [""; 6];
                for extra in [0., 1.] {
                    let mut selected = 0;
                    let bar = FloatingNavigationBar::new(&mut selected, &labels[..count])
                        .width((width_px + extra) / ppp)
                        .icon_painter(|_, _, _, _, _| {});
                    let response = ui.add(bar);
                    let last = ui.ctx().read_response(response.id.with(count - 1)).unwrap();
                    assert_eq!((last.rect.width() * ppp).round(), extra);
                    assert_eq!(last.interact_rect.is_positive(), extra > 0.);
                    assert_eq!(last.sense.is_focusable(), extra > 0.);
                }
            });
        }
    }

    #[test]
    fn equal_weights_absorb_rounding_errors_in_the_first_slots() {
        for (width, widths) in [
            (721., [181., 180., 180., 180.]),
            (719., [179., 180., 180., 180.]),
        ] {
            let mut x = 0.;
            for (i, expected) in widths.into_iter().enumerate() {
                let (left, slot) = docked_slot(width / 1.75, 4., i, 1.75);
                assert!((left * 1.75 - x).abs() < 0.001);
                assert!((slot * 1.75 - expected).abs() < 0.001);
                x += expected;
            }
        }
    }

    #[test]
    fn docked_divider_and_icon_round_separately_as_caption_inset_animates() {
        let ctx = Context::default();
        let ppp = 1.75;
        ctx.set_pixels_per_point(ppp);
        for (time, inset, height, y) in [
            (0., 0., 99., 27.),
            (0.1, 40., 99., 27.),
            (0.25, 40., 139., 20.),
            (0.4, 40., 155., 20.),
        ] {
            frame(&ctx, time, |ui| {
                let mut selected = 0;
                let icon = Cell::new(Rect::NOTHING);
                let bar = NavigationBar::new(&mut selected, &["Home"])
                    .mode(NavigationBarDisplayMode::IconOnly)
                    .width(181. / ppp)
                    .caption_inset(inset)
                    .icon_painter(|_, _, r, _, _| icon.set(r));
                assert!((bar.height(ui) * ppp - height).abs() < 0.001);
                let bounds = ui.add(bar).rect;
                // egui additionally quantizes allocated UI bounds to 1/32 pt.
                assert_eq!((bounds.height() * ppp).round(), height);
                let offset = (icon.get().min - bounds.min) * ppp;
                assert!((offset - vec2(68., y)).length() < 0.01);
                assert!((icon.get().height() * ppp - 46.).abs() < 0.01);
            });
        }
    }

    #[test]
    fn one_pixel_of_compaction_keeps_the_unselected_icon_on_the_half_pixel_tie() {
        let ctx = Context::default();
        ctx.set_pixels_per_point(3.);
        for (time, inset_px) in [(0., 63.), (0.1, 64.), (0.41, 64.)] {
            frame(&ctx, time, |ui| {
                let mut selected = 0;
                let top = Cell::new(f32::NAN);
                let bar = NavigationBar::new(&mut selected, &["A", "B"])
                    .show_divider(false)
                    .mode(NavigationBarDisplayMode::IconWithSelectedLabel)
                    .bottom_inset(inset_px / 3.)
                    .icon_painter(|_, index, rect, _, _| {
                        if index == 1 {
                            top.set(rect.top());
                        }
                    });
                let bounds = ui.add(bar).rect;
                assert!(((top.get() - bounds.top()) * 3. - 45.).abs() < 0.01);
            });
        }
    }

    #[test]
    fn selected_label_uses_the_first_animation_frame_as_its_time_origin() {
        // At frame four selection changes. Play time zero is sampled at five.
        for (density, positions) in [
            (1., [8., 8., 8., 10., 14., 15.]),
            (1.75, [14., 14., 14., 18., 24., 26.]),
            (2., [16., 16., 16., 20., 28., 30.]),
        ] {
            let ctx = Context::default();
            ctx.set_pixels_per_point(density);
            for (n, expected) in [3, 4, 5, 10, 15, 26].into_iter().zip(positions) {
                let time = f64::from(n) / 60.;
                frame(&ctx, time, |ui| {
                    let mut selection = usize::from(n >= 4);
                    let top = Cell::new(f32::NAN);
                    let bar = NavigationBar::new(&mut selection, &["A", "B", "C"])
                        .mode(NavigationBarDisplayMode::IconWithSelectedLabel)
                        .show_divider(false)
                        .icon_painter(|_, index, bounds, _, _| {
                            if index == 0 {
                                top.set(bounds.top());
                            }
                        });
                    let response = ui.add(bar);
                    let y = (top.get() - response.rect.top()) * density;
                    assert!(
                        (y - expected).abs() < 0.01,
                        "frame {n}, density {density}: {y} vs {expected}"
                    );
                    let key = response.id.with(0_usize).with("label");
                    let alpha = ui.memory_mut(|m| m.caches.cache::<BarTweens>().0[&key].at(time));
                    if n <= 5 {
                        assert_eq!(alpha, 1.);
                    } else if n == 26 {
                        assert_eq!(alpha, 0.);
                    } else {
                        assert!(alpha > 0. && alpha < 1.);
                    }
                });
            }
        }
    }

    #[test]
    fn selected_label_retargets_during_compaction_at_90_hz() {
        let ctx = Context::default();
        for n in 3..=22 {
            let (active, inset) = match n {
                3 => (0, 32.),
                4..=10 => (2, 4.),
                11..=13 => (0, 0.),
                14..=18 => (1, 22.),
                _ => (2, 32.),
            };
            let nanos = (i64::from(n) * 1_000_000_000 + 45) / 90;
            frame(&ctx, nanos as f64 / 1e9, |ui| {
                let mut selected = active;
                let top = Cell::new(f32::NAN);
                let bar = NavigationBar::new(&mut selected, &["A", "B", "C"])
                    .mode(NavigationBarDisplayMode::IconWithSelectedLabel)
                    .show_divider(false)
                    .bottom_inset(inset)
                    .icon_painter(|_, index, bounds, _, _| {
                        if index == 1 {
                            top.set(bounds.top());
                        }
                    });
                let bounds = ui.add(bar).rect;
                if n == 22 {
                    // Compose places the middle icon at round(12.49944).
                    assert_eq!(top.get() - bounds.top(), 12.);
                }
            });
        }
    }

    #[test]
    fn selected_label_restarts_at_the_current_selection_after_switching_modes() {
        use NavigationBarDisplayMode::{IconOnly, IconWithSelectedLabel};
        let ctx = Context::default();
        let run = |time, mode, selected| {
            let mut result = None;
            frame(&ctx, time, |ui| {
                let mut selected = selected;
                let top = Cell::new(f32::NAN);
                let bar = NavigationBar::new(&mut selected, &["A", "B"])
                    .show_divider(false)
                    .mode(mode)
                    .icon_painter(|_, index, rect, _, _| {
                        if index == 1 {
                            top.set(rect.top());
                        }
                    });
                let response = ui.add(bar);
                let label = response.id.with(1_usize).with("label");
                let tween = ui.memory_mut(|m| m.caches.cache::<BarTweens>().0.get(&label).copied());
                result = Some((top.get() - response.rect.top(), tween.map(|m| m.at(time))));
            });
            result.unwrap()
        };
        assert_eq!(run(0., IconWithSelectedLabel, 0), (15., Some(0.)));
        assert_eq!(run(0.1, IconOnly, 1), (15., None));
        assert_eq!(run(0.2, IconWithSelectedLabel, 1), (8., Some(1.)));
    }

    #[test]
    fn reinserted_destination_has_its_own_selected_label_and_icon_position() {
        let ctx = Context::default();
        let run = |time, labels: &[&str], selected| {
            let mut result = None;
            frame(&ctx, time, |ui| {
                let mut selected = selected;
                let top = Cell::new(0.);
                let response = ui.add(
                    NavigationBar::new(&mut selected, labels)
                        .show_divider(false)
                        .mode(NavigationBarDisplayMode::IconWithSelectedLabel)
                        .icon_painter(|_, index, rect, _, _| {
                            if index == 2 {
                                top.set(rect.top());
                            }
                        }),
                );
                if labels.len() > 2 {
                    let id = response.id.with(2_usize).with("label");
                    let alpha = ui.memory_mut(|m| m.caches.cache::<BarTweens>().0[&id].at(time));
                    result = Some((top.get() - response.rect.top(), alpha));
                }
            });
            result
        };
        assert_eq!(run(0., &["A", "B", "C"], 0), Some((15., 0.)));
        assert_eq!(run(0.1, &["A", "B"], 1), None);
        // A new destination enters already selected, without C's hidden state.
        assert_eq!(run(0.2, &["A", "B", "D"], 2), Some((8., 1.)));
        assert_eq!(run(0.3, &["A", "B", "D"], 0), Some((8., 1.)));
        assert_eq!(run(0.31, &["A", "B", "D"], 0), Some((8., 1.)));
        let (top, alpha) = run(0.45, &["A", "B", "D"], 0).unwrap();
        assert!((8.0..15.).contains(&top) && (0.0..1.).contains(&alpha));
        assert_eq!(run(0.61, &["A", "B", "D"], 0), Some((15., 0.)));
    }

    #[test]
    fn custom_footer_reserves_only_the_bottom_before_layout() {
        let ctx = Context::default();
        let ppp = 1.75;
        ctx.set_pixels_per_point(ppp);
        frame(&ctx, 0., |ui| {
            let bounds = Rect::from_min_size(pos2(20., 50.), vec2(220., 100.));
            for (layout, bottom_up) in [
                (egui::Layout::top_down(Align::Min), false),
                (egui::Layout::bottom_up(Align::Max), true),
            ] {
                let mut parent = ui.new_child(UiBuilder::new().max_rect(bounds).layout(layout));
                let insets = NavigationBarInsets {
                    start: 16.,
                    end: 24.,
                    bottom: 22.,
                    bottom_cutout: 25.4,
                    ..Default::default()
                };
                let footer = insets.with_bottom_padding(&mut parent, Id::new(bottom_up), |ui| {
                    assert_eq!(ui.available_width(), bounds.width());
                    assert_eq!(
                        ((bounds.height() - ui.available_height()) * ppp).round(),
                        44.
                    );
                    ui.allocate_exact_size(vec2(80., 32.), Sense::hover()).0
                });
                let rect = footer.response.rect;
                assert_eq!(rect.min, footer.inner.min);
                assert_eq!(rect.width(), 80.);
                assert_eq!(((rect.bottom() - footer.inner.bottom()) * ppp).round(), 44.);
                if bottom_up {
                    assert_eq!(rect.right_bottom(), bounds.right_bottom());
                } else {
                    assert_eq!(rect.min, bounds.min);
                }
            }
        });
    }

    #[test]
    fn custom_footer_constrains_the_gap_and_can_disable_it() {
        let ctx = Context::default();
        frame(&ctx, 0., |ui| {
            let bounds = Rect::from_min_size(pos2(20., 30.), vec2(80., 10.));
            for disabled in [false, true] {
                let mut parent = ui.new_child(UiBuilder::new().max_rect(bounds));
                let insets = NavigationBarInsets {
                    disabled,
                    ..Default::default()
                };
                let footer = insets.with_bottom_padding(&mut parent, Id::new("footer"), |ui| {
                    assert_eq!(ui.available_height(), if disabled { 10. } else { 0. });
                    ui.allocate_exact_size(vec2(60., 6.), Sense::hover()).0
                });
                let rect = footer.response.rect;
                assert_eq!(rect.min, bounds.min);
                assert_eq!(rect.width(), 60.);
                assert_eq!(rect.height(), if disabled { 6. } else { 10. });
            }
        });
    }

    #[test]
    fn custom_footer_and_both_bars_share_one_physical_caption_clock() {
        let ctx = Context::default();
        let ppp = 1.75;
        ctx.set_pixels_per_point(ppp);
        let id = Id::new("footer");
        // At 150 ms the 70.4375 px target first rounds to 70 px. Animating
        // the unsnapped input would give 55 px instead of 54.
        for (time, bottom, cutout, caption, floating, docked) in [
            (0., 0., 0., 0., 33., 22.),
            (0.10, 24., 25.4, 40.25, 44., 44.),
            (0.25, 26., 25.4, 40.25, 54., 54.),
            (0.41, 41., 0., 40.25, 72., 72.),
            (0.45, 0., 0., 40.25, 70., 70.),
        ] {
            frame(&ctx, time, |ui| {
                let insets = crate::NavigationBarInsets {
                    bottom,
                    bottom_cutout: cutout,
                    caption,
                    screen_corner_radius: 50.,
                    ..Default::default()
                };
                assert_eq!(insets.floating_bottom_padding(ui, id), floating / ppp);
                let footer = insets.with_bottom_padding(ui, id, |ui| ui.label("Pager"));
                let gap = footer.response.rect.bottom() - footer.inner.rect.bottom();
                assert_eq!((gap * ppp).round(), floating);
                // Opting out midway must leave the shared caption at 54 px.
                if time == 0.25 {
                    let sibling = NavigationBarInsets {
                        disabled: true,
                        ..insets
                    };
                    let bare = sibling.with_bottom_padding(ui, id, |_| ());
                    assert_eq!(bare.response.rect.height(), 0.);
                }
                ui.push_id("different scope", |ui| {
                    let mut selected = 0;
                    let bar = FloatingNavigationBar::new(&mut selected, &["Home"])
                        .icons(&["H"])
                        .window_insets(id, insets);
                    assert_eq!(bar.bottom_padding(ui), floating / ppp);
                    assert_eq!((bar.height(ui) * ppp).round(), 91. + floating);
                    assert_eq!((ui.add(bar).rect.height() * ppp).round(), 91. + floating);
                    let dock =
                        NavigationBar::new(&mut selected, &["Home"]).window_insets(id, insets);
                    assert_eq!(dock.bottom_padding(ui), docked / ppp);
                });
                assert_eq!(insets.docked_bottom_padding(ui, id), docked / ppp);
                assert_eq!(ui.memory_mut(|m| m.caches.cache::<BarTweens>().0.len()), 1);
            });
        }
    }

    #[test]
    fn independent_padding_sanitizes_inputs_and_applies_each_corner_limit() {
        let ctx = Context::default();
        let ppp = 1.75;
        ctx.set_pixels_per_point(ppp);
        frame(&ctx, 0., |ui| {
            let id = Id::new("insets");
            for (radius, floating, docked) in [
                (f32::NAN, 37., 0.),
                (2., 21., 1.),
                (50., 33., 22.),
                (500., 49., 37.),
            ] {
                let host = NavigationBarInsets {
                    screen_corner_radius: radius,
                    bottom: f32::INFINITY,
                    bottom_cutout: -4.,
                    caption: f32::NAN,
                    ..Default::default()
                };
                assert_eq!(host.floating_bottom_padding(ui, id), floating / ppp);
                assert_eq!(host.docked_bottom_padding(ui, id), docked / ppp);
            }
        });
    }

    #[test]
    fn disabling_one_host_drops_only_its_clock_and_restarting_snaps() {
        let ctx = Context::default();
        for (time, disabled, caption, gap, other) in [
            (0., false, 0., 21., 0.),
            (0.10, true, 60., 0., 0.),
            (0.25, false, 60., 60., 47.),
            (0.30, false, 0., 21., 0.),
        ] {
            frame(&ctx, time, |ui| {
                if time == 0.30 {
                    ui.style_mut().animation_time = 0.;
                }
                let source = NavigationBarInsets {
                    caption,
                    ..Default::default()
                };
                let own = NavigationBarInsets { disabled, ..source };
                assert_eq!(own.floating_bottom_padding(ui, Id::new("a")), gap);
                assert_eq!(source.docked_bottom_padding(ui, Id::new("b")), other);
                let count = ui.memory_mut(|m| m.caches.cache::<BarTweens>().0.len());
                assert_eq!(count, if disabled { 1 } else { 2 });
            });
        }
    }

    #[test]
    fn cutout_and_caption_use_the_same_bottom_gap_for_reservation_and_paint() {
        fn check<const FLOAT: bool>() {
            let ctx = Context::default();
            let mut selected = 0;
            let minimum = if FLOAT { 19. } else { 13. };
            for (time, system, cutout, caption, expected) in [
                (0., 5., 8., 0., minimum),
                (0.02, 32., 12., 0., 32.),
                (0.05, 12., 32., 0., 32.),
                (0.1, 12., 32., 60., 32.),
                (0.25, 12., 32., 60., 47.),
                (0.41, 12., 32., 60., 60.),
            ] {
                frame(&ctx, time, |ui| {
                    let bar = Navigation::<false, FLOAT>::new(&mut selected, &["A", "B"])
                        .icons(&["X", "Y"])
                        .show_divider(false)
                        .screen_corner_radius(50.)
                        .bottom_cutout_inset(cutout)
                        .bottom_inset(system)
                        .caption_inset(caption);
                    assert_eq!(bar.bottom_padding(ui), expected);
                    ui.label("Pager");
                    let height = bar.height(ui);
                    let row = if FLOAT {
                        52.
                    } else if expected >= 32. {
                        48.
                    } else {
                        56.
                    };
                    assert_eq!(height, row + expected);
                    assert_eq!(ui.add(bar).rect.height(), height);
                });
            }
            frame(&ctx, 0.5, |ui| {
                let empty =
                    Navigation::<false, FLOAT>::new(&mut selected, &[]).bottom_cutout_inset(40.);
                assert_eq!(empty.bottom_padding(ui), 0.);
                drop(empty);
                let managed = Navigation::<false, FLOAT>::new(&mut selected, &["A", "B"])
                    .bottom_inset(16.)
                    .bottom_cutout_inset(40.)
                    .default_window_insets_padding(false);
                assert_eq!(managed.bottom_padding(ui), 0.);
            });
        }
        check::<false>();
        check::<true>();
    }

    #[test]
    fn restoring_caption_padding_uses_the_new_inset_immediately() {
        let ctx = Context::default();
        for (time, enabled, caption, height) in [
            (0., true, 0., 56.),
            (0.1, false, 30., 56.),
            (0.2, true, 30., 78.),
        ] {
            frame(&ctx, time, |ui| {
                let mut selected = 0;
                let bar = NavigationBar::new(&mut selected, &["A"])
                    .mode(NavigationBarDisplayMode::IconOnly)
                    .icons(&["A"])
                    .show_divider(false)
                    .default_window_insets_padding(enabled)
                    .caption_inset(caption);
                assert_eq!(bar.height(ui), height);
                assert_eq!(ui.add(bar).rect.height(), height);
            });
        }
    }

    #[test]
    fn original_bar_centers_the_padded_item_before_placing_its_icon() {
        let ctx = Context::default();
        let ppp = 1.125;
        ctx.set_pixels_per_point(ppp);
        frame(&ctx, 0., |ui| {
            let mut selected = 0;
            let icon = Cell::new(Rect::NOTHING);
            let bar = FloatingNavigationBar::new(&mut selected, &["Home"])
                .default_window_insets_padding(false)
                .icon_painter(|_, _, r, _, _| icon.set(r));
            let bounds = ui.add(bar).rect;
            // 59 px row, 54 px item, 3 px above the item and 11 px of padding.
            assert!(((icon.get().top() - bounds.top()) * ppp - 14.).abs() < 0.01);
            assert!((icon.get().height() * ppp - 32.).abs() < 0.01);
        });
    }
}
