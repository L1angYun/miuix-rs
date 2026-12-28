// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from DropdownSection.kt, SpinnerSection.kt, DropdownPopupSection.kt
// and MenuSection.kt (Apache-2.0).

use super::{
    C, DropdownEntry, DropdownItem, DropdownMenu, OPTIONS, Preference, SpinnerPreference, Symbol,
    Ui, group,
};
use miuix::{IconCascadingDropdownMenu, IconDropdownMenu};

#[cfg(test)]
#[path = "preference_menu_tests.rs"]
mod tests;

const LONG: &[&str] = &[
    "Option 1",
    "Long Option 2",
    "Long Long Option 3",
    "Long Long Long Option 4",
    "Long Long Long Long Option 5",
    "Long Long Long Long Long Option 6",
    "Long Long Long Long Long Long Option 7",
    "Long Long Long Long Long Long Long Option 8",
    "Long Long Long Long Long Long Long Long Option 9",
    "Long Long Long Long Long Long Long Long Long Option 10",
    "Long Long Long Long Long Long Long Long Long Long Option 11",
    "Long Long Long Long Long Long Long Long Long Long Long Option 12",
];
const SORT: [&str; 3] = ["Name", "Date", "Size"];
const ORDER: [&str; 2] = ["Ascending", "Descending"];
const HOSTS: [&str; 2] = ["O", "W"];

#[derive(Default)]
struct Grouped {
    selected: [usize; 3],
    expanded: bool,
}

#[derive(Default)]
pub(super) struct Menus {
    dropdown: [usize; 2],
    dropdown_open: [bool; 2],
    dropdown_groups: [Grouped; 2],
    spinner: [usize; 4],
    spinner_open: [bool; 4],
    spinner_groups: [Grouped; 4],
    text: [usize; 2],
    popup: [usize; 2],
    dialog: [usize; 2],
    order: usize,
    icons: [usize; 2],
    cascades: [usize; 2],
}

fn status(open: bool) -> &'static str {
    if open { "Expanded" } else { "Collapsed" }
}

fn spinner_summary(i: usize, open: bool) -> String {
    if i >= 2 {
        format!("As Dialog ({}) ({})", HOSTS[i % 2], status(open))
    } else {
        status(open).to_owned()
    }
}

fn spinner_items() -> [DropdownItem<'static>; 4] {
    let swatches = [
        ("Red", C::from_rgb(255, 91, 41)),
        ("Green", C::from_rgb(54, 209, 103)),
        ("Blue", C::from_rgb(52, 130, 255)),
        ("Yellow", C::from_rgb(255, 178, 29)),
    ];
    std::array::from_fn(|i| {
        let (name, tint) = swatches[i];
        DropdownItem::new(OPTIONS[i]).summary(name).swatch(tint)
    })
}

fn choices(selected: usize) -> [DropdownItem<'static>; 3] {
    [
        DropdownItem::new("Name").selected(selected == 0),
        DropdownItem::new("Newest").selected(selected == 1),
        DropdownItem::new("Size (disabled)").enabled(false),
    ]
}

/// Each group owns its selection. The third also demonstrates disabled rows.
fn grouped_items<'a, const N: usize>(
    items: [DropdownItem<'a>; N],
    selected: usize,
    alternate: bool,
) -> [DropdownItem<'a>; N] {
    std::array::from_fn(|i| {
        items[i]
            .selected(i == selected)
            .enabled(!alternate || i % 2 == 0)
    })
}

impl Grouped {
    fn dropdown(&mut self, ui: &mut Ui, host: usize) {
        let [a, b, c] = self.selected;
        let a = grouped_items(
            ["Option A-1", "Option A-2"].map(DropdownItem::new),
            a,
            false,
        );
        let b = grouped_items(
            ["Option B-1", "Option B-2", "Option B-3"].map(DropdownItem::new),
            b,
            false,
        );
        let c = grouped_items(
            ["Option C-1", "Option C-2", "Option C-3", "Option C-4"].map(DropdownItem::new),
            c,
            true,
        );
        let entries = [
            DropdownEntry::new(&a),
            DropdownEntry::new(&b),
            DropdownEntry::new(&c),
        ];
        let title = format!("Grouped DropdownPref ({})", HOSTS[host]);
        let out = SpinnerPreference::from_entries(&title, &entries)
            .summary(status(self.expanded))
            .window(host == 1)
            .collapse_on_selection(false)
            .show(ui);
        self.expanded = out.expanded;
        if let Some((group, index)) = out.activated {
            self.selected[group] = index;
        }
    }

