// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{GlassShadow, GlassShape, glass_shadow};
use egui::{TextureId, emath::GuiRounding};
use std::cell::OnceCell;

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
    fn padding(&self, ui: &Ui, floating: bool, caption_id: Id) -> Padding {
        if self.disabled {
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
        let inset = self.bottom.max(caption).round_to_pixels(ppp);
        let minimum = if floating {
            if self.screen_radius > 0. {
                (self.screen_radius * 0.38).clamp(12., 28.)
            } else {
                21.
            }
        } else {
            (self.screen_radius * 0.25).min(21.)
        };
        let bottom = inset.max(minimum.round_to_pixels(ppp));
        let compact = (inset - 21.0_f32.round_to_pixels(ppp)).clamp(0., 8.);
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
        let reduced = ui.style().animation_time <= 0.;
        let value = ui.data_mut(|data| {
            let motion = data.get_temp_mut_or_insert_with(id, || Self {
                from: target,
                to: target,
                start: now,
            });
            if reduced || motion.to != target {
                *motion = Self {
                    from: if reduced { target } else { motion.at(now) },
                    to: target,
                    start: now,
                };
            }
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
            Align::Center => (free / 2.).round_to_pixels(ppp).min(free),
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

struct BarLayout {
    width: f32,
    start: f32,
    top: f32,
    docked_slot: f32,
    row: f32,
    padding: Padding,
    floating: FloatingLayout,
    heights: Vec<f32>,
    captions: Vec<Option<Caption>>,
}

impl<const V: bool, const F: bool> Navigation<'_, V, F> {
    fn bar_caption(&self, ui: &Ui, index: usize, width: f32, selected: bool) -> Option<Caption> {
        let icon = self.has_icon(index);
        if icon && (F || self.mode == NavigationBarDisplayMode::IconOnly) {
            return None;
        }
        let size = if icon { 12. } else { 14. } * self.font_scale;
        Some(Caption::new(
            ui,
            self.labels[index],
            size,
            width,
            selected,
            F,
        ))
    }

    fn bar_surface(&self, ui: &Ui, rect: Rect, id: Id) {
        let p = Palette::of(ui);
        let divider = self.bar_divider(ui);
        let radius = if F { self.bar.radius } else { 0. };
        let inner = if F { rect.shrink(divider) } else { rect };
        consume_background(ui, id, rect);
        if F {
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
        let mut fill = self.color.unwrap_or(default);
        if let Some(texture) = self.bar.blur {
            crate::GlassSurface::new()
                .corner_radius(radius)
                .shadow(false)
                .stroke(F)
                .backdrop_texture(texture)
                .paint(ui, inner);
            fill = fill.gamma_multiply(if F { 0.6 } else { 0.8 });
        }
        if F {
            fill_squircle(ui.painter(), inner, radius, fill);
        } else {
            ui.painter().rect_filled(rect, 0., fill);
            if self.divider {
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, vec2(rect.width(), divider)),
                    0.,
                    p.divider,
                );
            }
        }
    }

    fn bar_divider(&self, ui: &Ui) -> f32 {
        let thickness = self.divider_size();
        if F {
            thickness.round_to_pixels(ui.pixels_per_point())
        } else {
            thickness
        }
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
        let (start, end) = if self.insets.disabled {
            (0., 0.)
        } else {
            (self.insets.start.min(width), self.insets.end)
        };
        let usable = (width - start - end).max(0.);
        let divider = self.bar_divider(ui);
        let floating = self.bar.floating(usable, count, divider, ppp);
        let docked_slot = usable / count;
        let selected = (*self.selected).min(self.labels.len() - 1);
        let mut captions = Vec::with_capacity(self.labels.len());
        let mut heights = Vec::with_capacity(self.labels.len());
        let mut row = if F {
            FLOATING_HEIGHT.round_to_pixels(ppp)
        } else {
            padding.minimum_height
        };
        for i in 0..self.labels.len() {
            let slot = if F { floating.slot(i).1 } else { docked_slot };
            let text = self.bar_caption(ui, i, slot, i == selected);
            let text_height = text.as_ref().map_or(0., |c| c.size().y);
            let height = if F {
                text_height.max(floating.item)
            } else if self.has_icon(i) && text.is_some() {
                padding
                    .minimum_height
                    .max(34. + text_height + padding.label)
            } else {
                padding.minimum_height.max(text_height)
            };
            row = row.max(height + if F { 2. * divider } else { 0. });
            heights.push(height);
            captions.push(text);
        }
        let top = if F { 0. } else { divider };
        BarLayout {
            width,
            start,
            top,
            docked_slot,
            row,
            padding,
            floating,
            heights,
            captions,
        }
    }

    pub(super) fn show_bar(&mut self, ui: &mut Ui) -> Response {
        let BarLayout {
            width,
            start,
            top,
            docked_slot,
            row,
            padding,
            floating,
            heights,
            mut captions,
        } = self.measure_bar(ui);
        let selected = (*self.selected).min(self.labels.len() - 1);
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
        self.bar_surface(ui, bounds, response.id);
        let rects: Vec<_> = heights
            .into_iter()
            .enumerate()
            .map(|(index, height)| {
                let (offset, slot) = if F {
                    floating.slot(index)
                } else {
                    (docked_slot * index as f32, docked_slot)
                };
                let center = pos2(x(offset + slot * 0.5), y);
                Rect::from_center_size(center, vec2(slot, height))
            })
            .collect();
        let base = Palette::of(ui).on_surface_container;
        let mut group = ui.new_child(UiBuilder::new().id_salt(response.id).max_rect(bounds));
        let ui = &mut group;
        for tab in self.tabs(ui, &mut response, &rects) {
            let cell = tab.hit.rect;
            let i = tab.index;
            let colors = self.item(i).colors.or(self.bar.colors).unwrap_or([base; 2]);
            let tint = content_color(colors[tab.selected as usize], tab.selected, tab.pressed);
            let icon = self.has_icon(i);
            let (alpha, icon_top) =
                if icon && !F && self.mode == NavigationBarDisplayMode::IconWithSelectedLabel {
                    let top = if tab.selected {
                        8.
                    } else {
                        (padding.minimum_height - 26.) * 0.5
                    };
                    (
                        BarTween::animated(ui, tab.hit.id.with("label"), f32::from(tab.selected)),
                        BarTween::animated(ui, tab.hit.id.with("icon-top"), top)
                            .round_to_pixels(ui.pixels_per_point()),
                    )
                } else {
                    (1., 8.)
                };
            if icon {
                // The selected-label mode reserves a fixed 8-point layout
                // slot even while its icon moves over an invisible label.
                let cy = if captions[i].is_some() {
                    cell.top() + icon_top + 13.
                } else {
                    cell.center().y
                };
                let size = Vec2::splat(if F {
                    let ppp = ui.pixels_per_point();
                    (cell.width() - 2. * 10.0_f32.round_to_pixels(ppp))
                        .clamp(0., 28.0_f32.round_to_pixels(ppp))
                } else {
                    26.
                });
                let bounds = Rect::from_center_size(pos2(cell.center().x, cy), size);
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
                    pos2(cell.center().x, cell.top() + 34. + caption.size().y * 0.5)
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
