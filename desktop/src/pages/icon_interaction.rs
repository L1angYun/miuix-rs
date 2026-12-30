// SPDX-License-Identifier: GPL-3.0-only
//! Multi-frame input tests for the actual icon page and its modal layers.

use super::Pages;
use egui::{
    CentralPanel, Context, Event, FullOutput, Id, Key, Modifiers, PointerButton, Pos2, RawInput,
    Rect, ScrollArea, Shape, vec2,
};
use miuix::Symbol;

fn frame(ctx: &Context, pages: &mut Pages, events: Vec<Event>) -> FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 640.))),
        time: Some(ctx.cumulative_frame_nr() as f64 * 0.06),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            ScrollArea::vertical().animated(false).show(ui, |ui| {
                pages.show(ui, 1);
                ui.add_space(104.);
            });
        });
    })
}

fn label(output: &FullOutput, name: &str) -> Option<Pos2> {
    // The exact result is below the focused editor repeating the same text.
    output
        .shapes
        .iter()
        .filter_map(|s| {
            if let Shape::Text(t) = &s.shape
                && t.galley.text() == name
            {
                let p = s.shape.visual_bounding_rect().center();
                return s.clip_rect.contains(p).then_some(p);
            }
            None
        })
        .max_by(|a, b| a.y.total_cmp(&b.y))
}

fn click(ctx: &Context, pages: &mut Pages, pos: Pos2) -> FullOutput {
    let event = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    // Move the mouse before pressing. An abrupt jump and press together
    // would apply the whole cursor delta as a ScrollArea drag.
    frame(ctx, pages, vec![Event::PointerMoved(pos)]);
    frame(ctx, pages, vec![event(true)]);
    frame(ctx, pages, vec![event(false)])
}

fn settle(ctx: &Context, pages: &mut Pages) -> FullOutput {
    // Include hits built on the first unobscured frame after a modal spring finishes.
    for _ in 0..12 {
        frame(ctx, pages, vec![]);
    }
    frame(ctx, pages, vec![])
}

#[test]
fn glass_suggestion_fills_and_refocuses_the_editor_at_the_end() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    pages.toggle_search();
    let visible = settle(&ctx, &mut pages);
    let [alarm, search, settings] =
        ["Alarm", "Search", "Settings"].map(|s| label(&visible, s).unwrap());
    assert!(alarm.y < search.y && search.y < settings.y);
    let search_id = Id::new(("miuix_search", "icon.search"));
    let empty = visible.platform_output.ime.unwrap();
    let chosen = click(&ctx, &mut pages, alarm);
    assert_eq!(pages.query, "Alarm");
    assert_eq!(pages.last_query, pages.query);
    assert_eq!(pages.matches.first(), Some(&Symbol::Alarm));
    assert!(pages.searching && pages.pending_icon.is_none());
    assert!(ctx.memory(|m| m.has_focus(search_id.with("query"))));
    assert!(label(&chosen, "Settings").is_none());
    assert!(chosen.platform_output.ime.unwrap().cursor_rect.left() > empty.cursor_rect.left());
    let clear = ctx
        .read_response(search_id.with("clear"))
        .unwrap()
        .rect
        .center();
    frame(&ctx, &mut pages, vec![Event::Text("X".into())]);
    assert_eq!(pages.query, "AlarmX");
    frame(&ctx, &mut pages, vec![]);
    assert!(pages.matches.is_empty());
    // No scrolling or material change can incidentally request a new pass.
    let cleared = click(&ctx, &mut pages, clear);
    assert!(pages.query.is_empty() && pages.last_query.is_empty());
    assert_eq!(cleared.platform_output.ime, Some(empty));
    assert_eq!(label(&cleared, "Settings"), Some(settings));
    assert!(ctx.memory(|m| m.has_focus(search_id.with("query"))));
}

