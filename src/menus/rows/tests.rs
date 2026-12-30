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
fn another_viewport_cannot_consume_a_pending_arrow_or_hide_the_keyboard_highlight() {
    use egui::ViewportId;

    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let root = ViewportId::ROOT;
    let child = ViewportId::from_hash_of("menu peer");
    let id = Id::new("same menu");
    let first = id.with((0usize, 0usize));
    let second = id.with((0usize, 1usize));
    let items = [DropdownItem::new("First"), DropdownItem::new("Second")];
    let rows: Vec<_> = Items::Single(&items).rows(None).collect();
    let draw = |viewport_id, events| {
        let mut input = RawInput {
            viewport_id,
            events,
            ..Default::default()
        };
        input.viewports.entry(child).or_default().parent = Some(root);
        let mut state = None;
        let _ = ctx.run(input, |ctx| {
            if viewport_id == root {
                ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
            }
            CentralPanel::default().show(ctx, |ui| {
                if ctx.cumulative_pass_nr() == 0 {
                    ui.memory_mut(|m| m.request_focus(first));
                }
                ui.set_width(200.);
                let mut list = RowList::popup(ui, &rows, 200.);
                draw_list(ui, id, &mut list, None);
                state = Some((ui.memory(|m| m.focused()), keyboard_focus(ui)));
            });
        });
        state.unwrap()
    };
    draw(root, vec![]);
    draw(child, vec![]);
    draw(child, vec![]);
    let key = Event::Key {
        key: Key::ArrowDown,
        pressed: true,
        physical_key: None,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    assert_eq!(draw(root, vec![key]), (Some(second), true));
    // This child pass number is exactly the root's next pass number.
    assert_eq!(
        draw(child, vec![Event::PointerMoved(pos2(400., 200.))]),
        (Some(first), false)
    );
    assert_eq!(draw(root, vec![]), (Some(second), true));
}

#[test]
fn standalone_choices_match_the_list_edges_and_dialog_insets() {
    let ctx = Context::default();
    frame(&ctx, vec![], |ui| {
        let item = DropdownItem::new("Audio").icon(Symbol::Settings);
        for (index, height) in [58., 50., 58.].into_iter().enumerate() {
            let row = ui.add(DropdownRow::new(item).position(index, 3));
            assert_eq!(row.rect.height(), height);
        }
        let only = ui.add(DropdownRow::new(item));
        let middle = ui.add(DropdownRow::new(item).edges(false, false));
        let submenu = ui.add(DropdownRow::new("More").has_submenu(true));
        let dialog = ui.add(DropdownRow::new(item).dialog_mode(true));
        assert_eq!(only.rect.height(), 66.);
        assert_eq!(middle.rect.height(), 50.);
        assert_eq!(submenu.rect.height(), 72.);
        assert_eq!(dialog.rect.height(), 56.);
    });
}

#[test]
fn standalone_clicks_ignore_disabled_rows_and_keep_sibling_focus_ids() {
    let ctx = Context::default();
    let run = |enabled, events| {
        let mut rows = None;
        frame(&ctx, events, |ui| {
            rows = Some([
                ui.add(DropdownRow::new("First").enabled(enabled)),
                ui.add(DropdownRow::new("Second").selected(true)),
            ]);
        });
        rows.unwrap()
    };
    let [first, second] = run(false, vec![]);
    let pos = first.rect.center();
    assert!(!first.enabled());
    for enabled in [false, true] {
        run(enabled, vec![]);
        let rows = run(enabled, vec![Event::PointerMoved(pos), button(pos, true)]);
        assert_eq!(rows[1].id, second.id);
        assert!(!rows[0].clicked());
        let rows = run(enabled, vec![button(pos, false)]);
        assert_eq!(rows[0].clicked(), enabled);
        assert!(!rows[1].clicked());
    }
}

#[test]
fn disabling_a_pressed_standalone_choice_cancels_that_press() {
    let ctx = Context::default();
    let run = |enabled, events| {
        let mut hit = None;
        frame(&ctx, events, |ui| {
            hit = Some(ui.add(DropdownRow::new("Choice").enabled(enabled)));
        });
        hit.unwrap()
    };
    let pos = run(true, vec![]).rect.center();
    run(true, vec![Event::PointerMoved(pos), button(pos, true)]);
    run(false, vec![]);
    run(true, vec![]);
    assert!(!run(true, vec![button(pos, false)]).clicked());
    assert!(run(true, vec![button(pos, true), button(pos, false)]).clicked());
}

#[test]
fn cancelled_touch_does_not_leave_a_mouse_highlight_on_the_choice() {
    let ctx = Context::default();
    let draw = |events| {
        let mut hit = None;
        let out = frame(&ctx, events, |ui| {
            hit = Some(ui.add(DropdownRow::new("Choice")));
        });
        let tint = out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Path(p) if p.closed => Some(p.fill.a()),
            _ => None,
        });
        (hit.unwrap(), tint)
    };
    let pos = draw(vec![]).0.rect.center();
    let touch = |phase| Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase,
        pos,
        force: None,
    };
    let (_, tint) = draw(vec![
        touch(egui::TouchPhase::Start),
        Event::PointerMoved(pos),
        button(pos, true),
    ]);
    assert_eq!(tint, Some(26));
    let (hit, tint) = draw(vec![
        touch(egui::TouchPhase::Cancel),
        button(pos, false),
        Event::PointerGone,
    ]);
    assert!(!hit.clicked() && !hit.is_pointer_button_down_on());
    assert_eq!(tint, None);
    assert_eq!(draw(vec![Event::PointerMoved(pos)]).1, Some(14));
    assert_eq!(draw(vec![Event::WindowFocused(false)]).1, None);
}

