// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Dropdown.kt, OverlayDropdownMenu.kt, OverlaySpinnerPreference.kt,
// DropdownEntriesContent.kt, ListPopupLayout.kt and PopupPointerInput.kt
// in compose-miuix-ui/miuix.

//! Dropdown actions and spinner preferences with caller-owned selections.
//!
//! ```
//! use miuix::menus::{DropdownMenu, SpinnerPreference};
//! fn preferences(ui: &mut egui::Ui, sort: &mut usize, theme: &mut usize) {
//!     ui.add(DropdownMenu::new("Sort", sort, &["Date", "Name"]));
//!     ui.add(SpinnerPreference::new("Theme", theme, &["System", "Light", "Dark"]));
//! }
//! ```

use crate::{Button, Dialog, Palette, Preference, Symbol, geometry::fill_squircle};
use egui::{
    Color32, CursorIcon, FontId, Frame, Id, Key, Modifiers, Popup, PopupCloseBehavior, Rect,
    Response, ScrollArea, Sense, Stroke, Ui, Widget, WidgetInfo, WidgetType, emath::RectAlign,
    pos2, vec2,
};

/// An option with an optional leading symbol and second line.
#[derive(Clone, Copy, Debug)]
pub struct DropdownItem<'a> {
    pub text: &'a str,
    pub summary: Option<&'a str>,
    pub icon: Option<Symbol>,
    pub enabled: bool,
    /// Used by grouped menus. Indexed spinners derive selection from the bound index.
    pub selected: bool,
}

impl<'a> DropdownItem<'a> {
    pub const fn new(text: &'a str) -> Self {
        Self {
            text,
            summary: None,
            icon: None,
            enabled: true,
            selected: false,
        }
    }

    pub const fn summary(mut self, summary: &'a str) -> Self {
        self.summary = Some(summary);
        self
    }

    pub const fn icon(mut self, icon: Symbol) -> Self {
        self.icon = Some(icon);
        self
    }

    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

/// A visual group in the popup. Disabling the group disables every item.
#[derive(Clone, Copy, Debug)]
pub struct DropdownEntry<'a> {
    pub items: &'a [DropdownItem<'a>],
    pub enabled: bool,
}

impl<'a> DropdownEntry<'a> {
    pub const fn new(items: &'a [DropdownItem<'a>]) -> Self {
        Self {
            items,
            enabled: true,
        }
    }

    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Details returned by both menus' `show` methods.
pub struct DropdownResponse {
    pub response: Response,
    /// Original (group, item) indices, including a click on the current selection.
    pub activated: Option<(usize, usize)>,
    pub expanded: bool,
}

#[derive(Clone, Copy)]
enum Items<'a> {
    Labels(&'a [&'a str]),
    Single(&'a [DropdownItem<'a>]),
    Groups(&'a [DropdownEntry<'a>]),
}

#[derive(Clone, Copy)]
struct Row<'a> {
    index: (usize, usize),
    item: DropdownItem<'a>,
}

impl<'a> Items<'a> {
    // Skip empty entries without renumbering the indices reported to the caller.
    fn rows(self, selected: Option<usize>) -> impl Iterator<Item = Row<'a>> {
        let groups = match self {
            Self::Groups(entries) => entries.len(),
            _ => 1,
        };
        (0..groups).flat_map(move |group| {
            let count = match self {
                Self::Labels(labels) => labels.len(),
                Self::Single(items) => items.len(),
                Self::Groups(entries) => entries[group].items.len(),
            };
            (0..count).map(move |i| {
                let mut item = match self {
                    Self::Labels(labels) => DropdownItem::new(labels[i]),
                    Self::Single(items) => items[i],
                    Self::Groups(entries) => {
                        let entry = entries[group];
                        let item = entry.items[i];
                        item.enabled(item.enabled && entry.enabled)
                    }
                };
                if let Some(index) = selected {
                    item.selected = i == index;
                }
                Row {
                    index: (group, i),
                    item,
                }
            })
        })
    }
}

/// A Miuix preference row that opens a dropdown. Wrap in `ui.add_enabled` to disable.
#[must_use = "call show or add the menu to a Ui"]
pub struct DropdownMenu<'a> {
    title: &'a str,
    summary: Option<&'a str>,
    selected: Option<&'a mut usize>,
    items: Items<'a>,
    show_value: bool,
    collapse: bool,
    height: f32,
    dialog: Option<&'a str>,
}

