// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Dropdown.kt, DropdownEntriesContent.kt, CascadingMorphContent.kt
// MorphHeaderRow.kt and ListPopupColumn in ListPopup.kt (Apache-2.0).

use super::{DropdownItem, Row, RowContent, navigate};
use crate::{
    Colors, Squircle, Symbol,
    typography::{TextStyle, TextStyles},
};
use egui::{
    Color32, CursorIcon, Galley, Id, Key, Modifiers, Painter, Rect, Response, Sense, Shape, Stroke,
    Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
    emath::{GuiRounding, Rot2},
    pos2, vec2,
};
use std::sync::Arc;

mod standalone;
pub use standalone::{DropdownArrowEndAction, DropdownColors, DropdownRow};

#[cfg(test)]
mod tests;

type Index = (usize, usize);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Popup,
    Dialog,
    Primary,
    Header,
    Children,
    Standalone { dialog: bool, submenu: bool },
}

impl Mode {
    fn chevron(self, item: DropdownItem<'_>) -> bool {
        matches!(self, Self::Header | Self::Standalone { submenu: true, .. })
            || (self == Self::Primary && !item.children.is_empty())
    }

    fn dialog(self) -> bool {
        matches!(self, Self::Dialog | Self::Standalone { dialog: true, .. })
    }
}

fn icon_side(item: RowContent<'_>) -> f32 {
    if item.swatch_color().is_some() {
        24.
    } else {
        26.
    }
}

fn leading(item: RowContent<'_>, ppp: f32) -> f32 {
    if !item.has_icon() {
        return 0.;
    }
    icon_side(item).round_to_pixels(ppp) + 12.0_f32.round_to_pixels(ppp)
}

fn trailing(ppp: f32) -> f32 {
    12.0_f32.round_to_pixels(ppp) + 16.0_f32.round_to_pixels(ppp)
}

const VIEWPORT_CHILDREN: usize = 8;
// CascadingSecondaryColumn starts with the trigger header and a divider.
const SECONDARY_ROWS: usize = VIEWPORT_CHILDREN - 2;

pub(super) fn menu_width(ui: &Ui, rows: &[Row<'_>]) -> f32 {
    let (count, _) = popup_prefix(rows);
    intrinsic_width(ui, rows[..count].iter().map(|row| row.item))
}

pub(super) fn secondary_width<'a>(ui: &Ui, header: Row<'a>, children: &[Row<'a>]) -> f32 {
    let children = children.iter().take(SECONDARY_ROWS).map(|row| row.item);
    intrinsic_width(ui, std::iter::once(header.item).chain(children))
}

// Dropdown.kt and MorphHeaderRow.kt override Text's size and the title's
// weight. Keep the rest of main for both intrinsic width and wrapped layout.
fn row_styles(ui: &Ui) -> (TextStyle, TextStyle) {
    let styles = TextStyles::of(ui);
    let at_size = |font_size| TextStyle {
        font_size,
        ..styles.main
    };
    (
        at_size(styles.body1.font_size).medium(),
        at_size(styles.body2.font_size),
    )
}

fn intrinsic_width<'a>(ui: &Ui, items: impl Iterator<Item = RowContent<'a>>) -> f32 {
    let ppp = ui.pixels_per_point();
    let (title_style, summary_style) = row_styles(ui);
    let intrinsic = |style: TextStyle, text: &str| {
        let galley = style.layout_galley(ui, text, Color32::PLACEHOLDER, f32::INFINITY);
        (galley.size().x * ppp).ceil() / ppp
    };
    let edges = 2. * 20.0_f32.round_to_pixels(ppp) + trailing(ppp);
    items
        .map(|item| {
            let title = intrinsic(title_style, item.text);
            let summary = item
                .summary
                .map_or(0., |text| intrinsic(summary_style, text));
            let inner = title.max(summary) + leading(item, ppp);
            edges + inner.min(216.0_f32.round_to_pixels(ppp))
        })
        .fold(200.0_f32.round_to_pixels(ppp), f32::max)
}

pub(super) fn divider_height(ui: &Ui) -> f32 {
    let ppp = ui.pixels_per_point();
    2. * 4.0_f32.round_to_pixels(ppp) + 1.5_f32.round_to_pixels(ppp)
}

