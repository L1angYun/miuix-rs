// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{GlassShadow, GlassShape, glass_shadow};
use egui::{TextureId, emath::GuiRounding};
use std::cell::OnceCell;

// AppContent.kt applies material.EdgeStrokes to the original toolbar.
// The glass capsule has its own narrower, vertically lit preset.
fn floating_stroke(dark: bool) -> crate::EdgeStroke {
    crate::EdgeStroke {
        width: 0.8,
        bevel: if dark { 2. } else { 2.8 },
        color: Color32::from_white_alpha(if dark { 15 } else { 13 }),
        primary: crate::EdgeLightSource::new(0.5, 0.5, -0.5, if dark { 0.5 } else { 0.4 }),
        secondary: crate::EdgeLightSource::new(0.5, 0.8, -0.5, 0.25),
        peak: crate::EdgePeak::Axial,
    }
}

pub(super) struct Options {
    align: Align,
    outside: f32,
    radius: f32,
    shadow: bool,
    colors: Option<[Color32; 2]>,
    blur: Option<TextureId>,
    caption_motion: OnceCell<Id>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            align: Align::Center,
            outside: 36.,
            radius: 50.,
            shadow: true,
            colors: None,
            blur: None,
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

impl<const F: bool> Navigation<'_, false, F> {
    /// Current height including wrapped captions, divider and animated safe area.
    /// Call before allocating a pager or any other content above this bar.
    /// Use `.width(...)` if the host reserves a narrower viewport.
    pub fn height(&self, ui: &Ui) -> f32 {
        if self.labels.is_empty() {
            return 0.;
        }
        let layout = self.measure_bar(ui);
        layout.top + layout.row + layout.padding.bottom
    }

    /// Supply a screen-space blurred texture without any material tint. The
    /// official example blends in 80% surface or 60% floating surface.
    /// A transparent background leaves this theme tint intact. Other explicit
    /// colors customize the tint as well as the fallback fill.
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.bar.blur = Some(texture);
        self
    }

    /// Radius of the host screen corners used to derive minimum bottom padding.
    pub fn screen_corner_radius(mut self, radius: f32) -> Self {
        self.insets.screen_radius = points(radius);
        self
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
        Self {
            bottom: self.bottom.max(cutout),
            ..*self
        }
        .padding(ui, true, caption_id)
        .bottom
    }

    fn padding(&self, ui: &Ui, floating: bool, caption_id: Id) -> Padding {
        if self.disabled {
            // The caption animation leaves composition with the insets.
            ui.data_mut(|data| data.remove::<BarTween>(caption_id));
            return Padding {
                bottom: 0.,
                label: 0.,
                minimum_height: 56.,
            };
        }
        let ppp = ui.pixels_per_point();
        let caption = BarTween::animated(ui, caption_id, self.caption.round_to_pixels(ppp));
        // WindowInsets reports integer pixels. Compose rounds the animated
        // caption before taking the union, then subtracts a pixel threshold.
        let inset_px = (self.bottom.max(caption) * ppp).round() as i32;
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
}

impl BarTween {
    fn at(self, now: f64) -> f32 {
        if self.from == self.to {
            return self.to;
        }
        let t = (((now - self.start) / 0.3) as f32).clamp(0., 1.);
        egui::lerp(self.from..=self.to, fast_out_slow_in(t))
    }

