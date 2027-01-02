// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Dropdown.kt, OverlayDropdownMenu.kt, OverlaySpinnerPreference.kt,
// DropdownEntriesContent.kt, OverlayDropdownPopup.kt, WindowDropdownPopup.kt,
// ListPopupLayout.kt and PopupPointerInput.kt in compose-miuix-ui/miuix.

//! Dropdown actions and spinner preferences with caller-owned selections.
//!
//! ```
//! use miuix::menus::{DropdownMenu, SpinnerPreference};
//! fn preferences(ui: &mut egui::Ui, sort: &mut usize, theme: &mut usize) {
//!     ui.add(DropdownMenu::new("Sort", sort, &["Date", "Name"]));
//!     ui.add(SpinnerPreference::new("Theme", theme, &["System", "Light", "Dark"]));
//! }
//! ```

#[cfg(feature = "accesskit")]
mod accessibility;
mod cascade;
mod dropdown_popup;
pub(crate) mod host;
mod placement;
#[path = "preferences/dropdown.rs"]
mod preference;
mod row_icons;
pub use row_icons::{DropdownIcon, DropdownIconPainter};
pub(crate) use row_icons::{RowContent, row_icons as row_icon_options};
mod rows;
pub(crate) use cascade::popup_filter;
pub use cascade::{CascadingListPopup, OverlayCascadingListPopup, set_popup_filter};
pub use dropdown_popup::{DropdownPopup, OverlayDropdownPopup};
mod icon;
mod morph;
use crate::{Button, Colors, Dialog, ListPopup, ListPopupAlign, Preference, Symbol};
use egui::{
    Color32, Id, Key, Modifiers, Popup, Rect, Response, ScrollArea, Sense, Ui, Widget, vec2,
};
pub use icon::{CascadingDropdownResponse, IconCascadingDropdownMenu, IconDropdownMenu};
pub use morph::CascadingPopupDefaults;
pub use placement::*;
pub use preference::DropdownPreference;
pub use rows::{DropdownArrowEndAction, DropdownColors, DropdownRow};
use rows::{RowList, draw_list};
use std::borrow::Cow;

/// An option with an optional leading symbol and second line.
#[derive(Clone, Copy, Debug)]
pub struct DropdownItem<'a> {
    pub text: &'a str,
    pub summary: Option<&'a str>,
    pub icon: Option<Symbol>,
    /// A color preview in the leading icon slot.
    pub swatch: Option<Color32>,
    /// Used by cascading menus only. A child's own children are ignored.
    pub children: &'a [DropdownItem<'a>],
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
            swatch: None,
            children: &[],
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

    pub const fn children(mut self, children: &'a [DropdownItem<'a>]) -> Self {
        self.children = children;
        self
    }

    pub const fn swatch(mut self, color: Color32) -> Self {
        self.swatch = Some(color);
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

/// Whether the owner should open a context menu for this anchor. Call every
/// frame, before passing the owner's visibility to [DropdownPopup::visible]
/// or [CascadingListPopup::visible]. Includes secondary clicks, long touches
/// and, with AccessKit enabled, a distinct ShowContextMenu action. The
/// anchor's normal primary click remains available to its owner.
pub fn context_menu_requested(anchor: &Response) -> bool {
    if !anchor.enabled() {
        return false;
    }
    #[cfg(feature = "accesskit")]
    if accessibility::context_request(anchor) {
        return true;
    }
    anchor.secondary_clicked()
}

#[derive(Clone, Copy)]
enum Items<'a> {
    Labels(&'a [&'a str]),
    Single(&'a [DropdownItem<'a>]),
    Groups(&'a [DropdownEntry<'a>]),
}

#[derive(Clone, Copy)]
struct Options<'a> {
    items: Items<'a>,
    selected: Option<usize>,
    colors: Option<DropdownColors>,
    icons: &'a [DropdownIcon<'a>],
}

impl<'a> Options<'a> {
    fn rows(self) -> Vec<Row<'a>> {
        self.items
            .rows(self.selected)
            .map(|mut row| {
                row.item = row.item.at(self.icons, row.index, None);
                row
            })
            .collect()
    }
}

#[derive(Clone, Copy)]
struct Row<'a> {
    index: (usize, usize),
    item: RowContent<'a>,
}

