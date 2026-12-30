// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Event, FontId, Modifiers, PointerButton, RawInput};
use std::cell::Cell;

fn with_ui(mut test: impl FnMut(&mut Ui)) {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, &mut test);
    });
}

#[test]
fn replacing_text_releases_galleys_and_font_reset_releases_fractional_size_keys() {
    const FAMILY: &str = "Size retention probe";
    const STEPS: usize = 128;
    for vary_size in [false, true] {
        let ctx = Context::default();
        let mut defs = egui::FontDefinitions::default();
        let stack = defs.families[&FontFamily::Proportional].clone();
        defs.families.insert(FontFamily::Name(FAMILY.into()), stack);
        ctx.set_fonts(defs);
        let mut names = Vec::new();
        let mut rows = Vec::new();
        for step in 0..STEPS {
            // Same family name, distinct allocation. Only a persistent key or a
            // live galley can keep this allocation alive once the pass ends.
            let name: Arc<str> = FAMILY.into();
            names.push(Arc::downgrade(&name));
            let size = if vary_size {
                16. + step as f32 / 4096.
            } else {
                16.
            };
            let _ = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let row = Text::new(format!("Item {step}"))
                        .font_family(FontFamily::Name(name.clone()))
                        .font_size(size)
                        .layout(ui, Vec2::INFINITY);
                    rows.push(Arc::downgrade(&row.galley));
                });
            });
        }
        // The page has gone away. Give epaint's galley cache time to age.
        for _ in 0..3 {
            let _ = ctx.run(Default::default(), |_| {});
        }
        assert!(rows.iter().all(|r| r.strong_count() == 0));
        let live = names.iter().filter(|n| n.strong_count() != 0).count();
        eprintln!("vary_size={vary_size}, remaining family keys={live}/{STEPS}");
        if !vary_size {
            assert!(live <= 1);
        }
        // No exact assertion for fractional keys. A future epaint version
        // may coalesce or expire those keys before replacing font definitions.
        ctx.set_fonts(egui::FontDefinitions::default());
        let _ = ctx.run(Default::default(), |_| {});
        assert!(names.iter().all(|n| n.strong_count() == 0));
    }
}

#[test]
fn text_styles_resolve_during_layout_and_restore_across_nested_scopes() {
    with_ui(|ui| {
        let label = Text::new("Choose a display size");
        let width = label.layout(ui, Vec2::INFINITY).size.x + 1.;
        let available = vec2(width, f32::INFINITY);
        let root = TextStyles::of(ui);
        let original = label.layout(ui, available);
        let outer = TextStyles {
            main: TextStyle::new(30.).line_height(1.5),
            button: TextStyle::new(24.),
            ..root
        };
        outer.scope(ui, |ui| {
            let large = label.layout(ui, available);
            assert_eq!(large.font_size, 30.);
            assert!(large.line_count() > original.line_count());
            assert_eq!(large.size.y, 45. * large.line_count() as f32);
            let inner = TextStyles {
                main: TextStyle::new(12.).line_height(2.),
                ..TextStyles::of(ui)
            };
            inner.scope(ui, |ui| {
                ui.vertical(|ui| {
                    assert_eq!(TextStyles::of(ui).button, outer.button);
                    assert_eq!(label.layout(ui, available).font_size, 12.);
                    let size = Text::new("Size").font_size(16.).layout(ui, available);
                    assert_eq!(size.size.y, 32.);
                    let explicit = Text::new("Explicit").style(root.main).layout(ui, available);
                    assert_eq!(explicit.font_size, root.main.font_size);
                    assert_eq!(
                        explicit.galley.job.sections[0].format.line_height,
                        Some(root.main.line_height_for(ui))
                    );
                    let fitted = Text::new("A")
                        .auto_size(10., 32., 2.)
                        .layout(ui, vec2(100., 36.));
                    assert_eq!(fitted.font_size, 18.);
                });
            });
            assert_eq!(TextStyles::of(ui), outer);
            assert_eq!(label.layout(ui, available).size, large.size);
        });
        assert_eq!(TextStyles::of(ui), root);
        assert_eq!(label.layout(ui, available).size, original.size);
    });
}

