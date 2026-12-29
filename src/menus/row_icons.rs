// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the icon slots in Dropdown.kt and GlassPopup.kt (Apache-2.0).

use super::DropdownItem;
use egui::{Color32, Painter, Rect, Ui};

/// Draw a decorative image in its clipped slot, with the row's resolved text tint.
/// Loading and scheduling repaint remain the caller's responsibility.
pub type DropdownIconPainter<'a> = &'a dyn Fn(&Painter, Rect, Color32);

/// A borrowed leading image for one menu path. The menu still owns row input,
/// accessibility, text, selection and the submenu arrow. No icon is required on
/// the underlying item. A custom image replaces any existing symbol or swatch.
///
/// ```
/// # fn accounts(ui: &mut egui::Ui, avatar: Option<egui::TextureId>) {
/// use miuix::{DropdownEntry, DropdownIcon, DropdownItem, IconDropdownMenu, Symbol};
/// let items = [DropdownItem::new("Work").summary("Signed in").selected(true)];
/// let groups = [DropdownEntry::new(&items)];
/// let draw = |p: &egui::Painter, r: egui::Rect, tint: egui::Color32| {
///     if let Some(id) = avatar {
///         p.image(id, r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)), egui::Color32::WHITE);
///     } else {
///         p.circle_filled(r.center(), r.width() * 0.5, tint);
///     }
/// };
/// IconDropdownMenu::new(Symbol::More, &groups)
///     .row_icons(&[DropdownIcon::new(0, 0, &draw)])
///     .show(ui);
/// # }
/// ```
#[derive(Clone, Copy)]
pub struct DropdownIcon<'a> {
    path: (usize, usize, Option<usize>),
    paint: DropdownIconPainter<'a>,
}

impl<'a> DropdownIcon<'a> {
    /// Original, zero-based group and item indices. An indexed list uses group zero.
    pub const fn new(group: usize, item: usize, paint: DropdownIconPainter<'a>) -> Self {
        Self {
            path: (group, item, None),
            paint,
        }
    }

    /// Target an inline child of the specified parent. A separate submenu
    /// group in a glass menu instead uses its original group and item indices.
    pub const fn child(mut self, index: usize) -> Self {
        self.path.2 = Some(index);
        self
    }
}

macro_rules! row_icons {
    ($($field:tt).+) => {
        /// Set leading images for specific rows. See [crate::DropdownIcon].
        /// Supply each path once. Only visible slots invoke the painters.
        pub fn row_icons(mut self, icons: &'a [$crate::DropdownIcon<'a>]) -> Self {
            self.$($field).+ = icons;
            self
        }
    };
}
pub(crate) use row_icons;

// Keep DropdownItem compatible with struct literals and const arrays.
#[derive(Clone, Copy)]
pub(crate) struct RowContent<'a> {
    pub data: DropdownItem<'a>,
    pub custom: Option<DropdownIconPainter<'a>>,
}

impl<'a> From<DropdownItem<'a>> for RowContent<'a> {
    fn from(item: DropdownItem<'a>) -> Self {
        Self {
            data: item,
            custom: None,
        }
    }
}

