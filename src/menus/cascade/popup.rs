// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from OverlayCascadingListPopup.kt and WindowCascadingListPopup.kt (Apache-2.0).

use super::{
    CascadingDropdownResponse, CascadingListPopup, DropdownColors, Host, Items, ListPopupAlign,
    Options, State, Visibility, viewport_key,
};
use crate::{
    PopupPositionProvider,
    list_popup::valid_margins,
    menus::{DropdownEntry, filter_activation, scaffold_bounds},
};
use egui::epaint::MarginF32;
use egui::{Popup, Rect, Response, Ui, Vec2};

impl<'a> CascadingListPopup<'a> {
    /// Follow the anchor's full layout rect through scrolling. A custom
    /// [Self::position_provider] receives the clipped hit rect. Keep group
    /// and item order stable while open. Selection and enabled flags can change.
    pub fn new(anchor: &Response, entries: &'a [DropdownEntry<'a>]) -> Self {
        Self::from_options(
            anchor.clone(),
            Options {
                items: Items::Groups(entries),
                selected: None,
                colors: None,
                icons: &[],
            },
        )
    }

    pub(in crate::menus) fn from_options(response: Response, items: Options<'a>) -> Self {
        Self {
            response,
            items,
            visibility: Visibility::Automatic,
            window: false,
            root_scaffold: true,
            bounds: Rect::EVERYTHING,
            align: ListPopupAlign::End,
            rtl: None,
            margin: None,
            provider: None,
            dim: true,
            min_width: 200.,
            max_height: f32::INFINITY,
            collapse: true,
            back: 0.,
            surface: None,
            expansion: None,
            item_click: None,
            dismiss: None,
            finished: None,
        }
    }

    crate::menus::row_icon_options!(items.icons);

    /// Bind visibility to caller state. The anchor still toggles the popup.
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.visibility = Visibility::Bound(open);
        self
    }

    /// Drive visibility explicitly, as in Compose's `show` parameter. The
    /// caller handles the trigger. Ignoring a dismissal request keeps the menu open.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visibility = Visibility::Controlled(visible);
        self
    }

    /// Request the native popup surface of a supporting host.
    pub fn window(mut self, window: bool) -> Self {
        self.window = window;
        self
    }

    /// Use the nearest scaffold for an overlay when false.
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.root_scaffold = root;
        self
    }

    /// Further limit the host and its backdrop in screen coordinates.
    pub fn bounds(mut self, rect: Rect) -> Self {
        self.bounds = self.bounds.intersect(rect);
        self
    }

    /// Position the primary panel. Defaults to end alignment.
    pub fn align(mut self, align: ListPopupAlign) -> Self {
        self.align = align;
        self
    }

    /// Override the anchor UI's reading direction for both panels.
    pub fn rtl(mut self, rtl: bool) -> Self {
        self.rtl = Some(rtl);
        self
    }

    /// Clearance from the anchor and host edges in logical points.
    pub fn margins(self, margins: Vec2) -> Self {
        self.margin_sides(margins.into())
    }

    /// Set independent physical left, right, top and bottom clearances.
    pub fn margin_sides(mut self, margins: MarginF32) -> Self {
        if let Some(valid) = valid_margins(margins) {
            self.margin = Some(valid);
        }
        self
    }

    /// Choose the primary menu's top-left corner after measuring its viewport.
    /// The result stays inside the host, respecting margins when they fit.
    /// Non-finite coordinates fall back to the built-in placement.
    /// Supply a pure function, called once per live, nonempty layout pass.
    pub fn position_provider(mut self, provider: &'a PopupPositionProvider<'a>) -> Self {
        self.provider = Some(provider);
        self
    }

    /// The backdrop still intercepts outside taps when dimming is disabled.
    pub fn enable_window_dim(mut self, enabled: bool) -> Self {
        self.dim = enabled;
        self
    }

    /// Defaults to 200 points. A larger minimum can exceed the usual 288-point cap.
    pub fn min_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.min_width = width.max(200.);
        }
        self
    }

    /// Cap the visible height of each scrollable panel in logical points.
    pub fn max_height(mut self, height: f32) -> Self {
        if height.is_finite() {
            self.max_height = height.max(50.);
        }
        self
    }

    pub fn colors(mut self, colors: DropdownColors) -> Self {
        self.items.colors = Some(colors);
        self
    }

    /// Replace each panel's shadow and fill. The painter is clipped to the
    /// animated bounds. The last argument is the current corner outline in
    /// screen coordinates, including the child panel's morph.
    pub fn surface(mut self, paint: impl Fn(&egui::Painter, Rect, &[egui::Pos2]) + 'a) -> Self {
        self.surface = Some(Box::new(paint));
        self
    }

    /// Close after choosing a leaf. Set false to allow repeated selections.
    pub fn collapse_on_selection(mut self, collapse: bool) -> Self {
        self.collapse = collapse;
        self
    }

    /// Preview back on the topmost panel. Return to zero to cancel.
    pub fn back_progress(mut self, progress: f32) -> Self {
        if progress.is_finite() {
            self.back = progress.clamp(0., 1.);
        }
        self
    }

    /// Commit a host back gesture. The next [Self::show] collapses the child
    /// first, or requests dismissal if only the primary panel is visible.
    pub fn back(anchor: &Response) -> bool {
        let ctx = &anchor.ctx;
        let id = Popup::default_response_id(anchor);
        if !Host::new(ctx, id, ctx.screen_rect(), false).takes_back(ctx) {
            return false;
        }
        let key = viewport_key(ctx, id.with("cascade"));
        let handled = ctx.data_mut(|data| {
            let Some(mut state) = data.remove_temp::<State>(key) else {
                return false;
            };
            let active = state.motion.open;
            state.back_requested = active;
            data.insert_temp(key, state);
            active
        });
        if handled {
            ctx.request_repaint();
        }
        handled
    }

    /// Receive the original group, item and optional child indices before any
    /// dismissal request. The same indices are returned by [Self::show].
    pub fn on_item_click(mut self, f: impl FnOnce((usize, usize, Option<usize>)) + 'a) -> Self {
        self.item_click = Some(Box::new(f));
        self
    }

    /// Called once for a user dismissal of the full menu. Closing just the
    /// submenu or clearing the caller's visibility flag does not request dismissal.
    pub fn on_dismiss_request(mut self, f: impl FnOnce() + 'a) -> Self {
        self.dismiss = Some(Box::new(f));
        self
    }

    /// Called after the exit animation. Reopening during exit cancels it.
    pub fn on_dismiss_finished(mut self, f: impl FnOnce() + 'a) -> Self {
        self.finished = Some(Box::new(f));
        self
    }

    /// Show both panels using the anchor UI's theme and text styles.
    pub fn show(mut self, ui: &Ui) -> CascadingDropdownResponse {
        filter_activation(ui, &mut self.response);
        let mut bounds = ui.ctx().screen_rect().intersect(self.bounds);
        if !self.root_scaffold
            && !self.window
            && let Some(pane) = scaffold_bounds(ui)
        {
            bounds = bounds.intersect(pane);
        }
        let id = Popup::default_response_id(&self.response);
        let host = Host::new(ui.ctx(), id, bounds, self.window);
        super::run(ui, self, host)
    }
}
