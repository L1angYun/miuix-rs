// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassDropdownPopup.kt, GlassDropdownEntries.kt
// and GlassMotion.kt in compose-miuix-ui/miuix.

use super::{GlassPopup, MenuOptions};
use crate::{
    Colors, DropdownEntry, DropdownItem, GlassSurface, Symbol,
    typography::{TextStyle, TextStyles, paint_galley},
};
use egui::{
    Color32, CursorIcon, Pos2, Rect, Response, Sense, Shape, Ui, Vec2, WidgetInfo, WidgetType,
    emath::{GuiRounding, Rot2},
    pos2, vec2,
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
        let key = super::reveal_key(ctx, id);
        ctx.data(|d| d.get_temp::<super::Reveal>(key))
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
                    let ppp = ui.pixels_per_point();
                    let pad = 7.75_f32.round_to_pixels(ppp);
                    let inset = 20_f32.round_to_pixels(ppp);
                    let thickness = 0.5_f32.round_to_pixels(ppp).max(1. / ppp);
                    let (r, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), 2. * pad + thickness),
                        Sense::hover(),
                    );
                    ui.painter().rect_filled(
                        Rect::from_center_size(
                            r.center(),
                            vec2((r.width() - 2. * inset).max(0.), thickness),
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
                        // GlassDropdownEntries.kt confirms the action before
                        // the item callback, even when the selection is unchanged.
                        crate::perform_haptic_feedback(
                            ui.ctx(),
                            response.id,
                            crate::HapticFeedbackType::Confirm,
                        );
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

// Compose rounds each nested padding and size modifier separately. Keep
// both the intrinsic measurement and the rendered label in the same slots.
struct Slots {
    press: f32,
    inset: f32,
    icon: f32,
    gap: f32,
    tick: f32,
    leading: f32,
    trailing: f32,
}

impl Slots {
    fn new(ppp: f32, item: DropdownItem<'_>, arrow: bool) -> Self {
        let dp = |n: f32| n.round_to_pixels(ppp);
        let press = dp(7.);
        let inset = press + dp(13.);
        let icon = dp(24.);
        let gap = dp(8.);
        let tick = dp(16.);
        let leading = inset
            + if item.icon.is_some() || item.swatch.is_some() {
                icon + gap
            } else {
                0.
            };
        let trailing = inset + (tick + gap) * if arrow { 2. } else { 1. };
        Self {
            press,
            inset,
            icon,
            gap,
            tick,
            leading,
            trailing,
        }
    }
}

fn intrinsic(ui: &Ui, item: DropdownItem<'_>, styles: TextStyles, slots: &Slots) -> f32 {
    let ppp = ui.pixels_per_point();
    let width = |style: TextStyle, text: &str| {
        style.single_line_width(ui, text).unwrap_or_else(|| {
            let width = ui
                .painter()
                .layout_no_wrap(text.to_owned(), style.font_id(ui), Color32::WHITE)
                .size()
                .x;
            (width * ppp).ceil() / ppp
        })
    };
    let label = width(styles.body1.medium(), item.text);
    let summary = item.summary.map_or(0., |s| width(styles.body2, s));
    slots.leading + slots.trailing + label.max(summary)
}

pub(crate) fn row_width(ui: &Ui, item: DropdownItem<'_>, arrow: bool) -> f32 {
    let slots = Slots::new(ui.pixels_per_point(), item, arrow);
    intrinsic(ui, item, TextStyles::of(ui), &slots)
}

fn title_ink(p: &Colors, enabled: bool, selected: bool) -> Color32 {
    if !enabled {
        // contentColor.copy(alpha = 0.4f) replaces the dark scheme's
        // existing translucent ink rather than multiplying its alpha.
        let [r, g, b, _] = p.on_surface_container.to_srgba_unmultiplied();
        Color32::from_rgba_unmultiplied(r, g, b, 102)
    } else if selected {
        p.primary
    } else {
        p.on_surface_container
    }
}

pub(crate) fn row(
    ui: &mut Ui,
    item: DropdownItem<'_>,
    p: &Colors,
    arrow: Option<f32>,
    rtl: bool,
) -> Response {
    let styles = TextStyles::of(ui);
    let ppp = ui.pixels_per_point();
    let dp = |size: f32| size.round_to_pixels(ppp);
    let slots = Slots::new(ppp, item, arrow.is_some());
    if let Some(measure) = crate::glass_secondary_popup::intrinsic_measure(ui) {
        measure.observe(intrinsic(ui, item, styles, &slots));
    }
    let title = styles.body1.medium();
    let title_height = title.line_height_for(ui);
    let summary_height = item
        .summary
        .map_or(0., |_| styles.body2.line_height_for(ui));
    let text_height = title_height + summary_height;
    let adjacent = if arrow.is_some() {
        dp(32.)
    } else if item.icon.is_some() || item.swatch.is_some() {
        slots.icon
    } else {
        slots.tick
    };
    let height = (2. * dp(10.) + text_height.max(adjacent)).max(dp(44.));
    let (id, r) = ui.allocate_space(vec2(ui.available_width(), height));
    let press = r.shrink2(vec2(slots.press, 0.));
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
    if !painter.clip_rect().is_positive() || !painter.is_visible() {
        return hit.on_hover_cursor(CursorIcon::PointingHand);
    }
    if !hit.enabled() {
        painter.set_opacity(1.);
    } else if let Some(color) = super::indication::overlay(ui, &hit, p.background) {
        crate::geometry::fill_squircle(&painter, press, 15., color);
    }
    let tint = title_ink(p, hit.enabled(), item.selected);
    let from_start = |dx| if rtl { r.right() - dx } else { r.left() + dx };
    let center = r.center().y;
    let leading_box = Rect::from_center_size(
        pos2(from_start(slots.inset + slots.icon * 0.5), center),
        Vec2::splat(slots.icon),
    );
    if let Some(color) = item.swatch {
        crate::geometry::fill_squircle(&painter, leading_box, 6., color);
    } else if let Some(icon) = item.icon {
        icon.paint(&painter, leading_box, tint);
    }
    let width = (r.width() - slots.leading - slots.trailing).max(0.);
    let start = from_start(slots.leading);
    let text_painter = painter.with_clip_rect(Rect::from_min_size(
        pos2(if rtl { start - width } else { start }, r.top()),
        vec2(width, height),
    ));
    let label = |style: TextStyle, text: &str, color, top| {
        let mut job = style.layout_job(ui, text, color, width);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        job.break_on_newline = false;
        let galley = painter.layout_job(job);
        let x = start - if rtl { galley.size().x } else { 0. };
        let origin = pos2(x, top) + style.galley_offset(ui, &galley);
        paint_galley(&text_painter, origin, galley, color);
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
                pos2(
                    from_start(r.width() - slots.trailing + slots.gap + slots.tick * 0.5),
                    center,
                ),
                Vec2::splat(slots.tick),
            ),
            p.primary,
            700.,
        );
    }
    if let Some(turn) = arrow {
        let rect = Rect::from_center_size(
            pos2(
                from_start(r.width() - slots.inset - slots.tick * 0.5),
                center,
            ),
            vec2(slots.tick, dp(32.)),
        );
        if painter.is_visible() && painter.clip_rect().intersects(rect) {
            let angle = if rtl { 2. + turn } else { -turn } * std::f32::consts::FRAC_PI_2;
            let layer = painter.layer_id();
            let slot = (angle != 0.).then(|| ui.ctx().graphics_mut(|g| g.entry(layer).next_idx()));
            Symbol::Next.paint(&painter, rect, p.on_surface_container_variant);
            if let Some(slot) = slot {
                ui.ctx().graphics_mut(|g| {
                    let shapes = g.entry(layer);
                    if slot.0 >= shapes.next_idx().0 {
                        return;
                    }
                    shapes.mutate_shape(slot, |item| {
                        if let Shape::Mesh(mesh) = &mut item.shape {
                            std::sync::Arc::make_mut(mesh)
                                .rotate(Rot2::from_angle(angle), rect.center());
                        }
                    });
                });
            }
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
    fn disabled_ink_replaces_alpha_and_swatches_share_the_icon_slot() {
        for dark in [false, true] {
            let palette = Colors::fixed(dark);
            assert_eq!(title_ink(&palette, false, true).a(), 102);
            assert_eq!(title_ink(&palette, true, true), palette.primary);
            assert_eq!(
                title_ink(&palette, true, false),
                palette.on_surface_container
            );
        }
        let ctx = Context::default();
        for rtl in [false, true] {
            let mut row_rect = Rect::NOTHING;
            let output = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let item = DropdownItem::new("Shade").summary("Description");
                    let swatch = item.swatch(Color32::RED);
                    let with_icon = item.icon(Symbol::Ok);
                    assert_eq!(
                        row_width(ui, swatch, false),
                        row_width(ui, with_icon, false)
                    );
                    assert_eq!(
                        row_width(ui, swatch, false) - row_width(ui, item, false),
                        32.
                    );
                    let palette = Colors::of(ui);
                    row_rect = row(ui, swatch, &palette, None, rtl).rect;
                });
            });
            let swatch = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::Path(path) if path.fill == Color32::RED => {
                        Some(path.visual_bounding_rect())
                    }
                    _ => None,
                })
                .expect("leading swatch");
            let inset = if rtl {
                row_rect.right() - swatch.right()
            } else {
                swatch.left() - row_rect.left()
            };
            assert!((inset - 20.).abs() < 0.01);
            assert!((swatch.width() - 24.).abs() < 0.01);
        }
    }

    #[test]
    fn slot_sizes_round_each_modifier_to_device_pixels() {
        let ppp = 1.75;
        let slots = Slots::new(ppp, DropdownItem::new("Choice").icon(Symbol::Ok), true);
        let px = |value: f32| (value * ppp).round();
        let inset = px(7.) + px(13.);
        assert_eq!(px(slots.leading), inset + px(24.) + px(8.));
        assert_eq!(px(slots.trailing), inset + 2. * (px(16.) + px(8.)));
    }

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
        assert!(crate::take_haptic_events(&ctx).is_empty());
        frame(Some((second, true)));
        assert!(crate::take_haptic_events(&ctx).is_empty());
        let (activated, _) = frame(Some((second, false)));
        assert_eq!(activated, Some((2, 0)));
        assert!(Popup::is_any_open(&ctx));
        let feedback = crate::take_haptic_events(&ctx);
        assert_eq!(feedback.len(), 1);
        assert_eq!(feedback[0].kind, crate::HapticFeedbackType::Confirm);
        frame(None);
        assert!(crate::take_haptic_events(&ctx).is_empty());
    }
}