impl<'a> Items<'a> {
    // In the common indexed case a closed spinner only needs its chosen label.
    // Grouped preferences allocate a string only for a multi-line selection.
    fn value(self, index: Option<usize>) -> Cow<'a, str> {
        if let Some(index) = index {
            let label = match self {
                Self::Labels(labels) => labels.get(index).copied(),
                Self::Single(items) => items.get(index).map(|item| item.text),
                Self::Groups(_) => None,
            };
            return Cow::Borrowed(label.filter(|s| !s.trim().is_empty()).unwrap_or_default());
        }
        let mut labels = self
            .rows(None)
            .filter(|row| row.item.selected && !row.item.text.trim().is_empty())
            .map(|row| row.item.text);
        let mut value = Cow::Borrowed(labels.next().unwrap_or_default());
        for label in labels {
            let joined = value.to_mut();
            joined.push('\n');
            joined.push_str(label);
        }
        value
    }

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
                    item: item.into(),
                }
            })
        })
    }
}

/// A Miuix preference row that opens a dropdown. Wrap in `ui.add_enabled` to disable.
#[must_use = "call show or add the menu to a Ui"]
pub struct DropdownMenu<'a> {
    row: Preference<'a>,
    selected: Option<&'a mut usize>,
    items: Items<'a>,
    colors: Option<DropdownColors>,
    icons: &'a [DropdownIcon<'a>],
    show_value: bool,
    collapse: bool,
    height: f32,
    dialog: Option<&'a str>,
    dialog_title: Option<&'a str>,
    window: bool,
    root_scaffold: bool,
    back: f32,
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
            row: Preference::new(title).clickable(),
            selected,
            items,
            colors: None,
            icons: &[],
            show_value: false,
            collapse: !matches!(items, Items::Groups(entries) if entries.len() > 1),
            height: f32::INFINITY,
            dialog: None,
            dialog_title: None,
            window: false,
            root_scaffold: true,
            back: 0.,
        }
    }

    row_icon_options!(icons);

    /// Override the option colors without changing the preference title or arrow.
    pub fn colors(mut self, colors: DropdownColors) -> Self {
        self.colors = Some(colors);
        self
    }

    pub fn summary(mut self, text: &'a str) -> Self {
        self.row = self.row.summary(text);
        self
    }

    /// Insets shared by the labels, actions and the popup anchor.
    pub fn inside_margin(mut self, margin: egui::Margin) -> Self {
        self.row = self.row.inside_margin(margin);
        self
    }

    /// Leading content, measured before the title and selected value.
    pub fn start_action(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.row = self.row.start_action(content);
        self
    }

    /// Full-width content below the title and trailing action.
    pub fn bottom_action(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.row = self.row.bottom_action(content);
        self
    }

    /// Supply predictive back progress to the open popup.
    pub fn back_progress(mut self, progress: f32) -> Self {
        self.back = progress;
        self
    }

    pub fn max_height(mut self, height: f32) -> Self {
        if height.is_finite() && height > 0.0 {
            self.height = height;
        }
        self
    }

    /// False confines the overlay and its dim layer to the closest Scaffold.
    /// Defaults to the entire host window, matching OverlayDropdownPreference.
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.root_scaffold = root;
        self
    }

    /// Present in the owner's native dialog surface when the host supports it.
    pub fn window(mut self, enabled: bool) -> Self {
        self.window = enabled;
        self
    }

    /// Defaults to true for a single group and false for multiple groups.
    pub fn collapse_on_selection(mut self, collapse: bool) -> Self {
        self.collapse = collapse;
        self
    }

    pub fn show(self, ui: &mut Ui) -> DropdownResponse {
        self.show_with_value(ui, None, None)
    }

    fn show_with_value(
        self,
        ui: &mut Ui,
        override_value: Option<&'a str>,
        previous: Option<&mut bool>,
    ) -> DropdownResponse {
        let index = self.selected.as_deref().copied();
        let has_items = self.items.rows(index).next().is_some();
        let value = if self.show_value {
            override_value.map_or_else(|| self.items.value(index), Cow::Borrowed)
        } else {
            Cow::Borrowed("")
        };
        let title = self.row.title;
        let row = ui
            .add_enabled_ui(has_items, |ui| {
                self.row.show_with_custom_role(ui, |ui| {
                    crate::preferences::end_actions::dropdown(ui, &value)
                })
            })
            .inner;
        let mut response = row.response;
        // Preference already checked the pointer press before drawing feedback.
        filter_confirmation(ui, &mut response);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, response.enabled(), title)
        });
        let id = Popup::default_response_id(&response);
        let ctx = ui.ctx();
        let options = Options {
            items: self.items,
            selected: index,
            colors: self.colors,
            icons: self.icons,
        };
        let mut activated = None;
        let expanded;
        if let Some(cancel) = self.dialog {
            let owner: &Ui = ui;
            let dialog_id = id.with("dialog");
            let session = crate::list_popup::viewport_key(ctx, dialog_id);
            const GAP: f32 = 12.;
            const MIN_BUTTON: f32 = 50.;
            let (was_open, mut button_height, mut pending, mut scroll) = ctx
                .data(|d| d.get_temp::<(bool, f32, bool, Option<Id>)>(session))
                .unwrap_or((false, MIN_BUTTON, false, None));
            let footer = GAP + button_height;
            let min_list = self.height.min(48.);
            if let Some(previous) = previous {
                *previous = was_open;
            }
            let mut live = has_items && response.enabled() && (was_open != response.clicked());
            if live && !was_open {
                pending = true;
            }
            let result = Dialog::new(self.dialog_title.unwrap_or(title))
                .id(dialog_id)
                .window(self.window)
                .render_in_root_scaffold(self.root_scaffold)
                .back_progress(self.back)
                .inside_margin(vec2(0., 24.))
                .scrollable(false)
                .min_body_height(footer + min_list)
                .show_in_ui(owner, &mut live, |ui| {
                    let rows = options.rows();
                    ui.spacing_mut().item_spacing.y = 0.;
                    if !ui.is_sizing_pass() && std::mem::take(&mut pending) {
                        focus_start(ctx, id, &rows);
                    }
                    // OverlayDropdownDialog and WindowDropdownDialog reserve the
                    // measured dismiss button before assigning the list its height.
                    // If even the header overflows, the parent scrolls the panel.
                    let limit = self
                        .height
                        .min((ui.available_height() - footer).max(min_list));
                    let list = ScrollArea::vertical()
                        .animated(ui.style().animation_time > 0.)
                        .id_salt(dialog_id.with("choices"))
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .max_height(limit)
                        .min_scrolled_height(min_list)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            draw_options(owner, ui, id, &mut RowList::dialog(&rows), options.colors)
                        });
                    scroll = Some(list.id);
                    crate::list_popup::paint_thumb(
                        ui,
                        &list,
                        Colors::of(ui).on_surface,
                        menu_rtl(owner),
                    );
                    activated = list.inner;
                    ui.add_space(GAP);
                    let dismiss = egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(24, 0))
                        .show(ui, |ui| {
                            with_owner_text_styles(owner, ui, |ui| {
                                ui.add(
                                    Button::new(cancel)
                                        .width(ui.available_width())
                                        .min_height(MIN_BUTTON),
                                )
                            })
                        })
                        .inner;
                    // Keep rows first in keyboard traversal. Reuse the actual
                    // allocation instead of measuring the same label twice.
                    let measured = dismiss.rect.height();
                    if measured != button_height {
                        button_height = measured;
                        ctx.request_discard("Reserve the measured dialog action");
                        if !ctx.will_discard() {
                            ctx.request_repaint();
                        }
                    }
                    if dismiss.clicked() || (self.collapse && activated.is_some()) {
                        ui.close();
                    }
                });
            if result.dismiss_requested {
                response.request_focus();
            }
            // The launcher and its nested scroll area can disappear together
            // with a viewport, without a final dismiss or exit callback.
            if live || was_open || scroll.is_some() {
                crate::list_popup::store_popup_state(
                    ctx,
                    session,
                    (live, button_height, pending, scroll),
                    [scroll, None],
                );
            }
            expanded = live;
        } else {
            // OverlayDropdownPopup is a child of BasicComponent's end-action
            // Row. Keep the entire preference clickable, but position the list
            // relative to the measured value and arrow, even with a footer.
            let mut anchor = response.clone();
            if row.inner.is_positive() {
                anchor.rect = row.inner;
            }
            (expanded, activated) = show_options(
                ui,
                &anchor,
                options,
                self.collapse,
                ListPopup::new_in(ui, &anchor)
                    .max_height(self.height)
                    .window(self.window)
                    .back_progress(self.back),
                self.root_scaffold || self.window,
                previous,
            );
        }
        menu_feedback(&response, expanded, activated);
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

