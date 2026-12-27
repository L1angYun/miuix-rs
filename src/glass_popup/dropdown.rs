// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassDropdownPopup.kt, GlassDropdownEntries.kt
// and GlassMotion.kt in compose-miuix-ui/miuix.

use super::{GlassPopup, MenuOptions};
use crate::{Colors, DropdownEntry, DropdownItem, GlassSurface, Symbol, typography::TextStyles};
use egui::{
    Align2, CursorIcon, Pos2, Rect, Response, Sense, Ui, Vec2, WidgetInfo, WidgetType,
    emath::RectAlign, pos2, vec2,
};

/// Dropdown with independent size and position springs. Empty groups do not
/// draw a divider. Selection indices refer to the caller's original groups.
///
/// ```
/// use miuix::{DropdownEntry, DropdownItem, GlassDropdownPopup};
/// fn quality(ui: &mut egui::Ui, index: &mut usize) {
///     let anchor = ui.button("Quality");
///     let entries = [DropdownItem::new("Low").selected(*index==0),
///                    DropdownItem::new("High").selected(*index==1)];
///     if let Some((_, i)) = GlassDropdownPopup::new(&anchor)
///          .show(&[DropdownEntry::new(&entries)]) {
///         *index=i;
///     }
/// }
/// ```
#[must_use = "Call show every frame with the menu entries"]
pub struct GlassDropdownPopup<'a> {
    menu: GlassPopup<'a>,
    collapse: Option<bool>,
    pub(crate) options: MenuOptions<'a>,
}

impl<'a> GlassDropdownPopup<'a> {
    /// While mounted, the anchor value follows the predictive-back fraction.
    pub(crate) fn anchor_progress(ctx: &egui::Context, id: egui::Id) -> Option<f32> {
        ctx.data(|d| d.get_temp::<super::Reveal>(id.with("miuix.glass.reveal")))
            .map(|s| s.back.progress().clamp(0., 1.))
    }

    pub fn new(anchor: &'a Response) -> Self {
        let mut menu = GlassPopup::new(anchor);
        menu.dropdown = true;
        Self {
            menu,
            collapse: None,
            options: MenuOptions::default(),
        }
    }
    super::menu_options!();

    pub fn surface(mut self, surface: GlassSurface) -> Self {
        self.menu = self.menu.surface(surface);
        self
    }
    pub fn width(mut self, width: f32) -> Self {
        self.menu = self.menu.width(width);
        self
    }
    /// Use the bounds of the displayed value in window coordinates, so a
    /// value on the left aligns to the start instead of the trailing edge.
    pub fn value_anchor(mut self, bounds: Rect) -> Self {
        if bounds.is_finite() && bounds.is_positive() {
            self.menu.value_anchor = Some(bounds);
            self.menu.align = if bounds.center().x <= self.menu.anchor.ctx.screen_rect().center().x
            {
                RectAlign::BOTTOM_START
            } else {
                RectAlign::BOTTOM_END
            };
        }
        self
    }
    pub fn collapse_on_selection(mut self, collapse: bool) -> Self {
        self.collapse = Some(collapse);
        self
    }

    /// Controlled equivalent of `open(show).show(entries)`. The caller decides
    /// whether to accept each dismissal via `on_dismiss_request`.
    pub fn show_controlled(
        self,
        show: bool,
        entries: &[DropdownEntry<'_>],
    ) -> Option<(usize, usize)> {
        self.open(show).show(entries)
    }

    /// Supply custom rows. A row can request dismissal with `ui.close()`.
    /// No content runs during collapse. Custom rows handle their own actions.
    pub fn show_content<R>(
        self,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<egui::InnerResponse<R>> {
        self.menu.show_with(self.options, content)
    }

    /// Return the activated group/item pair. A disabled group never reports
    /// activations. By default a multi-group selection keeps the menu open.
    /// Use [Self::on_item_click] to update state before the dismissal handler
    /// runs. The returned pair is available after both callbacks.
    pub fn show(mut self, entries: &[DropdownEntry<'_>]) -> Option<(usize, usize)> {
        let collapse = self.collapse.unwrap_or(entries.len() <= 1);
        let mut selected = None;
        let mut item_click = self.options.item.take();
        self.show_content(|ui| {
            let palette = Colors::of(ui);
            let mut divider = false;
            for (group, entry) in entries
                .iter()
                .enumerate()
                .filter(|(_, e)| !e.items.is_empty())
            {
                if divider {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 16.), Sense::hover());
                    let thickness = 0.5f32.max(1. / ui.pixels_per_point());
                    ui.painter().rect_filled(
                        Rect::from_center_size(
                            r.center(),
                            vec2((r.width() - 40.).max(0.), thickness),
                        ),
                        0.,
                        palette.divider_line,
                    );
                }
                divider = true;
                for (i, item) in entry.items.iter().copied().enumerate() {
                    let response = ui
                        .push_id((group, i), |ui| {
                            ui.add_enabled_ui(entry.enabled && item.enabled, |ui| {
                                row(ui, item, &palette)
                            })
                            .inner
                        })
                        .inner;
                    if selected.is_none() && response.enabled() && response.clicked() {
                        selected = Some((group, i));
                        if let Some(click) = item_click.take() {
                            click((group, i));
                        }
                        if collapse {
                            ui.close();
                        }
                    }
                }
            }
        });
        selected
    }
}

pub(crate) fn row(ui: &mut Ui, item: DropdownItem<'_>, p: &Colors) -> Response {
    let height = if item.summary.is_some() { 62. } else { 44. };
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    hit.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::RadioButton,
            hit.enabled(),
            item.selected,
            item.text,
        )
    });
    if hit.is_pointer_button_down_on() || hit.hovered() || hit.has_focus() {
        ui.painter().rect_filled(
            r.shrink2(vec2(7., 0.)),
            12.,
            p.on_surface
                .gamma_multiply(if hit.is_pointer_button_down_on() {
                    0.1
                } else {
                    0.055
                }),
        );
    }
    let tint = if !hit.enabled() {
        p.on_surface_container.gamma_multiply(0.4)
    } else if item.selected {
        p.primary
    } else {
        p.on_surface_container
    };
    let mut x = r.left() + 20.;
    if let Some(icon) = item.icon {
        icon.paint(
            ui.painter(),
            Rect::from_center_size(pos2(x + 12., r.center().y), Vec2::splat(24.)),
            tint,
        );
        x += 32.;
    }
    let styles = TextStyles::default();
    let label = ui.painter_at(Rect::from_min_max(
        pos2(x, r.top()),
        pos2((r.right() - 44.).max(x), r.bottom()),
    ));
    let center = r.center().y;
    let offset = if item.summary.is_some() { 9. } else { 0. };
    label.text(
        pos2(x, center - offset),
        Align2::LEFT_CENTER,
        item.text,
        styles.body1.font_id(ui),
        tint,
    );
    if let Some(summary) = item.summary {
        label.text(
            pos2(x, center + 10.),
            Align2::LEFT_CENTER,
            summary,
            styles.body2.font_id(ui),
            p.on_surface_container_variant,
        );
    }
    if item.selected {
        Symbol::Ok.paint_weighted(
            ui.painter(),
            Rect::from_center_size(r.right_center() - vec2(28., 0.), Vec2::splat(16.)),
            p.primary,
            700.,
        );
    }
    hit.on_hover_cursor(CursorIcon::PointingHand)
}