pub(super) fn draw_divider(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 0.;
    let width = ui.available_width().max(0.);
    let inset = 20.0_f32.round_to_pixels(ui.pixels_per_point());
    let (_, rect) = ui.allocate_space(vec2(width, divider_height(ui)));
    if width > 2. * inset && ui.is_rect_visible(rect) {
        ui.painter().hline(
            rect.left() + inset..=rect.right() - inset,
            rect.center().y,
            Stroke::new(1.5_f32, Colors::of(ui).divider_line),
        );
    }
}

pub(super) struct Layout {
    title_style: TextStyle,
    summary_style: TextStyle,
    title: Arc<Galley>,
    summary: Option<Arc<Galley>>,
    text_height: f32,
    text_width: f32,
    pad: f32,
    top: f32,
    body: f32,
    pub(super) height: f32,
}

impl Layout {
    pub(super) fn header(ui: &Ui, row: Row<'_>, width: f32) -> Self {
        Self::measure(ui, row.item, width, Mode::Header, true, false)
    }

    fn measure(
        ui: &Ui,
        item: RowContent<'_>,
        width: f32,
        mode: Mode,
        first: bool,
        last: bool,
    ) -> Self {
        let ppp = ui.pixels_per_point();
        let dp = |size: f32| size.round_to_pixels(ppp);
        // The dropdown dialog is full-bleed. Only the action has a separate inset.
        let pad = if mode.dialog() { dp(28.) } else { dp(20.) };
        let mut inner = width - 2. * pad - trailing(ppp);
        if !mode.dialog() {
            inner = inner.min(dp(216.));
        }
        let text_width = (inner - leading(item, ppp)).max(1. / ppp);
        let (title_style, summary_style) = row_styles(ui);
        let title = title_style.layout_galley(ui, item.text, Color32::PLACEHOLDER, text_width);
        let summary = item
            .summary
            .map(|text| summary_style.layout_galley(ui, text, Color32::PLACEHOLDER, text_width));
        let text_height = dp(title.size().y) + summary.as_ref().map_or(0., |g| dp(g.size().y));
        // An unselected leaf reserves the same space as a checked leaf.
        let mut body = text_height.max(dp(if mode.chevron(item.data) { 32. } else { 16. }));
        if item.has_icon() {
            body = body.max(dp(26.));
        }
        let mut top = dp(if first && !mode.dialog() && mode != Mode::Children {
            20.
        } else {
            12.
        });
        let bottom = dp(if last && !mode.dialog() && mode != Mode::Header {
            20.
        } else {
            12.
        });
        let mut height = top + body + bottom;
        if mode.dialog() {
            height = height.max(dp(56.));
            top = dp((height - body) * 0.5);
        }
        Self {
            title_style,
            summary_style,
            title,
            summary,
            text_height,
            text_width,
            pad,
            top,
            body,
            height,
        }
    }
}

fn group_start(rows: &[Row<'_>], i: usize) -> bool {
    i > 0 && rows[i - 1].index.0 != rows[i].index.0
}

// ListPopupColumn takes intrinsic sizes from the first eight *children*.
// A divider is a child of its own and can itself be the eighth one.
fn popup_prefix(rows: &[Row<'_>]) -> (usize, usize) {
    let mut dividers = 0;
    for i in 0..rows.len() {
        if i + dividers == VIEWPORT_CHILDREN {
            return (i, dividers);
        }
        if group_start(rows, i) {
            dividers += 1;
            if i + dividers == VIEWPORT_CHILDREN {
                return (i, dividers);
            }
        }
    }
    (rows.len(), dividers)
}

// Keep the first eight children's measured galleys only until this pass draws
// them. Rows below the viewport are measured once, as they are registered.
pub(super) struct RowList<'a> {
    rows: &'a [Row<'a>],
    mode: Mode,
    pub(super) size: Vec2,
    measured: [Option<Layout>; VIEWPORT_CHILDREN],
}

