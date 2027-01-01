// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassDropdownPopup.kt, GlassDropdownEntries.kt
// and GlassMotion.kt in compose-miuix-ui/miuix.

use super::{GlassPopup, MenuOptions};
use crate::menus::RowContent;
use crate::{
    Colors, DropdownEntry, DropdownItem, GlassSurface, Symbol,
    typography::{TextStyle, TextStyles, paint_galley},
};
use egui::{
    Color32, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Response, Sense, Shape, Ui, Vec2,
    WidgetInfo, WidgetType,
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
    icons: &'a [crate::DropdownIcon<'a>],
}

impl<'a> GlassDropdownPopup<'a> {
    /// While mounted, the anchor value follows the predictive-back fraction.
    pub(crate) fn anchor_progress(ctx: &egui::Context, id: egui::Id) -> Option<f32> {
        let key = super::reveal_key(ctx, id);
        ctx.data(|d| d.get_temp::<super::Reveal>(key))
            // The trailing label starts its fade when the host has mounted.
            .filter(|s| {
                s.picture.is_some()
                    && (!s.open
                        || s.preference_clock
                            .is_none_or(|clock| clock == super::transform::ButtonClock::Running))
            })
            .map(|s| s.back.progress().clamp(0., 1.))
    }

    pub fn new(anchor: &'a Response) -> Self {
        let mut menu = GlassPopup::new(anchor);
        menu.dropdown = true;
        Self {
            menu,
            collapse: None,
            options: MenuOptions::default(),
            icons: &[],
        }
    }
    super::menu_options!();
    crate::menus::row_icon_options!(icons);