#[test]
fn choosing_a_scrolled_suggestion_resets_the_header_in_one_retry() {
    for limit in [2_usize, 4] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        ctx.options_mut(|o| o.max_passes = limit.try_into().unwrap());
        let mut pages = Pages::default();
        pages.icon_viewport(
            Rect::from_min_size(Pos2::ZERO, vec2(420., 192.)),
            0.,
            0.,
            0.,
        );
        pages.toggle_search();
        settle(&ctx, &mut pages);
        frame(
            &ctx,
            &mut pages,
            vec![
                Event::PointerMoved(Pos2::new(180., 120.)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -32.),
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let scrolled = settle(&ctx, &mut pages);
        assert!(pages.search_offset > 8.);
        let pos = label(&scrolled, "Search").unwrap();
        let selected = click(&ctx, &mut pages, pos);
        assert_eq!(pages.matches.first(), Some(&Symbol::Search));
        assert!(pages.searching && pages.pending_icon.is_none());
        assert_eq!(pages.search_offset, 0.);
        assert_eq!(selected.platform_output.num_completed_passes, 2);
        assert!(!selected.platform_output.requested_discard());
        let idle = frame(&ctx, &mut pages, vec![]);
        assert_eq!(idle.platform_output.num_completed_passes, 1);
    }
}

#[test]
fn single_pass_glass_suggestion_keeps_focus_until_the_repaint() {
    let ctx = Context::default();
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let mut pages = Pages::default();
    pages.toggle_search();
    let visible = settle(&ctx, &mut pages);
    let pos = label(&visible, "Search").unwrap();
    let selected = click(&ctx, &mut pages, pos);
    assert_eq!(pages.query, "Search");
    assert_eq!(selected.platform_output.num_completed_passes, 1);
    assert!(selected.platform_output.requested_discard());
    assert!(ctx.has_requested_repaint());
    assert!(ctx.memory(|m| m.has_focus(Id::new(("miuix_search", "icon.search")).with("query"))));
    frame(&ctx, &mut pages, vec![]);
    assert_eq!(pages.matches.first(), Some(&Symbol::Search));
    assert!(pages.searching && pages.pending_icon.is_none());
}

#[test]
fn opaque_search_suspends_grid_labels_and_hits_until_dismissal() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut pages = Pages::default();
        pages.icon_options(glass, true);
        let visible = settle(&ctx, &mut pages);
        let first = label(&visible, "Abstract").unwrap();
        let id = Id::new(("icon.cell", Symbol::Abstract));
        assert!(ctx.read_response(id).is_some());
        pages.toggle_search();
        let open = settle(&ctx, &mut pages);
        assert!(label(&open, "Abstract").is_none());
        assert!(ctx.read_response(id).is_none());
        pages.toggle_search();
        let restored = settle(&ctx, &mut pages);
        assert_eq!(label(&restored, "Abstract"), Some(first));
        assert!(ctx.read_response(id).is_some());
    }
}

#[test]
fn enter_cannot_open_a_grid_cell_scrolled_to_the_clip_edge() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    let cell = Id::new(("icon.cell", Symbol::Add));
    let draw = |pages: &mut Pages, bottom: f32, events| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 640.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let mut clip = ui.clip_rect();
                clip.max.y = bottom;
                ui.shrink_clip_rect(clip);
                pages.show(ui, 1);
            });
        });
    };
    draw(&mut pages, 640., vec![]);
    let top = ctx.read_response(cell).unwrap().rect.top();
    ctx.memory_mut(|m| m.request_focus(cell));
    draw(&mut pages, top + 1., vec![]);
    assert!(ctx.memory(|m| m.has_focus(cell)));
    draw(&mut pages, top, vec![key(Key::Enter)]);
    assert!(pages.preview.is_none());
    assert!(!ctx.memory(|m| m.has_focus(cell)));
}

