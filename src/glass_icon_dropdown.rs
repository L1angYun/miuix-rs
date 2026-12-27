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
    Colors, DropdownEntry, DropdownItem, DropdownResponse, GlassIcon, GlassIconButton,
    GlassPopupAnchor, GlassSurface, GlassTransformPopup,
    glass_popup::{MenuOptions, dropdown_row},
    menus::popup_dismissed,
};
use egui::{
    Id, Key, LayerId, Modifiers, Order, Popup, Rect, Response, Shape, Stroke, TextureId, Ui,
    Widget, WidgetInfo, WidgetType, emath::RectAlign, epaint::ClippedShape, vec2,
};
use std::sync::Arc;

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
    item: DropdownItem<'a>,
    kind: Kind,
}

// Freeze only the source bounds and its drawing. Item flags, callbacks
// and the child list are resolved again on every frame.
#[derive(Clone)]
struct Cascade {
    parent: Index,
    source: Rect,
    primary: Arc<[ClippedShape]>,
}

/// An icon-triggered glass menu. Call [`Self::show`] every frame, including
/// while closed, so [`GlassTransformPopup`] can finish its dismissal animation.
///
/// Activations retain the original `(group, item)` indices. By default,
/// selection comes from each [`DropdownItem`]'s `selected` flag.
#[must_use = "Call show or add the menu to a Ui"]
pub struct GlassIconDropdownMenu<'a> {
    button: GlassIconButton<'a>,
    entries: &'a [DropdownEntry<'a>],
    selected: Option<&'a mut Index>,
    submenus: Vec<(Index, usize)>,
    collapse: Option<bool>,
    surface: GlassSurface,
    secondary: Option<GlassSurface>,
    align: RectAlign,
    width: f32,
    options: MenuOptions<'a>,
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
            align: RectAlign::BOTTOM_END,
            width: 200.,
            options: MenuOptions::default(),
            child_click: None,
        }
    }

    crate::glass_popup::menu_options!();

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
        self.width = width;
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

    fn rows(&self, parent: Option<Index>) -> Vec<Row<'a>> {
        let mut rows = Vec::new();
        let mut inherited = true;
        let parent = parent.filter(|&index| self.has_children(index));
        let nested = parent.and_then(|index| self.child(index));
        if let Some((g, i)) = parent {
            let entry = self.entries[g];
            let item = entry.items[i];
            inherited = entry.enabled && item.enabled;
            rows.push(Row {
                index: (g, i),
                item: item.enabled(true),
                kind: Kind::Back,
            });
            if nested.is_none() {
                rows.extend(item.children.iter().enumerate().map(|(child, item)| Row {
                    index: (g, i),
                    item: item.enabled(inherited && item.enabled),
                    kind: Kind::Child(child),
                }));
                return rows;
            }
        }

        for (g, entry) in self.entries.iter().enumerate() {
            let visible = match nested {
                Some(child) => g == child,
                None => !self.submenus.iter().any(|&(_, child)| child == g),
            };
            if !visible {
                continue;
            }
            for (i, &item) in entry.items.iter().enumerate() {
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
                rows.push(Row { index, item, kind });
            }
        }
        rows
    }

    /// Draw the icon and its menu. Activations retain the original group
    /// and item indices, including a click on the current selection.
    pub fn show(self, ui: &mut Ui) -> DropdownResponse {
        let has_items = self.entries.iter().any(|e| !e.items.is_empty());
        let anchor = GlassPopupAnchor::show(ui, |ui| ui.add_enabled(has_items, self.button));
        self.show_anchored(&anchor)
    }

    /// Transfer the captured button drawing to the icon-to-menu transition.
    pub fn show_anchored(self, anchor: &GlassPopupAnchor) -> DropdownResponse {
        self.render(&anchor.response, GlassTransformPopup::anchored(anchor))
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
        let returned = ctx.data_mut(|data| {
            let Some(child) = data
                .remove_temp::<Option<Cascade>>(id.with(SUBMENU))
                .flatten()
            else {
                return false;
            };
            data.insert_temp(id.with("restore"), child.parent);
            true
        });
        if returned {
            ctx.request_discard("Return focus to the parent menu");
        }
        returned
    }

    /// Use an already drawn icon button. Call every frame to finish dismissal.
    pub fn show_at(self, trigger: &Response) -> DropdownResponse {
        self.render(trigger, GlassTransformPopup::new(trigger))
    }

    fn render(mut self, trigger: &Response, menu: GlassTransformPopup<'_>) -> DropdownResponse {
        let mut response = trigger.clone();
        let ctx = &trigger.ctx;
        let id = Popup::default_response_id(trigger);
        let path_id = id.with(SUBMENU);
        let was_open = Popup::is_id_open(ctx, id);
        let enabled = trigger.enabled() && self.entries.iter().any(|e| !e.items.is_empty());
        let mut options = std::mem::take(&mut self.options);
        if !enabled {
            options.open = Some(false);
        }
        let mut cascade = ctx
            .data_mut(|data| data.remove_temp::<Option<Cascade>>(path_id))
            .flatten()
            .filter(|s| options.open.unwrap_or(was_open) && self.has_children(s.parent));
        let mut restore = ctx.data_mut(|data| data.remove_temp::<Index>(id.with("restore")));
        if cascade.is_some()
            && !trigger.clicked()
            && (ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::NONE, Key::BrowserBack)
                    || i.consume_key(Modifiers::NONE, Key::ArrowLeft)
            }) || popup_dismissed(ctx, id))
        {
            // Outside and Back dismiss only the secondary. The primary must
            // neither request dismissal nor finish a spurious exit.
            restore = cascade.take().map(|s| s.parent);
            options.returned_from_child = true;
        }

        let layer = LayerId::new(Order::Foreground, id);
        let mut surface = self.surface;
        let mut width = self.width;
        if let Some(state) = &cascade {
            let mut painter = ctx.layer_painter(layer);
            painter.set_opacity(0.86);
            for item in state.primary.iter() {
                painter
                    .with_clip_rect(item.clip_rect)
                    .add(item.shape.clone());
            }
            surface = self.secondary.unwrap_or(surface);
            width = state.source.width();
            options.child_origin = Some(state.source);
        }

        let item_click = options.item.take();
        let child_click = self.child_click.take();
        let collapse = self.collapses();
        let hit = menu
            .surface(surface)
            .width(width)
            .align(self.align)
            .show_with(options, |ui| {
                let rows = self.rows(cascade.as_ref().map(|s| s.parent));
                let hit = panel(ui, id, &rows, restore);
                if let Some((row, _)) = hit {
                    match row.kind {
                        Kind::Item => {
                            if let Some(click) = item_click {
                                click(row.index);
                            }
                        }
                        Kind::Child(i) => {
                            if let Some(click) = child_click {
                                click((row.index.0, row.index.1, i));
                            }
                        }
                        Kind::Submenu | Kind::Back => return hit,
                    }
                    if collapse {
                        ui.close();
                    }
                }
                hit
            })
            .and_then(|result| result.inner);

        let mut activated = None;
        let mut child_activated = false;
        if let Some((row, rect)) = hit {
            match row.kind {
                Kind::Item => activated = Some(row.index),
                Kind::Child(_) => child_activated = true,
                Kind::Submenu => {
                    let primary = ctx.graphics(|graphics| {
                        graphics
                            .get(layer)
                            .map(|list| {
                                list.all_entries()
                                    .filter(|s| !matches!(s.shape, Shape::Noop))
                                    .cloned()
                                    .collect()
                            })
                            .unwrap_or_default()
                    });
                    cascade = Some(Cascade {
                        parent: row.index,
                        source: rect,
                        primary,
                    });
                    ctx.request_discard("Open the submenu at its trigger row");
                }
                Kind::Back => {
                    cascade = None;
                    ctx.data_mut(|data| data.insert_temp(id.with("restore"), row.index));
                    ctx.request_discard("Return focus to the parent menu");
                }
            }
        }

        let expanded = Popup::is_id_open(ctx, id);
        if expanded
            && collapse
            && (activated.is_some() || child_activated)
            && let Some(state) = cascade.take()
        {
            // A controlled owner can ignore dismissal. The selected child
            // still returns to its primary row.
            ctx.data_mut(|d| d.insert_temp(id.with("restore"), state.parent));
            ctx.request_discard("Dismiss the secondary menu");
        }
        if expanded && let Some(state) = cascade {
            ctx.data_mut(|d| d.insert_temp(path_id, Some(state)));
        }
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

