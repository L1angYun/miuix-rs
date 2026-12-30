// SPDX-License-Identifier: GPL-3.0-only
//! Page selection and input ownership in AppContent.kt's main pager.
use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase};

fn run(ctx: &Context, demo: &mut Demo, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| demo.show(ctx));
}

fn finger(ctx: &Context, demo: &mut Demo, phase: TouchPhase, x: f32) {
    let pos = pos2(x, 201.);
    let mut events = vec![
        Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos,
            force: None,
        },
        Event::PointerMoved(pos),
    ];
    if phase != TouchPhase::Move {
        events.push(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: phase == TouchPhase::Start,
            modifiers: Modifiers::NONE,
        });
        if phase != TouchPhase::Start {
            events.push(Event::PointerGone);
        }
    }
    run(ctx, demo, events);
}
fn back(key: Option<Key>, pressed: bool) -> Event {
    match key {
        Some(key) => Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
        None => Event::PointerButton {
            pos: pos2(54., 50.),
            button: PointerButton::Extra1,
            pressed,
            modifiers: Modifiers::NONE,
        },
    }
}

#[test]
fn color_swatches_follow_the_navigation_composition_window() {
    use egui::{Color32, Shape, Theme};
    use miuix::Colors;

    for deep in [false, true] {
        let ctx = Context::default();
        let mut app = Demo::new(2, false, false);
        let render = |app: &mut Demo, theme| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
                system_theme: Some(theme),
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                ctx.style_mut(|s| s.animation_time = 0.);
                app.show(ctx);
            })
        };
        // Start either directly on a detail over Color, or on an already
        // painted Color page that will later leave the composition window.
        if deep {
            let _ = render(&mut app, Theme::Light);
        }
        app.routes.open("Navigation test").unwrap();
        let _ = render(&mut app, Theme::Light);
        if deep {
            app.routes.open("Navigation test").unwrap();
        }
        let _ = render(&mut app, Theme::Dark);
        app.routes.return_to_main();
        let output = render(&mut app, Theme::Dark);
        let fills: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Path(path) if path.fill != Color32::TRANSPARENT => Some(path.fill),
                _ => None,
            })
            .collect();
        let card = Colors::fixed(true).surface_container;
        let rows = Colors::fixed(deep);
        assert!(
            fills
                .windows(3)
                .any(|trio| trio == [card, rows.primary, rows.on_primary]),
            "deep={deep}"
        );
    }
}

#[test]
fn root_back_returns_home_once_after_leaving_settings() {
    for which in [Some(Key::Escape), Some(Key::BrowserBack), None] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut app = Demo::new(6, false, false);
        run(&ctx, &mut app, vec![]);
        for page in [4, 0] {
            for pressed in [true, false] {
                run(&ctx, &mut app, vec![back(which, pressed)]);
            }
            assert_eq!((app.settings.sub, app.page), (0, page), "{which:?}");
        }
    }
}

#[test]
fn hidden_navigation_keeps_manual_page_input_independent() {
    for cross in [false, true] {
        for enabled in [false, true] {
            let ctx = Context::default();
            let mut app = Demo::new(3, false, false);
            app.settings.nav = false;
            app.settings.cross_axis = cross;
            app.settings.page_scroll = enabled;
            run(&ctx, &mut app, vec![]);
            finger(&ctx, &mut app, TouchPhase::Start, 48.);
            finger(&ctx, &mut app, TouchPhase::Move, 345.);
            finger(&ctx, &mut app, TouchPhase::End, 345.);
            for _ in 0..48 {
                run(&ctx, &mut app, vec![]);
            }
            assert_eq!(
                app.page,
                if enabled { 2 } else { 3 },
                "enabled={enabled},cross={cross}"
            );
        }
    }
}

#[test]
fn highlight_follows_manual_motion_but_holds_the_destination_for_tab_clicks() {
    let ctx = Context::default();
    let mut app = Demo::new(3, false, false);
    run(&ctx, &mut app, vec![]);
    finger(&ctx, &mut app, TouchPhase::Start, 48.);
    finger(&ctx, &mut app, TouchPhase::Move, 345.);
    assert!(app.pager.is_dragging());
    assert_eq!(app.page, 2);
    finger(&ctx, &mut app, TouchPhase::Move, 80.);
    assert_eq!(app.page, 3);
    finger(&ctx, &mut app, TouchPhase::End, 80.);
    app.page = 0;
    run(&ctx, &mut app, vec![]);
    assert!(app.pager.position() > 1.);
    assert_eq!(app.page, 0);
    finger(&ctx, &mut app, TouchPhase::Start, 342.);
    finger(&ctx, &mut app, TouchPhase::Move, 102.);
    assert!(
        app.pager.is_dragging(),
        "manual drag must interrupt a running spring"
    );
}

#[test]
fn active_icon_search_consumes_one_back_before_the_pager() {
    for glass in [true, false] {
        for which in [Some(Key::Escape), Some(Key::BrowserBack), None] {
            let ctx = Context::default();
            let mut app = Demo::new(1, false, false);
            app.settings.glass_top = glass;
            run(&ctx, &mut app, vec![]);
            app.catalog.toggle_search();
            for _ in 0..40 {
                run(&ctx, &mut app, vec![]);
            }
            assert!(app.catalog.icon_overlay_active());
            run(&ctx, &mut app, vec![back(which, true)]);
            if which == Some(Key::Escape) {
                assert!(app.catalog.icon_overlay_active());
            }
            run(&ctx, &mut app, vec![back(which, false)]);
            for _ in 0..45 {
                run(&ctx, &mut app, vec![]);
            }
            assert!(
                !app.catalog.icon_overlay_active(),
                "{which:?}, glass={glass}"
            );
            assert_eq!(app.page, 1);
            run(&ctx, &mut app, vec![back(which, true)]);
            run(&ctx, &mut app, vec![back(which, false)]);
            assert_eq!(app.page, 0);
        }
    }
}

#[test]
fn holding_back_after_leaving_settings_does_not_also_dismiss_the_tab() {
    let ctx = Context::default();
    let mut app = Demo::new(5, false, false);
    run(&ctx, &mut app, vec![]);
    run(&ctx, &mut app, vec![back(Some(Key::Escape), true)]);
    for _ in 0..3 {
        let mut key = back(Some(Key::Escape), true);
        if let Event::Key { repeat, .. } = &mut key {
            *repeat = true;
        }
        run(&ctx, &mut app, vec![key]);
    }
    assert_eq!((app.settings.sub, app.page), (0, 4));
}