impl<'a> RowList<'a> {
    fn new(rows: &'a [Row<'a>], mode: Mode) -> Self {
        Self {
            rows,
            mode,
            size: Vec2::ZERO,
            measured: [const { None }; VIEWPORT_CHILDREN],
        }
    }

    pub(super) fn dialog(rows: &'a [Row<'a>]) -> Self {
        // Dialogs take the parent's full width and have no intrinsic size probe.
        Self::new(rows, Mode::Dialog)
    }

    pub(super) fn popup(ui: &Ui, rows: &'a [Row<'a>], limit: f32) -> Self {
        Self::new(rows, Mode::Popup).measure(ui, menu_width(ui, rows).min(limit))
    }

    pub(super) fn primary(ui: &Ui, rows: &'a [Row<'a>], width: f32) -> Self {
        Self::new(rows, Mode::Primary).measure(ui, width)
    }

    pub(super) fn children(ui: &Ui, rows: &'a [Row<'a>], width: f32) -> Self {
        Self::new(rows, Mode::Children).measure(ui, width)
    }

    fn measure(mut self, ui: &Ui, width: f32) -> Self {
        let (count, dividers) = if self.mode == Mode::Children {
            (self.rows.len().min(SECONDARY_ROWS), 0)
        } else {
            popup_prefix(self.rows)
        };
        let mut height = 0.;
        for i in 0..count {
            let layout = self.layout(ui, i, width);
            height += layout.height;
            self.measured[i] = Some(layout);
        }
        self.size = vec2(width, height + dividers as f32 * divider_height(ui));
        self
    }

    fn layout(&self, ui: &Ui, i: usize, width: f32) -> Layout {
        // The outer insets depend on the complete list, including its tail.
        Layout::measure(
            ui,
            self.rows[i].item,
            width,
            self.mode,
            i == 0,
            i + 1 == self.rows.len(),
        )
    }
}

struct RowColors {
    palette: DropdownColors,
    disabled: Color32,
    dark: bool,
}

impl RowColors {
    fn new(ui: &Ui, mode: Mode, custom: Option<DropdownColors>) -> Self {
        let theme = Colors::of(ui);
        let palette = custom.unwrap_or_else(|| {
            let mut colors = DropdownColors::from_theme(&theme, mode == Mode::Dialog);
            // The enclosing list already paints surface_container. Avoid
            // painting over it on every ordinary row, especially during fades.
            if !matches!(mode, Mode::Standalone { .. } | Mode::Dialog) {
                colors.container = Color32::TRANSPARENT;
                colors.selected_container = Color32::TRANSPARENT;
            }
            colors
        });
        Self {
            palette,
            disabled: theme.disabled_on_secondary_variant,
            dark: theme.dark,
        }
    }
}

#[derive(Clone, Copy)]
struct Ink {
    title: Color32,
    summary: Color32,
    background: Color32,
    indicator: Color32,
}

impl Ink {
    fn new(colors: &RowColors, item: DropdownItem<'_>, mode: Mode, enabled: bool) -> Self {
        // The cloned header is a back button and always uses the regular palette.
        let selected = item.selected && mode != Mode::Header;
        let palette = colors.palette;
        let resolve = |normal, active| {
            if !enabled {
                colors.disabled
            } else if selected {
                active
            } else {
                normal
            }
        };
        Self {
            title: resolve(palette.content, palette.selected_content),
            summary: resolve(palette.summary, palette.selected_summary),
            indicator: if mode.chevron(item) {
                resolve(palette.summary, palette.selected_content)
            } else {
                resolve(Color32::TRANSPARENT, palette.selected_indicator)
            },
            background: if selected {
                palette.selected_container
            } else {
                palette.container
            },
        }
    }
}

// Keep the actual variable symbol, rotating just its image mesh. The primary
// trigger stays static while the cloned header turns toward the top edge.
fn chevron(painter: &Painter, rect: Rect, tint: Color32, rtl: bool, arrow: f32) {
    let layer = painter.layer_id();
    let base = if rtl { 180. } else { 0. };
    let turn = super::CascadingPopupDefaults::arrow_rotation_degrees(rtl);
    let angle = (base + turn * arrow).to_radians();
    if angle == 0. {
        Symbol::Next.paint(painter, rect, tint);
        return;
    }
    let index = painter.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    Symbol::Next.paint(painter, rect, tint);
    painter.ctx().graphics_mut(|g| {
        g.entry(layer).mutate_shape(index, |command| {
            if let Shape::Mesh(mesh) = &mut command.shape {
                Arc::make_mut(mesh).rotate(Rot2::from_angle(angle), rect.center());
            }
        });
    });
}