impl<'a> DropdownMenu<'a> {
    /// One group of labels. The selected index changes only on activation.
    pub fn new(title: &'a str, selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self::build(title, Some(selected), Items::Labels(labels))
    }

    pub fn from_items(
        title: &'a str,
        selected: &'a mut usize,
        items: &'a [DropdownItem<'a>],
    ) -> Self {
        Self::build(title, Some(selected), Items::Single(items))
    }

    /// Supply selection flags for independent groups and handle `show(ui).activated`.
    pub fn from_entries(title: &'a str, entries: &'a [DropdownEntry<'a>]) -> Self {
        Self::build(title, None, Items::Groups(entries))
    }

    fn build(title: &'a str, selected: Option<&'a mut usize>, items: Items<'a>) -> Self {
        Self {
            title,
            selected,
            items,
            summary: None,
            show_value: false,
            collapse: !matches!(items, Items::Groups(entries) if entries.len() > 1),
            height: f32::INFINITY,
            dialog: None,
        }
    }

    pub fn summary(mut self, text: &'a str) -> Self {
        self.summary = Some(text);
        self
    }

    pub fn max_height(mut self, height: f32) -> Self {
        if height.is_finite() && height > 0.0 {
            self.height = height;
        }
        self
    }

    /// Defaults to true for a single group and false for multiple groups.
    pub fn collapse_on_selection(mut self, collapse: bool) -> Self {
        self.collapse = collapse;
        self
    }

    pub fn show(self, ui: &mut Ui) -> DropdownResponse {
        let index = self.selected.as_deref().copied();
        let has_items = self.items.rows(index).next().is_some();
        let mut value = String::new();
        if self.show_value {
            for row in self
                .items
                .rows(index)
                .filter(|r| r.item.selected && !r.item.text.trim().is_empty())
            {
                if !value.is_empty() {
                    value.push('\n');
                }
                value.push_str(row.item.text);
            }
        }
        let mut preference = Preference::new(self.title).clickable();
        if let Some(summary) = self.summary {
            preference = preference.summary(summary);
        }
        let mut response = ui
            .add_enabled_ui(has_items, |ui| {
                preference.show(ui, |ui| end_action(ui, &value)).response
            })
            .inner;
        let id = Popup::default_response_id(&response);
        let ctx = ui.ctx();
        let enabled = has_items && response.enabled();
        let mut activated = None;
        let dialog_id = id.with("dialog");
        let mut expanded = if self.dialog.is_some() {
            let was_open = ctx.data(|d| d.get_temp::<bool>(dialog_id)).unwrap_or(false);
            enabled && (was_open != response.clicked())
        } else {
            if !enabled {
                Popup::close_id(ctx, id);
            } else if response.clicked() {
                Popup::toggle_id(ctx, id);
            }
            enabled && Popup::is_id_open(ctx, id)
        };
        if expanded {
            let rows: Vec<_> = self.items.rows(index).collect();
            if response.clicked()
                && let Some(start) = rows
                    .iter()
                    .find(|r| r.item.selected && r.item.enabled)
                    .or_else(|| rows.iter().find(|r| r.item.enabled))
            {
                ctx.memory_mut(|m| m.request_focus(id.with(start.index)));
            }
            // egui routes each new press using the previous pass's widget rectangles.
            // Resolve dismissal before registering any popup widgets. Unlike Compose's
            // fading popup there is no exit layer to paint here, so neither rows nor
            // the outside-tap target should survive into the next hit test.
            let mut close = false;
            if self.dialog.is_none() && !response.clicked() {
                close = popup_dismissed(ctx, id);
                if !close && self.collapse {
                    activated = popup_activation(ctx, id, &rows);
                    close = activated.is_some();
                }
            }
            if let Some(cancel) = self.dialog {
                let modal = Dialog::new(self.title).id(dialog_id).show(ctx, |ui| {
                    activated = draw_rows(ui, id, &rows, true);
                    ui.add_space(12.0);
                    ui.add(Button::new(cancel).width(ui.available_width()))
                        .clicked()
                });
                close = modal.inner || modal.should_close();
            } else if !close {
                let available = ctx.screen_rect().size() - vec2(24.0, 24.0);
                let width = menu_width(ui, &rows).min(available.x.max(1.0));
                let p = Palette::of(ui);
                let frame = Frame::NONE
                    .fill(p.surface_container)
                    .corner_radius(16)
                    .shadow(egui::epaint::Shadow {
                        blur: 24,
                        offset: [0, 4],
                        color: Color32::from_black_alpha(32),
                        ..Default::default()
                    });
                Popup::from_response(&response)
                    .open_memory(None)
                    .align(RectAlign::BOTTOM_END)
                    .align_alternatives(&[RectAlign::TOP_END])
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                    .width(width)
                    .frame(frame)
                    .show(|ui| {
                        block_popup_background(ui, id);
                        ui.set_width(width);
                        activated = ScrollArea::vertical()
                            .max_height(self.height.min(available.y).max(1.0))
                            .auto_shrink([false, true])
                            .show(ui, |ui| draw_rows(ui, id, &rows, false))
                            .inner;
                    });
            }
            if close || (self.collapse && activated.is_some()) {
                Popup::close_id(ctx, id);
                expanded = false;
                response.request_focus();
            }
        }
        if self.dialog.is_some() {
            ui.data_mut(|d| d.insert_temp(dialog_id, expanded));
        } else {
            expanded = enabled && Popup::is_id_open(ctx, id);
        }
        if let Some((_, i)) = activated {
            if let Some(selected) = self.selected {
                if *selected != i {
                    *selected = i;
                    response.mark_changed();
                }
            } else {
                response.mark_changed();
            }
            ctx.request_repaint();
        }
        DropdownResponse {
            response,
            activated,
            expanded,
        }
    }
}