#[test]
fn replacing_a_result_list_during_a_press_cannot_select_the_new_first_hit() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pages = Pages::default();
        pages.icon_options(glass, false);
        pages.toggle_search();
        settle(&ctx, &mut pages);
        frame(&ctx, &mut pages, vec![Event::Text("A".into())]);
        let list = frame(&ctx, &mut pages, vec![]);
        let pos = label(&list, pages.matches[0].name()).unwrap();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut pages, vec![Event::PointerMoved(pos)]);
        frame(&ctx, &mut pages, vec![button(true)]);
        pages.query = "Search".into();
        frame(&ctx, &mut pages, vec![]);
        frame(&ctx, &mut pages, vec![button(false)]);
        assert_eq!(pages.matches.first(), Some(&Symbol::Search));
        assert!(pages.searching && pages.pending_icon.is_none());
        let ready = frame(&ctx, &mut pages, vec![]);
        click(&ctx, &mut pages, label(&ready, "Search").unwrap());
        assert_eq!(pages.pending_icon, Some(Symbol::Search));
    }
}

#[test]
fn selecting_search_hit_jumps_to_full_grid_after_dismissal() {
    for glass in [true, false] {
        let ctx = Context::default();
        let mut pages = Pages {
            weight: 417.,
            ..Pages::default()
        };
        pages.icon_options(glass, true);
        let first = settle(&ctx, &mut pages);
        let cell = Id::new(("icon.cell", Symbol::VerticalSplit));
        assert!(ctx.read_response(cell).is_none());
        if glass {
            pages.toggle_search();
        } else {
            click(&ctx, &mut pages, label(&first, "Search icons").unwrap());
        }
        let visible = settle(&ctx, &mut pages);
        assert!(pages.searching);
        assert_eq!(label(&visible, "Settings").is_some(), glass);
        frame(&ctx, &mut pages, vec![Event::Text("VerticalSplit".into())]);
        let results = frame(&ctx, &mut pages, vec![]);
        click(&ctx, &mut pages, label(&results, "VerticalSplit").unwrap());
        assert!(
            !pages.searching,
            "glass={glass}, hit={:?}",
            pages.pending_icon
        );
        assert_eq!(pages.pending_icon, Some(Symbol::VerticalSplit));
        settle(&ctx, &mut pages);
        assert!(pages.query.is_empty() && pages.pending_icon.is_none());
        assert!(pages.preview.is_none());
        assert_eq!(pages.weight, 417.);
        let hit = ctx
            .read_response(cell)
            .expect("target not scrolled into view");
        assert!(hit.interact_rect.is_positive() && hit.rect.top() >= 56.);
        assert_eq!(pages.icons.len(), Symbol::ALL.len());
    }
}

#[test]
fn search_jump_waits_four_hundred_ms_even_when_motion_is_disabled() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pages = Pages::default();
        pages.icon_options(glass, true);
        pages.toggle_search();
        settle(&ctx, &mut pages);
        frame(&ctx, &mut pages, vec![Event::Text("VerticalSplit".into())]);
        let results = frame(&ctx, &mut pages, vec![]);
        click(&ctx, &mut pages, label(&results, "VerticalSplit").unwrap());
        assert!(!pages.searching);
        let at = ctx.input(|i| i.time);
        let cell = Id::new(("icon.cell", Symbol::VerticalSplit));
        for _ in 0..6 {
            frame(&ctx, &mut pages, vec![]);
            assert_eq!(pages.pending_icon, Some(Symbol::VerticalSplit));
            assert!(ctx.read_response(cell).is_none());
        }
        assert!(ctx.input(|i| i.time) < at + 0.4);
        frame(&ctx, &mut pages, vec![]);
        assert!(ctx.input(|i| i.time) >= at + 0.4);
        assert!(pages.pending_icon.is_none());
        frame(&ctx, &mut pages, vec![]);
        assert!(ctx.read_response(cell).is_some());
    }
}