impl Layout {
    fn paint(self, ui: &Ui, rect: Rect, item: RowContent<'_>, mode: Mode, ink: Ink, arrow: f32) {
        let painter = ui.painter_at(rect);
        let ppp = ui.pixels_per_point();
        let dp = |size: f32| size.round_to_pixels(ppp);
        let rtl = super::menu_rtl(ui);
        let from_start = |dx: f32| {
            if rtl {
                rect.right() - dx
            } else {
                rect.left() + dx
            }
        };
        let y = rect.top() + self.top + self.body * 0.5;
        let leading_box = |side: f32| {
            Rect::from_center_size(
                pos2(from_start(self.pad + side * 0.5), y),
                Vec2::splat(side),
            )
        };
        if let Some(color) = item.swatch_color() {
            Squircle::of(ui).fill(&painter, leading_box(dp(24.)), 6., color);
        } else if item.has_icon() {
            item.paint_icon(ui, &painter, leading_box(dp(icon_side(item))), ink.title);
        }
        let x = from_start(self.pad + leading(item, ppp));
        let start_y = y - self.text_height * 0.5;
        let label_rect = Rect::from_min_size(
            pos2(if rtl { x - self.text_width } else { x }, rect.top()),
            vec2(self.text_width, rect.height()),
        );
        let text = painter.with_clip_rect(label_rect);
        let draw = |style: TextStyle, galley: Arc<Galley>, y: f32, color| {
            let origin = pos2(if rtl { x - galley.size().x } else { x }, y);
            crate::typography::paint_galley(
                &text,
                origin + style.galley_offset(ui, &galley),
                galley,
                color,
            );
        };
        let summary_y = start_y + dp(self.title.size().y);
        draw(self.title_style, self.title, start_y, ink.title);
        if let Some(summary) = self.summary {
            draw(self.summary_style, summary, summary_y, ink.summary);
        }
        let size = dp(16.);
        let center = pos2(from_start(rect.width() - self.pad - size * 0.5), y);
        if mode.chevron(item.data) {
            let bounds = Rect::from_center_size(center, vec2(size, dp(32.)));
            chevron(&painter, bounds, ink.indicator, rtl, arrow);
        } else if item.selected {
            let check = Rect::from_center_size(center, Vec2::splat(size));
            Symbol::Ok.paint_weighted(&painter, check, ink.indicator, 700.);
        }
    }
}

// Keyboard navigation receives a highlight. The initial focus used for
// arrow-key routing should not paint an extra selected row after a tap.
fn keyboard_focus(ui: &Ui) -> bool {
    let key = crate::list_popup::viewport_key(ui.ctx(), Id::new("miuix.menu.keyboard"));
    ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false)
}

