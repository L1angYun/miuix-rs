// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::menus::{DropdownEntry, Items};
use egui::Pos2;
use egui::{CentralPanel, Context, Event, Frame, FullOutput, PointerButton, RawInput};

fn frame(ctx: &Context, events: Vec<Event>, mut draw: impl FnMut(&mut Ui)) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 800.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| draw(ui));
        },
    )
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn popup_edge_padding_spans_the_whole_grouped_list() {
    let ctx = Context::default();
    let id = Id::new("grouped");
    let items = [DropdownItem::new("A").icon(Symbol::Settings); 2];
    let groups = [DropdownEntry::new(&items), DropdownEntry::new(&items)];
    let rows: Vec<_> = Items::Groups(&groups).rows(None).collect();
    frame(&ctx, vec![], |ui| {
        let width = menu_width(ui, &rows);
        assert_eq!(width, 200.);
        ui.set_width(width);
        let height = rows_height(ui, &rows, width, false);
        let start = ui.cursor().top();
        assert_eq!(draw_rows(ui, id, &rows, false), None);
        assert_eq!(ui.cursor().top() - start, height);
        let rect = |i: usize| ui.ctx().read_response(id.with(rows[i].index)).unwrap().rect;
        assert_eq!(
            [
                rect(0).height(),
                rect(1).height(),
                rect(2).height(),
                rect(3).height()
            ],
            [58., 50., 50., 58.]
        );
        assert_eq!(rect(2).top() - rect(1).bottom(), divider_height(ui));
    });
}

#[test]
fn wrapping_dialog_and_child_measurements_match_registration() {
    let ctx = Context::default();
    let id = Id::new("measured");
    let items = [
        DropdownItem::new("Display").icon(Symbol::Settings),
        DropdownItem::new("An option with a very long title and many words to wrap")
            .summary("An equally long explanation to measure separately below it."),
    ];
    let rows: Vec<_> = Items::Single(&items).rows(None).collect();
    for mode in [Mode::Popup, Mode::Dialog, Mode::Primary, Mode::Children] {
        frame(&ctx, vec![], |ui| {
            assert_eq!(menu_width(ui, &rows), 284.);
            let width = 200.;
            // CentralPanel fills the viewport, so measure inside an actual 200 pt column.
            let mut column = ui.new_child(
                UiBuilder::new().max_rect(Rect::from_min_size(ui.cursor().min, vec2(width, 800.))),
            );
            let ui = &mut column;
            let start = ui.cursor().top();
            let height = match mode {
                Mode::Popup | Mode::Dialog => {
                    draw_rows(ui, id, &rows, mode == Mode::Dialog);
                    rows_height(ui, &rows, width, mode == Mode::Dialog)
                }
                Mode::Primary => {
                    draw_primary(ui, id, &rows, None, 0.);
                    primary_height(ui, &rows, width)
                }
                Mode::Children => {
                    draw_children(ui, id, &rows);
                    children_height(ui, &rows, width)
                }
                Mode::Header => unreachable!(),
            };
            let first = ctx.read_response(id.with(rows[0].index)).unwrap().rect;
            let last = ctx.read_response(id.with(rows[1].index)).unwrap().rect;
            assert_eq!(last.bottom() - start, height);
            assert!(last.height() > first.height());
            let expected = match mode {
                Mode::Dialog => 56.,
                Mode::Children => 50.,
                _ => 58.,
            };
            assert_eq!(first.height(), expected);
        });
    }
}

#[test]
fn only_primary_and_cloned_header_use_the_submenu_chevron() {
    let ctx = Context::default();
    let children = [DropdownItem::new("Date")];
    let item = DropdownItem::new("Sort by")
        .selected(true)
        .children(&children);
    let row = Row {
        index: (2, 3),
        item,
    };
    let id = Id::new("header");
    for (progress, expected) in [(0., 56.), (0.4, 59.), (1., 64.)] {
        let output = frame(&ctx, vec![], |ui| {
            ui.set_width(200.);
            let rows = [row];
            assert_eq!(primary_height(ui, &rows, 200.), 72.);
            assert!(rows_height(ui, &rows, 200., false) < 72.);
            assert_eq!(header_height(ui, row, 200.), 64.);
            let hit = draw_header(ui, id, row, progress, progress, 56., 12.);
            assert_eq!(hit.id, id);
            assert_eq!(hit.rect.height(), expected);
        });
        let image = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => Some(mesh),
                _ => None,
            })
            .unwrap();
        let size = image.calc_bounds().size();
        if progress == 0. {
            assert_eq!(size, vec2(16., 32.));
        } else if progress == 1. {
            assert!((size - vec2(32., 16.)).length() < 0.001);
        }
    }
}