// The trigger owns the opening request. Activating an enabled row confirms
// the choice even when it was already selected or the panel stays open.
fn menu_feedback(response: &Response, expanded: bool, activated: Option<(usize, usize)>) {
    use crate::{HapticFeedbackType, perform_haptic_feedback};
    if !response.enabled() {
        return;
    }
    if expanded && response.clicked() {
        perform_haptic_feedback(&response.ctx, response.id, HapticFeedbackType::ContextClick);
    }
    if let Some(index) = activated {
        let source = Popup::default_response_id(response).with(index);
        perform_haptic_feedback(&response.ctx, source, HapticFeedbackType::Confirm);
    }
}

/// Register behind the rows on the popup layer. The dismissing tap belongs to
/// this popup and must not also click a control underneath it. No keyboard focus.
pub(crate) fn block_popup_background(ui: &Ui, id: Id, bounds: Rect) {
    ui.interact(bounds, id.with("dismiss"), Sense::CLICK | Sense::DRAG);
}

pub(crate) fn filter_activation(ui: &Ui, hit: &mut Response) {
    crate::controls::cancel_press(ui, hit);
    filter_confirmation(ui, hit);
}

// egui derives a keyboard click each time a focused response is read. A menu
// can move focus to a newly built panel before the input pass has finished.
// Deliver the press once and let an actual tap win over a different focus.
fn filter_confirmation(ui: &Ui, hit: &mut Response) {
    use egui::response::Flags;
    if hit.flags.contains(Flags::FAKE_PRIMARY_CLICKED) {
        let elsewhere = ui
            .ctx()
            .interaction_snapshot(|s| s.clicked.is_some_and(|id| id != hit.id));
        let pointer_wins = ui.input_mut(|input| {
            consume_confirmation(input);
            elsewhere && input.pointer.primary_clicked()
        });
        if pointer_wins {
            hit.flags.remove(Flags::FAKE_PRIMARY_CLICKED);
        }
    }
}