fn show_row(
    ui: &mut Ui,
    id: Id,
    item: RowContent<'_>,
    mode: Mode,
    layout: Layout,
    arrow: f32,
    colors: &RowColors,
) -> Response {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), layout.height));
    let header = mode == Mode::Header;
    let mut response = if header || item.enabled {
        // A disabled row uses one child Ui. Reserve the same auto id when
        // enabled so toggling an option never shifts its siblings' focus.
        if matches!(mode, Mode::Standalone { .. }) {
            ui.skip_ahead_auto_ids(1);
        }
        ui.interact(rect, id, Sense::click())
    } else {
        ui.new_child(UiBuilder::new().max_rect(rect).disabled())
            .interact(rect, id, Sense::click())
    };
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if matches!(mode, Mode::Standalone { .. }) && response.has_focus() {
        update_modality(ui);
    }
    if !header && mode.chevron(item.data) && response.enabled() && response.has_focus() {
        if matches!(mode, Mode::Standalone { .. }) {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                )
            });
        }
        let forward = if super::menu_rtl(ui) {
            Key::ArrowLeft
        } else {
            Key::ArrowRight
        };
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, forward)) {
            response
                .flags
                .insert(egui::response::Flags::FAKE_PRIMARY_CLICKED);
        }
    }
    super::filter_activation(ui, &mut response);
    response.widget_info(|| {
        let role = if mode.chevron(item.data) {
            WidgetType::Button
        } else {
            WidgetType::RadioButton
        };
        let mut info =
            WidgetInfo::selected(role, response.enabled(), header || item.selected, item.text);
        if let Some(summary) = item.summary {
            info.label = Some(format!("{}, {summary}", item.text));
        }
        info
    });
    #[cfg(feature = "accesskit")]
    let _ = ui.ctx().accesskit_node_builder(id, |node| {
        use egui::accesskit::{HasPopup, Role};
        super::accessibility::restrict_actions(node);
        match mode {
            Mode::Header => {
                node.set_role(Role::MenuItem);
                node.clear_toggled();
            }
            Mode::Primary if mode.chevron(item.data) => {
                node.set_role(Role::MenuItem);
                node.clear_toggled();
                node.set_has_popup(HasPopup::Menu);
                node.set_expanded(false);
            }
            Mode::Primary | Mode::Children | Mode::Popup => node.set_role(Role::MenuItemRadio),
            Mode::Dialog | Mode::Standalone { .. } => {}
        }
    });
    if ui.is_rect_visible(rect) {
        let ink = Ink::new(colors, item.data, mode, item.enabled || header);
        if ink.background != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, 0., ink.background);
        }
        // egui keeps the last hover target through PointerGone and a
        // synthesized mouse-up. A cancelled touch must not become a hover.
        let hovered = response.hovered()
            && ui.input(|i| {
                i.pointer.has_pointer()
                    && !i.any_touches()
                    && !crate::controls::pointer_cancelled(i)
            });
        let pressed = response.is_pointer_button_down_on() && response.contains_pointer();
        if response.enabled()
            && (hovered || (response.has_focus() && keyboard_focus(ui)) || pressed)
        {
            let alpha = if pressed { 26 } else { 14 };
            let color = if colors.dark {
                Color32::from_white_alpha(alpha)
            } else {
                Color32::from_black_alpha(alpha)
            };
            Squircle::of(ui).fill(ui.painter(), rect.shrink2(vec2(4., 0.)), 12., color);
        }
        layout.paint(ui, rect, item, mode, ink, arrow);
    }
    if response.enabled() {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

fn update_modality(ui: &Ui) {
    let modality = ui.input(|i| {
        i.events.iter().rev().find_map(|event| match event {
            egui::Event::Key { pressed: true, .. } => Some(true),
            egui::Event::PointerButton { .. } | egui::Event::PointerMoved(_) => Some(false),
            _ => None,
        })
    });
    if let Some(keyboard) = modality {
        let key = crate::list_popup::viewport_key(ui.ctx(), Id::new("miuix.menu.keyboard"));
        ui.data_mut(|d| d.insert_temp(key, keyboard));
    }
}

pub(super) fn draw_list(
    ui: &mut Ui,
    id: Id,
    list: &mut RowList<'_>,
    custom: Option<DropdownColors>,
) -> Option<Index> {
    let rows = list.rows;
    let mode = list.mode;
    ui.spacing_mut().item_spacing.y = 0.;
    let width = ui.available_width();
    let mut activated = None;
    let palette = RowColors::new(ui, mode, custom);
    update_modality(ui);
    // The logical row IDs may match across windows, but focus is per viewport.
    let key = crate::list_popup::viewport_key(ui.ctx(), id.with("arrow-target"));
    if let Some((pass, target)) = ui.data_mut(|d| d.remove_temp::<(u64, Index)>(key))
        && pass.wrapping_add(1) == ui.ctx().cumulative_pass_nr()
        && rows.iter().any(|r| r.item.enabled && r.index == target)
        && ui.is_enabled()
    {
        ui.memory_mut(|m| m.request_focus(id.with(target)));
    }
    for (i, row) in rows.iter().enumerate() {
        if group_start(rows, i) {
            draw_divider(ui);
        }
        let layout = list
            .measured
            .get_mut(i)
            .and_then(Option::take)
            .filter(|_| list.size.x == width)
            .unwrap_or_else(|| list.layout(ui, i, width));
        let hit = show_row(ui, id.with(row.index), row.item, mode, layout, 0., &palette);
        if !hit.enabled() {
            continue;
        }
        if hit.clicked() {
            activated = Some(row.index);
        }
        if hit.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    hit.id,
                    egui::EventFilter {
                        vertical_arrows: true,
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                )
            });
            // Moving focus requests a second pass. Do not discard an action
            // that already belongs to this pass.
            if activated.is_none() {
                navigate(ui, id, rows, i);
            }
        }
    }
    activated
}

pub(super) fn draw_header(
    ui: &mut Ui,
    id: Id,
    row: Row<'_>,
    mut layout: Layout,
    (progress, arrow): (f32, f32),
    (anchor_height, anchor_padding): (f32, f32),
    colors: Option<DropdownColors>,
) -> Response {
    ui.spacing_mut().item_spacing.y = 0.;
    let ppp = ui.pixels_per_point();
    // MorphHeaderRow interpolates in integer pixels and truncates each frame.
    let morph = |from: f32, to: f32| {
        let px = egui::lerp((from * ppp).round()..=(to * ppp).round(), progress);
        px.trunc().max(0.) / ppp
    };
    layout.top = morph(anchor_padding, layout.top);
    if anchor_height > 0. {
        layout.height = morph(anchor_height, layout.height);
    }
    let palette = RowColors::new(ui, Mode::Header, colors);
    show_row(ui, id, row.item, Mode::Header, layout, arrow, &palette)
}
