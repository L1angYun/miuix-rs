// SPDX-License-Identifier: GPL-3.0-only

use super::{Pages, SwatchGrid};
use egui::{
    CentralPanel, Context, Event, Frame, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
    Rect, Shape, WidgetType, pos2, vec2,
};
use miuix::Colors;

#[test]
fn swatch_insets_and_last_row_remain_physical_pixels_at_fractional_scale() {
    for density in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let grid = SwatchGrid::new(density);
        for width in [167., 405., 679., 680., 901.] {
            let card = Rect::from_min_size(Pos2::ZERO, vec2(width / density, grid.height(52)));
            let px = |v: f32| (v * density).round();
            let pad = (16. * density).round();
            let row = (101. * density).round();
            for i in 0..26 {
                let a = grid.cell(card, i * 2);
                let b = grid.cell(card, i * 2 + 1);
                assert_eq!(px(a.left()), pad);
                assert_eq!(px(b.right()), width - pad);
                assert_eq!(px(b.left() - a.right()), pad);
                assert_eq!(px(a.height()), row);
                assert_eq!(px(a.top()), pad + i as f32 * (row + pad));
                assert_eq!(a.top(), b.top());
                assert_eq!(a.bottom(), b.bottom());
            }
            assert_eq!(px(card.bottom() - grid.cell(card, 51).bottom()), pad);
            assert_eq!(grid.height(51), grid.height(52));
        }
    }
}

#[test]
fn swatches_do_not_invert_or_escape_a_narrow_card() {
    for width in [0., 0.5, 3., 14., 32., 63.] {
        for scale in [1., 1.25, 1.75, 2.] {
            let grid = SwatchGrid::new(scale);
            let card = Rect::from_min_size(pos2(4., 6.), vec2(width, grid.height(2)));
            for i in 0..2 {
                let cell = grid.cell(card, i);
                assert!(cell.width() >= 0.);
                assert!(cell.left() >= card.left() && cell.right() <= card.right() + 0.001);
            }
        }
    }
}

#[test]
fn tight_cards_consume_fixed_insets_before_allocating_the_two_weights() {
    let grid = SwatchGrid::new(1.);
    for (width, first, second) in [(63., 0., 16.), (70., 3., 19.), (78., 7., 23.)] {
        let card = Rect::from_min_size(Pos2::ZERO, vec2(width, grid.height(2)));
        let left = grid.cell(card, 0);
        let right = grid.cell(card, 1);
        assert_eq!(left.left(), 16.);
        assert_eq!(left.width(), first);
        assert_eq!(right.width(), second);
        assert_eq!(right.right(), width - 16.);
    }
}

fn input(height: f32, events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., height))),
        events,
        ..Default::default()
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn texts(out: &egui::FullOutput) -> impl Iterator<Item = &egui::epaint::TextShape> {
    out.shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Text(text) => Some(text),
            _ => None,
        })
}

#[test]
fn reference_rows_have_no_copy_tooltip_clipboard_feedback_or_drag_capture() {
    for (page, target) in [(2, "Primary"), (3, "The Quick Brown Fox Jumps")] {
        let ctx = Context::default();
        let mut pages = Pages::default();
        let mut frame = |time, events| {
            let mut input = input(640., events);
            input.time = Some(time);
            let mut offset = 0.;
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let scrolled = egui::ScrollArea::vertical().show(ui, |ui| {
                        assert_eq!(pages.show(ui, page), None);
                    });
                    offset = scrolled.state.offset.y;
                });
            });
            assert!(
                !out.platform_output
                    .commands
                    .iter()
                    .any(|c| matches!(c, OutputCommand::CopyText(_)))
            );
            assert_ne!(
                out.platform_output.cursor_icon,
                egui::CursorIcon::PointingHand
            );
            assert!(texts(&out).all(|t| !t.galley.text().starts_with("Copy ")));
            (out, offset)
        };
        let (out, _) = frame(0., vec![]);
        let pos = texts(&out)
            .find(|t| t.galley.text() == target)
            .unwrap()
            .visual_bounding_rect()
            .center();
        frame(0.1, vec![Event::PointerMoved(pos)]);
        frame(1.2, vec![]);
        frame(1.3, vec![button(pos, true)]);
        frame(1.4, vec![button(pos, false)]);
        // The desktop host reports both a touch contact and its primary pointer.
        use egui::TouchPhase::{End, Move, Start};
        let touch = |phase, pos| Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(0),
            phase,
            pos,
            force: None,
        };
        frame(
            1.5,
            vec![
                touch(Start, pos),
                Event::PointerMoved(pos),
                button(pos, true),
            ],
        );
        let end = pos - vec2(0., 65.);
        frame(1.52, vec![touch(Move, end), Event::PointerMoved(end)]);
        let end = end - vec2(0., 8.);
        let (_, offset) = frame(1.54, vec![touch(Move, end), Event::PointerMoved(end)]);
        assert!(
            offset > 0.,
            "page {page} must scroll when dragging its text"
        );
        frame(
            1.56,
            vec![touch(End, end), button(end, false), Event::PointerGone],
        );
    }
}