#[test]
fn search_jump_snaps_the_title_independently_of_the_grid() {
    let ctx = Context::default();
    let mut pages = Pages {
        pending_icon: Some(Symbol::VerticalSplit),
        jump_after: 0.4,
        ..Pages::default()
    };
    let mut offset = 0.;
    let mut draw = |time| {
        let mut sample = (0., 0., false);
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 640.))),
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let out =
                        ScrollArea::vertical()
                            .vertical_scroll_offset(offset)
                            .show(ui, |list| {
                                list.add_space(92.);
                                pages.show(list, 1);
                                false
                            });
                    let header = pages.icon_jump_header(ui, offset, 36., &out);
                    offset = out.state.offset.y;
                    sample = (header, offset, pages.icon_jump.is_some());
                });
            },
        );
        sample
    };
    assert_eq!(draw(0.399), (0., 0., false));
    assert_eq!(draw(0.4), (0., 0., true));
    let (early, _, _) = draw(0.42);
    let (middle, grid, moving) = draw(0.46);
    assert!(early > 0. && middle > early && middle < 36. && moving);
    assert!(
        grid > 36.,
        "the title is still snapping even after the grid moved {grid} points"
    );
    let (header, _, moving) = draw(0.7);
    assert!(header >= 36. && !moving);
    draw(0.8);
    assert!(
        ctx.read_response(Id::new(("icon.cell", Symbol::VerticalSplit)))
            .is_some()
    );
    assert!(pages.pending_icon.is_none() && pages.icon_jump.is_none());
}

#[test]
fn search_jump_recovers_on_a_short_grid_and_never_replays_its_destination() {
    let ctx = Context::default();
    let mut pages = Pages {
        pending_icon: Some(Symbol::VerticalSplit),
        ..Pages::default()
    };
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            if ctx.current_pass_index() == 0 {
                assert_eq!(
                    pages.take_search_target(ctx, false),
                    Some(Symbol::VerticalSplit)
                );
                let short = ScrollArea::vertical().show(ui, |list| {
                    list.add_space(20.);
                    false
                });
                assert_eq!(pages.icon_jump_header(ui, 12., 36., &short), 0.);
                assert!(pages.icon_jump.is_none());
                ctx.request_discard("Repeat layout after the search closes");
            }
            assert_eq!(pages.take_search_target(ctx, false), None);
        });
    });
}

#[test]
fn glass_search_clears_stale_scroll_material_in_the_same_frame() {
    for clear in [true, false] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pages = Pages::default();
        pages.toggle_search();
        settle(&ctx, &mut pages);
        frame(&ctx, &mut pages, vec![Event::Text("S".into())]);
        frame(
            &ctx,
            &mut pages,
            vec![
                Event::PointerMoved(Pos2::new(180., 290.)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -240.),
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let scrolled = settle(&ctx, &mut pages);
        let layers = |out: FullOutput| {
            let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
            [
                crate::gpu::SEARCH_GLASS,
                egui::TextureId::User(u64::MAX - 3),
            ]
            .map(|id| {
                jobs.iter().any(|job| {
                    matches!(&job.primitive,
                    egui::epaint::Primitive::Mesh(m) if m.texture_id == id)
                })
            })
        };
        assert!(pages.search_offset > 8.);
        assert_eq!(layers(scrolled), [true, true]);
        let result = if clear {
            let id = Id::new(("miuix_search", "icon.search")).with("clear");
            let button = ctx.read_response(id).unwrap().rect.center();
            click(&ctx, &mut pages, button)
        } else {
            frame(&ctx, &mut pages, vec![Event::Text("zzzz".into())])
        };
        assert_eq!(pages.query, if clear { "" } else { "Szzzz" });
        assert!(pages.matches.is_empty());
        assert_eq!(pages.search_offset, 0.);
        assert_eq!(label(&result, "Settings").is_some(), clear);
        assert_eq!(layers(result), [false, false]);
    }
}

#[test]
fn repeated_back_after_clearing_a_suggestion_does_not_select_a_result() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    let search = Id::new(("miuix_search", "icon.search"));
    for back in [Key::Escape, Key::BrowserBack] {
        pages.toggle_search();
        let visible = settle(&ctx, &mut pages);
        click(&ctx, &mut pages, label(&visible, "Search").unwrap());
        assert_eq!(pages.query, "Search");
        let clear = ctx
            .read_response(search.with("clear"))
            .unwrap()
            .rect
            .center();
        let suggestions = click(&ctx, &mut pages, clear);
        click(&ctx, &mut pages, label(&suggestions, "Alarm").unwrap());
        assert_eq!(pages.matches.first(), Some(&Symbol::Alarm));
        assert!(pages.searching && pages.pending_icon.is_none());
        frame(&ctx, &mut pages, vec![key(back)]);
        frame(&ctx, &mut pages, vec![release(back)]);
        assert!(!pages.searching && pages.query.is_empty());
        assert!(pages.pending_icon.is_none());
        settle(&ctx, &mut pages);
        assert!(pages.matches.is_empty() && pages.preview.is_none());
    }
    // The suggestion and its exact hit both occupy slot zero. A new click
    // must still activate the result after the previous sessions closed.
    pages.toggle_search();
    let suggestions = settle(&ctx, &mut pages);
    let results = click(&ctx, &mut pages, label(&suggestions, "Alarm").unwrap());
    click(&ctx, &mut pages, label(&results, "Alarm").unwrap());
    assert_eq!(pages.pending_icon, Some(Symbol::Alarm));
    assert!(!pages.searching);
}