pub(crate) fn consume_confirmation(input: &mut egui::InputState) {
    // Match egui's key_pressed, including modified presses.
    input.events.retain(|event| {
        !matches!(
            event,
            egui::Event::Key {
                key: Key::Space | Key::Enter,
                pressed: true,
                ..
            }
        )
    });
}

fn popup_activation<'a>(
    ui: &Ui,
    id: Id,
    mut rows: impl Iterator<Item = Row<'a>>,
) -> Option<Row<'a>> {
    let ctx = ui.ctx();
    let target = ctx
        .interaction_snapshot(|i| i.clicked)
        .or_else(|| ctx.memory(|m| m.focused()))?;
    let mut hit = ctx.read_response(target)?;
    if !hit.clicked() {
        return None;
    }
    let row = rows.find(|row| row.item.enabled && id.with(row.index) == target)?;
    filter_activation(ui, &mut hit);
    hit.clicked().then_some(row)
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

    row_icon_options!(0.icons);

    /// Overrides the popup or dialog row colors.
    pub fn colors(mut self, colors: DropdownColors) -> Self {
        self.0 = self.0.colors(colors);
        self
    }

    pub fn summary(mut self, text: &'a str) -> Self {
        self.0 = self.0.summary(text);
        self
    }

    pub fn inside_margin(mut self, margin: egui::Margin) -> Self {
        self.0 = self.0.inside_margin(margin);
        self
    }

    pub fn start_action(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.0 = self.0.start_action(content);
        self
    }

    pub fn bottom_action(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.0 = self.0.bottom_action(content);
        self
    }

    pub fn back_progress(mut self, progress: f32) -> Self {
        self.0 = self.0.back_progress(progress);
        self
    }

    /// False confines the list or dialog overlay to the nearest Scaffold.
    /// A separate window always uses the viewport.
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.0.root_scaffold = root;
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

    pub fn dialog_title(mut self, title: &'a str) -> Self {
        self.0.dialog_title = Some(title);
        self
    }

    pub fn window(mut self, enabled: bool) -> Self {
        self.0.window = enabled;
        self
    }

    /// Present the options in a Miuix dialog with a dismiss button.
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
            let target = id.with(rows[next].index);
            ui.memory_mut(|m| m.request_focus(target));
            // A preceding row was already drawn without focus. By the next
            // pass gained_focus() can be false, so scroll it into view now.
            if next < current
                && let Some(row) = ui.ctx().read_response(target)
            {
                row.scroll_to_me(None);
            }
            // egui applies its own directional focus search at the end of
            // this pass. Resolve the logical row before the next key event.
            let ctx = ui.ctx();
            let key = crate::list_popup::viewport_key(ctx, id.with("arrow-target"));
            let target = (ctx.cumulative_pass_nr(), rows[next].index);
            crate::list_popup::store_popup_state(ctx, key, target, [None; 2]);
            ui.ctx()
                .request_discard("Apply menu keyboard focus before painting");
            break;
        }
    }
}

