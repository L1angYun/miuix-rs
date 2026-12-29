// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Dropdown.kt (Apache-2.0).

use super::{Layout, Mode, RowColors, show_row};
use crate::{Colors, DropdownItem};
use egui::{Color32, Response, Ui, Widget};

/// Row colors shared by standalone choices, menus, and spinner dialogs.
/// Disabled text and indicators use the theme's disabled action color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropdownColors {
    pub content: Color32,
    pub summary: Color32,
    pub container: Color32,
    pub selected_content: Color32,
    pub selected_summary: Color32,
    pub selected_container: Color32,
    pub selected_indicator: Color32,
}

impl DropdownColors {
    pub fn of(ui: &Ui) -> Self {
        Self::from_theme(&Colors::of(ui), false)
    }

    pub fn dialog(ui: &Ui) -> Self {
        Self::from_theme(&Colors::of(ui), true)
    }

    pub(super) fn from_theme(theme: &Colors, dialog: bool) -> Self {
        let selected = if dialog {
            theme.on_tertiary_container
        } else {
            theme.primary
        };
        Self {
            content: theme.on_surface_container,
            summary: theme.on_surface_variant_summary,
            container: if dialog {
                Color32::TRANSPARENT
            } else {
                theme.surface_container
            },
            selected_content: selected,
            selected_summary: selected,
            selected_container: if dialog {
                theme.tertiary_container
            } else {
                theme.surface_container
            },
            selected_indicator: selected,
        }
    }
}

impl<'a> From<&'a str> for DropdownItem<'a> {
    fn from(text: &'a str) -> Self {
        Self::new(text)
    }
}

/// One selectable dropdown option, without a trigger, popup, or implicit dismissal.
/// The caller owns the selection and can use the returned response to open a submenu.
///
/// ```
/// # fn choices(ui: &mut egui::Ui, selected: &mut usize) {
/// use miuix::{DropdownItem, DropdownRow};
/// let options = [DropdownItem::new("Auto").summary("Recommended"), DropdownItem::new("Manual")];
/// for (index, item) in options.iter().enumerate() {
///     let row = DropdownRow::new(*item).position(index, options.len()).selected(*selected == index);
///     if ui.add(row).clicked() {
///         *selected = index;
///     }
/// }
/// # }
/// ```
#[must_use = "add the option with ui.add(...)"]
pub struct DropdownRow<'a> {
    item: DropdownItem<'a>,
    custom: Option<crate::DropdownIconPainter<'a>>,
    first: bool,
    last: bool,
    dialog: bool,
    submenu: bool,
    colors: Option<DropdownColors>,
}

impl<'a> DropdownRow<'a> {
    /// Accept a text label or a complete item. A single row has both outer insets.
    pub fn new(item: impl Into<DropdownItem<'a>>) -> Self {
        Self {
            custom: None,
            item: item.into(),
            first: true,
            last: true,
            dialog: false,
            submenu: false,
            colors: None,
        }
    }

    /// Zero-based position among all visible choices, excluding dividers.
    pub fn position(mut self, index: usize, count: usize) -> Self {
        self.first = index == 0 && count > 0;
        self.last = count.checked_sub(1) == Some(index);
        self
    }

    /// Override the outer insets, for instance when composing separate groups.
    pub fn edges(mut self, first: bool, last: bool) -> Self {
        self.first = first;
        self.last = last;
        self
    }

    /// Draw the leading icon in the existing row, preserving its input and semantics.
    pub fn icon_content(mut self, paint: crate::DropdownIconPainter<'a>) -> Self {
        self.custom = Some(paint);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.item.selected = selected;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.item.enabled = enabled;
        self
    }

    /// Apply the uniform dialog insets and minimum height. Use
    /// [DropdownColors::dialog] for the matching dialog selection colors.
    pub fn dialog_mode(mut self, dialog: bool) -> Self {
        self.dialog = dialog;
        self
    }

    /// Use a directional chevron and a button role in place of a radio choice.
    /// The forward arrow key activates a focused submenu trigger.
    pub fn has_submenu(mut self, submenu: bool) -> Self {
        self.submenu = submenu;
        self
    }

    pub fn colors(mut self, colors: DropdownColors) -> Self {
        self.colors = Some(colors);
        self
    }
}

impl Widget for DropdownRow<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        self.item.enabled &= crate::nav::paint_enabled(ui);
        let mode = Mode::Standalone {
            dialog: self.dialog,
            submenu: self.submenu,
        };
        let palette = RowColors::new(ui, mode, self.colors);
        let item = crate::menus::RowContent {
            data: self.item,
            custom: self.custom,
        };
        let layout = Layout::measure(ui, item, ui.available_width(), mode, self.first, self.last);
        let id = ui.next_auto_id();
        show_row(ui, id, item, mode, layout, 0., &palette)
    }
}

/// The decorative up/down icon used in dropdown preference end slots.
/// The returned response bounds are also suitable for anchoring a [crate::ListPopup].
#[must_use = "add the arrow with ui.add(...)"]
pub struct DropdownArrowEndAction(Color32);

impl DropdownArrowEndAction {
    pub fn new(action_color: Color32) -> Self {
        Self(action_color)
    }
}

impl Widget for DropdownArrowEndAction {
    fn ui(self, ui: &mut Ui) -> Response {
        crate::preferences::end_actions::dropdown_arrow(ui, self.0)
    }
}