    pub fn surface(mut self, surface: GlassSurface) -> Self {
        self.menu = self.menu.surface(surface);
        self
    }
    /// Resolve the surface at the animated position of this dropdown.
    pub fn surface_with(
        mut self,
        resolve: impl FnOnce(super::GlassPopupFrame) -> GlassSurface + 'a,
    ) -> Self {
        self.menu = self.menu.surface_with(resolve);
        self
    }
    pub fn width(mut self, width: f32) -> Self {
        self.menu = self.menu.width(width);
        self
    }
    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.menu = self.menu.corner_radius(radius);
        self
    }
    /// Padding inside the panel, scrolling with the rows.
    pub fn padding(mut self, padding: egui::Margin) -> Self {
        self.menu = self.menu.padding(padding);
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
        self.menu
            .show_with(self.options, |_, _| Vec2::ZERO, content)
    }

    /// Return the activated group/item pair. A disabled group never reports
    /// activations. By default a multi-group selection keeps the menu open.
    /// Use [Self::on_item_click] to update state before the dismissal handler
    /// runs. The returned pair is available after both callbacks.
    pub fn show(self, entries: &[DropdownEntry<'_>]) -> Option<(usize, usize)> {
        let items = entries.iter().enumerate().flat_map(|(group, entry)| {
            entry
                .items
                .iter()
                .enumerate()
                .map(move |(i, &item)| (group, i, item.enabled(entry.enabled && item.enabled)))
        });
        self.show_items(entries.len(), items)
    }

    // Indexed preferences synthesize rows as needed. Cloning the iterator for
    // measurement does not allocate a second list or visit its offscreen tail.
    pub(crate) fn show_items<'i>(
        mut self,
        groups: usize,
        items: impl Iterator<Item = (usize, usize, DropdownItem<'i>)> + Clone,
    ) -> Option<(usize, usize)> {
        let collapse = self.collapse.unwrap_or(groups <= 1);
        let mut selected = None;
        let mut item_click = self.options.item.take();
        let rtl = self.menu.rtl;
        let keyboard = self.menu.anchor.has_focus();
        if self.options.open == Some(true) {
            MenuFocus::guard_back(&self.menu.anchor.ctx, None);
        }
        let items = items.map(|(group, i, item)| {
            (
                group,
                i,
                RowContent::from(item).at(self.icons, (group, i), None),
            )
        });
        let probe = items.clone();
        self.menu.show_with(
            self.options,
            |ui, width| {
                measure_rows(
                    ui,
                    width,
                    probe.map(|(group, _, item)| (group, item, false)),
                )
            },
            |ui| {
                let palette = Colors::of(ui);
                let rows = MenuRows::new(ui, &palette, rtl);
                let mut previous = None;
                let mut focus = MenuFocus::new(ui);
                for (group, i, item) in items {
                    if previous.replace(group).is_some_and(|last| last != group) {
                        divider(ui, &palette);
                    }
                    let response = rows.show(ui, (group, i), item, None);
                    focus.observe(&response, false, false, item.selected);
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
                focus.finish(ui, keyboard, selected.is_some());
            },
        );
        selected
    }
}

type Target = (Id, Rect);

// A single pass through the enabled rows. Only adjacent targets, wraparound
// endpoints and the preferred initial target are needed for navigation.
#[derive(Default)]
pub(crate) struct MenuFocus {
    first: Option<Target>,
    last: Option<Target>,
    before: Option<Target>,
    after: Option<Target>,
    preferred: Option<([bool; 3], Target)>,
    focused: bool,
}

impl MenuFocus {
    // A controlled popup still lays out live rows when the owner declines
    // dismissal. Leave Back itself to the popup and prevent that same input
    // batch from confirming a row or entering its submenu.
    pub(crate) fn guard_back(ctx: &egui::Context, forward: Option<Key>) {
        ctx.input_mut(|input| {
            if input.focused && crate::nav::pending_discrete_back(input) == Some(true) {
                crate::menus::consume_confirmation(input);
                if let Some(key) = forward {
                    input.consume_key(Modifiers::NONE, key);
                }
            }
        });
    }

    fn key(ui: &Ui) -> Id {
        super::viewport_key(ui.ctx(), ui.layer_id().id.with("glass.focus"))
    }

    pub(crate) fn new(ui: &Ui) -> Self {
        let key = Self::key(ui);
        if let Some((pass, id)) = ui
            .data_mut(|data| data.remove_temp::<Option<(u64, Id)>>(key))
            .flatten()
            && pass + 1 == ui.ctx().cumulative_pass_nr()
        {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        Self::default()
    }

    pub(crate) fn observe(
        &mut self,
        hit: &Response,
        restore: bool,
        header: bool,
        selected: bool,
    ) -> bool {
        if !hit.enabled() {
            return false;
        }
        let target = (hit.id, hit.rect);
        self.first.get_or_insert(target);
        let priority = [!restore, header, !selected];
        if self.preferred.is_none_or(|(rank, _)| priority < rank) {
            self.preferred = Some((priority, target));
        }
        let current = hit.has_focus();
        if current {
            self.before = self.last;
            self.focused = true;
            if hit.gained_focus() {
                hit.scroll_to_me(None);
            }
            hit.ctx.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    hit.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        // The popup releases focus if dismissal is accepted.
                        escape: true,
                        ..Default::default()
                    },
                );
            });
        } else if self.focused {
            self.after.get_or_insert(target);
        }
        self.last = Some(target);
        current
    }

    pub(crate) fn finish(self, ui: &Ui, focus_on_open: bool, activated: bool) -> bool {
        if self.first.is_none() {
            return false;
        }
        let key = |key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
        let up = key(Key::ArrowUp);
        let down = key(Key::ArrowDown);
        // Navigation requests another pass. Keep a confirmed action and its
        // focus on the row that received it, even with a simultaneous arrow.
        if activated {
            return true;
        }
        let next = if up {
            self.before.or(self.last)
        } else if down {
            self.after.or(self.first)
        } else if !self.focused && focus_on_open {
            self.preferred.map(|(_, target)| target)
        } else {
            None
        };
        if let Some((id, rect)) = next {
            ui.memory_mut(|m| m.request_focus(id));
            ui.scroll_to_rect(rect, None);
            if up || down {
                // egui's end-of-pass directional search runs even after the
                // key was consumed. Restore the logical target on the next pass.
                let pass = ui.ctx().cumulative_pass_nr();
                let key = Self::key(ui);
                // On a single-pass host the menu or its viewport can disappear
                // before new() gets a chance to consume this correction.
                crate::list_popup::store_popup_state(ui.ctx(), key, Some((pass, id)), [None; 2]);
                ui.ctx().request_discard("Apply glass menu keyboard focus");
                if !ui.ctx().will_discard() {
                    ui.ctx().request_repaint();
                }
            }
            true
        } else {
            false
        }
    }
}

fn divider_size(ppp: f32) -> (f32, f32) {
    let pad = 7.75_f32.round_to_pixels(ppp);
    let thickness = 0.5_f32.round_to_pixels(ppp).max(1. / ppp);
    (2. * pad + thickness, thickness)
}