/// Call before `Popup::show` for an already open, single-panel list popup.
pub(crate) fn popup_dismissed(ctx: &egui::Context, id: Id) -> bool {
    ctx.input(|i| i.key_pressed(Key::Escape))
        || ctx.read_response(id).is_some_and(|r| r.clicked_elsewhere())
}

/// Register behind the rows on the popup layer. The dismissing tap belongs to
/// this popup and must not also click a control underneath it. No keyboard focus.
pub(crate) fn block_popup_background(ui: &Ui, id: Id) {
    ui.interact(ui.ctx().screen_rect(), id.with("dismiss"), Sense::CLICK);
}

fn popup_activation(ctx: &egui::Context, id: Id, rows: &[Row<'_>]) -> Option<(usize, usize)> {
    let target = ctx
        .interaction_snapshot(|i| i.clicked)
        .or_else(|| ctx.memory(|m| m.focused()))?;
    if !ctx.read_response(target)?.clicked() {
        return None;
    }
    rows.iter()
        .find(|row| row.item.enabled && id.with(row.index) == target)
        .map(|row| row.index)
}

impl Widget for DropdownMenu<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

/// A dropdown with a trailing value. An optional dialog presents the same options.
#[must_use = "call show or add the spinner to a Ui"]
pub struct SpinnerPreference<'a>(DropdownMenu<'a>);

impl<'a> SpinnerPreference<'a> {
    pub fn new(title: &'a str, selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self(DropdownMenu::new(title, selected, labels)).show_value(true)
    }

    pub fn from_items(
        title: &'a str,
        selected: &'a mut usize,
        items: &'a [DropdownItem<'a>],
    ) -> Self {
        Self(DropdownMenu::from_items(title, selected, items)).show_value(true)
    }

    pub fn from_entries(title: &'a str, entries: &'a [DropdownEntry<'a>]) -> Self {
        Self(DropdownMenu::from_entries(title, entries)).show_value(true)
    }

    pub fn summary(mut self, text: &'a str) -> Self {
        self.0 = self.0.summary(text);
        self
    }

    pub fn show_value(mut self, show: bool) -> Self {
        self.0.show_value = show;
        self
    }

    pub fn max_height(mut self, height: f32) -> Self {
        self.0 = self.0.max_height(height);
        self
    }

    pub fn collapse_on_selection(mut self, collapse: bool) -> Self {
        self.0.collapse = collapse;
        self
    }

    /// Present the options in a centered Miuix dialog with a dismiss button.
    pub fn dialog(mut self, dismiss_label: &'a str) -> Self {
        self.0.dialog = Some(dismiss_label);
        self
    }

    pub fn show(self, ui: &mut Ui) -> DropdownResponse {
        self.0.show(ui)
    }
}

impl Widget for SpinnerPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

