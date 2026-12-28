// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassDropdownPopup.kt, GlassDropdownEntries.kt
// and GlassMotion.kt in compose-miuix-ui/miuix.

use super::{GlassPopup, MenuOptions};
use crate::{
    Colors, DropdownEntry, DropdownItem, GlassSurface, Symbol,
    typography::{TextStyle, TextStyles},
};
use egui::{
    Color32, CursorIcon, Pos2, Rect, Response, Sense, Shape, Ui, Vec2, WidgetInfo, WidgetType,
    emath::Rot2, pos2, vec2,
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
    /// Mirror menu rows. A supplied value still opens toward its nearest host edge.
    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.menu = self.menu.right_to_left(rtl);
        self
    }
    pub fn window_bounds(mut self, bounds: Rect) -> Self {
        self.menu = self.menu.window_bounds(bounds);
        self
    }
    /// Use the bounds of the displayed value in window coordinates, so a
    /// value on the left aligns to the start instead of the trailing edge.
    pub fn value_anchor(mut self, bounds: Rect) -> Self {
        if bounds.is_finite() && bounds.is_positive() {
            self.menu.value_anchor = Some(bounds);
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
        self.menu.show_with(self.options, |_| 0., content)
    }

    /// Return the activated group/item pair. A disabled group never reports
    /// activations. By default a multi-group selection keeps the menu open.
    /// Use [Self::on_item_click] to update state before the dismissal handler
    /// runs. The returned pair is available after both callbacks.
    pub fn show(mut self, entries: &[DropdownEntry<'_>]) -> Option<(usize, usize)> {
        let collapse = self.collapse.unwrap_or(entries.len() <= 1);
        let mut selected = None;
        let mut item_click = self.options.item.take();
        let rtl = self.menu.rtl;
        let measure = |ui: &Ui| {
            entries
                .iter()
                .flat_map(|group| group.items)
                .map(|item| row_width(ui, *item, false))
                .fold(0., f32::max)
        };
        self.menu.show_with(self.options, measure, |ui| {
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
                                row(ui, item, &palette, None, rtl)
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

pub(crate) fn row_width(ui: &Ui, item: DropdownItem<'_>, arrow: bool) -> f32 {
    let styles = TextStyles::of(ui);
    let width = |style: TextStyle, text: &str| {
        style.single_line_width(ui, text).unwrap_or_else(|| {
            ui.painter()
                .layout_no_wrap(text.to_owned(), style.font_id(ui), Color32::WHITE)
                .size()
                .x
        })
    };
    let label = width(styles.body1.medium(), item.text);
    let summary = item.summary.map_or(0., |s| width(styles.body2, s));
    40. + 24.
        + f32::from(arrow) * 24.
        + f32::from(item.icon.is_some()) * 32.
        + label.max(summary).ceil()
}

pub(crate) fn row(
    ui: &mut Ui,
    item: DropdownItem<'_>,
    p: &Colors,
    arrow: Option<f32>,
    rtl: bool,
) -> Response {
    let styles = TextStyles::of(ui);
    let title = styles.body1.medium();
    let title_height = title.line_height_for(ui);
    let summary_height = item
        .summary
        .map_or(0., |_| styles.body2.line_height_for(ui));
    let text_height = title_height + summary_height;
    let height = (20. + text_height).max(if arrow.is_some() { 52. } else { 44. });
    let (id, r) = ui.allocate_space(vec2(ui.available_width(), height));
    let press = r.shrink2(vec2(7., 0.));
    let mut hit = ui.interact(press, id, Sense::click());
    crate::controls::cancel_press(ui, &mut hit);
    hit.rect = r;
    hit.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::RadioButton,
            hit.enabled(),
            item.selected,
            item.text,
        )
    });
    let mut painter = ui.painter_at(r);
    let pressed = hit.is_pointer_button_down_on() && hit.contains_pointer();
    if !hit.enabled() {
        painter.set_opacity(1.);
    } else if pressed || hit.hovered() || hit.has_focus() {
        let color = if p.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        crate::geometry::fill_squircle(
            &painter,
            press,
            15.,
            color.gamma_multiply(if pressed { 0.1 } else { 0.055 }),
        );
    }
    let tint = if !hit.enabled() {
        p.on_surface_container.gamma_multiply(0.4)
    } else if item.selected {
        p.primary
    } else {
        p.on_surface_container
    };
    let from_start = |dx| if rtl { r.right() - dx } else { r.left() + dx };
    let center = r.center().y;
    let mut leading = 20.;
    if let Some(icon) = item.icon {
        icon.paint(
            &painter,
            Rect::from_center_size(pos2(from_start(leading + 12.), center), Vec2::splat(24.)),
            tint,
        );
        leading += 32.;
    }
    let trailing = if arrow.is_some() { 68. } else { 44. };
    let width = (r.width() - leading - trailing).max(0.);
    let label = |style: TextStyle, text: &str, color, top| {
        let mut job = style.layout_job(ui, text, color, width);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        job.break_on_newline = false;
        let galley = painter.layout_job(job);
        let x = from_start(leading) - if rtl { galley.size().x } else { 0. };
        let origin = pos2(x, top) + style.galley_offset(ui, &galley);
        painter.galley(origin, galley, color);
    };
    let top = center - text_height * 0.5;
    if width > 0. {
        label(title, item.text, tint, top);
        if let Some(summary) = item.summary {
            label(
                styles.body2,
                summary,
                p.on_surface_container_variant,
                top + title_height,
            );
        }
    }
    if item.selected {
        Symbol::Ok.paint_weighted(
            &painter,
            Rect::from_center_size(
                pos2(from_start(r.width() - trailing + 16.), center),
                Vec2::splat(16.),
            ),
            p.primary,
            700.,
        );
    }
    if let Some(turn) = arrow {
        let rect =
            Rect::from_center_size(pos2(from_start(r.width() - 28.), center), vec2(16., 32.));
        if painter.is_visible() && painter.clip_rect().intersects(rect) {
            let layer = painter.layer_id();
            let slot = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
            Symbol::Next.paint(&painter, rect, p.on_surface_container_variant);
            let angle = if rtl { 2. + turn } else { -turn } * std::f32::consts::FRAC_PI_2;
            ui.ctx().graphics_mut(|g| {
                g.entry(layer).mutate_shape(slot, |item| {
                    if let Shape::Mesh(mesh) = &mut item.shape {
                        std::sync::Arc::make_mut(mesh)
                            .rotate(Rot2::from_angle(angle), rect.center());
                    }
                });
            });
        }
    }
    hit.on_hover_cursor(CursorIcon::PointingHand)
}

/// Mimic arcFrame by interpolating width and aspect ratio on one
/// spring, and the center point on a faster (slower on exit) spring.
pub(super) fn arc_frame(
    anchor: Rect,
    area: Rect,
    left: bool,
    align_top: bool,
    size: f32,
    position: f32,
) -> Rect {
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
    } else if align_top {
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
        let start = arc_frame(anchor, full, false, true, 0., 0.);
        assert_eq!(start.right(), full.right());
        assert_eq!(start.center().y, anchor.center().y);
        assert!((start.width() - 138.).abs() < 0.001);
        assert_eq!(arc_frame(anchor, full, false, true, 1., 1.), full);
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