#[test]
fn standalone_submenu_activates_on_the_logical_forward_arrow() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let run = |events| {
            let mut row = None;
            frame(&ctx, events, |ui| {
                let mut owner =
                    ui.new_child(UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl)));
                row = Some(owner.add(DropdownRow::new("More").has_submenu(true)));
            });
            row.unwrap()
        };
        run(vec![]).request_focus();
        assert!(run(vec![]).has_focus());
        let key = if rtl { Key::ArrowLeft } else { Key::ArrowRight };
        let events = [true, false].map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        assert!(run(events.into()).clicked());
        assert!(!run(vec![]).clicked());
    }
}

#[test]
fn custom_selected_title_summary_indicator_and_background_are_independent() {
    let ctx = Context::default();
    let selected = DropdownItem::new("Music").summary("Stereo").selected(true);
    let out = frame(&ctx, vec![], |ui| {
        let custom = DropdownColors {
            selected_content: Color32::RED,
            selected_summary: Color32::GREEN,
            selected_indicator: Color32::BLUE,
            selected_container: Color32::YELLOW,
            ..DropdownColors::of(ui)
        };
        ui.add(DropdownRow::new(selected).colors(custom));
        let colors = RowColors::new(ui, Mode::Primary, Some(custom));
        let children = [DropdownItem::new("Preset")];
        let submenu = Ink::new(&colors, selected.children(&children), Mode::Primary, true);
        assert_eq!(submenu.indicator, custom.selected_content);
        let disabled = Ink::new(&colors, selected, Mode::Popup, false);
        assert_eq!(
            disabled.indicator,
            Colors::of(ui).disabled_on_secondary_variant
        );
        assert_eq!(disabled.background, custom.selected_container);
    });
    for (label, color) in [("Music", Color32::RED), ("Stereo", Color32::GREEN)] {
        assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
            if t.galley.text() == label && t.fallback_color == color)));
    }
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == Color32::YELLOW))
    );
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Mesh(mesh)
        if mesh.vertices.iter().any(|v| v.color == Color32::BLUE)))
    );
}

#[test]
fn dropdown_rows_inherit_main_leading_and_summary_weight_with_either_indicator() {
    let ctx = Context::default();
    frame(&ctx, vec![], |ui| {
        let styles = TextStyles {
            main: TextStyle::new(18.).bold().line_height(1.5),
            body1: TextStyle::new(16.).line_height(2.),
            body2: TextStyle::new(14.).line_height(2.),
            ..Default::default()
        };
        styles.scope(ui, |ui| {
            let item = DropdownItem::new("Audio")
                .summary("Stereo")
                .icon(Symbol::Settings);
            let layout = Layout::measure(ui, item.into(), 200., Mode::Header, false, false);
            assert_eq!(
                layout.title_style,
                TextStyle::new(16.).medium().line_height(1.5)
            );
            assert_eq!(
                layout.summary_style,
                TextStyle::new(14.).bold().line_height(1.5)
            );
            for submenu in [false, true] {
                let row = ui.add(
                    DropdownRow::new(item)
                        .edges(false, false)
                        .selected(true)
                        .has_submenu(submenu)
                        .enabled(false),
                );
                assert!(!row.enabled());
                assert_eq!(row.rect.height(), 12. + 24. + 21. + 12.);
            }
        });
    });
}

