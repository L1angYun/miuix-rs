// SPDX-License-Identifier: GPL-3.0-only

use super::{Pages, SwatchGrid};
use egui::{
    CentralPanel, Context, Event, Frame, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
    Rect, Shape, WidgetType, pos2, vec2,
};
use miuix::Colors;

// Keep the mode switch deterministic on machines without MiSans. The same
// registered face is measured by the platform path and by the mobile path.
fn native_context() -> Context {
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts
        .families
        .insert(miuix::typography::FontWeight::Normal.family(), stack);
    ctx.set_fonts(fonts);
    ctx
}

fn scaled_input(density: f32) -> RawInput {
    let mut raw = input(1600., vec![]);
    raw.viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(density);
    raw
}

#[test]
fn a_desktop_hold_copies_exactly_once_and_release_does_not_open_the_preview() {
    let ctx = native_context();
    miuix::typography::set_platform_metrics(&ctx, true);
    let mut pages = Pages::default();
    let mut frame = |time, events| {
        let mut raw = scaled_input(1.75);
        raw.time = Some(time);
        raw.events = events;
        let mut notice = None;
        let out = ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| notice = pages.show(ui, 1));
            });
        });
        let copied = out
            .platform_output
            .commands
            .iter()
            .filter(|c| matches!(c,OutputCommand::CopyText(s) if s=="Abstract"))
            .count();
        (notice, copied, pages.preview.is_some())
    };
    frame(0., vec![]);
    let center = ctx
        .read_response(egui::Id::new(("icon.cell", miuix::Symbol::Abstract)))
        .unwrap()
        .rect
        .center();
    let press = || vec![Event::PointerMoved(center), button(center, true)];
    let idle = (None, 0, false);
    assert_eq!(frame(0.1, press()), idle);
    assert_eq!(frame(0.2, vec![]), idle);
    let held = frame(0.7, vec![]);
    assert_eq!(held, (Some("Copied \"Abstract\"".into()), 1, false));
    assert_eq!(frame(0.75, vec![]), idle);
    assert_eq!(frame(0.79, vec![button(center, false)]), idle);
    frame(1., press());
    frame(1.1, vec![Event::PointerMoved(center + vec2(95., 0.))]);
    assert_eq!(frame(1.65, vec![Event::PointerMoved(center)]), idle);
    assert_eq!(frame(1.7, vec![button(center, false)]), idle);
    frame(1.95, press());
    assert_eq!(frame(2., vec![Event::WindowFocused(false)]), idle);
    assert_eq!(frame(2.55, vec![Event::WindowFocused(true)]), idle);
    assert_eq!(frame(2.6, vec![button(center, false)]), idle);
    frame(3., press());
    assert_eq!(frame(3.05, vec![button(center, false)]), (None, 0, true));
}

#[test]
fn a_swatch_can_break_at_a_trailing_space_without_loosening_the_content_width() {
    let ctx = native_context();
    miuix::typography::set_platform_metrics(&ctx, true);
    let _ = ctx.run(scaled_input(1.75), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let label = "Disabled Primary Button";
            let style = miuix::typography::TextStyles::default().main;
            let layout = |s, width| super::swatch_text(ui, style, s, egui::Color32::BLACK, width);
            let width = layout("Disabled Primary", f32::INFINITY).rows[0].size.x + 0.1;
            for (w, first) in [(width, "Disabled Primary"), (width - 1., "Disabled")] {
                let galley = layout(label, w);
                assert_eq!(galley.text(), label);
                assert!(galley.rows.iter().all(|r| r.size.x <= w + 0.001));
                let rendered: String = galley.rows[0].glyphs.iter().map(|g| g.chr).collect();
                assert_eq!(rendered.trim_end(), first);
            }
        });
    });
}

#[test]
fn native_icon_truncation_keeps_the_text_inside_both_horizontal_insets() {
    // Always exercise a registered face, even without the desktop's local fonts.
    check_icon_truncation(native_context(), true);
    let ctx = Context::default();
    let _gallery = crate::gallery::Gallery::new(&ctx, false);
    check_icon_truncation(ctx, false);
}

fn check_icon_truncation(ctx: Context, require_native: bool) {
    miuix::typography::set_platform_metrics(&ctx, true);
    let mut pages = Pages::default();
    let mut native = false;
    for width in [720., 728., 715.] {
        let mut raw = scaled_input(1.75);
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(width / 1.75, 1000.)));
        let (out, labels) = miuix::typography::MeshLabels::capture(|| {
            ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    native = miuix::typography::uses_platform_metrics(ui);
                    pages.show(ui, 1);
                });
            })
        });
        if !native {
            assert!(!require_native);
            return;
        }
        let mut elided = 0;
        for g in out.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.as_ref()),
            Shape::Mesh(mesh) => labels.get(mesh),
            _ => None,
        }) {
            if g.job.halign != egui::Align::Center || g.job.wrap.max_rows != 1 {
                continue;
            }
            if g.elided {
                elided += 1;
            }
            assert!(
                g.rows[0].size.x <= g.job.wrap.max_width + 0.001,
                "{} has {}dp for {}dp",
                g.text(),
                g.rows[0].size.x,
                g.job.wrap.max_width
            );
        }
        assert!(elided > 0);
    }
}