impl<'a> std::ops::Deref for RowContent<'a> {
    type Target = DropdownItem<'a>;
    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

impl<'a> RowContent<'a> {
    pub fn at(
        mut self,
        icons: &[DropdownIcon<'a>],
        (g, i): (usize, usize),
        child: Option<usize>,
    ) -> Self {
        if !icons.is_empty() {
            let path = (g, i, child);
            // Direct lookup for a dense list of avatars, sparse overrides otherwise.
            self.custom = icons
                .get(child.unwrap_or(i))
                .filter(|icon| icon.path == path)
                .or_else(|| icons.iter().find(|icon| icon.path == path))
                .map(|icon| icon.paint);
        }
        self
    }

    pub fn has_icon(self) -> bool {
        self.custom.is_some() || self.icon.is_some() || self.swatch.is_some()
    }

    pub fn swatch_color(self) -> Option<Color32> {
        self.swatch.filter(|_| self.custom.is_none())
    }

    pub fn paint_icon(self, ui: &Ui, painter: &Painter, bounds: Rect, tint: Color32) {
        if let Some(paint) = self.custom {
            if !ui.is_sizing_pass()
                && ui.opacity() > 0.
                && painter.opacity() > 0.
                && painter.clip_rect().intersect(bounds).is_positive()
            {
                paint(&painter.with_clip_rect(bounds), bounds, tint);
            }
        } else if let Some(icon) = self.icon {
            icon.paint(painter, bounds, tint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CascadingListPopup, DropdownEntry, DropdownRow, GlassIconDropdownMenu, GlassPopupItem,
        Symbol,
    };
    use egui::{CentralPanel, Context, Frame, TextureId, UiBuilder, Vec2};
    use std::cell::Cell;

    #[test]
    fn grouped_menus_replace_the_avatar_on_the_next_draw_without_reopening() {
        for glass in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|style| style.animation_time = 0.);
            let items = [DropdownItem::new("Work")
                .summary("Signed in")
                .selected(true)];
            let groups = [DropdownEntry::new(&[]), DropdownEntry::new(&items)];
            let image = Cell::new(1);
            let calls = Cell::new(0);
            let draw = |p: &Painter, bounds: Rect, _: Color32| {
                assert_eq!(bounds.size(), Vec2::splat(if glass { 24. } else { 26. }));
                calls.set(calls.get() + 1);
                p.image(
                    TextureId::User(image.get()),
                    bounds,
                    Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(1.)),
                    Color32::WHITE,
                );
            };
            let wrong: DropdownIconPainter<'_> = &|_, _, _| panic!("wrong source path");
            let icons = [
                DropdownIcon::new(0, 0, wrong),
                DropdownIcon::new(1, 0, wrong).child(0),
                DropdownIcon::new(1, 0, &draw),
            ];
            let frame = |open| {
                ctx.run(Default::default(), |ctx| {
                    calls.set(0);
                    CentralPanel::default().show(ctx, |ui| {
                        let trigger = ui.button("Accounts");
                        if glass {
                            GlassIconDropdownMenu::new(Symbol::More, "Accounts", &groups)
                                .row_icons(&icons)
                                .open(open)
                                .show_at(&trigger);
                        } else {
                            CascadingListPopup::new(&trigger, &groups)
                                .row_icons(&icons)
                                .visible(open)
                                .show(ui);
                        }
                    });
                })
            };
            let _ = frame(true);
            for id in [1, 2] {
                image.set(id);
                let out = frame(true);
                assert_eq!(calls.get(), 1);
                assert!(
                    out.shapes
                        .iter()
                        .any(|s| s.shape.texture_id() == TextureId::User(id))
                );
            }
            let _ = frame(false);
            assert_eq!(calls.get(), 0);
        }
    }

    #[test]
    fn standalone_rows_reserve_the_slot_in_rtl_and_only_paint_visible_icons() {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                for glass in [false, true] {
                    let call = Cell::new(None);
                    let draw = |p: &Painter, r: Rect, tint: Color32| {
                        assert_eq!(p.clip_rect(), r);
                        assert!(call.replace(Some((r, tint))).is_none());
                    };
                    let row = |ui: &mut Ui| {
                        let item = DropdownItem::new("Other")
                            .enabled(false)
                            .summary("Offline")
                            .selected(true);
                        if glass {
                            ui.add(
                                GlassPopupItem::from_item(item)
                                    .right_to_left(true)
                                    .show_arrow(true)
                                    .content_color(Color32::RED)
                                    .icon_content(&draw),
                            )
                        } else {
                            ui.add(DropdownRow::new(item).has_submenu(true).icon_content(&draw))
                        }
                    };
                    let builder =
                        || UiBuilder::new().ui_stack_info(crate::menus::direction_info(true));
                    let mut measure = ui.new_child(builder().sizing_pass());
                    let _ = row(&mut measure);
                    assert!(call.get().is_none());
                    let mut panel = ui.new_child(builder());
                    panel.set_width(260.);
                    let hit = row(&mut panel);
                    assert!(!hit.enabled());
                    let (slot, tint) = call.take().unwrap();
                    assert_eq!(slot.right(), hit.rect.right() - 20.);
                    assert_eq!(
                        tint,
                        if glass {
                            Color32::from_rgba_unmultiplied(255, 0, 0, 102)
                        } else {
                            crate::Colors::of(&panel).disabled_on_secondary_variant
                        }
                    );
                    let mut clip = panel.clip_rect();
                    clip.max.x = hit.rect.center().x;
                    panel.set_clip_rect(clip);
                    let _ = row(&mut panel);
                    assert!(call.get().is_none());
                    ui.advance_cursor_after_rect(panel.min_rect());
                }
            });
        });
    }
}
