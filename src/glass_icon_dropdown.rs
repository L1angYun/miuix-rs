// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassIconDropdownMenu.kt and
// GlassDropdownEntries.kt in compose-miuix-ui/miuix.

//! Glass icon menus with caller-controlled selection and optional submenus.
//!
//! ```
//! use miuix::{DropdownEntry, DropdownItem, GlassIconDropdownMenu, Symbol};
//!
//! fn menu(ui: &mut egui::Ui, selected: &mut (usize, usize)) {
//!     let actions = [DropdownItem::new("Sort by"), DropdownItem::new("Refresh")];
//!     let sort = [DropdownItem::new("Name"), DropdownItem::new("Date")];
//!     let groups = [DropdownEntry::new(&actions), DropdownEntry::new(&sort)];
//!     GlassIconDropdownMenu::new(Symbol::Settings, "Options", &groups)
//!         .submenu((0, 0), 1)
//!         .selected(selected)
//!         .show(ui);
//! }
//! ```

use crate::{
    Colors, DropdownEntry, DropdownResponse, GlassIcon, GlassIconButton, GlassPopupAnchor,
    GlassSecondaryPopup, GlassSurface, GlassTransformPopup,
    glass_popup::{MenuOptions, MenuRows, divider, measure_rows},
    list_popup::{store_popup_state, viewport_key},
    typography::TextStyles,
};
use egui::{
    Id, Key, Modifiers, Popup, Rect, Response, TextureId, Ui, Widget, WidgetInfo, WidgetType,
    emath::RectAlign,
};

type Index = (usize, usize);
type ChildClick<'a> = Box<dyn FnOnce((usize, usize, usize)) + 'a>;
const SUBMENU: &str = "miuix.glass.icon.submenu";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Item,
    Child(usize),
    Submenu,
    Back,
}

#[derive(Clone, Copy)]
struct Row<'a> {
    index: Index,
    item: crate::menus::RowContent<'a>,
    kind: Kind,
}

// Keep the original bounds in recording coordinates. Refit once from these
// bounds each frame, so repeated density or host changes cannot accumulate.
#[derive(Clone, Copy)]
struct Cascade {
    parent: Index,
    source: Rect,
}

/// An icon-triggered glass menu. Call [`Self::show`] every frame, including
/// while closed, so [`GlassTransformPopup`] can finish its dismissal animation.
///
/// Activations retain the original `(group, item)` indices. By default,
/// selection comes from each [`crate::DropdownItem`]'s `selected` flag.
#[must_use = "Call show or add the menu to a Ui"]
pub struct GlassIconDropdownMenu<'a> {
    button: GlassIconButton<'a>,
    entries: &'a [DropdownEntry<'a>],
    selected: Option<&'a mut Index>,
    submenus: Vec<(Index, usize)>,
    collapse: Option<bool>,
    surface: GlassSurface,
    secondary: Option<GlassSurface>,
    content_version: Option<Id>,
    align: RectAlign,
    width: Option<f32>,
    rtl: Option<bool>,
    bounds: Option<Rect>,
    options: MenuOptions<'a>,
    icons: &'a [crate::DropdownIcon<'a>],
    child_click: Option<ChildClick<'a>>,
}