pub(crate) fn divider(ui: &mut Ui, palette: &Colors) {
    let ppp = ui.pixels_per_point();
    let (height, thickness) = divider_size(ppp);
    let inset = 20_f32.round_to_pixels(ppp);
    let (_, r) = ui.allocate_space(vec2(ui.available_width(), height));
    if !ui.clip_rect().intersect(r).is_positive() || !ui.is_visible() {
        return;
    }
    ui.painter().rect_filled(
        Rect::from_center_size(
            r.center(),
            vec2((r.width() - 2. * inset).max(0.), thickness),
        ),
        0.,
        palette.divider_line,
    );
}

// GlassPopupColumn probes at most eight direct children, including dividers.
// All rows are still laid out by the scroll area, even those outside the probe.
pub(super) const PROBE_COUNT: usize = 8;

pub(crate) fn measure_rows<'a, T: Into<RowContent<'a>>>(
    ui: &Ui,
    measure_width: bool,
    rows: impl Iterator<Item = (usize, T, bool)>,
) -> Vec2 {
    let mut size = Vec2::ZERO;
    let mut previous = None;
    let mut remaining = PROBE_COUNT;
    let styles = TextStyles::of(ui);
    let title = styles.body1.medium().line_height_for(ui);
    let summary = styles.body2.line_height_for(ui);
    let ppp = ui.pixels_per_point();
    for (group, item, arrow) in rows {
        let item = item.into();
        if previous.replace(group).is_some_and(|last| last != group) {
            size.y += divider_size(ppp).0;
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        }
        if measure_width {
            let slots = Slots::new(ppp, item, arrow);
            size.x = size.x.max(intrinsic(ui, item.data, styles, &slots));
        }
        let text = title + if item.summary.is_some() { summary } else { 0. };
        size.y += row_height(ppp, item, arrow, text);
        remaining -= 1;
        if remaining == 0 {
            break;
        }
    }
    size
}

fn row_height(ppp: f32, item: RowContent<'_>, arrow: bool, text: f32) -> f32 {
    let dp = |size: f32| size.round_to_pixels(ppp);
    let adjacent = if arrow {
        dp(32.)
    } else if item.has_icon() {
        dp(24.)
    } else {
        dp(16.)
    };
    (2. * dp(10.) + text.max(adjacent)).max(dp(44.))
}

// Compose rounds each nested padding and size modifier separately. Keep
// both the intrinsic measurement and the rendered label in the same slots.
struct Slots {
    inset: f32,
    icon: f32,
    gap: f32,
    tick: f32,
    leading: f32,
    trailing: f32,
}