#[test]
fn keyboard_back_clears_results_without_moving_the_grid() {
    for back in [Key::Escape, Key::BrowserBack] {
        let ctx = Context::default();
        let mut pages = Pages::default();
        pages.toggle_search();
        settle(&ctx, &mut pages);
        frame(&ctx, &mut pages, vec![Event::Text("Search".into())]);
        let pressed = frame(&ctx, &mut pages, vec![key(back)]);
        let closed = if back == Key::Escape {
            // GlassSearchOverlay.kt handles Escape in onPreviewKeyEvent on key up.
            assert!(pages.searching);
            assert_eq!(pages.query, "Search");
            let mut release = key(back);
            if let Event::Key { pressed, .. } = &mut release {
                *pressed = false;
            }
            frame(&ctx, &mut pages, vec![release])
        } else {
            pressed
        };
        let editor = Id::new(("miuix_search", "icon.search")).with("query");
        assert!(!pages.searching && pages.query.is_empty());
        assert!(!ctx.memory(|m| m.has_focus(editor)));
        assert!(closed.platform_output.ime.is_none());
        settle(&ctx, &mut pages);
        assert!(!pages.searching && pages.query.is_empty());
        assert!(pages.pending_icon.is_none() && pages.preview.is_none());
        assert!(
            ctx.read_response(Id::new(("icon.cell", Symbol::Abstract)))
                .is_some()
        );
    }
}

fn release(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn plain_search_has_a_non_editable_launcher_and_a_focused_expanded_input() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    pages.icon_options(false, true);
    settle(&ctx, &mut pages);
    let launch = Id::new("icon.search.launch");
    let pager = Id::new("icon.search.pager");
    let field = pager.with("query");
    ctx.memory_mut(|m| m.request_focus(launch));
    frame(&ctx, &mut pages, vec![]);
    assert!(!pages.searching);
    frame(&ctx, &mut pages, vec![key(Key::Enter), release(Key::Enter)]);
    assert!(pages.searching);
    let open = settle(&ctx, &mut pages);
    assert!(ctx.memory(|m| m.has_focus(field)));
    assert!(label(&open, "Search icons").is_none());
    assert!(label(&open, "Settings").is_none());
    assert!(label(&open, "Cancel").is_some());
    assert!(ctx.read_response(launch).is_none());
    let bounds = ctx.read_response(field).unwrap().rect;
    frame(&ctx, &mut pages, vec![Event::Text("Alarm".into())]);
    let results = settle(&ctx, &mut pages);
    assert!(label(&results, "Alarm").unwrap().y > bounds.bottom());
    frame(&ctx, &mut pages, vec![key(Key::Enter), release(Key::Enter)]);
    assert!(pages.searching && pages.query == "Alarm");
    assert!(ctx.memory(|m| m.has_focus(field)));
    click(&ctx, &mut pages, bounds.right_center() - vec2(26., 0.));
    assert!(pages.query.is_empty() && pages.matches.is_empty());
    assert!(ctx.memory(|m| m.has_focus(field)));
    frame(&ctx, &mut pages, vec![Event::Text("Search".into())]);
    let open = frame(&ctx, &mut pages, vec![]);
    assert_eq!(pages.query, "Search");
    click(&ctx, &mut pages, label(&open, "Cancel").unwrap());
    assert!(!pages.searching && pages.query.is_empty());
    assert!(!ctx.memory(|m| m.has_focus(field)));
    settle(&ctx, &mut pages);
    assert!(pages.last_query.is_empty() && pages.matches.is_empty());
    assert!(ctx.read_response(launch).is_some());
}