#[test]
fn screen_reader_announces_swatch_names_and_style_samples_as_static_text() {
    for (page, expected) in [
        (2, &["Current Theme Colors", "Primary", "On Primary"][..]),
        (
            3,
            &[
                "Title Styles",
                "title1",
                "32sp",
                "天地玄黄 宇宙洪荒",
                "The Quick Brown Fox Jumps",
                "0123456789 !@#$%&",
            ][..],
        ),
    ] {
        let mut pages = Pages::default();
        let ctx = Context::default();
        ctx.memory_mut(|m| m.options.screen_reader = true);
        let mut frame = |events| {
            ctx.run(input(680., events), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    assert_eq!(pages.show(ui, page), None);
                });
            })
        };
        frame(vec![]);
        for label in expected {
            let key = |pressed| Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            let out = frame(vec![key(true), key(false)]);
            let event = out
                .platform_output
                .events
                .iter()
                .map(|e| e.widget_info())
                .find(|i| i.typ == WidgetType::Label);
            assert_eq!(
                event.and_then(|i| i.label.as_deref()),
                Some(*label),
                "{:?}",
                out.platform_output.events
            );
        }
    }
}

#[test]
fn painted_swatch_remembers_theme_but_current_card_and_recreated_page_follow_live_colors() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    let dark = Colors::fixed(true);
    let light = Colors::fixed(false);
    let dynamic = Colors::platform_dynamic(true);
    let check = |pages: &mut Pages, current: Colors, remembered: Colors| {
        current.apply(&ctx);
        let output = ctx.run(input(660., vec![]), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                assert_eq!(pages.show(ui, 2), None);
            });
        });
        let mut fills = output.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Path(path) if path.fill != egui::Color32::TRANSPARENT => Some(path.fill),
            _ => None,
        });
        assert_eq!(fills.next(), Some(current.surface_container));
        assert_eq!(fills.next(), Some(remembered.primary));
        assert_eq!(fills.next(), Some(remembered.on_primary));
    };
    check(&mut pages, dark, dark);
    check(&mut pages, light, dark);
    check(&mut pages, dynamic, dark);
    pages.retain_color_page(4., light);
    pages.retain_color_page(3., light);
    pages.retain_color_page(2., dark);
    check(&mut pages, dark, light);
    pages.retain_color_page(0., light);
    check(&mut pages, dark, dark);
}

#[test]
fn style_overview_repeats_each_description_and_all_three_samples() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    let out = ctx.run(input(6000., vec![]), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            pages.show(ui, 3);
        });
    });
    let mut labels = texts(&out).map(|t| t.galley.text());
    let entries = [
        ("title1", "32sp"),
        ("title2", "24sp"),
        ("title3", "20sp"),
        ("title4", "18sp"),
        ("headline1", "17sp"),
        ("headline2", "16sp"),
        ("subtitle", "14sp / Bold"),
        ("main", "17sp"),
        ("paragraph", "17sp / lineHeight 1.2em"),
        ("body1", "16sp"),
        ("body2", "14sp"),
        ("button", "17sp"),
        ("footnote1", "13sp"),
        ("footnote2", "11sp"),
    ];
    for (heading, range) in [
        ("Title Styles", 0..4),
        ("Headline Styles", 4..6),
        ("Body Styles", 6..12),
        ("Footnote Styles", 12..14),
        ("All Styles Overview", 0..14),
    ] {
        assert_eq!(labels.next(), Some(heading));
        for &(name, description) in &entries[range] {
            for expected in [
                name,
                description,
                "天地玄黄 宇宙洪荒",
                "The Quick Brown Fox Jumps",
                "0123456789 !@#$%&",
            ] {
                assert_eq!(labels.next(), Some(expected), "{name}");
            }
        }
    }
    assert_eq!(labels.next(), None);
}

#[test]
fn color_sections_show_the_same_52_roles_and_skip_the_slider_background_extension() {
    let ctx = Context::default();
    let mut pages = Pages::default();
    let out = ctx.run(input(16000., vec![]), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            pages.show(ui, 2);
        });
    });
    let mut labels = texts(&out).map(|t| t.galley.text());
    let roles = Colors::fixed(false).swatches();
    for title in [
        "Current Theme Colors",
        "Light Theme Colors",
        "Dynamic Light Colors",
        "Dark Theme Colors",
        "Dynamic Dark Colors",
    ] {
        assert_eq!(labels.next(), Some(title));
        for &(name, _, _) in &roles[..52] {
            assert_eq!(labels.next(), Some(name), "{title}");
        }
    }
    assert_eq!(labels.next(), None);
}