fn end_action(ui: &mut Ui, value: &str) {
    let p = Palette::of(ui);
    ui.spacing_mut().item_spacing.x = 0.0;
    let color = if !crate::nav::paint_enabled(ui) {
        p.disabled_on_secondary_variant
    } else if p.dark {
        Color32::from_white_alpha(102)
    } else {
        Color32::from_black_alpha(102)
    };
    let (arrow, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
    Symbol::CallOutMenu.paint_weighted(
        ui.painter(),
        Rect::from_center_size(arrow.center(), vec2(14.0, 32.0)),
        color,
        250.0,
    );
    if !value.is_empty() {
        let galley = ui
            .painter()
            .layout_no_wrap(value.into(), FontId::proportional(14.0), color);
        let width = (galley.size().x + 8.0).min(ui.available_width().max(0.0));
        let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
        ui.painter_at(rect).galley(
            arrow.left_center() - vec2(8.0 + galley.size().x, galley.size().y * 0.5),
            galley,
            color,
        );
    }
}

fn menu_width(ui: &Ui, rows: &[Row<'_>]) -> f32 {
    let measure = |s: &str, size| {
        ui.painter()
            .layout_no_wrap(s.into(), FontId::proportional(size), Color32::WHITE)
            .size()
            .x
    };
    rows.iter()
        .map(|r| {
            let label =
                measure(r.item.text, 16.0).max(r.item.summary.map_or(0.0, |s| measure(s, 14.0)));
            let icon = if r.item.icon.is_some() { 38.0 } else { 0.0 };
            (label.ceil() + icon).min(216.0) + 68.0
        })
        .fold(200.0, f32::max)
}

fn draw_rows(ui: &mut Ui, id: Id, rows: &[Row<'_>], dialog: bool) -> Option<(usize, usize)> {
    ui.spacing_mut().item_spacing.y = 0.0;
    let p = Palette::of(ui);
    let mut activated = None;
    let width = ui.available_width();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 && row.index.0 != rows[i - 1].index.0 {
            let (_, divider) = ui.allocate_space(vec2(width, 9.5));
            let inset = 20.0_f32.min(width * 0.2);
            ui.painter().hline(
                divider.left() + inset..=divider.right() - inset,
                divider.center().y,
                Stroke::new(1.5_f32, p.divider),
            );
        }
        let item = row.item;
        let top = if !dialog && i == 0 { 20.0 } else { 12.0 };
        let bottom = if !dialog && i + 1 == rows.len() {
            20.0
        } else {
            12.0
        };
        let pad = if dialog { 4.0 } else { 20.0 };
        let icon: f32 = if item.icon.is_some() { 38.0 } else { 0.0 };
        let text_width = (width - pad * 2.0 - icon - 28.0).max(1.0);
        let ink = if !item.enabled {
            p.disabled_on_secondary_variant
        } else if item.selected {
            p.primary
        } else {
            p.on_surface_container
        };
        let muted = if item.selected || !item.enabled {
            ink
        } else {
            p.foreground_variant
        };
        let title = ui.painter().layout(
            item.text.into(),
            FontId::proportional(16.0),
            ink,
            text_width,
        );
        let summary = item.summary.map(|text| {
            ui.painter()
                .layout(text.into(), FontId::proportional(14.0), muted, text_width)
        });
        let text_height = title.size().y + summary.as_ref().map_or(0.0, |g| g.size().y);
        let height =
            (text_height.max(icon.min(26.0)) + top + bottom).max(if dialog { 56.0 } else { 0.0 });
        let (_, rect) = ui.allocate_space(vec2(width, height));
        let sense = if item.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(rect, id.with(row.index), sense);
        response.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::RadioButton,
                item.enabled,
                item.selected,
                item.text,
            )
        });
        if dialog && item.selected {
            fill_squircle(
                ui.painter(),
                rect,
                12.0,
                p.primary.gamma_multiply(if p.dark { 0.18 } else { 0.10 }),
            );
        }
        if item.enabled {
            if response.clicked() {
                activated = Some(row.index);
            }
            if response.has_focus() {
                if response.gained_focus() {
                    response.scroll_to_me(None);
                }
                navigate(ui, id, rows, i);
            }
            if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
                let alpha = if response.is_pointer_button_down_on() {
                    26
                } else {
                    14
                };
                let color = if p.dark {
                    Color32::from_white_alpha(alpha)
                } else {
                    Color32::from_black_alpha(alpha)
                };
                fill_squircle(ui.painter(), rect.shrink2(vec2(4.0, 0.0)), 12.0, color);
            }
            response.on_hover_cursor(CursorIcon::PointingHand);
        }
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let painter = ui.painter_at(rect);
        let y = rect.center().y + (top - bottom) * 0.5;
        if let Some(symbol) = item.icon {
            symbol.paint(
                &painter,
                Rect::from_center_size(pos2(rect.left() + pad + 13.0, y), vec2(26.0, 26.0)),
                ink,
            );
        }
        let pos = pos2(rect.left() + pad + icon, y - text_height * 0.5);
        let second = pos + vec2(0.0, title.size().y);
        painter.galley(pos, title, ink);
        if let Some(summary) = summary {
            painter.galley(second, summary, muted);
        }
        if item.selected {
            let check = Rect::from_center_size(pos2(rect.right() - pad - 8.0, y), vec2(16.0, 16.0));
            Symbol::Ok.paint_weighted(&painter, check, ink, 700.0);
        }
    }
    activated
}