#[test]
fn main_role_matches_typography_and_explicit_values_win_over_style() {
    with_ui(|ui| {
        let default = Text::new("Miuix").layout(ui, Vec2::INFINITY);
        let style = TextStyles::default().main;
        let format = &default.galley.job.sections[0].format;
        assert_eq!(format.color, Palette::LIGHT.on_surface);
        assert_eq!(format.font_id, style.font_id(ui));
        assert_eq!(default.offset, style.galley_offset(ui, &default.galley));
        ui.visuals_mut().override_text_color = Some(Color32::BLUE);
        let local = Text::new("Local").layout(ui, Vec2::INFINITY);
        assert_eq!(local.galley.job.sections[0].format.color, Color32::BLUE);
        let base = Text::new("Base")
            .style_color(Color32::GREEN)
            .layout(ui, Vec2::INFINITY);
        assert_eq!(base.galley.job.sections[0].format.color, Color32::GREEN);
        let result = Text::new("Styled")
            .font_size(21.)
            .font_family(FontFamily::Monospace)
            .italic(true)
            .letter_spacing(1.5)
            .line_height_points(28.)
            .underline(true)
            .strikethrough(true)
            .color(Color32::RED)
            .style_color(Color32::GREEN)
            .style(TextStyles::default().paragraph)
            .layout(ui, Vec2::INFINITY);
        let format = &result.galley.job.sections[0].format;
        assert_eq!(format.color, Color32::RED);
        assert_eq!(format.font_id, FontId::monospace(21.));
        assert_eq!(format.line_height, Some(28.));
        assert_eq!(format.extra_letter_spacing, 1.5);
        assert!(format.italics && format.underline.width > 0. && format.strikethrough.width > 0.);
    });
}

#[test]
fn no_wrap_preserves_explicit_breaks_and_minimum_height() {
    with_ui(|ui| {
        let result = Text::new("a long first line\nsecond")
            .soft_wrap(false)
            .min_lines(3)
            .line_height_points(24.)
            .width(40.)
            .text_align(Align::Center)
            .layout(ui, Vec2::INFINITY);
        assert_eq!(result.size, vec2(40., 72.));
        assert_eq!(result.line_count(), 2);
        assert!(result.did_overflow_width && !result.did_overflow_height);
        assert_eq!(result.offset.x, 20.);
        assert_eq!(result.last_baseline - result.first_baseline, 24.);
        let empty = Text::new("")
            .min_lines(2)
            .line_height_points(24.)
            .layout(ui, Vec2::INFINITY);
        assert_eq!(empty.size.y, 48.);
    });
}

#[test]
fn desktop_baselines_match_the_painted_face_on_blank_and_fallback_lines() {
    let ctx = crate::typography::test_metrics_context(true);
    for scale in [1., 1.25, 1.75] {
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let styles = TextStyles::of(ui);
                for style in [styles.main, styles.paragraph, styles.title1] {
                    let layout = |s| Text::new(s).style(style).layout(ui, Vec2::INFINITY);
                    let regular = layout("A");
                    let reference = regular.offset.y + regular.galley.rows[0].glyphs[0].pos.y;
                    for s in ["", "\n", "\nA\n", "⌘A\n⌘", "⌘\nA\n", "\n⌘A"] {
                        let measured = layout(s);
                        let last = measured.galley.rows.last().unwrap();
                        assert!((measured.first_baseline - reference).abs() < 0.001, "{s:?}");
                        assert!(
                            (measured.last_baseline - last.pos.y - reference).abs() < 0.001,
                            "{s:?}"
                        );
                    }
                }
            });
        });
    }
}

#[test]
fn letter_spacing_crosses_runs_once_and_resets_at_hard_breaks() {
    for platform in [true, false] {
        let ctx = crate::typography::test_metrics_context(platform);
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let layout = |text: Text<'_>, spacing| {
                    text.letter_spacing(spacing).layout(ui, Vec2::INFINITY)
                };
                let base = layout(Text::new("A").append("米"), 0.);
                let pen = base.galley.rows[0].glyphs[1].pos.x;
                for spacing in [-2., 3.] {
                    for text in [
                        Text::new("A").append("").append("米"),
                        Text::new("A").link("米", |_| {}),
                    ] {
                        let line = layout(text, spacing);
                        assert_eq!(line.galley.text(), "A米");
                        assert_eq!(line.galley.rows[0].glyphs[1].pos.x, pen + spacing);
                    }
                    for text in [
                        Text::new("A\nA"),
                        Text::new("A").append("\n").append("A"),
                        Text::new("A\n\nA").font_family(FontFamily::Monospace),
                    ] {
                        let line = layout(text, spacing);
                        let last = line.galley.rows.last().unwrap();
                        assert_eq!(last.glyphs[0].pos.x, 0.);
                    }
                }
            });
        });
    }
}

