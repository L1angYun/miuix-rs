// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from OverlayDropdownPopup.kt and WindowDropdownPopup.kt (Apache-2.0).

use super::{
    DropdownColors, DropdownEntry, DropdownResponse, Items, Options, filter_activation,
    menu_feedback, show_options,
};
use crate::{ListPopup, list_popup::Visibility};
use egui::{Response, Ui};

type ItemClick<'a> = dyn FnOnce((usize, usize)) + 'a;

/// A grouped dropdown attached to an existing widget. Call [Self::show] every
/// frame, including during dismissal. The caller owns the selection.
///
/// ```
/// use miuix::{DropdownEntry, DropdownItem, OverlayDropdownPopup};
/// fn context_menu(ui: &mut egui::Ui, visible: &mut bool) {
///     let anchor = ui.button("Document");
///     if miuix::context_menu_requested(&anchor) {
///         *visible = true;
///     }
///     let items = [DropdownItem::new("Copy"), DropdownItem::new("Rename")];
///     let entries = [DropdownEntry::new(&items)];
///     let result = OverlayDropdownPopup::new(&anchor, &entries)
///         .visible(*visible)
///         .on_dismiss_request(|| *visible = false)
///         .show(ui);
///     if result.activated == Some((0, 0)) {
///         ui.ctx().copy_text("Document".into());
///     }
/// }
/// ```
#[must_use = "Call show every frame"]
pub struct DropdownPopup<'a> {
    response: Response,
    entries: &'a [DropdownEntry<'a>],
    visibility: Visibility<'a>,
    window: bool,
    root_scaffold: bool,
    collapse: bool,
    colors: Option<DropdownColors>,
    icons: &'a [crate::DropdownIcon<'a>],
    max_height: f32,
    back: f32,
    item_click: Option<Box<ItemClick<'a>>>,
    dismiss: Option<Box<dyn FnOnce() + 'a>>,
    finished: Option<Box<dyn FnOnce() + 'a>>,
}

/// The default overlay host for [DropdownPopup].
pub type OverlayDropdownPopup<'a> = DropdownPopup<'a>;

impl<'a> DropdownPopup<'a> {
    /// By default a primary click toggles the popup. Single-group menus
    /// collapse on selection, while multiple groups allow repeated choices.
    pub fn new(anchor: &Response, entries: &'a [DropdownEntry<'a>]) -> Self {
        Self {
            response: anchor.clone(),
            entries,
            visibility: Visibility::Automatic,
            window: false,
            root_scaffold: true,
            collapse: entries.len() <= 1,
            colors: None,
            icons: &[],
            max_height: f32::INFINITY,
            back: 0.,
            item_click: None,
            dismiss: None,
            finished: None,
        }
    }

    /// Bind the popup state. The anchor still toggles it.
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.visibility = Visibility::Bound(open);
        self
    }

    /// Drive visibility explicitly. The caller handles the trigger and
    /// can ignore dismissal requests to leave the menu open.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visibility = Visibility::Controlled(visible);
        self
    }

    /// Request a native popup surface on supporting hosts.
    pub fn window(mut self, window: bool) -> Self {
        self.window = window;
        self
    }

    /// Use the nearest scaffold for the overlay when false.
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.root_scaffold = root;
        self
    }

    pub fn max_height(mut self, height: f32) -> Self {
        self.max_height = height;
        self
    }

    pub fn back_progress(mut self, progress: f32) -> Self {
        self.back = progress;
        self
    }

    crate::menus::row_icon_options!(icons);

    pub fn colors(mut self, colors: DropdownColors) -> Self {
        self.colors = Some(colors);
        self
    }

    pub fn collapse_on_selection(mut self, collapse: bool) -> Self {
        self.collapse = collapse;
        self
    }

    /// Receive original group and item indices before any dismissal request.
    pub fn on_item_click(mut self, f: impl FnOnce((usize, usize)) + 'a) -> Self {
        self.item_click = Some(Box::new(f));
        self
    }

    pub fn on_dismiss_request(mut self, f: impl FnOnce() + 'a) -> Self {
        self.dismiss = Some(Box::new(f));
        self
    }

    /// Called once after the exit finishes. Reopening cancels it.
    pub fn on_dismiss_finished(mut self, f: impl FnOnce() + 'a) -> Self {
        self.finished = Some(Box::new(f));
        self
    }

    pub fn show(self, ui: &Ui) -> DropdownResponse {
        let automatic_trigger = !self.visibility.controlled();
        let mut response = self.response;
        filter_activation(ui, &mut response);
        let mut dismiss = false;
        let mut finished = false;
        let mut popup = ListPopup::new_in(ui, &response)
            .window(self.window)
            .max_height(self.max_height)
            .back_progress(self.back);
        popup.visibility = self.visibility;
        if self.dismiss.is_some() {
            popup = popup.on_dismiss_request(|| dismiss = true);
        }
        if self.finished.is_some() {
            popup = popup.on_dismiss_finished(|| finished = true);
        }
        let options = Options {
            items: Items::Groups(self.entries),
            selected: None,
            colors: self.colors,
            icons: self.icons,
        };
        let (expanded, activated) = show_options(
            ui,
            &response,
            options,
            self.collapse,
            popup,
            self.root_scaffold || self.window,
            None,
        );
        menu_feedback(&response, expanded && automatic_trigger, activated);
        if let Some(index) = activated {
            response.mark_changed();
            response.ctx.request_repaint();
            if let Some(click) = self.item_click {
                click(index);
            }
        }
        if dismiss && let Some(request) = self.dismiss {
            request();
        }
        if finished && let Some(done) = self.finished {
            done();
        }
        DropdownResponse {
            response,
            expanded,
            activated,
        }
    }
}

#[cfg(test)]
mod tests;
