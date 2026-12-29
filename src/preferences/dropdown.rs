// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 Overlay/WindowDropdownPreference.kt and SpinnerPreference.kt.

use super::{
    DropdownColors, DropdownEntry, DropdownItem, DropdownMenu, DropdownResponse, Items,
    SpinnerPreference,
};
use crate::surfaces::BasicComponentColors;
use egui::{Margin, Response, Ui, Widget};

type ItemClick<'a> = Box<dyn FnOnce((usize, usize)) + 'a>;

// Keep the trigger's ink independent of the popup's DropdownColors.
macro_rules! label_options {
    ($($field:tt).+) => {
        pub fn title_color(mut self, colors: BasicComponentColors) -> Self {
            self.$($field).+ = self.$($field).+.title_color(colors);
            self
        }

        pub fn summary_color(mut self, colors: BasicComponentColors) -> Self {
            self.$($field).+ = self.$($field).+.summary_color(colors);
            self
        }

        /// Replace the visible labels. The title still names the preference.
        pub fn content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
            self.$($field).+ = self.$($field).+.content(content);
            self
        }
    };
}

/// A dropdown preference showing the current selection beside its arrow.
///
/// A single entry displays the first selected item's text. A list of groups
/// joins all selected, nonblank labels, even when it has only one group.
/// Both forms preserve the item flags and report activations through [`Self::show`].
#[must_use = "call show or add the dropdown preference to a Ui"]
pub struct DropdownPreference<'a> {
    menu: DropdownMenu<'a>,
    first_only: bool,
    on_expanded_change: Option<Box<dyn FnOnce(bool) + 'a>>,
    on_item_click: Option<ItemClick<'a>>,
}

impl<'a> DropdownPreference<'a> {
    /// An indexed list. An out-of-range selection leaves the value empty.
    pub fn new(title: &'a str, selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self::build(DropdownMenu::new(title, selected, labels), true)
    }

    /// An indexed list of labels with optional summaries and leading icons.
    pub fn from_items(
        title: &'a str,
        selected: &'a mut usize,
        items: &'a [DropdownItem<'a>],
    ) -> Self {
        Self::build(DropdownMenu::from_items(title, selected, items), true)
    }

    /// A single entry with caller-owned selection flags.
    pub fn from_entry(title: &'a str, entry: &'a DropdownEntry<'a>) -> Self {
        Self::build(DropdownMenu::from_entry(title, entry), true)
    }

    /// Show all selected labels in group order. Multiple groups keep the popup open by default.
    pub fn from_entries(title: &'a str, entries: &'a [DropdownEntry<'a>]) -> Self {
        Self::build(DropdownMenu::from_entries(title, entries), false)
    }

    fn build(mut menu: DropdownMenu<'a>, first_only: bool) -> Self {
        menu.show_value = true;
        Self {
            menu,
            first_only,
            on_expanded_change: None,
            on_item_click: None,
        }
    }

    label_options!(menu.row);
    super::row_icon_options!(menu.icons);

    /// Notify once when the panel opens or closes, including an outside dismissal.
    pub fn on_expanded_change(mut self, notify: impl FnOnce(bool) + 'a) -> Self {
        self.on_expanded_change = Some(Box::new(notify));
        self
    }

    /// Report original group and item indices, including a repeated selection.
    pub fn on_item_click(mut self, notify: impl FnOnce((usize, usize)) + 'a) -> Self {
        self.on_item_click = Some(Box::new(notify));
        self
    }

    /// Hide the selected label while preserving the arrow and popup selection.
    pub fn show_value(mut self, show: bool) -> Self {
        self.menu.show_value = show;
        self
    }

    pub fn colors(mut self, colors: DropdownColors) -> Self {
        self.menu = self.menu.colors(colors);
        self
    }

    pub fn summary(mut self, summary: &'a str) -> Self {
        self.menu = self.menu.summary(summary);
        self
    }

    pub fn inside_margin(mut self, margin: Margin) -> Self {
        self.menu = self.menu.inside_margin(margin);
        self
    }

    pub fn start_action(mut self, action: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.menu = self.menu.start_action(action);
        self
    }

    pub fn bottom_action(mut self, action: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.menu = self.menu.bottom_action(action);
        self
    }

    pub fn back_progress(mut self, progress: f32) -> Self {
        self.menu = self.menu.back_progress(progress);
        self
    }

    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.menu = self.menu.render_in_root_scaffold(root);
        self
    }

    pub fn max_height(mut self, height: f32) -> Self {
        self.menu = self.menu.max_height(height);
        self
    }

    pub fn collapse_on_selection(mut self, collapse: bool) -> Self {
        self.menu = self.menu.collapse_on_selection(collapse);
        self
    }

    pub fn window(mut self, enabled: bool) -> Self {
        self.menu = self.menu.window(enabled);
        self
    }

    fn value_override(&self) -> Option<&'a str> {
        if !self.first_only || !self.menu.show_value {
            return None;
        }
        // The single-entry overload checks isNullOrEmpty, not isBlank.
        // A selected empty label must not fall through to the next item.
        let text = match self.menu.items {
            Items::Labels(labels) => self
                .menu
                .selected
                .as_deref()
                .and_then(|&i| labels.get(i).copied()),
            Items::Single(items) => self
                .menu
                .selected
                .as_deref()
                .and_then(|&i| items.get(i))
                .map(|item| item.text),
            Items::Groups(groups) => groups
                .first()
                .and_then(|g| g.items.iter().find(|item| item.selected))
                .map(|item| item.text),
        };
        Some(text.unwrap_or_default())
    }

    /// Returns the row response, expanded state and original group/item indices.
    pub fn show(self, ui: &mut Ui) -> DropdownResponse {
        let value = self.value_override();
        let mut previous = false;
        let observer = self.on_expanded_change.is_some().then_some(&mut previous);
        let result = self.menu.show_with_value(ui, value, observer);
        if let (Some(index), Some(notify)) = (result.activated, self.on_item_click) {
            notify(index);
        }
        if previous != result.expanded
            && let Some(notify) = self.on_expanded_change
        {
            notify(result.expanded);
        }
        result
    }
}

impl Widget for DropdownPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

impl<'a> DropdownMenu<'a> {
    label_options!(row);

    /// One group of action items, preserving its group-level enabled state.
    pub fn from_entry(title: &'a str, entry: &'a DropdownEntry<'a>) -> Self {
        Self::from_entries(title, std::slice::from_ref(entry))
    }
}

impl<'a> SpinnerPreference<'a> {
    label_options!(0.row);

    /// A spinner uses all selected nonblank labels even for one entry.
    pub fn from_entry(title: &'a str, entry: &'a DropdownEntry<'a>) -> Self {
        Self::from_entries(title, std::slice::from_ref(entry))
    }
}