#[test]
fn wrap_clip_and_ellipsis_respect_both_limits() {
    with_ui(|ui| {
        let source = "A paragraph with enough words to span more than two lines.";
        let limits = vec2(80., 1000.);
        let clipped = Text::new(source).max_lines(2).layout(ui, limits);
        assert_eq!(clipped.line_count(), 2);
        assert!(clipped.has_visual_overflow());
        assert!(!clipped.galley.rows[1].text().ends_with('…'));
        let truncated = Text::new(source)
            .overflow(TextOverflow::Ellipsis)
            .line_height_points(22.)
            .layout(ui, vec2(80., 45.));
        assert_eq!(truncated.line_count(), 2);
        assert!(truncated.galley.rows[1].text().ends_with('…'));
        assert!(truncated.did_overflow_height);
        let visible = Text::new(source)
            .soft_wrap(false)
            .overflow(TextOverflow::Visible)
            .layout(ui, limits);
        assert_eq!(visible.galley.rows[0].text(), source);
        assert_eq!(visible.size.x, limits.x);
        assert!(visible.galley.size().x > limits.x);
    });
}

#[test]
fn single_line_ellipsis_preserves_utf8_and_excludes_the_marker_from_links() {
    with_ui(|ui| {
        let label = "A very long link with 中文 and Ελληνικά inside Z";
        for mode in [
            TextOverflow::StartEllipsis,
            TextOverflow::MiddleEllipsis,
            TextOverflow::Ellipsis,
        ] {
            let result = Text::new("")
                .link(label, |_| {})
                .max_lines(1)
                .overflow(mode)
                .layout(ui, vec2(100., 80.));
            assert!(result.galley.elided);
            assert_eq!(result.line_count(), 1);
            let row = &result.galley.rows[0];
            let displayed = row.text();
            assert_eq!(
                displayed.starts_with('A'),
                mode != TextOverflow::StartEllipsis
            );
            assert_eq!(displayed.ends_with('Z'), mode != TextOverflow::Ellipsis);
            let marker = row.glyphs.iter().find(|g| g.chr == '…').unwrap();
            let center =
                row.pos + vec2(marker.pos.x + marker.advance_width * 0.5, row.size.y * 0.5);
            let links = result.run_rects(0..label.chars().count(), Pos2::ZERO);
            assert_eq!(
                links.len(),
                if mode == TextOverflow::MiddleEllipsis {
                    2
                } else {
                    1
                }
            );
            assert!(links.iter().all(|r| !r.contains(center)));
        }
    });
}

#[test]
fn auto_size_picks_largest_step_and_observes_only_the_final_result() {
    with_ui(|ui| {
        let samples = Cell::new(0);
        let observed = Cell::new(None);
        let result = Text::new("X\nY")
            .color_producer(|_| {
                samples.set(samples.get() + 1);
                Color32::RED
            })
            .auto_size(10., 30., 2.)
            .font_size(33.)
            .line_height(1.)
            .on_text_layout(|l| observed.set(Some(l.font_size)));
        let output = ui.allocate_ui(vec2(120., 33.), |ui| result.show(ui)).inner;
        assert_eq!(samples.get(), 1);
        assert_eq!(observed.get(), Some(16.));
        assert_eq!(output.layout.font_size, 16.);
        assert!(!output.layout.has_visual_overflow());
        assert_eq!(
            output.layout.galley.job.sections[0].format.color,
            Color32::RED
        );
    });
}

#[test]
fn annotation_formats_and_inline_content_survive_layout() {
    with_ui(|ui| {
        let custom = TextFormat::simple(FontId::monospace(15.), Color32::GREEN);
        let child = Cell::new(Vec2::ZERO);
        let output = Text::new("See ")
            .link("docs", |_| {})
            .styled_link("custom", Some(custom.clone()), |_| {})
            .inline_content("icon", vec2(16., 16.), |ui| child.set(ui.max_rect().size()))
            .append(" now")
            .show(ui);
        let runs = &output.layout.galley.job.sections;
        assert_eq!(runs[1].format.color, Palette::LIGHT.primary);
        assert!(runs[1].format.underline.width > 0.);
        assert_eq!(runs[2].format, custom);
        assert_eq!(child.get(), vec2(16., 16.));
    });
}

