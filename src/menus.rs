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

mod cascade;
pub(crate) mod host;
mod placement;
#[path = "preferences/dropdown.rs"]
mod preference;
mod rows;
pub(crate) use cascade::popup_filter;
pub use cascade::{CascadingListPopup, OverlayCascadingListPopup, set_popup_filter};
mod icon;
mod morph;
use crate::{Button, Colors, Dialog, ListPopup, ListPopupAlign, Preference, Symbol};
use egui::{
    Color32, Id, Key, Modifiers, Popup, Rect, Response, ScrollArea, Sense, Ui, Widget, vec2,
};
pub use icon::{CascadingDropdownResponse, IconCascadingDropdownMenu, IconDropdownMenu};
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
}

impl<'a> Options<'a> {
    fn rows(self) -> Vec<Row<'a>> {
        self.items.rows(self.selected).collect()
    }
}

#[derive(Clone, Copy)]
struct Row<'a> {
    index: (usize, usize),
    item: DropdownItem<'a>,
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
                    item,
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
                self.row.show(ui, |ui| {
                    crate::preferences::end_actions::dropdown(ui, &value)
                })
            })
            .inner;
        let mut response = row.response;
        // Preference already checked the pointer press before drawing feedback.
        filter_confirmation(ui, &mut response);
        let id = Popup::default_response_id(&response);
        let ctx = ui.ctx();
        let options = Options {
            items: self.items,
            selected: index,
            colors: self.colors,
        };
        let mut activated = None;
        let expanded;
        if let Some(cancel) = self.dialog {
            let owner: &Ui = ui;
            let dialog_id = id.with("dialog");
            let was_open = ctx.data(|d| d.get_temp::<bool>(dialog_id)).unwrap_or(false);
            if let Some(previous) = previous {
                *previous = was_open;
            }
            let mut live = has_items && response.enabled() && (was_open != response.clicked());
            if live && !was_open {
                ctx.data_mut(|d| d.insert_temp(dialog_id.with("initial-focus"), true));
            }
            let result = Dialog::new(self.dialog_title.unwrap_or(title))
                .id(dialog_id)
                .window(self.window)
                .back_progress(self.back)
                .inside_margin(vec2(0., 24.))
                .scrollable(false)
                .min_body_height(62. + 48.)
                .show_open(ctx, &mut live, |ui| {
                    let rows = options.rows();
                    ui.spacing_mut().item_spacing.y = 0.;
                    if !ui.is_sizing_pass()
                        && ui
                            .data_mut(|d| d.remove_temp::<bool>(dialog_id.with("initial-focus")))
                            .is_some()
                    {
                        focus_start(ctx, id, &rows);
                    }
                    // In a very short window the parent scrolls the entire panel.
                    // Keep one row reachable above the 12 + 50 point footer.
                    let limit = self.height.min((ui.available_height() - 62.).max(48.));
                    let list = ScrollArea::vertical()
                        .id_salt(dialog_id.with("choices"))
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .max_height(limit)
                        .min_scrolled_height(0.)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            draw_options(owner, ui, id, &mut RowList::dialog(&rows), options.colors)
                        });
                    crate::list_popup::paint_thumb(
                        ui,
                        &list,
                        Colors::of(ui).on_surface,
                        menu_rtl(owner),
                    );
                    activated = list.inner;
                    ui.add_space(12.);
                    let pressed = egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(24, 0))
                        .show(ui, |ui| {
                            ui.add(
                                Button::new(cancel)
                                    .width(ui.available_width())
                                    .min_height(50.),
                            )
                            .clicked()
                        })
                        .inner;
                    if pressed || (self.collapse && activated.is_some()) {
                        ui.close();
                    }
                });
            if result.dismiss_requested {
                response.request_focus();
            }
            ctx.data_mut(|d| d.insert_temp(dialog_id, live));
            expanded = live;
        } else {
            // OverlayDropdownPopup is a child of BasicComponent's end-action
            // Row. Keep the entire preference clickable, but position the list
            // relative to the measured value and arrow, even with a footer.
            let mut anchor = response.clone();
            if row.inner.is_positive() {
                anchor.interact_rect = row.inner;
            }
            (expanded, activated) = show_options(
                ui,
                &anchor,
                options,
                self.collapse,
                ListPopup::new(&anchor)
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

fn consume_confirmation(input: &mut egui::InputState) {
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

    /// Confine a dropdown to the nearest scaffold instead of the host window.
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
            // egui applies its own directional focus search at the end of
            // this pass. Resolve the logical row before the next key event.
            let pass = ui.ctx().cumulative_pass_nr();
            ui.data_mut(|d| d.insert_temp(id.with("arrow-target"), (pass, rows[next].index)));
            ui.ctx()
                .request_discard("Apply menu keyboard focus before painting");
            break;
        }
    }
}

/// A desktop host calls this immediately after Context::run. A window-backed
/// popup must request its surface again on each pass.
pub fn take_window_popup(ctx: &egui::Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.remove_temp::<u64>(Id::new("miuix.window.popup")))
        .is_some_and(|recorded| recorded.wrapping_add(1) == pass)
}

pub(crate) fn request_window(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(Id::new("miuix.window.popup"), pass));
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
    let mut visible = ctx.screen_rect();
    if !root_scaffold && let Some(bounds) = scaffold_bounds(ui) {
        visible = bounds;
        popup = popup.bounds(visible);
    }
    let host = popup.host();
    let open = host.is_open(ctx);
    if let Some(previous) = previous {
        *previous = open;
    }
    let mut activated = None;
    let pending = id.with("miuix.focus");
    if response.clicked() && !open {
        ctx.data_mut(|d| d.insert_temp(pending, true));
    }
    let rows = if open || response.clicked() {
        options.rows()
    } else {
        Vec::new()
    };
    let mut list = (!rows.is_empty()).then(|| RowList::popup(ui, &rows, visible.width().max(0.)));
    if let Some(list) = &list {
        popup = popup.measured_size(list.size);
    }
    if let Some(out) = popup.show(|panel| {
        if !panel.is_sizing_pass() && ctx.data_mut(|d| d.remove_temp::<bool>(pending)).is_some() {
            focus_start(ctx, id, &rows);
        }
        let hit = draw_options(ui, panel, id, list.as_mut()?, options.colors);
        if collapse && hit.is_some() {
            panel.close();
        }
        hit
    }) && let Some(index) = out.inner
    {
        activated = Some(index);
        if collapse {
            response.request_focus();
        }
    }
    (host.is_open(ctx), activated)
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