impl Slots {
    fn new<'a>(ppp: f32, item: impl Into<RowContent<'a>>, arrow: bool) -> Self {
        let item = item.into();
        let dp = |n: f32| n.round_to_pixels(ppp);
        let press = dp(7.);
        let inset = press + dp(13.);
        let icon = dp(24.);
        let gap = dp(8.);
        let tick = dp(16.);
        let leading = inset + if item.has_icon() { icon + gap } else { 0. };
        let trailing = inset + (tick + gap) * if arrow { 2. } else { 1. };
        Self {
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

#[cfg(test)]
fn row_width(ui: &Ui, item: DropdownItem<'_>, arrow: bool) -> f32 {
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

#[cfg(test)]
pub(crate) fn row(
    ui: &mut Ui,
    item: DropdownItem<'_>,
    p: &Colors,
    arrow: Option<f32>,
    rtl: bool,
) -> Response {
    MenuRows::new(ui, p, rtl).draw(ui, None, item.into(), arrow, None)
}

// A typed menu shares its font metrics and palette across all rows. Keep
// keyboard targets for clipped rows without building two child Uis per item.
pub(crate) struct MenuRows<'a> {
    palette: &'a Colors,
    rtl: bool,
    styles: TextStyles,
    ppp: f32,
    title_height: f32,
    summary_height: f32,
}

impl<'a> MenuRows<'a> {
    pub(crate) fn new(ui: &Ui, palette: &'a Colors, rtl: bool) -> Self {
        let styles = TextStyles::of(ui);
        Self {
            palette,
            rtl,
            styles,
            ppp: ui.pixels_per_point(),
            title_height: styles.body1.medium().line_height_for(ui),
            summary_height: styles.body2.line_height_for(ui),
        }
    }

    pub(crate) fn show(
        &self,
        ui: &mut Ui,
        key: impl std::hash::Hash,
        item: RowContent<'_>,
        arrow: Option<f32>,
    ) -> Response {
        let id = ui.make_persistent_id(key);
        ui.add_enabled(item.enabled, |ui: &mut Ui| {
            self.draw(ui, Some(id), item, arrow, None)
        })
    }

    pub(super) fn draw(
        &self,
        ui: &mut Ui,
        id: Option<Id>,
        item: RowContent<'_>,
        arrow: Option<f32>,
        pressed: Option<Color32>,
    ) -> Response {
        let styles = self.styles;
        let p = self.palette;
        let rtl = self.rtl;
        let ppp = self.ppp;
        let dp = |size: f32| size.round_to_pixels(ppp);
        let title = styles.body1.medium();
        let title_height = self.title_height;
        let summary_height = if item.summary.is_some() {
            self.summary_height
        } else {
            0.
        };
        let text_height = title_height + summary_height;
        let height = row_height(ppp, item, arrow.is_some(), text_height);
        let (auto_id, r) = ui.allocate_space(vec2(ui.available_width(), height));
        let probe = if id.is_none() {
            super::item::RowProbe::get(ui)
        } else {
            None
        };
        if let Some(probe) = probe {
            probe.observe(r.bottom(), || {
                let slots = Slots::new(ppp, item, arrow.is_some());
                intrinsic(ui, item.data, styles, &slots)
            });
        }
        let label_layer = probe.and_then(|p| p.label_layer.get()).copied();
        let press = r.shrink2(vec2(dp(7.), 0.));
        // A background recording paints the original colors without
        // publishing focus targets or duplicate menu semantics.
        let recording = super::stacked::recording_offset(ui).is_some();
        let mut hit = if recording {
            ui.interact(Rect::NOTHING, id.unwrap_or(auto_id), Sense::hover())
        } else {
            ui.interact(press, id.unwrap_or(auto_id), Sense::click())
        };
        hit.rect = r;
        if !recording {
            crate::menus::filter_activation(ui, &mut hit);
            hit.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    hit.enabled(),
                    item.selected,
                    item.text,
                )
            });
        }
        if !ui.clip_rect().intersect(r).is_positive() || !ui.is_visible() {
            return hit;
        }
        let mut painter = ui.painter_at(r);
        if !hit.enabled() {
            painter.set_opacity(1.);
        } else if let Some(color) = super::indication::overlay(ui, &hit, p.background, pressed) {
            crate::geometry::fill_squircle(&painter, press, 15., color);
        }
        let slots = Slots::new(ppp, item, arrow.is_some());
        let tint = title_ink(
            p,
            if recording {
                item.enabled
            } else {
                hit.enabled()
            },
            item.selected,
        );
        let from_start = |dx| if rtl { r.right() - dx } else { r.left() + dx };
        // Row rounds each child's free vertical space in physical pixels.
        // egui's 1/32-point layout grid can put a half-pixel tie just below
        // the midpoint after a divider, shifting labels and checkmarks up.
        let slot_top = |slot: f32| {
            let spare = (r.height() * ppp).round() - (slot * ppp).round();
            ((r.top() * ppp).round() + (spare * 0.5).round()) / ppp
        };
        let center = |slot| slot_top(slot) + slot * 0.5;
        let leading_box = Rect::from_center_size(
            pos2(
                from_start(slots.inset + slots.icon * 0.5),
                center(slots.icon),
            ),
            Vec2::splat(slots.icon),
        );
        if let Some(color) = item.swatch_color() {
            crate::geometry::fill_squircle(&painter, leading_box, 6., color);
        } else {
            item.paint_icon(ui, &painter, leading_box, tint);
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
            if let Some(layer) = label_layer
                && crate::typography::mask::popup_title(
                    &text_painter,
                    &galley,
                    origin,
                    color,
                    layer,
                )
            {
                return;
            }
            paint_galley(&text_painter, origin, galley, color);
        };
        let top = slot_top(text_height);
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
                        center(slots.tick),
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
                    center(dp(32.)),
                ),
                vec2(slots.tick, dp(32.)),
            );
            if painter.is_visible() && painter.clip_rect().intersects(rect) {
                let angle = if rtl { 2. + turn } else { -turn } * std::f32::consts::FRAC_PI_2;
                let layer = painter.layer_id();
                let slot =
                    (angle != 0.).then(|| ui.ctx().graphics_mut(|g| g.entry(layer).next_idx()));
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
    fn controlled_back_keeps_the_current_row_and_confirmation_stays_on_its_target() {
        use std::cell::Cell;

        for icon in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|style| style.animation_time = 0.);
            let items = [
                DropdownItem::new("Default").selected(true),
                DropdownItem::new("Unavailable").enabled(false),
                DropdownItem::new("Other"),
            ];
            let entries = [DropdownEntry::new(&items)];
            let requests = Cell::new(0);
            let choices = Cell::new(0);
            let run = |keys: &[Key]| {
                let mut raw = RawInput::default();
                for &key in keys {
                    raw.events.extend([true, false].map(|pressed| Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }));
                }
                let _ = ctx.run(raw, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let anchor = ui.button("Options");
                        if !Popup::is_any_open(ctx) {
                            anchor.request_focus();
                        }
                        let dismiss = || requests.set(requests.get() + 1);
                        let choose = |index| {
                            assert_eq!(index, (0, 2));
                            choices.set(choices.get() + 1);
                        };
                        if icon {
                            crate::GlassIconDropdownMenu::new("...", "Menu", &entries)
                                .open(true)
                                .collapse_on_selection(false)
                                .on_dismiss_request(dismiss)
                                .on_item_click(choose)
                                .show_at(&anchor);
                        } else {
                            GlassDropdownPopup::new(&anchor)
                                .open(true)
                                .collapse_on_selection(false)
                                .on_dismiss_request(dismiss)
                                .on_item_click(choose)
                                .show(&entries);
                        }
                    });
                });
                ctx.memory(|m| m.focused())
            };
            run(&[]);
            let first = run(&[]).unwrap();
            run(&[Key::ArrowDown]);
            let other = run(&[]).unwrap();
            assert_ne!(first, other);
            assert_eq!(run(&[Key::Escape]), Some(other));
            assert_eq!(run(&[Key::BrowserBack, Key::Enter]), Some(other));
            assert_eq!(run(&[Key::BrowserBack, Key::Space]), Some(other));
            assert_eq!((requests.get(), choices.get()), (3, 0));
            assert_eq!(run(&[Key::Enter, Key::ArrowUp]), Some(other));
            assert_eq!((requests.get(), choices.get()), (3, 1));
            assert_eq!(run(&[Key::ArrowUp]), Some(first));
        }
    }

    #[test]
    fn intrinsic_probe_stops_at_eight_children_including_dividers() {
        let ctx = Context::default();
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let short = DropdownItem::new("I");
                let long = DropdownItem::new("A very long option beyond the measured prefix")
                    .summary("This description must not stretch the menu");
                let mut visits = 0;
                let items = (0..10_000).map(|i| {
                    visits += 1;
                    (0, if i < 8 { short } else { long }, false)
                });
                let measured = measure_rows(ui, true, items);
                assert_eq!(visits, 8);
                assert_eq!(measured.x, row_width(ui, short, false));
                let grouped = (0..9).map(|i| {
                    if i < 7 {
                        (0, short, false)
                    } else {
                        (1, long, false)
                    }
                });
                let with_divider = measure_rows(ui, true, grouped);
                assert_eq!(with_divider.x, measured.x);
                assert!(
                    (with_divider.y
                        - (measured.y * 7. / 8. + divider_size(ui.pixels_per_point()).0))
                        .abs()
                        < 0.01
                );
                let fixed = measure_rows(ui, false, std::iter::repeat_n((0, short, false), 10));
                assert_eq!(fixed, vec2(0., measured.y));
            });
        });
    }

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
    fn odd_line_box_stays_centered_after_a_fractional_density_divider() {
        let ctx = Context::default();
        let mut input = RawInput::default();
        let ppp = 1.75;
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(ppp);
        let mut offset = 0.;
        let output = ctx.run(input, |ctx| {
            CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    let colors = Colors::of(ui);
                    let mut rows = MenuRows::new(ui, &colors, false);
                    // Use an odd integral line height without depending on a host font.
                    rows.title_height = 37. / ppp;
                    let style = rows.styles.body1.medium();
                    let job = style.layout_job(ui, "Sort", Color32::WHITE, ui.available_width());
                    let galley = ui.painter().layout_job(job);
                    offset = style.galley_offset(ui, &galley).y;
                    divider(ui, &colors);
                    rows.show(ui, 0, DropdownItem::new("Sort").into(), Some(0.));
                });
        });
        let origin = output.shapes.iter().find_map(|item| match &item.shape {
            Shape::Text(t) if t.galley.text() == "Sort" => Some(t.pos.y),
            _ => None,
        });
        // 29 px divider, 92 px arrow row, 37 px label. The extra pixel is above it.
        assert!(((origin.unwrap() - offset) * ppp - (29. + 28.)).abs() < 1e-3);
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