#[test]
fn selectable_text_copies_a_styled_range_without_the_surrounding_text() {
    check_selection_copy(
        || {
            Text::new("A ")
                .span(
                    "héllo",
                    TextFormat::simple(FontId::monospace(16.), Color32::GREEN),
                )
                .append(" Z")
        },
        2..7,
        "héllo",
    );
}

#[test]
fn horizontal_drag_from_inside_a_cjk_link_copies_across_styles_without_clicking() {
    check_selection_copy(
        || {
            Text::new("前 ")
                .link("去文", |_| panic!("dragging activated the link"))
                .span(
                    "档hé",
                    TextFormat::simple(FontId::monospace(16.), Color32::GREEN),
                )
                .append(" 后")
        },
        3..7,
        "文档hé",
    );
}

fn check_selection_copy<'a>(
    build: impl Fn() -> Text<'a>,
    selected: std::ops::Range<usize>,
    expected: &str,
) {
    let ctx = Context::default();
    let host_copy = Cell::new(false);
    let frame = |events: Vec<Event>| {
        let copying = events.contains(&Event::Copy);
        let mut points = [Pos2::ZERO; 2];
        let out = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    if host_copy.get() {
                        ctx.copy_text("host".into());
                    }
                    let clip = ui.clip_rect();
                    let output = build().selectable(true).show(ui);
                    if copying {
                        assert!(ui.input(|i| i.events.contains(&Event::Copy)));
                    }
                    assert_eq!(clip, ui.clip_rect());
                    assert!(!output.response.sense.senses_drag());
                    let origin = output.response.rect.min + output.layout.offset;
                    let range = output.layout.run_rects(selected.clone(), origin)[0];
                    points = [range.left_center(), range.right_center()];
                });
            },
        );
        (points, out.platform_output.commands)
    };
    let ([start, end], _) = frame(vec![]);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(vec![Event::PointerMoved(start), button(start, true)]);
    frame(vec![Event::PointerMoved(end)]);
    frame(vec![button(end, false)]);
    let (_, commands) = frame(vec![Event::Copy]);
    assert!(matches!(
        commands.as_slice(),
        [egui::OutputCommand::CopyText(s)] if s == expected
    ));
    host_copy.set(true);
    let (_, commands) = frame(vec![Event::Copy]);
    assert!(matches!(
        commands.as_slice(),
        [egui::OutputCommand::CopyText(s)] if s == "host"
    ));
    host_copy.set(false);
    frame(vec![button(end, true)]);
    frame(vec![button(end, false)]);
    assert!(frame(vec![Event::Copy]).1.is_empty());
}

#[test]
fn selectable_text_leaves_row_clicks_and_horizontal_wheel_to_the_parent() {
    let ctx = Context::default();
    let mut pager = crate::PagerState::new(1);
    let viewport = Rect::from_min_size(Pos2::ZERO, vec2(400., 240.));
    let mut frame = |events| {
        let mut clicked = false;
        let mut pos = Pos2::ZERO;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(viewport),
                events,
                ..Default::default()
            },
            |ctx| {
                pager.update(
                    ctx,
                    1,
                    3,
                    viewport,
                    Some(crate::PagerGesture::Horizontal),
                    false,
                );
                CentralPanel::default().show(ctx, |ui| {
                    clicked = ui
                        .interact(ui.max_rect(), ui.id().with("row"), Sense::click())
                        .clicked();
                    pos = ui
                        .add(Text::new("可选择 Text").selectable(true))
                        .rect
                        .center();
                });
            },
        );
        (pos, clicked, pager.position())
    };
    let (pos, _, _) = frame(vec![]);
    for pressed in [true, false] {
        let (_, clicked, _) = frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert_eq!(clicked, !pressed);
    }
    let (_, _, position) = frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(-40., 0.),
        modifiers: Modifiers::NONE,
    }]);
    assert!(position > 1.);
}