    fn animated(ui: &Ui, id: Id, target: f32) -> f32 {
        let now = ui.input(|i| i.time);
        let frame = ui.ctx().cumulative_frame_nr();
        let reduced = ui.style().animation_time <= 0.;
        let value = ui.data_mut(|data| {
            let initial = Self {
                from: target,
                to: target,
                start: now,
                last_frame: frame,
            };
            let motion = data.get_temp_mut_or_insert_with(id, || initial);
            // A tab that left composition no longer owns its slot's tween.
            // Repeated measurement passes in one frame still share it.
            if reduced || frame.saturating_sub(motion.last_frame) > 1 {
                *motion = initial;
            } else if motion.to != target {
                *motion = Self {
                    from: motion.at(now),
                    ..initial
                };
            }
            motion.last_frame = frame;
            motion.at(now)
        });
        if value != target {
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
    fn slot(&self, index: usize) -> (f32, f32) {
        let inner = (self.width - 2. * self.inset).max(0.);
        let offset = ((self.item + self.gap) * index as f32).min(inner);
        (
            self.start + self.inset + offset,
            self.item.min(inner - offset),
        )
    }
}

impl Options {
    fn floating(&self, width: f32, count: f32, divider: f32, ppp: f32) -> FloatingLayout {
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
            Align::Center => centered(free, ppp).min(free),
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
    width: f32,
    start: f32,
    top: f32,
    cells: Vec<Rect>,
    row: f32,
    padding: Padding,
    floating: FloatingLayout,
    captions: Vec<Option<Caption>>,
}

impl<const V: bool, const F: bool> Navigation<'_, V, F> {
    fn bar_caption(&self, ui: &Ui, index: usize, width: f32, selected: bool) -> Option<Caption> {
        let icon = self.has_icon(index);
        if icon && (F || self.mode == NavigationBarDisplayMode::IconOnly) {
            return None;
        }
        let size = if icon { 12. } else { 14. } * self.font_scale;
        // NavigationBarItem specifies font size and weight but no fixed
        // leading. Desktop therefore includes the actual face's descent.
        let mut style = TextStyle::new(size);
        if !crate::typography::uses_platform_metrics(ui) {
            style = style.line_height(14. / 12.);
        }
        let mut caption = Caption::layout(ui, self.labels[index], style, width, selected, F);
        if caption.platform && !caption.galley.elided && caption.galley.rows.len() == 1 {
            // Column positions the whole Text composable at an integer
            // pixel before TextAlign.Center centers its fractional ink.
            let extra = (width - column_width(ui, &caption.galley)).max(0.);
            caption.offset.x += centered(extra, ui.pixels_per_point()) - extra * 0.5;
        }
        Some(caption)
    }

    fn bar_surface(&self, ui: &Ui, rect: Rect, id: Id) {
        let p = Palette::of(ui);
        let divider = self.bar_divider(ui);
        let radius = if F { self.bar.radius } else { 0. };
        let inner = if F { rect.shrink(divider) } else { rect };
        // Compose installs the gesture consumer inside the floating row's
        // horizontal padding, after the optional divider. Its outer gutters
        // let the content below the capsule receive taps.
        let hit = if F {
            inner.shrink2(vec2(12.0_f32.round_to_pixels(ui.pixels_per_point()), 0.))
        } else {
            rect
        };
        if hit.is_positive() {
            consume_background(ui, id, hit);
        }
        if F && self.bar.blur.is_none() {
            if self.divider {
                fill_squircle(ui.painter(), rect, radius, p.divider);
            }
            if self.bar.shadow {
                // The shared shadow renderer uses three design units per point.
                glass_shadow(
                    ui,
                    inner,
                    GlassShape::new(radius),
                    GlassShadow {
                        radius: 30.,
                        color: Color32::from_black_alpha(51),
                        ..GlassShadow::FLOAT
                    },
                    1.,
                );
            }
        }
        let default = if F {
            p.surface_container
        } else {
            p.page_surface
        };
        let fill = self.color.unwrap_or(default);
        if let Some(texture) = self.bar.blur {
            // AppContent makes the flat background transparent, but copies
            // the theme color with a fixed alpha into the blur material.
            let tint = self
                .color
                .filter(|color| *color != Color32::TRANSPARENT)
                .unwrap_or_else(|| default.to_opaque())
                .gamma_multiply(if F { 0.6 } else { 0.8 });
            // AppContent applies its tint inside textureBlur, then adds the
            // Middle edge stroke. Drawing the shadow before this texture would
            // include its solid interior in the captured background.
            crate::GlassSurface::new()
                .corner_radius(radius)
                .shadow(false)
                .edge_stroke(F.then(|| floating_stroke(p.dark)))
                .material([crate::GlassColorLayer::SrcOver(tint)])
                .fill(fill)
                .backdrop_texture(texture)
                .paint(ui, inner);
            if F && self.bar.shadow {
                blur_shadow::paint(ui, inner, radius);
            }
            if F && self.divider {
                let path = GlassShape::new(radius).contour(rect, false);
                let line = egui::epaint::PathStroke::new(divider, p.divider).inside();
                ui.painter().add(egui::Shape::closed_line(path, line));
            }
        } else if F {
            fill_squircle(ui.painter(), inner, radius, fill);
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

    fn measure_bar(&self, ui: &Ui) -> BarLayout {
        let count = self.labels.len() as f32;
        let available = ui.available_width();
        let width = self.width.unwrap_or_else(|| {
            if available.is_finite() && available > 0. {
                available
            } else {
                72. * count
            }
        });
        // A pager can add widgets between height() and add(bar). Keep the
        // animation tied to the first measurement even if the auto ID moves.
        let caption_id = *self
            .bar
            .caption_motion
            .get_or_init(|| ui.auto_id_with(("caption-inset", F)));
        let padding = self.insets.padding(ui, F, caption_id);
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
        let floating = self.bar.floating(usable, count, divider, ppp);
        let mut cells = Vec::with_capacity(self.labels.len());
        let icon_and_padding = 8.0_f32.round_to_pixels(ppp) + 26.0_f32.round_to_pixels(ppp);
        let minimum = padding.minimum_height.round_to_pixels(ppp);
        let selected = (*self.selected).min(self.labels.len() - 1);
        let mut captions = Vec::with_capacity(self.labels.len());
        let mut row = if F {
            FLOATING_HEIGHT.round_to_pixels(ppp)
        } else {
            minimum
        };
        for i in 0..self.labels.len() {
            let slot = if F {
                floating.slot(i)
            } else {
                docked_slot(usable, count, i, ppp)
            };
            let text = self.bar_caption(ui, i, slot.1, i == selected);
            let text_height = text
                .as_ref()
                .map_or(0., |c| c.size().y.round_to_pixels(ppp));
            let height = if F {
                text_height.max(floating.item)
            } else if self.has_icon(i) && text.is_some() {
                minimum.max(icon_and_padding + text_height + padding.label)
            } else {
                minimum.max(text_height)
            };
            row = row.max(height + if F { 2. * divider } else { 0. });
            cells.push(Rect::from_min_size(pos2(slot.0, 0.), vec2(slot.1, height)));
            captions.push(text);
        }
        let top = if F { 0. } else { divider };
        BarLayout {
            width,
            start,
            top,
            cells,
            row,
            padding,
            floating,
            captions,
        }
    }

    pub(super) fn show_bar(&mut self, ui: &mut Ui) -> Response {
        let BarLayout {
            width,
            start,
            top,
            mut cells,
            row,
            padding,
            floating,
            mut captions,
        } = self.measure_bar(ui);
        let selected = (*self.selected).min(self.labels.len() - 1);
        let ppp = ui.pixels_per_point();
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, top + row + padding.bottom), Sense::hover());
        let rtl = ui.layout().prefer_right_to_left();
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
        let bounds = if crate::typography::uses_platform_metrics(ui) {
            bounds.round_to_pixels(ppp)
        } else {
            bounds
        };
        self.bar_surface(ui, bounds, response.id);
        for cell in &mut cells {
            let left = x(if rtl { cell.right() } else { cell.left() });
            let item_top = rect.top() + top + centered(row - cell.height(), ppp);
            *cell = Rect::from_min_size(pos2(left, item_top), cell.size());
        }
        let base = Palette::of(ui).on_surface_container;
        let mut group = ui.new_child(UiBuilder::new().id_salt(response.id).max_rect(bounds));
        let ui = &mut group;
        for tab in self.tabs(ui, &mut response, &cells) {
            let cell = tab.hit.rect;
            let i = tab.index;
            let colors = self.item(i).colors.or(self.bar.colors).unwrap_or([base; 2]);
            let tint = content_color(colors[tab.selected as usize], tab.selected, tab.pressed);
            let icon = self.has_icon(i);
            let label_id = tab.hit.id.with("label");
            let icon_id = tab.hit.id.with("icon-top");
            let (alpha, icon_top) =
                if icon && !F && self.mode == NavigationBarDisplayMode::IconWithSelectedLabel {
                    let top = if tab.selected {
                        8.
                    } else {
                        (padding.minimum_height - 26.) * 0.5
                    };
                    (
                        BarTween::animated(ui, label_id, f32::from(tab.selected)),
                        BarTween::animated(ui, icon_id, top).round_to_pixels(ppp),
                    )
                } else {
                    // Only the selected-label branch owns these animations.
                    ui.data_mut(|data| {
                        data.remove::<BarTween>(label_id);
                        data.remove::<BarTween>(icon_id);
                    });
                    (1., 8.0_f32.round_to_pixels(ppp))
                };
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
                let offset = if captions[i].is_some() {
                    icon_top
                } else {
                    centered(cell.height() - height, ppp)
                };
                let origin = cell.min + vec2(centered(cell.width() - width, ppp), offset);
                let bounds = Rect::from_min_size(origin, vec2(width, height));
                self.paint_icon(ui, &tab, bounds, tint);
            }
            if tab.selected != (i == selected) {
                let changed = self.bar_caption(ui, i, cell.width(), tab.selected);
                if changed.as_ref().map(|c| c.size().y) != captions[i].as_ref().map(|c| c.size().y)
                {
                    ui.ctx()
                        .request_discard("Navigation label wrapped after selection");
                }
                captions[i] = changed;
            }
            if let Some(caption) = &captions[i]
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
            tab.focus(ui, cell);
        }
        response.with_new_rect(rect)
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
                let tween = ui.data(|data| data.get_temp::<BarTween>(label));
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
                    let alpha = ui.data(|data| data.get_temp::<BarTween>(id).unwrap().at(time));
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
        let (top, alpha) = run(0.45, &["A", "B", "D"], 0).unwrap();
        assert!((8.0..15.).contains(&top) && (0.0..1.).contains(&alpha));
        assert_eq!(run(0.61, &["A", "B", "D"], 0), Some((15., 0.)));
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