/// Take the root viewport's native popup request immediately after rendering.
/// Use [take_window_popup_for] for additional viewports.
pub fn take_window_popup(ctx: &egui::Context) -> bool {
    take_window_popup_for(ctx, egui::ViewportId::ROOT)
}

/// Take one viewport's request after its final pass. An egui Context shares
/// temporary data across viewports, but each one has an independent pass count.
pub fn take_window_popup_for(ctx: &egui::Context, viewport: egui::ViewportId) -> bool {
    let pass = ctx.cumulative_pass_nr_for(viewport);
    let key = Id::new(("miuix.window.popup", viewport));
    crate::list_popup::take_window_pass(ctx, key)
        .is_some_and(|recorded| recorded.wrapping_add(1) == pass)
}

pub(crate) fn request_window(ctx: &egui::Context) {
    let key = Id::new(("miuix.window.popup", ctx.viewport_id()));
    // The lifecycle entry already records the viewport and pass. No separate
    // boxed payload is needed, even when several windows share a context.
    crate::list_popup::store_popup_with_input::<()>(ctx, key, None, [None; 2], None);
}

fn focus_start(ctx: &egui::Context, id: Id, rows: &[Row<'_>]) {
    if let Some(row) = rows
        .iter()
        .find(|r| r.item.selected && r.item.enabled)
        .or_else(|| rows.iter().find(|r| r.item.enabled))
    {
        ctx.memory_mut(|m| m.request_focus(id.with(row.index)));
    }
}

pub(crate) fn direction_info(rtl: bool) -> egui::UiStackInfo {
    egui::UiStackInfo::default().with_tag_value("miuix.reading.rtl", rtl)
}

fn menu_rtl(ui: &Ui) -> bool {
    ui.stack()
        .iter()
        .find_map(|s| s.tags().get_downcast::<bool>("miuix.reading.rtl").copied())
        .unwrap_or_else(|| ui.layout().prefer_right_to_left())
}

/// The closest scaffold's visible viewport in global popup coordinates.
pub(crate) fn scaffold_bounds(ui: &Ui) -> Option<Rect> {
    let pane = ui.stack().iter().find_map(|s| {
        s.tags()
            .get_downcast::<Rect>("miuix.scaffold.bounds")
            .copied()
    })?;
    let ctx = ui.ctx();
    let global = ctx
        .layer_transform_to_global(ui.layer_id())
        .map_or(pane, |t| t * pane);
    Some(ctx.screen_rect().intersect(global))
}

// A popup or dialog creates a new root Ui. Preserve the trigger's text styles
// for both intrinsic measurement and live rows, including nested menus.
fn with_owner_text_styles<R>(owner: &Ui, panel: &mut Ui, render: impl FnOnce(&mut Ui) -> R) -> R {
    let styles = crate::typography::TextStyles::of(owner);
    if styles == crate::typography::TextStyles::of(panel) {
        render(panel)
    } else {
        styles.scope(panel, render).inner
    }
}

fn draw_options(
    owner: &Ui,
    panel: &mut Ui,
    id: Id,
    rows: &mut RowList<'_>,
    colors: Option<DropdownColors>,
) -> Option<(usize, usize)> {
    let rtl = menu_rtl(owner);
    with_owner_text_styles(owner, panel, |ui| {
        if rtl == menu_rtl(ui) {
            draw_list(ui, id, rows, colors)
        } else {
            let mut list = ui.new_child(egui::UiBuilder::new().ui_stack_info(direction_info(rtl)));
            let hit = draw_list(&mut list, id, rows, colors);
            ui.advance_cursor_after_rect(list.min_rect());
            hit
        }
    })
}

// Escape clears egui focus before the owner gets a chance to decline
// dismissal. Keep the same live row, without taking focus from another
// control or restoring a selection that disappeared during the update.
fn retain_popup_focus(ctx: &egui::Context, id: Id, rows: &[Row<'_>]) {
    ctx.memory_mut(|m| {
        if m.focused().is_none()
            && let Some(row) = rows
                .iter()
                .find(|r| r.item.enabled && m.had_focus_last_frame(id.with(r.index)))
        {
            m.request_focus(id.with(row.index));
        }
    });
}

fn with_menu<R>(ui: &mut Ui, id: Id, draw: impl FnOnce(&mut Ui) -> R) -> R {
    #[cfg(feature = "accesskit")]
    {
        accessibility::menu(ui, id, draw)
    }
    #[cfg(not(feature = "accesskit"))]
    {
        let _ = id;
        draw(ui)
    }
}

fn show_options(
    ui: &Ui,
    response: &Response,
    options: Options<'_>,
    collapse: bool,
    popup: ListPopup<'_>,
    root_scaffold: bool,
    previous: Option<&mut bool>,
) -> (bool, Option<(usize, usize)>) {
    let ctx = &response.ctx;
    let id = Popup::default_response_id(response);
    let rtl = menu_rtl(ui);
    let mut popup = popup.align(ListPopupAlign::End).rtl(rtl);
    if !root_scaffold {
        popup = popup.in_scaffold(ui);
    }
    let host = popup.host();
    let open = host.is_open(ctx);
    if let Some(previous) = previous {
        *previous = open;
    }
    let mut activated = None;
    let pending = crate::list_popup::viewport_key(ctx, id.with("miuix.focus"));
    let controlled = popup.visibility.controlled();
    let clicked = !controlled && response.clicked();
    let requested = popup.visibility.requested().unwrap_or(open);
    let rows = if (clicked || requested) && response.enabled() {
        options.rows()
    } else {
        Vec::new()
    };
    if rows.is_empty() {
        // Removing all actions must not leave an invisible blocking backdrop.
        if let crate::list_popup::Visibility::Bound(open) = &mut popup.visibility {
            **open = false;
        }
        popup = popup.visible(false);
    } else if !open {
        crate::list_popup::store_popup_state(ctx, pending, true, [None; 2]);
    }
    let mut list = (!rows.is_empty())
        .then(|| RowList::popup(ui, &rows, popup.content_bounds().width().max(0.)));
    if let Some(list) = &list {
        popup = popup.measured_size(list.size);
    }
    let output = popup.show(|panel| {
        if !panel.is_sizing_pass() && ctx.data_mut(|d| d.remove_temp::<bool>(pending)).is_some() {
            focus_start(ctx, id, &rows);
        }
        let list = list.as_mut()?;
        let hit = with_menu(panel, id, |panel| {
            draw_options(ui, panel, id, list, options.colors)
        });
        if collapse && hit.is_some() {
            panel.close();
        }
        hit
    });
    let expanded = host.is_open(ctx);
    #[cfg(feature = "accesskit")]
    {
        if (expanded && output.is_none())
            || (!expanded && (open || (host.window && crate::list_popup::present(response))))
        {
            accessibility::hide(ctx, id);
        }
        accessibility::trigger(response, controlled, expanded, None);
    }
    if let Some(index) = output.and_then(|out| out.inner) {
        activated = Some(index);
        if collapse && !expanded {
            response.request_focus();
        }
    }
    if controlled && host.takes_back(ctx) {
        retain_popup_focus(ctx, id, &rows);
    }
    (expanded, activated)
}

#[cfg(test)]
mod touch_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, PointerButton, Pos2, RawInput, pos2};

    #[test]
    fn single_values_borrow_the_label_and_grouped_values_skip_blank_selections() {
        let labels = Items::Labels(&["A", "B", "   "]);
        assert!(matches!(labels.value(Some(1)), Cow::Borrowed("B")));
        assert!(matches!(labels.value(Some(2)), Cow::Borrowed("")));
        assert!(matches!(labels.value(Some(9)), Cow::Borrowed("")));
        let first = [
            DropdownItem::new("A").selected(true),
            DropdownItem::new("  ").selected(true),
        ];
        let last = [DropdownItem::new("B").selected(true)];
        assert!(matches!(
            Items::Single(&first).value(Some(0)),
            Cow::Borrowed("A")
        ));
        let groups = [
            DropdownEntry::new(&first),
            DropdownEntry::new(&last).enabled(false),
        ];
        assert!(matches!(
            Items::Groups(&groups[..1]).value(None),
            Cow::Borrowed("A")
        ));
        assert_eq!(Items::Groups(&groups).value(None), "A\nB");
    }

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
            let opening = crate::take_haptic_events(&ctx);
            assert_eq!(opening.len(), 1);
            assert_eq!(opening[0].kind, crate::HapticFeedbackType::ContextClick);
            assert_eq!(opening[0].source, row.id);
            // Both the dialog slide and popup reveal move the hit rectangles.
            for _ in 0..36 {
                frame(&ctx, &mut index, dialog, vec![]);
                assert!(crate::take_haptic_events(&ctx).is_empty());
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
            assert!(crate::take_haptic_events(&ctx).is_empty());
            assert_eq!(index, 0);
            let selected = click(&ctx, &mut index, dialog, center(2));
            assert_eq!(selected.activated, Some((0, 2)));
            assert!(!selected.expanded);
            assert!(selected.response.changed());
            let feedback = crate::take_haptic_events(&ctx);
            assert_eq!(feedback.len(), 1);
            assert_eq!(feedback[0].kind, crate::HapticFeedbackType::Confirm);
            assert_eq!(feedback[0].source, id.with((0usize, 2usize)));
            assert_eq!(index, 2);
        }
    }

    #[test]
    fn identical_spinner_dialogs_only_expand_in_the_triggering_viewport() {
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        ctx.style_mut(|s| s.animation_time = 0.);
        let root = egui::ViewportId::ROOT;
        let child = egui::ViewportId::from_hash_of("second window");
        let render = |viewport_id, events| {
            let mut raw = RawInput {
                viewport_id,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 600.))),
                events,
                ..Default::default()
            };
            raw.viewports.entry(child).or_default().parent = Some(root);
            let mut result = None;
            let mut index = 0;
            let _ = ctx.run(raw, |ctx| {
                // The test drives child frames separately. Keep their hit map
                // alive across every parent pass, including sizing passes.
                if viewport_id == root {
                    ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
                }
                // Two custom window roots can use the same logical widget ids.
                let mut ui = Ui::new(ctx.clone(), Id::new("settings"), egui::UiBuilder::new());
                result = Some(
                    SpinnerPreference::new("Mode", &mut index, &["A", "B"])
                        .window(true)
                        .dialog("Done")
                        .show(&mut ui),
                );
            });
            let menu = result.unwrap();
            assert_eq!(
                crate::take_window_popup_for(&ctx, viewport_id),
                menu.expanded
            );
            menu
        };
        let anchor = render(root, vec![]).response;
        let pos = anchor.rect.center();
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        assert!(
            render(
                root,
                vec![Event::PointerMoved(pos), button(true), button(false)]
            )
            .expanded
        );
        let second = render(child, vec![]);
        assert_eq!(second.response.id, anchor.id);
        assert!(!second.expanded);
        let child_passes = ctx.cumulative_pass_nr_for(child);
        assert!(child_passes > 0);
        assert!(render(root, vec![]).expanded);
        assert_eq!(ctx.cumulative_pass_nr_for(child), child_passes);
        assert!(
            render(
                child,
                vec![Event::PointerMoved(pos), button(true), button(false)]
            )
            .expanded
        );
        // Remove the whole child before it gets a close pass. Reusing its
        // viewport id must not resurrect the old dialog.
        let _ = ctx.run(RawInput::default(), |_| {});
        assert_eq!(ctx.cumulative_pass_nr_for(child), 0);
        assert!(!render(child, vec![]).expanded);
    }

    #[test]
    fn spinner_dialog_confines_only_a_local_overlay_to_its_scaffold() {
        for (root, window) in [(false, false), (true, false), (false, true)] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(960., 640.));
            let pane = Rect::from_min_max(screen.center_top(), screen.max);
            let mut index = 0;
            let mut render = |events| {
                let mut sample = None;
                let input = RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let sibling = ui.button("Other pane");
                            let mut owner = ui.new_child(egui::UiBuilder::new().max_rect(pane));
                            let menu = crate::Scaffold::new().show(&mut owner, |ui| {
                                SpinnerPreference::new("Theme", &mut index, &["Light", "Dark"])
                                    .render_in_root_scaffold(root)
                                    .window(window)
                                    .dialog("Done")
                                    .show(ui)
                            });
                            sample = Some((menu.inner, sibling));
                        });
                });
                sample.unwrap()
            };
            let tap = |pos| {
                let button = |pressed| Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                };
                vec![Event::PointerMoved(pos), button(true), button(false)]
            };
            let (menu, sibling) = render(vec![]);
            let id = Popup::default_response_id(&menu.response);
            assert!(render(tap(menu.response.rect.center())).0.expanded);
            let _ = render(vec![]);
            assert!(render(vec![]).0.expanded);
            assert_eq!(crate::take_window_popup(&ctx), window);
            let row = ctx.read_response(id.with((0usize, 1usize))).unwrap();
            assert!(row.interact_rect.is_positive());
            assert_eq!(pane.contains_rect(row.interact_rect), !root && !window);
            if !root && !window {
                let (menu, left) = render(tap(sibling.rect.center()));
                assert!(left.clicked() && menu.expanded);
                let (menu, _) = render(tap(row.interact_rect.center()));
                assert_eq!(menu.activated, Some((0, 1)));
                assert!(!menu.expanded);
                assert_eq!(index, 1);
            }
        }
    }

    #[test]
    fn dialog_list_reserves_the_actual_dismiss_height_across_reflows() {
        for window in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let screen = Rect::from_min_size(pos2(0., 0.), vec2(320., 360.));
            let mut selected = 0;
            let mut frame = |label: &str, events| {
                let mut response = None;
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            response = Some(
                                SpinnerPreference::new("Theme", &mut selected, &["Item"; 20])
                                    .window(window)
                                    .dialog(label)
                                    .show(ui),
                            );
                        });
                    },
                );
                response.unwrap()
            };
            let trigger = frame("Done", vec![]).response;
            let id = Popup::default_response_id(&trigger);
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            let at = trigger.rect.center();
            frame("Done", vec![Event::PointerMoved(at), button(at, true)]);
            assert!(frame("Done", vec![button(at, false)]).expanded);
            let mut measure = |label: &str| {
                for _ in 0..4 {
                    assert!(frame(label, vec![]).expanded);
                }
                assert_eq!(crate::take_window_popup(&ctx), window);
                let panel = ctx.memory(|m| m.area_rect(id.with("dialog"))).unwrap();
                assert!(screen.contains_rect(panel), "dialog overflowed: {panel:?}");
                let visible: f32 = (0..20usize)
                    .map(|i| {
                        ctx.read_response(id.with((0usize, i)))
                            .unwrap()
                            .interact_rect
                            .height()
                            .max(0.)
                    })
                    .sum();
                (panel, visible)
            };
            let (panel, full) = measure("Done");
            let tall = "Cancel\nwithout\nsaving\nchanges";
            let (resized, reduced) = measure(tall);
            assert_eq!(resized, panel);
            assert!(reduced > 0. && reduced < full);
            assert_eq!(measure("Done"), (panel, full));

            let cancel = pos2(panel.center().x, panel.bottom() - 24. - 50. / 2.);
            frame(
                "Done",
                vec![Event::PointerMoved(cancel), button(cancel, true)],
            );
            let closed = frame("Done", vec![button(cancel, false)]);
            assert!(!closed.expanded && closed.activated.is_none());
        }
    }

    #[test]
    fn popup_and_dialog_confirm_reselecting_the_current_option() {
        for dialog in [false, true] {
            let ctx = Context::default();
            let mut index = 0;
            let trigger = frame(&ctx, &mut index, dialog, vec![]).response;
            assert!(click(&ctx, &mut index, dialog, trigger.rect.center()).expanded);
            for _ in 0..36 {
                frame(&ctx, &mut index, dialog, vec![]);
            }
            let source = Popup::default_response_id(&trigger).with((0usize, 0usize));
            let selected = ctx.read_response(source).unwrap();
            let result = click(&ctx, &mut index, dialog, selected.rect.center());
            assert_eq!(result.activated, Some((0, 0)));
            assert!(!result.response.changed() && !result.expanded);
            let feedback = crate::take_haptic_events(&ctx);
            assert_eq!(feedback.len(), 1);
            assert_eq!(feedback[0].source, source);
            assert_eq!(feedback[0].kind, crate::HapticFeedbackType::Confirm);
        }
    }
}