#[test]
fn disabled_groups_ignore_clicks_and_enabled_triggers_keep_their_key() {
    let ctx = Context::default();
    let id = Id::new("actions");
    let children = [DropdownItem::new("Name")];
    let items = [DropdownItem::new("Sort").children(&children)];
    let groups = [
        DropdownEntry::new(&items).enabled(false),
        DropdownEntry::new(&items),
    ];
    let rows: Vec<_> = Items::Groups(&groups).rows(None).collect();
    let run = |events| {
        let mut action = None;
        frame(&ctx, events, |ui| {
            ui.set_width(200.);
            action = draw_primary(ui, id, &rows, None, 0.);
        });
        action
    };
    run(vec![]);
    for row in &rows {
        let response = ctx.read_response(id.with(row.index)).unwrap();
        assert_eq!(response.enabled(), row.item.enabled);
        let pos = response.rect.center();
        assert_eq!(run(vec![Event::PointerMoved(pos), button(pos, true)]), None);
        assert_eq!(
            run(vec![button(pos, false)]),
            row.item.enabled.then_some(row.index)
        );
    }
}

#[test]
fn dialog_selection_uses_container_roles_even_when_disabled() {
    frame(&Context::default(), vec![], |ui| {
        let item = DropdownItem::new("Selected").selected(true);
        let colors = Colors::of(ui);
        let active = Ink::new(&colors, item, Mode::Dialog, true);
        assert_eq!(active.title, colors.on_tertiary_container);
        assert_eq!(active.summary, colors.on_tertiary_container);
        assert_eq!(active.background, colors.tertiary_container);
        let disabled = Ink::new(&colors, item, Mode::Dialog, false);
        assert_eq!(disabled.title, colors.disabled_on_secondary_variant);
        assert_eq!(disabled.background, colors.tertiary_container);
        let header = Ink::new(&colors, item, Mode::Header, true);
        assert_eq!(header.title, colors.on_surface_container);
        assert_eq!(header.summary, colors.on_surface_variant_summary);
        assert_eq!(
            Ink::new(&colors, item, Mode::Primary, true).title,
            colors.primary
        );
    });
}

#[test]
fn a_preference_packs_controls_from_the_end_but_keeps_the_page_reading_direction() {
    for platform in [false, true] {
        let ctx = Context::default();
        if platform {
            let mut fonts = egui::FontDefinitions::default();
            let stack = fonts.families[&egui::FontFamily::Proportional].clone();
            for weight in [
                crate::typography::FontWeight::Normal,
                crate::typography::FontWeight::Medium,
            ] {
                fonts.families.insert(weight.family(), stack.clone());
            }
            ctx.set_fonts(fonts);
        }
        crate::typography::set_platform_metrics(&ctx, platform);
        frame(&ctx, vec![], |ui| {
            assert_eq!(crate::typography::uses_platform_metrics(ui), platform);
            for rtl in [false, true] {
                let mut section =
                    ui.new_child(UiBuilder::new().layout(egui::Layout::top_down(if rtl {
                        egui::Align::Max
                    } else {
                        egui::Align::Min
                    })));
                crate::Preference::new("Actions").show(&mut section, |trailing| {
                    // Pack inward from the logical end. Menu text and alignment
                    // inherit the page's reading direction, not the packing order.
                    assert_eq!(trailing.layout().prefer_right_to_left(), !rtl);
                    assert_eq!(crate::menus::menu_rtl(trailing), rtl);
                });
            }
        });
    }
}