#[test]
fn plain_empty_search_restores_its_hint_before_the_launcher_can_be_clicked() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    pages.icon_options(false, false);
    let launcher = Id::new("icon.search.launch");
    let grid = settle(&ctx, &mut pages);
    let resting = label(&grid, "Search icons").unwrap();
    click(&ctx, &mut pages, resting);
    let open = settle(&ctx, &mut pages);
    assert!(label(&open, "Search icons").is_none());
    click(&ctx, &mut pages, label(&open, "Cancel").unwrap());
    let closing = frame(&ctx, &mut pages, vec![]);
    let moving = label(&closing, "Search icons").unwrap();
    assert!(moving.y < resting.y);
    assert!(ctx.read_response(launcher).is_none());
    assert!(ctx.memory(|m| m.top_modal_layer().is_some()));
    let grid = settle(&ctx, &mut pages);
    assert_eq!(label(&grid, "Search icons"), Some(resting));
    assert!(ctx.read_response(launcher).is_some());
}

#[test]
fn ordinary_escape_waits_for_key_up_and_keeps_the_modal_until_the_return_is_done() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    pages.icon_options(false, false);
    let grid = settle(&ctx, &mut pages);
    click(&ctx, &mut pages, label(&grid, "Search icons").unwrap());
    settle(&ctx, &mut pages);
    frame(&ctx, &mut pages, vec![Event::Text("Alarm".into())]);
    frame(&ctx, &mut pages, vec![key(Key::Escape)]);
    assert!(pages.searching && pages.query == "Alarm");
    frame(&ctx, &mut pages, vec![release(Key::Escape)]);
    assert!(!pages.searching);
    assert!(ctx.memory(|m| m.top_modal_layer().is_some()));
    frame(&ctx, &mut pages, vec![Event::Text("ignore".into())]);
    assert_eq!(pages.query, "Alarm");
    // read_response may fall back to the previous pass for a removed widget.
    frame(&ctx, &mut pages, vec![]);
    assert!(
        ctx.read_response(Id::new("icon.search.pager").with("cancel"))
            .is_none()
    );
    settle(&ctx, &mut pages);
    assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
    assert!(pages.query.is_empty() && pages.last_query.is_empty() && pages.matches.is_empty());
    assert!(pages.pending_icon.is_none());
    assert_eq!(pages.search_offset, 0.);
}

#[test]
fn browser_back_during_ordinary_expansion_cannot_leave_a_stale_query_or_focus() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    pages.icon_options(false, true);
    let grid = settle(&ctx, &mut pages);
    click(&ctx, &mut pages, label(&grid, "Search icons").unwrap());
    frame(&ctx, &mut pages, vec![]);
    frame(&ctx, &mut pages, vec![Event::Text("Icon".into())]);
    let closed = frame(&ctx, &mut pages, vec![key(Key::BrowserBack)]);
    assert!(!pages.searching && pages.query.is_empty());
    assert!(closed.platform_output.ime.is_none());
    let grid = settle(&ctx, &mut pages);
    assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
    click(&ctx, &mut pages, label(&grid, "Search icons").unwrap());
    settle(&ctx, &mut pages);
    frame(&ctx, &mut pages, vec![Event::Text("New".into())]);
    assert_eq!(pages.query, "New");
}