fn panel<'a>(
    ui: &mut Ui,
    id: Id,
    rows: &[Row<'a>],
    restore: Option<Index>,
) -> Option<(Row<'a>, Rect)> {
    let p = Colors::of(ui);
    let mut hits = Vec::with_capacity(rows.len());
    let mut result = None;
    for (i, &row) in rows.iter().enumerate() {
        if i > 0 && (rows[i - 1].kind == Kind::Back || rows[i - 1].index.0 != row.index.0) {
            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 16.));
            let thickness = 0.5f32.max(1. / ui.pixels_per_point());
            ui.painter().rect_filled(
                Rect::from_center_size(
                    rect.center(),
                    vec2((rect.width() - 40.).max(0.), thickness),
                ),
                0.,
                p.divider_line,
            );
        }
        let mut item = row.item;
        if matches!(row.kind, Kind::Submenu | Kind::Back) {
            item.selected = false;
        }
        let hit = ui
            .push_id((id, row.index, row.kind), |ui| {
                ui.add_enabled_ui(item.enabled, |ui| dropdown_row(ui, item, &p))
                    .inner
            })
            .inner;
        if matches!(row.kind, Kind::Submenu | Kind::Back) {
            hit.widget_info(|| {
                let name = if row.kind == Kind::Back {
                    format!("Back from {}", item.text)
                } else {
                    item.text.to_owned()
                };
                WidgetInfo::labeled(WidgetType::Button, hit.enabled(), name)
            });
            let turn = ui
                .ctx()
                .animate_bool(id.with(("arrow", row.index)), row.kind == Kind::Back);
            let (s, c) = (turn * std::f32::consts::PI).sin_cos();
            let center = hit.rect.right_center() - vec2(28., 0.);
            let dx = vec2(c, s) * 2.75;
            let dy = vec2(-s, c) * 5.;
            let tint = if item.enabled {
                p.on_surface_container
            } else {
                p.disabled_on_secondary_variant
            };
            ui.painter_at(hit.rect).add(Shape::line(
                vec![center - dx - dy, center + dx, center - dx + dy],
                Stroke::new(1.8_f32, tint),
            ));
        }
        if hit.gained_focus() {
            hit.scroll_to_me(None);
        }
        if hit.enabled() && hit.clicked() {
            result = Some((row, hit.rect));
        }
        hits.push(hit);
    }

    let focused = hits.iter().position(Response::has_focus);
    let key = |k| ui.input_mut(|input| input.consume_key(Modifiers::NONE, k));
    let focus = if let Some(i) = focused {
        let up = key(Key::ArrowUp);
        if up || key(Key::ArrowDown) {
            let n = rows.len();
            (1..=n)
                .map(|step| {
                    if up {
                        (i + n - step) % n
                    } else {
                        (i + step) % n
                    }
                })
                .find(|&next| hits[next].enabled())
        } else {
            if hits[i].enabled() && rows[i].kind == Kind::Submenu && key(Key::ArrowRight) {
                result = Some((rows[i], hits[i].rect));
            }
            None
        }
    } else {
        (0..rows.len())
            .filter(|&i| hits[i].enabled())
            .min_by_key(|&i| {
                (
                    Some(rows[i].index) != restore,
                    rows[i].kind == Kind::Back,
                    !rows[i].item.selected,
                )
            })
    };
    if let Some(i) = focus {
        hits[i].request_focus();
        hits[i].scroll_to_me(None);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let rows = menu.rows(None);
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
        let primary = menu.rows(None);
        assert_eq!(primary.len(), 1);
        assert_eq!(primary[0].kind, Kind::Submenu);
        assert!(menu.collapses());
        let rows = menu.rows(Some((0, 0)));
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
        let rows = menu.rows(Some((8, 3)));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, Kind::Item);
        assert!(rows[0].item.enabled);
        assert!(!rows[1].item.enabled);
    }

    #[test]
    fn child_anchors_to_clicked_row_and_back_keeps_the_menu_open() {
        use egui::{CentralPanel, Context, Event, PointerButton, Pos2, RawInput};

        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let items = [DropdownItem::new("Refresh"), DropdownItem::new("Sort")];
        let sort = [DropdownItem::new("Date"), DropdownItem::new("Title")];
        let groups = [DropdownEntry::new(&items), DropdownEntry::new(&sort)];
        let frame = |events, open| {
            let mut id = Id::NULL;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 640.))),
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
        let panel = ctx.read_response(id).unwrap().rect;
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
                    primary: Arc::default(),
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