#[test]
fn desktop_grid_distributes_whole_pixels_and_keeps_odd_masks_on_exact_edges() {
    let density = 1.75;
    for width in [717., 720., 721., 723.] {
        let ctx = native_context();
        miuix::typography::set_platform_metrics(&ctx, true);
        let mut pages = Pages::default();
        let mut raw = scaled_input(density);
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(width / density, 860.)));
        let out = ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                pages.show(ui, 1);
            });
        });
        let px = |n: f32| (n * density).round();
        let available = width - 2. * (px(12.) + px(6.));
        let share = (available / 4.).round();
        let leftover = available - 4. * share;
        let mut start = px(12.) + px(6.);
        for (i, &symbol) in pages.icons.iter().take(4).enumerate() {
            let hit = ctx
                .read_response(egui::Id::new(("icon.cell", symbol)))
                .unwrap();
            let size = share
                + if (i as f32) < leftover.abs() {
                    leftover.signum()
                } else {
                    0.
                };
            assert_eq!(px(hit.rect.left()), start);
            assert_eq!(px(hit.rect.width()), size);
            let mask = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Mesh(m) if hit.rect.contains(m.calc_bounds().center()) => {
                        Some(m.calc_bounds())
                    }
                    _ => None,
                })
                .expect("symbol texture");
            assert_eq!(px(mask.width()), px(28.));
            assert!(
                (mask.left() * density - (start + ((size - px(28.)) * 0.5).round())).abs() < 0.001
            );
            assert!((mask.top() * density - (px(hit.rect.top()) + px(10.))).abs() < 0.001);
            start += size;
        }
    }
}

#[test]
fn native_cards_independently_snap_icon_padding_and_include_the_swatch_border() {
    for density in [1.25, 1.5, 1.75, 2.] {
        let ctx = native_context();
        for native in [true, false, true] {
            miuix::typography::set_platform_metrics(&ctx, native);
            let _ = ctx.run(scaled_input(density), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    assert_eq!(ui.pixels_per_point(), density);
                    assert_eq!(miuix::typography::uses_platform_metrics(ui), native);
                    let px = |dp: f32| (dp * density).round();
                    let label = miuix::typography::TextStyles::default().footnote2;
                    let grid = super::IconGrid::measure(ui, label);
                    let row = if native {
                        2. * px(10.) + px(28.) + px(6.) + px(label.line_height_for(ui))
                    } else {
                        px(54. + label.line_height_points())
                    };
                    let bounds = Rect::from_min_size(
                        Pos2::ZERO,
                        vec2(ui.available_width(), grid.height(128)),
                    );
                    let first = grid.cell(bounds, 0);
                    let last = grid.cell(bounds, grid.columns * 18);
                    assert_eq!(px(last.top() - first.top()), 18. * (row + 2. * px(2.)));
                    let swatches = SwatchGrid::measure(ui);
                    let stride = px(if native { 100. } else { 101. }) + px(16.);
                    assert_eq!(px(swatches.row_offset(25)), 25. * stride);
                });
            });
        }
    }
}

#[test]
fn text_style_dividers_follow_measured_glyph_rows_with_independent_spacing() {
    for density in [1.25, 1.75, 2.] {
        let ctx = native_context();
        miuix::typography::set_platform_metrics(&ctx, true);
        let mut pages = Pages::default();
        let styles = miuix::typography::TextStyles::default();
        let mut heights = [0.; 3];
        let out = ctx.run(scaled_input(density), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                heights =
                    [styles.footnote1, styles.title2, styles.title3].map(|s| s.line_height_for(ui));
                pages.show(ui, 3);
            });
        });
        let px = |v: f32| (v * density).round();
        // Subpixel strokes paint one extra pixel above the layout edge.
        // Include it in the mesh height, but measure spacing from the edge.
        let stroke_px = miuix::Divider::THICKNESS * density;
        let leading_px = if stroke_px < 1.0 { 1.0 } else { 0.0 };
        let dividers = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Mesh(mesh) if mesh.texture_id == egui::TextureId::default() => {
                    let bounds = mesh.calc_bounds();
                    (bounds.width() > 250. && px(bounds.height()) == stroke_px.ceil() + leading_px)
                        .then_some(bounds.top() + leading_px / density)
                }
                _ => None,
            })
            .take(3)
            .collect::<Vec<_>>();
        assert_eq!(dividers.len(), 3);
        for (i, span) in dividers.windows(2).enumerate() {
            let lines: usize = texts(&out)
                .filter(|t| {
                    t.pos.y > span[0]
                        && t.pos.y < span[1]
                        && t.galley.job.sections[0].format.font_id.size == [24., 20.][i]
                })
                .map(|t| t.galley.rows.len())
                .sum();
            assert!(lines >= 3);
            let expected = 2. * px(10.)
                + px(8.)
                + px(heights[0])
                + 4. * px(2.)
                + px(0.75)
                + lines as f32 * px(heights[i + 1]);
            assert_eq!(px(span[1] - span[0]), expected);
        }
    }
}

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
    pages.retain_pager_resources(4., light);
    pages.retain_pager_resources(3., light);
    pages.retain_pager_resources(2., dark);
    check(&mut pages, dark, light);
    pages.retain_pager_resources(0., light);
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