#[test]
fn dropdown_arrow_reserves_the_small_slot_and_keeps_its_unbounded_image() {
    let ctx = Context::default();
    let output = frame(&ctx, vec![], |ui| {
        ui.add_space(20.);
        ui.horizontal(|ui| {
            let arrow = ui.add(DropdownArrowEndAction::new(Color32::RED));
            assert_eq!(arrow.rect.size(), vec2(10., 16.));
            assert!(!arrow.sense.senses_click());
        });
    });
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Mesh(mesh)
        if mesh.calc_bounds().size() == vec2(14., 32.)
            && mesh.vertices.iter().any(|v| v.color == Color32::RED)))
    );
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
        let mut list = RowList::popup(ui, &rows, width);
        let height = list.size.y;
        let start = ui.cursor().top();
        assert_eq!(draw_list(ui, id, &mut list, None), None);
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
fn drawing_consumes_the_measured_prefix_and_reflows_if_the_host_narrows() {
    let ctx = Context::default();
    let items = [DropdownItem::new("A long label that wraps in a narrow host"); 10];
    let rows: Vec<_> = Items::Single(&items).rows(None).collect();
    let id = Id::new("measured-prefix");
    for width in [284., 180.] {
        let mut measured = None;
        let output = frame(&ctx, vec![], |ui| {
            let mut list = RowList::primary(ui, &rows, 284.);
            assert_eq!(list.measured.iter().flatten().count(), 8);
            let first = list.measured[0].as_mut().unwrap();
            // Give the probe its own Arc so an egui font cache hit can't
            // masquerade as reuse of the measured row.
            first.title = Arc::new((*first.title).clone());
            measured = Some(first.title.clone());
            let mut column = ui.new_child(
                UiBuilder::new().max_rect(Rect::from_min_size(ui.cursor().min, vec2(width, 800.))),
            );
            draw_list(&mut column, id, &mut list, None);
            assert!(list.measured.iter().all(Option::is_none));
            let last = ctx.read_response(id.with(rows[9].index)).unwrap();
            assert_eq!(last.rect.width(), width);
        });
        let first = measured.unwrap();
        let reused = output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(t) if Arc::ptr_eq(&t.galley, &first)));
        assert_eq!(reused, width == 284.);
    }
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
            let mut list = RowList::new(&rows, mode).measure(ui, width);
            let height = list.size.y;
            if mode == Mode::Dialog {
                list = RowList::dialog(&rows);
            }
            draw_list(ui, id, &mut list, None);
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
        item: item.into(),
    };
    let id = Id::new("header");
    for (progress, expected) in [(0., 56.), (0.4, 59.), (1., 64.)] {
        let output = frame(&ctx, vec![], |ui| {
            ui.set_width(200.);
            let rows = [row];
            assert_eq!(RowList::primary(ui, &rows, 200.).size.y, 72.);
            assert!(RowList::popup(ui, &rows, 200.).size.y < 72.);
            let header = Layout::header(ui, row, 200.);
            assert_eq!(header.height, 64.);
            let hit = draw_header(ui, id, row, header, (progress, progress), (56., 12.), None);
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
            let mut list = RowList::primary(ui, &rows, 200.);
            action = draw_list(ui, id, &mut list, None);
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
        let dialog = RowColors::new(ui, Mode::Dialog, None);
        let popup = RowColors::new(ui, Mode::Primary, None);
        let active = Ink::new(&dialog, item, Mode::Dialog, true);
        assert_eq!(active.title, colors.on_tertiary_container);
        assert_eq!(active.summary, colors.on_tertiary_container);
        assert_eq!(active.background, colors.tertiary_container);
        let disabled = Ink::new(&dialog, item, Mode::Dialog, false);
        assert_eq!(disabled.title, colors.disabled_on_secondary_variant);
        assert_eq!(disabled.background, colors.tertiary_container);
        let header = Ink::new(&popup, item, Mode::Header, true);
        assert_eq!(header.title, colors.on_surface_container);
        assert_eq!(header.summary, colors.on_surface_variant_summary);
        assert_eq!(
            Ink::new(&popup, item, Mode::Primary, true).title,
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