fn navigate(ui: &Ui, id: Id, rows: &[Row<'_>], current: usize) {
    let reverse = if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp)) {
        true
    } else if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown)) {
        false
    } else {
        return;
    };
    let n = rows.len();
    for step in 1..=n {
        let next = if reverse {
            (current + n - step) % n
        } else {
            (current + step) % n
        };
        if rows[next].item.enabled {
            ui.memory_mut(|m| m.request_focus(id.with(rows[next].index)));
            break;
        }
    }
}

#[cfg(test)]
mod touch_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, PointerButton, Pos2, RawInput};

    #[test]
    fn grouped_items_preserve_indices_and_combine_enabled_flags() {
        let muted = [DropdownItem::new("Muted").selected(true)];
        let remaining = [
            DropdownItem::new("Locked").enabled(false),
            DropdownItem::new("Available"),
        ];
        let entries = [
            DropdownEntry::new(&[]),
            DropdownEntry::new(&muted).enabled(false),
            DropdownEntry::new(&remaining),
        ];
        let menu = DropdownMenu::from_entries("Sound", &entries);
        assert!(!menu.collapse);
        let rows: Vec<_> = menu.items.rows(None).collect();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].index, (1, 0));
        assert!(rows[0].item.selected && !rows[0].item.enabled);
        assert!(!rows[1].item.enabled);
        assert!(rows[2].item.enabled);
        assert_eq!(rows[2].index, (2, 1));
    }

    #[test]
    fn empty_and_disabled_rows_do_not_rewrite_the_index() {
        let mut index = 7;
        let _ = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let empty = SpinnerPreference::new("Empty", &mut index, &[]).show(ui);
                assert!(!empty.response.enabled());
                assert!(!empty.expanded);
                let disabled =
                    ui.add_enabled(false, DropdownMenu::new("Mode", &mut index, &["Auto"]));
                assert!(!disabled.enabled());
                assert!(!disabled.changed());
            });
        });
        assert_eq!(index, 7);
    }

    fn frame(
        ctx: &Context,
        index: &mut usize,
        dialog: bool,
        events: Vec<Event>,
    ) -> DropdownResponse {
        let mut result = None;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(440.0, 600.0))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let items = [
                    DropdownItem::new("System").icon(Symbol::Settings),
                    DropdownItem::new("Unavailable").enabled(false),
                    DropdownItem::new("Dark").summary("Always use dark colors"),
                ];
                let spinner = SpinnerPreference::from_items("Theme", index, &items);
                let spinner = if dialog {
                    spinner.dialog("Cancel")
                } else {
                    spinner
                };
                result = Some(spinner.show(ui));
            });
        });
        result.unwrap()
    }

    fn click(ctx: &Context, index: &mut usize, dialog: bool, pos: Pos2) -> DropdownResponse {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(
            ctx,
            index,
            dialog,
            vec![Event::PointerMoved(pos), button(true)],
        );
        frame(ctx, index, dialog, vec![button(false)])
    }

    #[test]
    fn popup_and_dialog_commit_only_enabled_options() {
        for dialog in [false, true] {
            let ctx = Context::default();
            let mut index = 0;
            let row = frame(&ctx, &mut index, dialog, vec![]).response;
            let id = Popup::default_response_id(&row);
            assert!(click(&ctx, &mut index, dialog, row.rect.center()).expanded);
            for _ in 0..2 {
                frame(&ctx, &mut index, dialog, vec![]);
            }
            let center = |i: usize| {
                ctx.read_response(id.with((0usize, i)))
                    .unwrap()
                    .rect
                    .center()
            };
            let disabled = click(&ctx, &mut index, dialog, center(1));
            assert!(disabled.expanded);
            assert!(disabled.activated.is_none());
            assert_eq!(index, 0);
            let selected = click(&ctx, &mut index, dialog, center(2));
            assert_eq!(selected.activated, Some((0, 2)));
            assert!(!selected.expanded);
            assert!(selected.response.changed());
            assert_eq!(index, 2);
        }
    }
}