    fn spinner(&mut self, ui: &mut Ui, i: usize, items: [DropdownItem<'_>; 4]) {
        let [a, b, c] = self.selected;
        let a = grouped_items([items[0], items[1]], a, false);
        let b = grouped_items([items[2], items[3]], b, false);
        let c = grouped_items(items, c, true);
        let entries = [
            DropdownEntry::new(&a),
            DropdownEntry::new(&b),
            DropdownEntry::new(&c),
        ];
        let title = format!("Grouped SpinnerPref ({})", HOSTS[i % 2]);
        let summary = spinner_summary(i, self.expanded);
        let menu = SpinnerPreference::from_entries(&title, &entries)
            .summary(&summary)
            .window(i % 2 == 1)
            .collapse_on_selection(false);
        let out = if i >= 2 { menu.dialog("OK") } else { menu }.show(ui);
        self.expanded = out.expanded;
        if let Some((group, index)) = out.activated {
            self.selected[group] = index;
        }
    }
}

impl Menus {
    pub(super) fn new() -> Self {
        Self {
            spinner: [0, 1, 2, 3],
            ..Self::default()
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        self.dropdowns(ui);
        self.spinners(ui);
        group(ui, "Text menus", 0, |ui| {
            for (i, title) in ["OverlayDropdownMenu", "WindowDropdownMenu"]
                .into_iter()
                .enumerate()
            {
                let items = choices(self.text[i]);
                let summary = format!("Selected: {}", items[self.text[i]].text);
                ui.add(
                    DropdownMenu::from_items(title, &mut self.text[i], &items)
                        .window(i == 1)
                        .summary(&summary),
                );
            }
        });
        self.popup_examples(ui);
        self.icon_examples(ui);
    }

    fn dropdowns(&mut self, ui: &mut Ui) {
        group(ui, "Dropdown", 0, |ui| {
            for (i, host) in HOSTS.into_iter().enumerate() {
                let title = format!("DropdownPref ({host})");
                let options = if i == 0 { OPTIONS } else { LONG };
                self.dropdown_open[i] =
                    SpinnerPreference::new(&title, &mut self.dropdown[i], options)
                        .window(i == 1)
                        .summary(status(self.dropdown_open[i]))
                        .show(ui)
                        .expanded;
            }
            for (i, menu) in self.dropdown_groups.iter_mut().enumerate() {
                menu.dropdown(ui, i);
            }
            for (i, host) in HOSTS.into_iter().enumerate() {
                ui.add_enabled(
                    false,
                    SpinnerPreference::new(
                        &format!("Disabled DropdownPref ({host})"),
                        &mut 0,
                        &["Option 1"],
                    )
                    .window(i == 1),
                );
            }
        });
    }

    fn spinners(&mut self, ui: &mut Ui) {
        group(ui, "Spinner", 0, |ui| {
            let items = spinner_items();
            for (i, selected) in self.spinner.iter_mut().enumerate() {
                let title = format!("SpinnerPref ({})", HOSTS[i % 2]);
                let summary = spinner_summary(i, self.spinner_open[i]);
                let menu = SpinnerPreference::from_items(&title, selected, &items)
                    .window(i % 2 == 1)
                    .summary(&summary);
                self.spinner_open[i] = if i >= 2 { menu.dialog("OK") } else { menu }
                    .show(ui)
                    .expanded;
            }
            for (i, menu) in self.spinner_groups.iter_mut().enumerate() {
                menu.spinner(ui, i, items);
            }
            for (i, host) in HOSTS.into_iter().enumerate() {
                let disabled = [if i == 0 { "Option 5" } else { "Option 6" }];
                ui.add_enabled(
                    false,
                    SpinnerPreference::new(
                        &format!("Disabled SpinnerPref ({host})"),
                        &mut 0,
                        &disabled,
                    )
                    .window(i == 1)
                    .summary("Collapsed"),
                );
            }
        });
    }

    fn popup_examples(&mut self, ui: &mut Ui) {
        group(ui, "Dropdown Popup", 0, |ui| {
            for (i, title) in ["OverlayDropdownPopup", "WindowDropdownPopup"]
                .into_iter()
                .enumerate()
            {
                let summary = format!("Sort by {} · select to close", SORT[self.popup[i]]);
                ui.add(
                    DropdownMenu::new(title, &mut self.popup[i], &SORT)
                        .window(i == 1)
                        .max_height(300.)
                        .summary(&summary),
                );
            }
        });
        group(ui, "Dropdown Dialog", 0, |ui| {
            let summary = format!("Sort by {} · select, then Done", SORT[self.dialog[0]]);
            ui.add(
                SpinnerPreference::new("OverlayDropdownDialog", &mut self.dialog[0], &SORT)
                    .summary(&summary)
                    .show_value(false)
                    .dialog("Done")
                    .dialog_title("Sort by")
                    .collapse_on_selection(false),
            );
            let summary = format!(
                "{} · {} · select, then Done",
                SORT[self.dialog[1]], ORDER[self.order]
            );
            let sort = grouped_items(SORT.map(DropdownItem::new), self.dialog[1], false);
            let order = grouped_items(ORDER.map(DropdownItem::new), self.order, false);
            let entries = [DropdownEntry::new(&sort), DropdownEntry::new(&order)];
            let out = SpinnerPreference::from_entries("WindowDropdownDialog", &entries)
                .window(true)
                .summary(&summary)
                .show_value(false)
                .dialog("Done")
                .dialog_title("Sort and order")
                .collapse_on_selection(false)
                .show(ui);
            match out.activated {
                Some((0, index)) => self.dialog[1] = index,
                Some((1, index)) => self.order = index,
                _ => {}
            }
        });
    }

    fn icon_examples(&mut self, ui: &mut Ui) {
        group(ui, "Icon Menus", 0, |ui| {
            for (i, (title, summary, description)) in [
                (
                    "Overlay Icon Menu",
                    "Icon-triggered menu in an overlay",
                    "Open overlay icon menu",
                ),
                (
                    "Window Icon Menu",
                    "Icon-triggered menu in a separate window",
                    "Open window icon menu",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let items = choices(self.icons[i]);
                let entries = [DropdownEntry::new(&items)];
                let row = Preference::new(title).summary(summary).show(ui, |ui| {
                    IconDropdownMenu::new(Symbol::More, &entries)
                        .window(i == 1)
                        .content_description(description)
                        .show(ui)
                });
                if let Some((_, index)) = row.inner.activated {
                    self.icons[i] = index;
                }
            }
        });
        group(ui, "Cascading Menus", 0, |ui| {
            for (i, (title, summary, description)) in [
                (
                    "Overlay Cascading Menu",
                    "Icon-triggered overlay menu with submenus",
                    "Open overlay cascading menu",
                ),
                (
                    "Window Cascading Menu",
                    "Icon-triggered window menu with submenus",
                    "Open window cascading menu",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let sort = choices(self.cascades[i]);
                let items = [
                    DropdownItem::new("Sort by")
                        .summary("Open sorting options")
                        .children(&sort),
                    DropdownItem::new("Favorites").selected(self.cascades[i] == 2),
                    DropdownItem::new("Archive (disabled)").enabled(false),
                ];
                let entries = [DropdownEntry::new(&items)];
                let row = Preference::new(title).summary(summary).show(ui, |ui| {
                    IconCascadingDropdownMenu::new(Symbol::More, &entries)
                        .window(i == 1)
                        .content_description(description)
                        .show(ui)
                });
                match row.inner.activated {
                    Some((_, 0, Some(child))) => self.cascades[i] = child,
                    Some((_, 1, None)) => self.cascades[i] = 2,
                    _ => {}
                }
            }
        });
    }
}
