// Copyright 2025, compose-miuix-ui contributors
// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Native adaptation of basic/NavigationBar.kt, basic/NavigationRail.kt and
//! internal/NavigationBarInsets.kt. Sizes are in egui logical points.

use crate::{geometry::fill_squircle, theme::Palette};
use egui::{
    Align2, Color32, FontId, Painter, Rect, Response, Sense, Ui, Vec2, Widget, WidgetInfo,
    WidgetType, pos2, vec2,
};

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

/// Shared implementation of the navigation widgets.
#[must_use = "Add this widget to a Ui with ui.add(...)"]
pub struct Navigation<'a, const VERTICAL: bool, const FLOATING: bool = false> {
    selected: &'a mut usize,
    labels: &'a [&'a str],
    icons: &'a [&'a str],
    paint_icon: Option<Box<IconPainter<'a>>>,
    width: Option<f32>,
    divider: bool,
    mode: NavigationBarDisplayMode,
    expanded: bool,
    bottom_inset: Option<f32>,
}

impl Navigation<'_, false> {
    /// Defaults to showing both the icon and label.
    pub fn mode(mut self, mode: NavigationBarDisplayMode) -> Self {
        self.mode = mode;
        self
    }
}

impl Navigation<'_, true> {
    /// Switch between stacked items and the 240-point rail with inline labels.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }
}

impl<const F: bool> Navigation<'_, false, F> {
    /// Turn off when an enclosing container already handles bottom padding.
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.bottom_inset = enabled.then_some(self.bottom_inset.unwrap_or(0.));
        self
    }

    /// Supply a host system inset. Desktop defaults to zero.
    pub fn bottom_inset(mut self, points: f32) -> Self {
        if points.is_finite() {
            self.bottom_inset = Some(points.max(0.));
        }
        self
    }
}

impl<'a, const V: bool, const F: bool> Navigation<'a, V, F> {
    /// Empty lists preserve the selection. Enabled widgets clamp stale indices.
    pub fn new(selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self {
            selected,
            labels,
            icons: &[],
            paint_icon: None,
            width: None,
            divider: !F,
            mode: NavigationBarDisplayMode::default(),
            expanded: false,
            bottom_inset: Some(0.),
        }
    }

    /// Set the total width. Invalid values restore the default.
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

    /// Toggle the top divider, trailing rail divider or floating outline.
    pub fn show_divider(mut self, show: bool) -> Self {
        self.divider = show;
        self
    }