#[test]
fn selectable_text_in_an_inline_slot_copies_only_the_displayed_range() {
    let ctx = Context::default();
    let frame = |width, events| {
        let mut bounds = Rect::NOTHING;
        let mut displayed = String::new();
        let out = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.add(
                        Text::new("前 ")
                            .selectable(true)
                            .inline_content("编号", vec2(width, 36.), |child| {
                                let output = Text::new("版本 ABCDEFGHIJKLMNOPQRSTUVWXYZ")
                                    .max_lines(1)
                                    .overflow(TextOverflow::Ellipsis)
                                    .selectable(true)
                                    .show(child);
                                let row = &output.layout.galley.rows[0];
                                let origin = output.response.rect.min + output.layout.offset;
                                bounds = row.rect().translate(origin.to_vec2());
                                displayed = row.text();
                            })
                            .append(" 后"),
                    );
                });
            },
        );
        (bounds, displayed, out.platform_output.commands)
    };
    let (bounds, displayed, _) = frame(100., vec![]);
    assert!(displayed.ends_with('…'));
    let start = bounds.left_center() + vec2(1., 0.);
    let end = bounds.right_center() + vec2(1., 0.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(100., vec![Event::PointerMoved(start), button(start, true)]);
    frame(100., vec![Event::PointerMoved(end)]);
    frame(100., vec![button(end, false)]);
    let (_, _, commands) = frame(100., vec![Event::Copy]);
    assert!(matches!(commands.as_slice(), [egui::OutputCommand::CopyText(s)] if s == &displayed));
    let (_, narrower, commands) = frame(52., vec![Event::Copy]);
    assert_ne!(narrower, displayed);
    assert!(commands.is_empty());
}

#[test]
fn selection_is_opt_in_and_never_copies_inline_placeholders() {
    with_ui(|ui| {
        let id = ui.next_auto_id();
        let plain = ui.add(Text::new("plain"));
        assert_eq!(plain.id, id);
        assert_eq!(plain.sense, Sense::hover());
        let inline =
            Text::new("A")
                .selectable(true)
                .inline_content("icon", Vec2::splat(12.), |_| {});
        assert!(!ui.add(inline).sense.senses_drag());
        let disabled = ui.add_enabled(false, Text::new("B").selectable(true));
        assert!(!disabled.sense.senses_drag());
    });
}

#[test]
fn link_only_activates_on_its_own_range_and_respects_disabled_state() {
    check_link_activation(false);
    check_link_activation(true);
}

fn check_link_activation(selectable: bool) {
    let ctx = Context::default();
    let count = Cell::new(0);
    let frame = |events, enabled| {
        let mut center = Pos2::ZERO;
        let _ = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.add_enabled_ui(enabled, |ui| {
                        let output = Text::new("See ")
                            .selectable(selectable)
                            .link("docs", |_| count.set(count.get() + 1))
                            .show(ui);
                        let origin = output.response.rect.min + output.layout.offset;
                        center = output.layout.run_rects(4..8, origin)[0].center();
                    });
                });
            },
        );
        center
    };
    for enabled in [false, true] {
        let pos = frame(vec![], enabled);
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
                enabled,
            );
        }
        assert_eq!(count.get(), i32::from(enabled));
    }
}

#[test]
fn screen_reader_label_keeps_hidden_text_and_inline_alternatives() {
    let ctx = Context::default();
    let output = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let id = ui.next_auto_id();
            ui.memory_mut(|memory| {
                memory.options.screen_reader = true;
                memory.request_focus(id);
            });
            let output = Text::new("Search through ")
                .inline_content("photos", Vec2::splat(20.), |_| {})
                .append(" and documents")
                .width(50.)
                .max_lines(1)
                .overflow(TextOverflow::Ellipsis)
                .show(ui);
            assert!(output.response.has_focus());
            assert!(output.layout.galley.elided);
        });
    });
    assert!(output.platform_output.events.iter().any(|e| {
        let info = e.widget_info();
        info.typ == WidgetType::Label
            && info.label.as_deref() == Some("Search through photos and documents")
    }));
}

#[test]
#[should_panic(expected = "expected 1 <= min_lines <= max_lines")]
fn invalid_line_counts_are_rejected() {
    with_ui(|ui| {
        Text::new("x")
            .max_lines(1)
            .min_lines(2)
            .layout(ui, Vec2::INFINITY);
    });
}