impl<'a> GlassIconDropdownMenu<'a> {
    /// `label` is the accessible name of the icon button.
    pub fn new(
        icon: impl Into<GlassIcon<'a>>,
        label: &'a str,
        entries: &'a [DropdownEntry<'a>],
    ) -> Self {
        Self::from_button(GlassIconButton::new(icon, label), entries)
    }

    /// Create a menu containing a single group.
    pub fn from_entry(
        icon: impl Into<GlassIcon<'a>>,
        label: &'a str,
        entry: &'a DropdownEntry<'a>,
    ) -> Self {
        Self::new(icon, label, std::slice::from_ref(entry))
    }

    /// Use a customized glass button as the trigger.
    pub fn from_button(button: GlassIconButton<'a>, entries: &'a [DropdownEntry<'a>]) -> Self {
        Self {
            button,
            entries,
            selected: None,
            submenus: Vec::new(),
            collapse: None,
            surface: GlassSurface::new(),
            secondary: None,
            content_version: None,
            align: RectAlign::BOTTOM_END,
            width: None,
            rtl: None,
            bounds: None,
            options: MenuOptions::default(),
            icons: &[],
            child_click: None,
        }
    }

    crate::glass_popup::menu_options!();
    crate::menus::row_icon_options!(icons);

    /// Handle an inline `DropdownItem::children` leaf as (group, parent, child).
    /// Its selection comes from the child flags. The two-index `activated`
    /// field remains reserved for regular entries and `submenu` group links.
    pub fn on_child_click(mut self, callback: impl FnOnce((usize, usize, usize)) + 'a) -> Self {
        self.child_click = Some(Box::new(callback));
        self
    }

    /// Bind an exclusive selection, overriding individual selection flags.
    pub fn selected(mut self, selected: &'a mut (usize, usize)) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Display `child_group` under `parent` instead of in the primary list.
    /// The submenu shares the popup and has a back header. Links are one
    /// level deep. Invalid, duplicate and circular links are ignored.
    pub fn submenu(mut self, parent: (usize, usize), child_group: usize) -> Self {
        let valid = parent.0 != child_group
            && child_group < self.entries.len()
            && self
                .entries
                .get(parent.0)
                .and_then(|e| e.items.get(parent.1))
                .is_some()
            && !self.submenus.iter().any(|&(other, child)| {
                other == parent
                    || child == child_group
                    || other.0 == child_group
                    || child == parent.0
            });
        if valid {
            self.submenus.push((parent, child_group));
        }
        self
    }

    /// Defaults to true for one primary group and false for multiple groups.
    pub fn collapse_on_selection(mut self, collapse: bool) -> Self {
        self.collapse = Some(collapse);
        self
    }

    /// Supply the same screen-space backdrop to the trigger and popup.
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.button = self.button.backdrop_texture(texture);
        self.surface = self.surface.backdrop_texture(texture);
        self
    }

    /// Refresh changed primary rows behind an open submenu. Pass the same
    /// revision each frame until labels, selection or other row data change.
    /// The visible submenu always uses the current entries.
    pub fn content_version(mut self, version: impl std::hash::Hash) -> Self {
        self.content_version = Some(Id::new(version));
        self
    }

    /// Customize the popup material independently of the trigger.
    pub fn surface(mut self, surface: GlassSurface) -> Self {
        self.surface = surface;
        self
    }

    /// Supply a precomposited secondary backdrop, or a different material.
    /// By default the submenu inherits the primary popup's surface.
    pub fn secondary_surface(mut self, surface: GlassSurface) -> Self {
        self.secondary = Some(surface);
        self
    }

    pub fn align(mut self, align: RectAlign) -> Self {
        self.align = align;
        self
    }

    /// The popup applies its standard width and screen bounds.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.rtl = Some(rtl);
        self
    }
    /// Constrain both panels and their dismissal gestures to the same host.
    pub fn window_bounds(mut self, bounds: Rect) -> Self {
        self.bounds = Some(bounds);
        self
    }

    fn collapses(&self) -> bool {
        self.collapse
            .unwrap_or(self.entries.len() - self.submenus.len() <= 1)
    }

    fn child(&self, index: Index) -> Option<usize> {
        self.submenus.iter().find_map(|&(parent, group)| {
            (parent == index && !self.entries[group].items.is_empty()).then_some(group)
        })
    }

    fn has_children(&self, index: Index) -> bool {
        self.child(index).is_some()
            || self
                .entries
                .get(index.0)
                .and_then(|g| g.items.get(index.1))
                .is_some_and(|item| !item.children.is_empty())
    }

    // The size probe consumes a short prefix. Rendering walks the same
    // borrowed entries directly, without flattening a menu-sized Vec twice.
    fn rows(&self, parent: Option<Index>) -> impl Iterator<Item = Row<'a>> + '_ {
        let parent = parent.filter(|&index| self.has_children(index));
        let nested = parent.and_then(|index| self.child(index));
        let header = parent.map(|(g, i)| {
            let mut item = self.entries[g].items[i].enabled(true);
            if let Some(&selected) = self.selected.as_deref() {
                item.selected = selected == (g, i);
            }
            Row {
                index: (g, i),
                item: crate::menus::RowContent::from(item).at(self.icons, (g, i), None),
                kind: Kind::Back,
            }
        });
        let inherited =
            parent.is_none_or(|(g, i)| self.entries[g].enabled && self.entries[g].items[i].enabled);
        let inline = header.filter(|_| nested.is_none());
        let children = inline.into_iter().flat_map(move |row| {
            row.item
                .data
                .children
                .iter()
                .enumerate()
                .map(move |(i, item)| Row {
                    index: row.index,
                    item: crate::menus::RowContent::from(item.enabled(inherited && item.enabled))
                        .at(self.icons, row.index, Some(i)),
                    kind: Kind::Child(i),
                })
        });
        let groups = if inline.is_some() {
            &[][..]
        } else {
            self.entries
        };
        let rows = groups
            .iter()
            .enumerate()
            .filter(move |&(g, _)| match nested {
                Some(child) => g == child,
                None => !self.submenus.iter().any(|&(_, child)| child == g),
            })
            .flat_map(move |(g, entry)| {
                entry.items.iter().enumerate().map(move |(i, item)| {
                    let index = (g, i);
                    let mut item = item.enabled(inherited && entry.enabled && item.enabled);
                    if let Some(&selected) = self.selected.as_deref() {
                        item.selected = selected == index;
                    }
                    let kind = if nested.is_none() && self.has_children(index) {
                        Kind::Submenu
                    } else {
                        Kind::Item
                    };
                    Row {
                        index,
                        item: crate::menus::RowContent::from(item).at(self.icons, index, None),
                        kind,
                    }
                })
            });
        header.into_iter().chain(children).chain(rows)
    }

    /// Draw the icon and its menu. Activations retain the original group
    /// and item indices, including a click on the current selection.
    pub fn show(mut self, ui: &mut Ui) -> DropdownResponse {
        self.options.text_styles = Some(TextStyles::of(ui));
        let has_items = self.entries.iter().any(|e| !e.items.is_empty());
        let anchor = GlassPopupAnchor::show(ui, |ui| ui.add_enabled(has_items, self.button));
        self.show_anchored(&anchor)
    }

    /// Transfer the captured button drawing to the icon-to-menu transition.
    pub fn show_anchored(self, anchor: &GlassPopupAnchor) -> DropdownResponse {
        self.render(&anchor.response, Some(anchor))
    }

    /// Return to the parent menu and restore focus to the originating row.
    ///
    /// Pass the trigger or the response from [Self::show] after handling an
    /// activation with `collapse_on_selection(false)`. Returns false when
    /// this trigger has no open submenu.
    pub fn back(trigger: &Response) -> bool {
        let id = Popup::default_response_id(trigger);
        let ctx = &trigger.ctx;
        if !Popup::is_id_open(ctx, id) {
            return false;
        }
        let path = viewport_key(ctx, id.with(SUBMENU));
        let Some(child) = ctx
            .data_mut(|data| data.remove_temp::<Option<Cascade>>(path))
            .flatten()
        else {
            return false;
        };
        store_popup_state(
            ctx,
            viewport_key(ctx, id.with("restore")),
            child.parent,
            [None; 2],
        );
        ctx.request_discard("Return focus to the parent menu");
        if !ctx.will_discard() {
            ctx.request_repaint();
        }
        true
    }

    /// Use an already drawn icon button. Call every frame to finish dismissal.
    pub fn show_at(self, trigger: &Response) -> DropdownResponse {
        self.render(trigger, None)
    }

    fn render(mut self, trigger: &Response, anchor: Option<&GlassPopupAnchor>) -> DropdownResponse {
        let mut response = trigger.clone();
        let ctx = &trigger.ctx;
        let id = Popup::default_response_id(trigger);
        let path_id = viewport_key(ctx, id.with(SUBMENU));
        let restore_id = viewport_key(ctx, id.with("restore"));
        let was_open = Popup::is_id_open(ctx, id);
        let enabled = trigger.enabled() && self.entries.iter().any(|e| !e.items.is_empty());
        let mut options = std::mem::take(&mut self.options);
        if !enabled {
            options.open = Some(false);
        }
        let cascade = ctx
            .data_mut(|data| data.remove_temp::<Option<Cascade>>(path_id))
            .flatten()
            .filter(|s| options.open.unwrap_or(was_open) && self.has_children(s.parent));
        let restore = ctx.data_mut(|data| data.remove_temp::<Index>(restore_id));
        let rtl = self.rtl.unwrap_or_else(|| anchor.is_some_and(|a| a.rtl));
        let controlled = options.open.is_some();
        let button_event = !controlled && anchor.is_some();
        // Escape and item activation return keyboard focus to the trigger.
        // A later pointer click on that same button does not clear it in egui.
        if button_event && !was_open && trigger.clicked_by(egui::PointerButton::Primary) {
            trigger.surrender_focus();
        }
        let styles = options.text_styles;
        let sizing = options.sizing.unwrap_or_default();
        let preview = if cascade.is_some() {
            std::mem::take(&mut options.back)
        } else {
            0.
        };
        let child_request = if cascade.is_some() {
            options.request.take()
        } else {
            None
        };
        let mut item_click = options.item.take();
        let mut child_click = self.child_click.take();
        if options.open == Some(true) && cascade.is_none() {
            let forward = if rtl { Key::ArrowLeft } else { Key::ArrowRight };
            crate::glass_popup::MenuFocus::guard_back(ctx, Some(forward));
        }
        let collapse = self.collapses();
        let host = self.bounds.unwrap_or_else(|| ctx.screen_rect());

        let mut menu = anchor
            .map_or_else(
                || GlassTransformPopup::new(trigger),
                GlassTransformPopup::anchored,
            )
            .button_event(button_event)
            .surface(self.surface)
            .align(self.align)
            .window_bounds(host)
            .right_to_left(rtl)
            .stacked(cascade.is_some())
            .secondary_back_progress(preview);
        if let Some(width) = self.width {
            menu = menu.width(width);
        }
        if let Some(version) = self.content_version {
            menu = menu.content_version(version);
        }
        let primary = menu
            .show_with(
                options,
                |ui, width| menu_size(ui, width, self.rows(None)),
                |ui| {
                    // A pointer opening an icon menu can already hover the first row.
                    let focus_primary = !button_event || restore.is_some() || trigger.has_focus();
                    let hit = panel(ui, id, self.rows(None), restore, rtl, 0., focus_primary);
                    if let Some((row, _)) = hit
                        && row.kind == Kind::Item
                    {
                        if let Some(click) = item_click.take() {
                            click(row.index);
                        }
                        if collapse {
                            ui.close();
                        }
                    }
                    hit
                },
            )
            .and_then(|result| result.inner);

        // Keep a stable, independent area through the secondary exit. Its
        // scroll offset and hit map never replace the frozen primary's.
        let source = cascade.map_or(Rect::ZERO, |s| s.source);
        let mut child_open = cascade.is_some() && Popup::is_id_open(ctx, id);
        let (visibility, turn, source) = GlassTransformPopup::secondary_visuals(trigger, source);
        let (child, child_present) = GlassSecondaryPopup::new(path_id, source)
            .window_bounds(host)
            .primary(id, crate::glass_popup::origin(trigger), visibility)
            .surface(self.secondary.unwrap_or(self.surface))
            .sizing(sizing)
            .width(source.width())
            .right_to_left(rtl)
            .back_progress(preview)
            .show_with(
                ctx,
                &mut child_open,
                styles,
                Some(|ui: &Ui, width| menu_size(ui, width, self.rows(cascade.map(|s| s.parent)))),
                |ui| {
                    let rows = self.rows(cascade.map(|s| s.parent));
                    let hit = panel(ui, path_id, rows, None, rtl, turn, true);
                    if let Some((row, _)) = hit {
                        match row.kind {
                            Kind::Child(index) => {
                                if let Some(click) = child_click.take() {
                                    click((row.index.0, row.index.1, index));
                                }
                            }
                            Kind::Item => {
                                if let Some(click) = item_click.take() {
                                    click(row.index);
                                }
                            }
                            Kind::Back | Kind::Submenu => {}
                        }
                        if collapse || row.kind == Kind::Back {
                            ui.close();
                        }
                    }
                    hit
                },
            );
        let hit = child.and_then(|result| result.inner).or(primary);
        let activated = hit
            .filter(|(row, _)| row.kind == Kind::Item)
            .map(|(row, _)| row.index);
        let child_activated = hit.is_some_and(|(row, _)| matches!(row.kind, Kind::Child(_)));
        let selected = activated.is_some() || child_activated;
        if let Some(state) = cascade {
            if child_open {
                store_popup_state(ctx, path_id, Some(state), [None; 2]);
            } else {
                if selected && collapse {
                    if let Some(request) = child_request {
                        request();
                    }
                    if !controlled {
                        Popup::close_id(ctx, id);
                    }
                }
                if Popup::is_id_open(ctx, id) {
                    store_popup_state(ctx, restore_id, state.parent, [None; 2]);
                }
                ctx.request_discard("Restore primary menu after closing its submenu");
                ctx.request_repaint();
            }
        } else if let Some((row, source)) = primary
            && row.kind == Kind::Submenu
            // As in GlassIconDropdownMenu, only opening another submenu
            // must wait for the previous one to finish collapsing.
            && !child_present
        {
            let state = Cascade {
                parent: row.index,
                source,
            };
            store_popup_state(ctx, path_id, Some(state), [None; 2]);
            ctx.request_discard("Expand the submenu from the activated row");
            ctx.request_repaint();
        }

        let expanded = Popup::is_id_open(ctx, id);
        if was_open
            && !expanded
            && enabled
            && (activated.is_some() || child_activated || ctx.input(|i| i.key_pressed(Key::Escape)))
        {
            response.request_focus();
        }
        if child_activated {
            response.mark_changed();
            ctx.request_repaint();
        } else if let Some(index) = activated {
            let changed = match self.selected {
                Some(selected) => std::mem::replace(selected, index) != index,
                None => true,
            };
            if changed {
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

impl Widget for GlassIconDropdownMenu<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

impl Row<'_> {
    // A submenu header is a separate group even for inline children, whose
    // public activation index still belongs to that same parent.
    fn section(self) -> usize {
        if self.kind == Kind::Back {
            usize::MAX
        } else {
            self.index.0
        }
    }

    fn has_arrow(self) -> bool {
        matches!(self.kind, Kind::Back | Kind::Submenu)
    }
}

fn menu_size<'a>(ui: &Ui, width: bool, rows: impl Iterator<Item = Row<'a>>) -> egui::Vec2 {
    measure_rows(
        ui,
        width,
        rows.map(|row| (row.section(), row.item, row.has_arrow())),
    )
}

fn panel<'a>(
    ui: &mut Ui,
    id: Id,
    rows: impl Iterator<Item = Row<'a>>,
    restore: Option<Index>,
    rtl: bool,
    turn: f32,
    focus_on_open: bool,
) -> Option<(Row<'a>, Rect)> {
    let p = Colors::of(ui);
    let layout = MenuRows::new(ui, &p, rtl);
    let mut focus = ui
        .is_enabled()
        .then(|| crate::glass_popup::MenuFocus::new(ui));
    let mut previous = None;
    let mut result = None;
    let mut forward = None;
    for row in rows {
        let section = row.section();
        if previous
            .replace(section)
            .is_some_and(|last| last != section)
        {
            divider(ui, &p);
        }
        let item = row.item;
        let arrow = row.has_arrow().then_some(turn);
        let hit = layout.show(ui, (id, row.index, row.kind), item, arrow);
        let Some(focus) = &mut focus else {
            continue;
        };
        if row.has_arrow() {
            hit.widget_info(|| {
                let name = if row.kind == Kind::Back {
                    format!("Back from {}", item.text)
                } else {
                    item.text.to_owned()
                };
                WidgetInfo::labeled(WidgetType::Button, hit.enabled(), name)
            });
        }
        // The row's press target has a 7dp inset on either side. A submenu
        // grows from the entire visible row, including those two gutters.
        let source = || crate::glass_popup::clipped_anchor(hit.rect, ui.clip_rect());
        if focus.observe(
            &hit,
            Some(row.index) == restore,
            row.kind == Kind::Back,
            item.selected,
        ) && row.kind == Kind::Submenu
        {
            forward = Some((row, source()));
        }
        if hit.enabled() && hit.clicked() {
            result = Some((row, source()));
        }
    }
    if !focus?.finish(ui, focus_on_open, result.is_some())
        && forward.is_some()
        && ui.input_mut(|input| {
            input.consume_key(
                Modifiers::NONE,
                if rtl { Key::ArrowLeft } else { Key::ArrowRight },
            )
        })
    {
        return forward;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DropdownItem;
    use egui::vec2;

    #[test]
    fn declining_back_does_not_open_the_submenu_with_a_simultaneous_forward_key() {
        use egui::{CentralPanel, Context, Event, RawInput};
        for rtl in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let children = [DropdownItem::new("Name")];
            let items = [DropdownItem::new("Sort").children(&children)];
            let entries = [DropdownEntry::new(&items)];
            let forward = if rtl { Key::ArrowLeft } else { Key::ArrowRight };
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
                let mut id = Id::NULL;
                let _ = ctx.run(raw, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let anchor = ui.button("Actions");
                        id = Popup::default_response_id(&anchor);
                        GlassIconDropdownMenu::new("...", "Menu", &entries)
                            .open(true)
                            .right_to_left(rtl)
                            .on_dismiss_request(|| {})
                            .show_at(&anchor);
                    });
                });
                ctx.data(|d| d.get_temp::<Option<Cascade>>(id.with(SUBMENU)))
                    .flatten()
                    .map(|c| c.parent)
            };
            run(&[]);
            run(&[]);
            assert_eq!(run(&[Key::BrowserBack, forward]), None);
            assert_eq!(run(&[forward]), Some((0, 0)));
        }
    }

    #[test]
    fn empty_groups_preserve_indices_and_disabled_state() {
        let items = [
            DropdownItem::new("A").selected(true),
            DropdownItem::new("B"),
        ];
        let groups = [
            DropdownEntry::new(&[]),
            DropdownEntry::new(&items).enabled(false),
        ];
        let menu = GlassIconDropdownMenu::new("⋮", "Options", &groups);
        let rows: Vec<_> = menu.rows(None).collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].index, (1, 0));
        assert!(rows[0].item.selected);
        assert!(rows.iter().all(|r| !r.item.enabled));
        assert!(!menu.collapses());
    }

    #[test]
    fn submenu_keeps_original_indices_and_allows_back_when_disabled() {
        let actions = [DropdownItem::new("Sort").enabled(false)];
        let sort = [DropdownItem::new("Name"), DropdownItem::new("Date")];
        let groups = [DropdownEntry::new(&actions), DropdownEntry::new(&sort)];
        let mut selected = (1, 1);
        let menu = GlassIconDropdownMenu::new("⋮", "Options", &groups)
            .submenu((0, 0), 1)
            .selected(&mut selected);
        let primary: Vec<_> = menu.rows(None).collect();
        assert_eq!(primary.len(), 1);
        assert_eq!(primary[0].kind, Kind::Submenu);
        assert!(menu.collapses());
        let rows: Vec<_> = menu.rows(Some((0, 0))).collect();
        assert_eq!(rows[0].kind, Kind::Back);
        assert!(rows[0].item.enabled);
        assert!(rows[1..].iter().all(|r| !r.item.enabled));
        assert_eq!(rows[2].index, (1, 1));
        assert!(rows[2].item.selected);
    }

    #[test]
    fn empty_children_and_stale_paths_fall_back_to_primary() {
        let actions = [
            DropdownItem::new("Open"),
            DropdownItem::new("Save").enabled(false),
        ];
        let groups = [DropdownEntry::new(&actions), DropdownEntry::new(&[])];
        let menu = GlassIconDropdownMenu::new("⋮", "Options", &groups)
            .submenu((0, 0), 1)
            .submenu((0, 1), 0)
            .collapse_on_selection(false);
        assert!(menu.child((0, 0)).is_none());
        assert!(!menu.collapses());
        let rows: Vec<_> = menu.rows(Some((8, 3))).collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, Kind::Item);
        assert!(rows[0].item.enabled);
        assert!(!rows[1].item.enabled);
    }

    #[test]
    fn rtl_submenu_expands_from_the_visible_row_including_both_gutters() {
        use egui::{CentralPanel, Context, Event, Frame, RawInput};

        let ctx = Context::default();
        let children = [DropdownItem::new("Name")];
        let items = [DropdownItem::new("Sort").children(&children)];
        let entries = [DropdownEntry::new(&items)];
        let menu = GlassIconDropdownMenu::new("...", "Menu", &entries);
        let visible = Rect::from_min_max(egui::pos2(50., 15.), egui::pos2(270., 40.));
        let frame = |events| {
            let mut source = None;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let mut panel_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(visible.with_min_y(0.).with_max_y(200.)),
                        );
                        panel_ui.set_clip_rect(visible);
                        source = panel(
                            &mut panel_ui,
                            Id::new("menu"),
                            menu.rows(None),
                            None,
                            true,
                            0.,
                            true,
                        )
                        .map(|(_, rect)| rect);
                    });
                },
            );
            source
        };
        assert_eq!(frame(vec![]), None);
        let forward = Event::Key {
            key: Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(frame(vec![forward]), Some(visible));
    }

    #[test]
    fn child_anchors_to_clicked_row_and_back_keeps_the_menu_open() {
        use egui::{CentralPanel, Context, Event, PointerButton, Pos2, RawInput};

        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let items = [DropdownItem::new("Refresh"), DropdownItem::new("Sort")];
        let sort = [DropdownItem::new("Date"), DropdownItem::new("Title")];
        let groups = [DropdownEntry::new(&items), DropdownEntry::new(&sort)];
        let width = std::cell::Cell::new(480.);
        let frame = |events, open| {
            let mut id = Id::NULL;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width.get(), 640.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let trigger = ui.button("Menu");
                        id = Popup::default_response_id(&trigger);
                        if open {
                            Popup::open_id(ctx, id);
                        }
                        let result = GlassIconDropdownMenu::new("⋮", "Menu", &groups)
                            .submenu((0, 1), 1)
                            .show_at(&trigger);
                        assert!(result.activated.is_none());
                        assert!(result.expanded);
                    });
                },
            );
            id
        };
        frame(vec![], true);
        frame(vec![], false);
        let id = frame(vec![], false);
        // After Context::run, egui swaps this_pass and prev_pass. A
        // read_response here prefers the older hit map, which on the first
        // zoom frame still has the previous screen size scaled by the zoom.
        let rendered = |id| ctx.viewport(|vp| vp.prev_pass.widgets.get(id).unwrap().rect);
        let panel = rendered(id);
        let pos = panel.center_top() + vec2(0., 8. + 44. + 22.);
        for pressed in [true, false] {
            frame(
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
                false,
            );
        }
        let active = || {
            ctx.data(|d| d.get_temp::<Option<Cascade>>(id.with(SUBMENU)))
                .flatten()
        };
        let child = active().unwrap();
        assert_eq!(child.parent, (0, 1));
        assert!(child.source.contains(pos));
        assert_eq!(child.source.width(), panel.width());
        // The parent stays frozen. A narrower host refits its recording.
        // The child starts at the refitted row and never rescales old results.
        let child_id = Id::new(("miuix.glass.secondary", id.with(SUBMENU)));
        for (size, density) in [(164., 1.5), (188., 1.25), (480., 1.)] {
            width.set(size);
            ctx.set_pixels_per_point(density);
            frame(vec![], false);
            frame(vec![], false);
            assert_eq!(ctx.screen_rect().width(), size);
            let fitted = ((size - 24.) / panel.width()).min(1.);
            let row_top = panel.top() + (child.source.top() - panel.top()) * fitted;
            let top = rendered(child_id).top();
            assert!((top - row_top).abs() * density <= 1., "{top} vs {row_top}");
            assert_eq!(active().unwrap().source, child.source);
        }
        frame(
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            false,
        );
        assert!(active().is_none());
    }

    #[test]
    fn same_anchor_in_another_viewport_cannot_consume_a_path_or_its_return_focus() {
        use egui::{CentralPanel, Context, RawInput, Sense, ViewportId, pos2};
        let ctx = Context::default();
        let child = ViewportId::from_hash_of("child");
        let input = |viewport_id| {
            let mut raw = RawInput {
                viewport_id,
                ..Default::default()
            };
            raw.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
            raw
        };
        let mut id = Id::NULL;
        let _ = ctx.run(input(ViewportId::ROOT), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let source = Rect::from_min_size(pos2(20., 20.), vec2(180., 48.));
                let trigger = ui.interact(source, Id::new("same"), Sense::click());
                id = Popup::default_response_id(&trigger);
                let state = Cascade {
                    parent: (1, 2),
                    source,
                };
                store_popup_state(ctx, id.with(SUBMENU), Some(state), [None; 2]);
            });
        });
        let _ = ctx.run(input(child), |ctx| {
            if ctx.current_pass_index() != 0 {
                return;
            }
            CentralPanel::default().show(ctx, |ui| {
                let source = Rect::from_min_size(pos2(20., 20.), vec2(180., 48.));
                let trigger = ui.interact(source, Id::new("same"), Sense::click());
                assert_eq!(Popup::default_response_id(&trigger), id);
                Popup::open_id(ctx, id);
                assert!(!GlassIconDropdownMenu::back(&trigger));
                let state = Cascade {
                    parent: (0, 1),
                    source,
                };
                store_popup_state(
                    ctx,
                    viewport_key(ctx, id.with(SUBMENU)),
                    Some(state),
                    [None; 2],
                );
                assert!(GlassIconDropdownMenu::back(&trigger));
            });
        });
        let restore = id.with("restore");
        ctx.data(|data| {
            let root = data
                .get_temp::<Option<Cascade>>(id.with(SUBMENU))
                .flatten()
                .unwrap();
            assert_eq!(root.parent, (1, 2));
            assert!(data.get_temp::<Index>(restore).is_none());
            assert_eq!(data.get_temp::<Index>(restore.with(child)), Some((0, 1)));
        });
        // Root owner unmounts, while the child viewport is unregistered.
        let _ = ctx.run(RawInput::default(), |_| {});
        ctx.data(|data| {
            assert!(data.get_temp::<Option<Cascade>>(id.with(SUBMENU)).is_none());
            assert!(data.get_temp::<Index>(restore.with(child)).is_none());
        });
    }

    #[test]
    fn programmatic_back_restores_the_parent_only_for_its_own_trigger() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            if ctx.current_pass_index() > 0 {
                return;
            }
            egui::CentralPanel::default().show(ctx, |ui| {
                let trigger = ui.button("Menu");
                let other = ui.button("Other");
                let id = Popup::default_response_id(&trigger);
                Popup::open_id(ctx, id);
                let state = Cascade {
                    parent: (0, 2),
                    source: trigger.rect,
                };
                ctx.data_mut(|d| d.insert_temp(id.with(SUBMENU), Some(state)));
                assert!(!GlassIconDropdownMenu::back(&other));
                assert!(GlassIconDropdownMenu::back(&trigger));
                assert!(Popup::is_id_open(ctx, id));
                assert_eq!(
                    ctx.data(|d| d.get_temp::<Index>(id.with("restore"))),
                    Some((0, 2))
                );
                assert!(!GlassIconDropdownMenu::back(&trigger));
            });
        });
    }
}