    fn items(&mut self, ui: &Ui, response: &mut Response, first: Rect, step: Vec2) {
        let mut active = (*self.selected).min(self.labels.len() - 1);
        let mut items = Vec::with_capacity(self.labels.len());
        // Resolve input before painting so a click updates both tabs at once.
        for index in 0..self.labels.len() {
            let cell = first.translate(step * index as f32);
            let item = ui.interact(cell, response.id.with(index), Sense::click());
            if item.enabled() && item.clicked() {
                active = index;
                item.request_focus();
            }
            items.push(item);
        }
        if ui.is_enabled() && *self.selected != active {
            *self.selected = active;
            response.mark_changed();
        }

        let palette = Palette::of(ui);
        for (index, item) in items.into_iter().enumerate() {
            let selected = index == active;
            let label = self.labels[index];
            item.widget_info(|| {
                WidgetInfo::selected(WidgetType::RadioButton, item.enabled(), selected, label)
            });
            let cell = item.rect;
            let painter = ui.painter_at(cell);
            let pressed = item.enabled() && item.is_pointer_button_down_on();
            let glyph = self.icons.get(index).copied().unwrap_or("").trim();
            let has_icon = self.paint_icon.is_some() || !glyph.is_empty();
            let tint = if V {
                palette.on_surface_container
            } else {
                content_color(palette.on_surface_container, selected, pressed)
            };

            let mut icon_center = cell.center();
            let mut text = cell;
            let mut alpha = 1.;
            if V {
                let indicator = if self.expanded {
                    icon_center.x = cell.left() + 40.;
                    if has_icon {
                        text.min.x = cell.left() + 70.;
                        text.max.x = cell.right() - 26.;
                    }
                    cell.shrink2(vec2(12., 0.))
                } else if has_icon {
                    icon_center.y = cell.top() + 30.;
                    text.min.y = cell.top() + 52.;
                    text.max.y = cell.bottom() - 12.;
                    Rect::from_center_size(icon_center, vec2(56., 36.))
                } else {
                    cell.shrink(12.)
                };
                if selected {
                    fill_squircle(&painter, indicator, 16., palette.surface_container_high);
                }
                if pressed {
                    let overlay = tint.gamma_multiply(0.1);
                    if self.expanded {
                        fill_squircle(&painter, indicator, 16., overlay);
                    } else {
                        painter.rect_filled(cell, 0., overlay);
                    }
                }
            } else if has_icon {
                alpha = match self.mode {
                    _ if F => 0.,
                    NavigationBarDisplayMode::IconOnly => 0.,
                    NavigationBarDisplayMode::IconAndText => 1.,
                    NavigationBarDisplayMode::IconWithSelectedLabel => {
                        let duration = if ui.style().animation_time > 0. {
                            0.3
                        } else {
                            0.
                        };
                        ui.ctx().animate_bool_with_time_and_easing(
                            item.id.with("label"),
                            selected,
                            duration,
                            fast_out_slow_in,
                        )
                    }
                };
                icon_center.y = egui::lerp(cell.center().y..=cell.top() + 21., alpha);
                text.min.y = cell.top() + 34.;
                text.max.y = text.min.y + 14.4;
            }
            if has_icon {
                let size = if V || F { 28. } else { 26. };
                if let Some(draw) = &self.paint_icon {
                    draw(
                        &painter,
                        index,
                        Rect::from_center_size(icon_center, Vec2::splat(size)),
                        tint,
                        selected,
                    );
                } else {
                    painter.text(
                        icon_center,
                        Align2::CENTER_CENTER,
                        glyph,
                        FontId::proportional(size),
                        tint,
                    );
                }
            }
            if alpha > 0. && text.is_positive() {
                let font = if self.expanded {
                    16.
                } else if has_icon {
                    12.
                } else {
                    14.
                };
                let color = tint.gamma_multiply(alpha);
                let mut job = egui::text::LayoutJob::simple_singleline(
                    label.to_owned(),
                    FontId::proportional(font),
                    color,
                );
                job.wrap.max_width = text.width();
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                let galley = painter.layout_job(job);
                let mut pos = text.center() - galley.size() * 0.5;
                if self.expanded && has_icon {
                    pos.x = text.left();
                }
                // egui's default proportional family has no bold face.
                if selected && !V && !pressed && alpha == 1. {
                    painter.galley(pos + vec2(0.5, 0.), galley.clone(), color);
                }
                painter.galley(pos, galley, color);
            }
            *response |= item;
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

// Compose tween's default cubic-bezier(0.4, 0, 0.2, 1).
fn fast_out_slow_in(x: f32) -> f32 {
    if x <= 0. || x >= 1. {
        return x;
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..12 {
        let t = (lo + hi) * 0.5;
        if ((1.6 * t - 1.8) * t + 1.2) * t < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) * 0.5;
    t * t * (3. - 2. * t)
}

impl<const V: bool, const F: bool> Widget for Navigation<'_, V, F> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let count = self.labels.len() as f32;
        if count == 0. {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        let palette = Palette::of(ui);
        let divider = if self.divider { DIVIDER } else { 0. };
        let available = ui.available_width();
        let fallback = if available.is_finite() && available > 0. {
            available
        } else {
            72. * count
        };
        if V {
            let width = self
                .width
                .unwrap_or(if self.expanded { 240. } else { 80. } + divider);
            let item_height = if self.expanded { 56. } else { 64. + 14.4 };
            let natural = 2. * RAIL_PADDING + count * item_height;
            let height = ui.available_height();
            let height = if height.is_finite() && height > 0. {
                height
            } else {
                natural
            };
            let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            ui.painter().rect_filled(rect, 0., palette.page_surface);
            let mut column = rect;
            column.max.x -= divider.min(width);
            if self.divider {
                ui.painter().rect_filled(
                    Rect::from_min_max(column.right_top(), rect.max),
                    0.,
                    palette.divider,
                );
            }
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(column)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut child, |ui| {
                    let (content, _) =
                        ui.allocate_exact_size(vec2(column.width(), natural), Sense::hover());
                    let first = Rect::from_min_size(
                        content.min + vec2(0., RAIL_PADDING),
                        vec2(column.width(), item_height),
                    );
                    self.items(ui, &mut response, first, vec2(0., item_height));
                });
            return response.with_new_rect(rect);
        }

        let width = self.width.unwrap_or(fallback);
        if F {
            let gap = self.bottom_inset.map_or(0., |inset| inset.max(21.));
            let (rect, mut response) =
                ui.allocate_exact_size(vec2(width, FLOATING_HEIGHT + gap), Sense::hover());
            // Scale horizontal spacing together with hit areas in narrow windows.
            let natural = 60. * count + 12.;
            let scale = ((width - 2. * divider) / natural).clamp(0., 1.);
            let bounds = Rect::from_center_size(
                pos2(rect.center().x, rect.top() + 26.),
                vec2(natural * scale + 2. * divider, FLOATING_HEIGHT),
            );
            let shadow = egui::epaint::Shadow {
                blur: 10,
                color: Color32::from_black_alpha(51),
                ..Default::default()
            };
            ui.painter().add(shadow.as_shape(bounds, 26));
            if self.divider {
                fill_squircle(ui.painter(), bounds, 50., palette.divider);
            }
            fill_squircle(
                ui.painter(),
                bounds.shrink(divider),
                50.,
                palette.surface_container,
            );
            let first = Rect::from_center_size(
                pos2(bounds.left() + divider + 36. * scale, bounds.center().y),
                vec2(48. * scale, 48.),
            );
            self.items(ui, &mut response, first, vec2(60. * scale, 0.));
            return response;
        }

        let inset = self.bottom_inset.unwrap_or(0.);
        let item_height = 56. - (inset - 21.).clamp(0., 8.);
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, item_height + inset + divider), Sense::hover());
        ui.painter().rect_filled(rect, 0., palette.page_surface);
        if self.divider {
            ui.painter().rect_filled(
                Rect::from_min_size(rect.min, vec2(width, divider)),
                0.,
                palette.divider,
            );
        }
        let first = Rect::from_min_size(
            rect.min + vec2(0., divider),
            vec2(width / count, item_height),
        );
        self.items(ui, &mut response, first, vec2(width / count, 0.));
        response
    }
}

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