#[test]
fn switching_search_style_disposes_the_inactive_overlay() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    pages.toggle_search();
    settle(&ctx, &mut pages);
    frame(&ctx, &mut pages, vec![Event::Text("Alarm".into())]);
    pages.icon_options(false, true);
    let plain = settle(&ctx, &mut pages);
    assert!(!pages.searching && pages.query.is_empty());
    assert!(label(&plain, "Search icons").is_some());
    pages.icon_options(true, true);
    frame(&ctx, &mut pages, vec![]);
    assert!(
        ctx.memory(|m| m.top_modal_layer().is_none()),
        "disposed glass overlay reappeared"
    );
    pages.toggle_search();
    settle(&ctx, &mut pages);
    frame(&ctx, &mut pages, vec![Event::Text("New".into())]);
    assert_eq!(pages.query, "New");
}

#[test]
fn ordinary_search_resets_a_scrolled_result_list_on_query_change() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut pages = Pages::default();
    pages.icon_options(false, false);
    let grid = settle(&ctx, &mut pages);
    click(&ctx, &mut pages, label(&grid, "Search icons").unwrap());
    settle(&ctx, &mut pages);
    frame(&ctx, &mut pages, vec![Event::Text("S".into())]);
    frame(
        &ctx,
        &mut pages,
        vec![
            Event::PointerMoved(Pos2::new(180., 290.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -200.),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    settle(&ctx, &mut pages);
    assert!(pages.search_offset > 0.);
    frame(&ctx, &mut pages, vec![Event::Text("earch".into())]);
    assert_eq!(pages.query, "Search");
    assert_eq!(pages.search_offset, 0.);
    assert_eq!(pages.matches.first(), Some(&Symbol::Search));
    frame(&ctx, &mut pages, vec![key(Key::BrowserBack)]);
    frame(&ctx, &mut pages, vec![]);
    assert!(pages.query.is_empty() && pages.matches.is_empty());
    assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
}

#[test]
fn plain_header_is_pinned_then_the_field_travels_from_it_to_the_safe_top() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    pages.icon_options(false, true);
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(420., 640.));
    let launch = Id::new("icon.search.launch");
    let pager = Id::new("icon.search.pager");
    let field = pager.with("query");
    let mut draw = |header, scroll, events| {
        let mut positions = [None; 2];
        let input = RawInput {
            screen_rect: Some(bounds),
            time: Some(ctx.cumulative_frame_nr() as f64 * 0.06),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    pages.icon_viewport(bounds, 16., header, (header - 72.).max(0.));
                    ScrollArea::vertical().show(ui, |ui| {
                        ui.add_space(header);
                        pages.show(ui, 1);
                    });
                    pages.icon_search_bar(ui, scroll);
                    positions =
                        [launch, field].map(|id| ctx.read_response(id).map(|hit| hit.rect.top()));
                });
        });
        positions
    };
    assert!(draw(0., 0., vec![])[0].is_none());
    assert_eq!(draw(108., 0., vec![])[0], Some(108.));
    let origin = draw(108., 350., vec![])[0].unwrap();
    assert_eq!(origin, 72.);
    ctx.memory_mut(|m| m.request_focus(launch));
    draw(108., 350., vec![key(Key::Space), release(Key::Space)]);
    assert_eq!(draw(108., 350., vec![])[1], Some(origin));
    let middle = draw(108., 350., vec![])[1].unwrap();
    assert!(middle > 28. && middle < origin, "{middle}");
    assert!(ctx.read_response(pager.with("cancel")).is_none());
    for _ in 0..6 {
        draw(108., 350., vec![]);
    }
    assert_eq!(ctx.read_response(field).unwrap().rect.top(), 28.);
    assert!(ctx.read_response(pager.with("cancel")).is_some());
    assert!(ctx.memory(|m| m.has_focus(field)));
    draw(108., 350., vec![key(Key::BrowserBack)]);
    assert!(!ctx.memory(|m| m.has_focus(field)));
    for _ in 0..6 {
        draw(108., 350., vec![]);
    }
    assert_eq!(draw(108., 350., vec![])[0], Some(origin));
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn preview_slider_drag_and_keys_stay_local_and_reopen_at_the_grid_weight() {
    let ctx = Context::default();
    let mut pages = Pages {
        weight: 412.5,
        ..Pages::default()
    };
    let grid = settle(&ctx, &mut pages);
    assert!(label(&grid, "413").is_some());
    let icon = Symbol::Abstract;
    let cell = ctx
        .read_response(Id::new(("icon.cell", icon)))
        .unwrap()
        .rect
        .center();
    let dialog = Id::new(("icon.preview", icon));
    click(&ctx, &mut pages, cell);
    let visible = settle(&ctx, &mut pages);
    assert!(label(&visible, "wght = 413 (Content)").is_some());
    let preset = ctx.read_response(dialog.with(0usize)).unwrap().rect;
    let start = Pos2::new(preset.center().x, preset.top() - 12. - 14.);
    let end = start + vec2(preset.width() * 3., 0.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(
        &ctx,
        &mut pages,
        vec![Event::PointerMoved(start), button(start, true)],
    );
    frame(&ctx, &mut pages, vec![Event::PointerMoved(end)]);
    frame(&ctx, &mut pages, vec![button(end, false)]);
    let dragged = pages.preview.as_ref().unwrap().weight;
    assert!((500. ..700.).contains(&dragged), "{dragged}");
    frame(&ctx, &mut pages, vec![key(Key::ArrowLeft)]);
    assert!((pages.preview.as_ref().unwrap().weight - (dragged - 5.5)).abs() < 0.01);
    for (k, expected) in [(Key::Home, 150.), (Key::End, 700.)] {
        frame(&ctx, &mut pages, vec![key(k)]);
        assert_eq!(pages.preview.as_ref().unwrap().weight, expected);
    }
    assert_eq!(pages.weight, 412.5);
    let shown = frame(&ctx, &mut pages, vec![]);
    click(&ctx, &mut pages, label(&shown, "Close").unwrap());
    assert!(!pages.preview.as_ref().unwrap().open);
    settle(&ctx, &mut pages);
    assert!(pages.preview.is_none());
    let restored = ctx.read_response(Id::new(("icon.cell", icon))).unwrap();
    assert_eq!(restored.rect.center(), cell);
    assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
    click(&ctx, &mut pages, cell);
    assert_eq!(pages.preview.as_ref().unwrap().weight, 412.5);
}

#[test]
fn glass_preview_obeys_blur_and_keeps_the_modal_through_exit() {
    for (blur, back) in [(false, Key::Escape), (true, Key::BrowserBack)] {
        let ctx = Context::default();
        let mut pages = Pages::default();
        pages.icon_options(true, blur);
        settle(&ctx, &mut pages);
        let cell = ctx
            .read_response(Id::new(("icon.cell", Symbol::Abstract)))
            .unwrap()
            .rect
            .center();
        click(&ctx, &mut pages, cell);
        let visible = settle(&ctx, &mut pages);
        let primitives = ctx.tessellate(visible.shapes, visible.pixels_per_point);
        assert_eq!(
            primitives.iter().any(|p| matches!(&p.primitive,
                egui::epaint::Primitive::Mesh(m) if m.texture_id == crate::gpu::OVERLAY_GLASS
            )),
            blur
        );
        frame(&ctx, &mut pages, vec![key(back)]);
        assert!(!pages.preview.as_ref().unwrap().open);
        pages.toggle_search();
        assert!(!pages.searching);
        let exit = frame(&ctx, &mut pages, vec![Event::Copy]);
        assert!(exit.platform_output.commands.is_empty());
        settle(&ctx, &mut pages);
        assert!(pages.preview.is_none());
    }
}