/// Mimic arcFrame by interpolating width and aspect ratio on one
/// spring, and the center point on a faster (slower on exit) spring.
pub(super) fn arc_frame(anchor: Rect, area: Rect, left: bool, size: f32, position: f32) -> Rect {
    let start_width = 0.69 * area.width();
    let half_height = 0.1 * start_width;
    let width = egui::lerp(start_width..=area.width(), size);
    let ratio = egui::lerp(0.2..=area.height() / area.width().max(0.01), size);
    let x = if left {
        area.left() + start_width * 0.5
    } else {
        area.right() - start_width * 0.5
    };
    let low = area.top() + half_height;
    let high = (area.bottom() - half_height).max(low);
    let y = if anchor.top() > area.top() && anchor.bottom() < area.bottom() {
        anchor.center().y.clamp(low, high)
    } else if anchor.center().y <= area.center().y {
        low
    } else {
        high
    };
    let start = Pos2::new(x, y);
    Rect::from_center_size(
        start.lerp(area.center(), position),
        vec2(width, width * ratio),
    )
}

#[cfg(test)]
mod tests {
    use super::super::Reveal;
    use super::*;
    use egui::{CentralPanel, Context, Event, Modifiers, PointerButton, Popup, RawInput};

    #[test]
    fn dropdown_reverses_relative_spring_speed_and_keeps_overlap_pivot() {
        let mut motion = Reveal {
            dropdown: true,
            ..Default::default()
        };
        motion.update(0., true, true);
        motion.update(0.05, true, true);
        assert!(motion.position > motion.progress);
        assert_eq!(motion.alpha, 1.);
        motion.update(1., true, true);
        motion.update(1., false, true);
        motion.update(1.05, false, true);
        assert!(motion.position > motion.progress);
        assert!((motion.alpha - 0.75).abs() < 0.001);
        let full = Rect::from_min_size(pos2(12., 50.), vec2(200., 300.));
        let anchor = Rect::from_min_size(pos2(170., 255.), vec2(30., 30.));
        let start = arc_frame(anchor, full, false, 0., 0.);
        assert_eq!(start.right(), full.right());
        assert_eq!(start.center().y, anchor.center().y);
        assert!((start.width() - 138.).abs() < 0.001);
        assert_eq!(arc_frame(anchor, full, false, 1., 1.), full);
    }

    #[test]
    fn groups_keep_source_indices_block_disabled_entries_and_stay_open() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let frame = |pointer: Option<(Pos2, bool)>| {
            let events = pointer.map_or_else(Vec::new, |(pos, pressed)| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ]
            });
            let mut state = (None, None);
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let anchor = ui.button("Options");
                        let id = Popup::default_response_id(&anchor);
                        if !Popup::is_id_open(ctx, id) && pointer.is_none() {
                            Popup::open_id(ctx, id);
                        }
                        let items = [DropdownItem::new("Choice")];
                        let entries = [
                            DropdownEntry::new(&[]),
                            DropdownEntry::new(&items).enabled(false),
                            DropdownEntry::new(&items),
                        ];
                        let selected = GlassDropdownPopup::new(&anchor).show(&entries);
                        state = (selected, ctx.read_response(id).map(|r| r.rect));
                    });
                },
            );
            state
        };
        frame(None);
        frame(None);
        let (_, bounds) = frame(None);
        let top = bounds.unwrap().center_top();
        let first = top + vec2(0., 30.);
        let second = top + vec2(0., 90.);
        frame(Some((first, true)));
        assert_eq!(frame(Some((first, false))).0, None);
        frame(Some((second, true)));
        let (activated, _) = frame(Some((second, false)));
        assert_eq!(activated, Some((2, 0)));
        assert!(Popup::is_any_open(&ctx));
    }
}
