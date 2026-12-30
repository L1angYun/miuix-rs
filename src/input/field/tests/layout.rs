// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::{cell::Cell, sync::Arc};

#[test]
fn desktop_ime_and_selection_share_the_shaped_final_stop() {
    // Ubuntu Light's m advances 863/1000 em. At 17 sp and 1.75x the
    // integer atlas gives 25.405 px while the shaped pen is at 25.674 px.
    let ctx = crate::typography::test_metrics_context(true);
    ctx.set_pixels_per_point(1.75);
    let mut value = String::new();
    let mut draw = |events| {
        let mut layout = None;
        let (response, output) = frame(&ctx, events, |ui| {
            ui.add(TextField::new(&mut value).on_text_layout(|l| layout = Some(l)))
        });
        (response, layout.unwrap(), output.platform_output.ime)
    };
    draw(vec![]).0.request_focus();
    let (_, empty, _) = draw(vec![]);
    let (_, mark, _) = draw(vec![Event::Ime(ImeEvent::Preedit("m".into()))]);
    assert_eq!(mark.cursor_range.unwrap().as_sorted_char_range(), 0..1);
    let (_, done, ime) = draw(vec![Event::Ime(ImeEvent::Commit("m".into()))]);
    assert_eq!(done.cursor_range.unwrap().as_sorted_char_range(), 1..1);
    let caret = ime.unwrap().cursor_rect;
    assert_eq!(done.cursor_rect, Some(caret));
    assert_eq!(
        ((caret.center().x - empty.galley_pos.x) * 1.75).round(),
        26.
    );
    let row = &done.galley.rows[0];
    assert_eq!(mark.galley.rows[0].size.x, row.size.x);
    assert_eq!(row.glyphs[0].max_x(), row.size.x);
    assert_eq!(row.char_at(12.75 / 1.75), 0);
    assert_eq!(row.char_at(13. / 1.75), 1);
    let (_, deleted, _) = draw(key(Key::Backspace, Modifiers::NONE));
    assert_eq!(deleted.cursor_rect, empty.cursor_rect);

    // The trailing space adds 228/1000 em. Its shaped end rounds DOWN to
    // 32 px, while a rounded start at 26 plus the atlas advance reaches 33.
    let (_, spaced, ime) = draw(vec![Event::Text("m ".into())]);
    assert_eq!(spaced.cursor_range.unwrap().primary.index, 2);
    assert_eq!(spaced.cursor_rect, Some(ime.unwrap().cursor_rect));
    assert_eq!((spaced.galley.rows[0].x_offset(2) * 1.75).round(), 32.);
    let (_, space, _) = draw(key(Key::ArrowLeft, Modifiers::SHIFT));
    assert_eq!(space.cursor_range.unwrap().as_sorted_char_range(), 1..2);
    let (_, accent, _) = draw(vec![Event::Text("e\u{301}".into())]);
    assert_eq!(accent.galley.text(), "me\u{301}");
    assert_eq!(accent.cursor_range.unwrap().primary.index, 3);
    let (_, restored, _) = draw(key(Key::Backspace, Modifiers::NONE));
    assert_eq!(restored.galley.text(), "m");
    assert_eq!(restored.cursor_rect, done.cursor_rect);
}

#[test]
fn desktop_midline_commit_keeps_the_ime_anchor_before_the_suffix() {
    let ctx = crate::typography::test_metrics_context(true);
    ctx.set_pixels_per_point(1.75);
    let mut text = "AxyM ".to_owned();
    let mut state = TextEditState::default();
    let reverse = CCursorRange::two(CCursor::new(3), CCursor::new(1));
    state.cursor.set_char_range(Some(reverse));
    let mut draw = |events| {
        let mut layout = None;
        let (response, output) = frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut text)
                    .state(&mut state)
                    .on_text_layout(|l| layout = Some(l)),
            )
        });
        let layout = layout.unwrap();
        assert_eq!(
            layout.cursor_rect,
            output.platform_output.ime.map(|i| i.cursor_rect)
        );
        (response, layout, state.cursor.char_range())
    };
    draw(vec![]).0.request_focus();
    let (response, mark, model) = draw(vec![Event::Ime(ImeEvent::Preedit("mi\u{301}".into()))]);
    assert!(!response.changed() && mark.composing);
    assert_eq!(model, Some(reverse));
    assert_eq!(mark.cursor_range.unwrap().as_sorted_char_range(), 1..4);
    let (response, done, model) = draw(vec![Event::Ime(ImeEvent::Commit("米".into()))]);
    assert!(response.changed() && !done.composing);
    assert_eq!(text, "A米M ");
    assert_eq!(model, done.cursor_range);
    assert_eq!(model.unwrap().as_sorted_char_range(), 2..2);
    let x = done.galley_pos.x + done.galley.rows[0].glyphs[2].pos.x;
    assert!((done.cursor_rect.unwrap().center().x - x).abs() < 0.001);
}

#[cfg(windows)]
#[test]
fn editor_and_hint_masks_follow_replaced_faces_size_and_density() {
    use crate::typography::{FontWeight, MeshLabels};
    let (Ok(first), Ok(second)) = (
        std::fs::read("C:/Windows/Fonts/MiSans-Medium.ttf"),
        std::fs::read("C:/Windows/Fonts/MiSans-Regular.ttf"),
    ) else {
        return;
    };
    let first = Arc::new(egui::FontData::from_owned(first));
    let second = Arc::new(egui::FontData::from_owned(second));
    let ctx = crate::typography::test_metrics_context(true);
    let install = |font: &Arc<egui::FontData>| {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert("field".into(), font.clone());
        for weight in [FontWeight::Normal, FontWeight::Medium] {
            fonts.families.insert(weight.family(), vec!["field".into()]);
        }
        ctx.set_fonts(fonts);
    };
    let draw = |hint: bool, size, density| {
        let sample = "A米17";
        let mut value = if hint { String::new() } else { sample.into() };
        let mut raw = RawInput::default();
        raw.viewports
            .get_mut(&raw.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(density);
        let (output, labels) = MeshLabels::capture(|| {
            ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.add(
                        TextField::new(&mut value)
                            .id(Id::new("same editor"))
                            .hint(sample)
                            .single_line(true)
                            .text_style(TextStyle::new(size))
                            .inside_margin(0, 0)
                            .width(240.),
                    );
                });
            })
        });
        assert_eq!(output.pixels_per_point, density);
        let mesh = output
            .shapes
            .into_iter()
            .find_map(|entry| match entry.shape {
                Shape::Mesh(m) if labels.get(&m).is_some_and(|g| g.text() == sample) => Some(m),
                _ => None,
            })
            .unwrap();
        // The same texture page may serve both faces. Check the actual tiles.
        let uv: Vec<_> = mesh.vertices.iter().map(|v| v.uv).collect();
        let points: Vec<_> = mesh.vertices.iter().map(|v| v.pos).collect();
        ((mesh.texture_id, uv), points)
    };
    for hint in [true, false] {
        install(&first);
        let a = draw(hint, 17., 1.);
        install(&second);
        let b = draw(hint, 17., 1.);
        assert_ne!(a.0, b.0);
        assert_ne!(b.0, draw(hint, 17., 1.75).0);
        if !hint {
            assert_ne!(b.0, draw(false, 21., 1.).0);
            // Same physical em: reuse glyphs, but place them at half size.
            let small = draw(false, 8.5, 2.);
            assert_eq!(small.0, b.0);
            assert!(small.1.iter().zip(&b.1).all(|(p, q)| *p * 2. == *q));
        }
        install(&first);
        assert_eq!(a, draw(hint, 17., 1.));
    }
}

#[cfg(windows)]
#[test]
fn desktop_misans_commit_advances_one_full_em_and_backspace_returns_to_origin() {
    use crate::typography::FontWeight;
    let Ok(bytes) = std::fs::read("C:/Windows/Fonts/MiSans-Medium.ttf") else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("MiSans".into(), egui::FontData::from_owned(bytes).into());
    fonts
        .families
        .insert(FontWeight::Normal.family(), vec!["MiSans".into()]);
    let ctx = crate::typography::test_metrics_context(true);
    ctx.set_fonts(fonts);
    ctx.set_pixels_per_point(1.75);
    let mut text = String::new();
    let mut draw = |events| frame(&ctx, events, |ui| ui.add(GlassTextField::new(&mut text)));
    draw(vec![]).0.request_focus();
    let x = |out: FullOutput| out.platform_output.ime.unwrap().cursor_rect.center().x;
    let origin = x(draw(vec![]).1);
    let committed = x(draw(vec![Event::Ime(ImeEvent::Commit("米".into()))]).1);
    assert_eq!(((committed - origin) * 1.75).round(), 30.);
    assert_eq!(x(draw(key(Key::Backspace, Modifiers::NONE)).1), origin);
}

#[test]
fn desktop_wrapped_fields_retain_each_native_row_end() {
    let ctx = crate::typography::test_metrics_context(true);
    ctx.set_pixels_per_point(1.75);
    for count in [80, 4097] {
        let mut value = "m".repeat(count);
        frame(&ctx, vec![], |ui| {
            let mut layout = None;
            let response = ui.add(
                TextField::new(&mut value)
                    .width(144.)
                    .max_lines(2)
                    .on_text_layout(|l| layout = Some(l)),
            );
            let actual = layout.unwrap().galley;
            let original = ui.painter().layout_job((*actual.job).clone());
            assert!(actual.rows.len() > 1, "expected {count} glyphs to wrap");
            assert_eq!(actual.rows.len(), original.rows.len());
            for (line, expected) in actual.rows.iter().zip(&original.rows) {
                assert_eq!(line.glyphs.len(), expected.glyphs.len());
                assert_eq!(line.size.x, expected.size.x);
            }
            response
        });
    }
}

#[test]
fn the_change_frame_exposes_the_painted_galley_and_the_translated_ime_anchor() {
    for glass in [false, true] {
        let ctx = Context::default();
        let mut value = String::new();
        let mut run = |events| {
            let mut layout = None;
            let (response, output) = frame(&ctx, events, |ui| {
                let report = |result| layout = Some(result);
                if glass {
                    ui.add(
                        GlassTextField::new(&mut value)
                            .label("姓名")
                            .on_text_layout(report),
                    )
                } else {
                    ui.add(
                        TextField::new(&mut value)
                            .label("姓名")
                            .on_text_layout(report),
                    )
                }
            });
            (response, layout.unwrap(), output)
        };
        run(vec![]).0.request_focus();
        let (_, empty, _) = run(vec![]);
        let (response, filled, output) = run(vec![Event::Text("你好".into())]);
        assert!(response.changed());
        assert_eq!(filled.galley.text(), "你好");
        assert_eq!(filled.galley_pos.y - empty.galley_pos.y, 8.);
        assert_eq!(filled.cursor_range.unwrap().primary.index, 2);
        assert_eq!(
            filled.cursor_rect,
            Some(output.platform_output.ime.unwrap().cursor_rect)
        );
        assert!(
            output
                .shapes
                .iter()
                .any(|item| matches!(&item.shape, Shape::Text(text)
            if Arc::ptr_eq(&text.galley, &filled.galley) && text.pos == filled.galley_pos))
        );
        let (_, settled, _) = run(vec![]);
        assert_eq!(settled.galley_pos, filled.galley_pos);
        assert_eq!(settled.text_clip_rect, filled.text_clip_rect);
    }
}

#[test]
fn the_layout_only_exposes_masked_preedit_and_preserves_the_model_selection() {
    let ctx = Context::default();
    let mut value = "A密😀B".to_owned();
    let mut state = TextEditState::default();
    let reverse = CCursorRange::two(CCursor::new(3), CCursor::new(1));
    state.cursor.set_char_range(Some(reverse));
    let mut run = |events| {
        let mut layout = None;
        let (response, _) = frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut value)
                    .state(&mut state)
                    .password(true)
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        (response, layout.unwrap(), state.cursor.char_range())
    };
    run(vec![]).0.request_focus();
    let mask = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR.to_string();
    let (response, preview, selection) = run(vec![Event::Ime(ImeEvent::Preedit("hao".into()))]);
    assert!(!response.changed() && preview.composing);
    assert_eq!(preview.galley.text(), mask.repeat(5));
    assert_eq!(preview.cursor_range.unwrap().as_sorted_char_range(), 1..4);
    assert_eq!(selection, Some(reverse));
    let (response, committed, _) = run(vec![Event::Ime(ImeEvent::Commit("好".into()))]);
    assert!(response.changed() && !committed.composing);
    assert_eq!(committed.galley.text(), mask.repeat(3));
    assert_eq!(committed.cursor_range.unwrap().primary.index, 2);
    assert_eq!(value, "A好B");
}

#[test]
fn desktop_explicit_leading_survives_ime_wrapping_and_selection() {
    let ctx = crate::typography::test_metrics_context(true);
    let style = TextStyle::new(18.).line_height(2.);
    let id = Id::new("wrapped selection");
    let mut value = "AB".to_owned();
    let mut state = TextEditState::default();
    let selection = CCursorRange::two(CCursor::new(2), CCursor::new(1));
    state.cursor.set_char_range(Some(selection));
    let mut draw = |events| {
        let mut layout = None;
        let mut baseline = 0.;
        let (_, out) = frame(&ctx, events, |ui| {
            ui.memory_mut(|m| m.request_focus(id));
            baseline = style.platform_baseline(ui, &style.font_id(ui)).unwrap();
            ui.add(
                TextField::new(&mut value)
                    .id(id)
                    .state(&mut state)
                    .text_style(style)
                    .max_lines(2)
                    .width(112.)
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        let layout = layout.unwrap();
        assert_eq!(
            layout.cursor_rect,
            Some(out.platform_output.ime.unwrap().cursor_rect)
        );
        assert_eq!(state.cursor.char_range(), Some(selection));
        for row in &layout.galley.rows {
            assert_eq!(row.glyphs[0].pos.y, baseline);
            // The highlight spans the original row, not the shifted glyphs.
            let vertices = &row.visuals.mesh.vertices;
            assert!(vertices.iter().any(|v| v.pos.y == 0.));
            assert!(vertices.iter().any(|v| v.pos.y == row.height()));
        }
        layout
    };
    assert_eq!(draw(vec![]).galley.rows.len(), 1);
    let marked = draw(vec![Event::Ime(ImeEvent::Preedit("m".repeat(24)))]);
    assert!(marked.composing && marked.galley.rows.len() > 2);
    assert_eq!(marked.cursor_range.unwrap().as_sorted_char_range(), 1..25);
    let cancelled = draw(vec![Event::Ime(ImeEvent::Disabled)]);
    assert_eq!(cancelled.cursor_range, Some(selection));
    assert_eq!(value, "AB");
}

#[test]
fn desktop_password_leading_uses_only_the_displayed_glyphs() {
    let ctx = crate::typography::test_metrics_context(true);
    let style = TextStyle::new(18.).line_height(2.);
    let id = Id::new("masked leading");
    let mask = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR;
    let mut value = "AB".to_owned();
    let mut draw = |visible, events| {
        let mut layout = None;
        let mut expected = 0.;
        let (_, output) = frame(&ctx, events, |ui| {
            ui.memory_mut(|m| m.request_focus(id));
            let first = if visible { 'A' } else { mask };
            let reference = style.layout_galley(ui, &first.to_string(), egui::Color32::WHITE, 200.);
            expected = reference.rows[0].glyphs[0].pos.y + style.galley_offset(ui, &reference).y;
            ui.add(
                GlassTextField::new(&mut value)
                    .id(id)
                    .password_with_visibility(visible)
                    .text_style(style)
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        let layout = layout.unwrap();
        assert_eq!(
            layout.cursor_rect,
            Some(output.platform_output.ime.unwrap().cursor_rect)
        );
        assert_eq!(layout.galley.rows[0].glyphs[0].pos.y, expected);
        if !visible {
            assert!(layout.galley.text().chars().all(|c| c == mask));
        }
        layout
    };
    draw(false, vec![]);
    let marked = draw(false, vec![Event::Ime(ImeEvent::Preedit("mi".into()))]);
    assert_eq!(marked.galley.text().chars().count(), 4);
    assert_eq!(draw(true, vec![]).galley.text(), "ABmi");
    draw(false, vec![Event::Ime(ImeEvent::Disabled)]);
    assert_eq!(value, "AB");
}

#[test]
fn a_styled_password_never_passes_plaintext_to_the_display_mapper_or_layout() {
    let ctx = Context::default();
    let mut value = "密😀".to_owned();
    let mut run = |events| {
        let mut layout = None;
        let (response, output) = frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut value)
                    .password(true)
                    .text_style(TextStyle::new(18.).line_height(2.))
                    .output_transformation(|_| panic!("unmasked input"))
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        let layout = layout.unwrap();
        let mask = egui::epaint::text::PASSWORD_REPLACEMENT_CHAR;
        assert!(layout.galley.text().chars().all(|c| c == mask));
        assert!(output.shapes.iter().all(|entry| {
            !matches!(&entry.shape, Shape::Text(t) if t.galley.text().chars().any(|c| c != mask))
        }));
        (response, layout.galley.text().chars().count())
    };
    run(vec![]).0.request_focus();
    assert_eq!(run(vec![Event::Ime(ImeEvent::Preedit("zi".into()))]).1, 4);
    assert_eq!(run(vec![Event::Ime(ImeEvent::Commit("字".into()))]).1, 3);
    assert_eq!(value, "密😀字");
}

#[test]
fn multiline_measurement_and_editing_share_one_initial_output_transformation() {
    let ctx = Context::default();
    let mut value = "Ab字".repeat(256);
    let count = value.chars().count();
    let mapped = Cell::new(0_usize);
    let mut run = |events| {
        mapped.set(0);
        let mut layout = None;
        let (response, output) = frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut value)
                    // egui snaps this constraint to the logical UI grid.
                    .width(220.1)
                    .output_transformation(|c| {
                        mapped.set(mapped.get() + 1);
                        c.to_ascii_uppercase()
                    })
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        (
            response,
            layout.unwrap(),
            output.platform_output.num_completed_passes,
        )
    };
    let (response, layout, passes) = run(vec![]);
    assert_eq!(mapped.get(), count * passes);
    assert_eq!(layout.galley.text(), "AB字".repeat(256));
    response.request_focus();
    let (_, moved, passes) = run(key(Key::ArrowLeft, Modifiers::NONE));
    assert_eq!(mapped.get(), count * passes);
    assert_eq!(moved.cursor_range.unwrap().primary.index, count - 1);
    let (_, edited, _) = run(vec![Event::Text("z".into())]);
    assert!(edited.galley.text().ends_with("ABZ字"));
    assert!(value.ends_with("Abz字"));
}

#[test]
fn explicit_line_height_sizes_the_scrolling_viewport_and_the_galley_together() {
    let ctx = Context::default();
    let mut value = "a\nb\nc\nd\ne".to_owned();
    let mut offset = 12.;
    let mut layout = None;
    let (response, _) = frame(&ctx, vec![], |ui| {
        ui.add(
            GlassTextField::new(&mut value)
                .text_style(TextStyle::new(18.).medium().line_height(2.))
                .min_lines(2)
                .max_lines(2)
                .scroll_offset(&mut offset)
                .on_text_layout(|result| layout = Some(result)),
        )
    });
    let layout = layout.unwrap();
    let format = &layout.galley.job.sections[0].format;
    assert_eq!(format.font_id.size, 18.);
    assert_eq!(format.line_height, Some(36.));
    assert_eq!(layout.text_clip_rect.height(), 72.);
    assert_eq!(
        response.rect.height(),
        72. + 2. * f32::from(TextField::INSIDE_MARGIN[1])
    );
    assert!(offset > 0. && layout.galley_pos.y < layout.text_clip_rect.top());
    assert!(layout.galley.size().y > layout.text_clip_rect.height());
}

#[test]
fn fractional_line_height_reserves_whole_rendered_rows() {
    let ctx = Context::default();
    let mut value = "a\nb\nc\nd".to_owned();
    let mut layout = None;
    frame(&ctx, vec![], |ui| {
        ui.add(
            TextField::new(&mut value)
                .text_style(TextStyle::new(17.).line_height(1.2))
                .min_lines(3)
                .max_lines(3)
                .on_text_layout(|result| layout = Some(result)),
        )
    });
    let layout = layout.unwrap();
    assert_eq!(layout.text_clip_rect.height(), layout.galley.rows[3].pos.y);
}

#[test]
fn a_parent_clip_stays_fixed_when_the_label_rises() {
    for bounded in [false, true] {
        let ctx = Context::default();
        let mut value = String::new();
        let mut draw = |events| {
            let mut layout = None;
            let (response, output) = frame(&ctx, events, |ui| {
                let mut clip = ui.clip_rect();
                clip.min.y = 20.;
                ui.shrink_clip_rect(clip);
                ui.add(
                    GlassTextField::new(&mut value)
                        .label("Name")
                        .max_lines(if bounded { 2 } else { usize::MAX })
                        .on_text_layout(|result| layout = Some(result)),
                )
            });
            let layout = layout.unwrap();
            let clip = output.shapes.iter().find_map(|entry| match &entry.shape {
                Shape::Text(t) if Arc::ptr_eq(&t.galley, &layout.galley) => Some(entry.clip_rect),
                _ => None,
            });
            (response, clip, layout.text_clip_rect)
        };
        draw(vec![]).0.request_focus();
        let (_, clip, viewport) = draw(vec![Event::Text("A".into())]);
        let (_, settled, _) = draw(vec![]);
        assert_eq!(clip, settled);
        assert!(clip.unwrap().contains_rect(viewport));
    }
}

#[test]
fn single_line_preedit_keeps_a_scrolled_midline_caret_in_place() {
    for (glass, rtl, scale) in [(false, false, 1.), (true, true, 1.75), (false, true, 2.5)] {
        let ctx = crate::typography::test_metrics_context(true);
        ctx.set_pixels_per_point(scale);
        let mut text = "m".repeat(40);
        let mut state = TextEditState::default();
        let mut draw = |events, caret: Option<usize>| {
            if let Some(i) = caret {
                state
                    .cursor
                    .set_char_range(Some(CCursorRange::one(CCursor::new(i))));
            }
            let mut layout = None;
            let (response, out) = frame(&ctx, events, |ui| {
                let mut child = ui.new_child(
                    egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl)),
                );
                let report = |l| layout = Some(l);
                if glass {
                    child.add(
                        GlassTextField::new(&mut text)
                            .width(180.)
                            .single_line(true)
                            .state(&mut state)
                            .on_text_layout(report),
                    )
                } else {
                    child.add(
                        TextField::new(&mut text)
                            .width(180.)
                            .single_line(true)
                            .state(&mut state)
                            .on_text_layout(report),
                    )
                }
            });
            let layout = layout.unwrap();
            if response.has_focus() {
                let ime = out.platform_output.ime.unwrap();
                assert!(
                    ime.cursor_rect
                        .center()
                        .distance(layout.cursor_rect.unwrap().center())
                        < 0.001
                );
                assert_eq!(ime.rect.x_range(), layout.text_clip_rect.x_range());
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                    if t.pos == layout.galley_pos && t.galley.text() == layout.galley.text())));
            }
            (response, layout)
        };
        draw(vec![], Some(40)).0.request_focus();
        let (_, tail) = draw(vec![], Some(40));
        let (_, before) = draw(vec![], Some(35));
        assert!(before.galley_pos.x < before.text_clip_rect.left());
        assert_eq!(tail.galley_pos, before.galley_pos);
        let mark = |s: &str| vec![Event::Ime(ImeEvent::Preedit(s.into()))];
        let (_, short) = draw(mark("mi"), None);
        assert_eq!(short.cursor_range.unwrap().as_sorted_char_range(), 35..37);
        assert!((short.galley_pos.x - before.galley_pos.x).abs() < 0.001);
        let (_, long) = draw(mark(&"m".repeat(32)), None);
        assert!(long.galley_pos.x < before.galley_pos.x);
        assert!(
            (long.cursor_rect.unwrap().center().x - before.text_clip_rect.right()).abs() < 0.001
        );
        let (_, cancelled) = draw(vec![Event::Ime(ImeEvent::Disabled)], None);
        assert_eq!(cancelled.galley_pos, before.galley_pos);
        draw(mark("mi"), None);
        let (_, done) = draw(vec![Event::Ime(ImeEvent::Commit("米".into()))], None);
        assert_eq!(done.cursor_range.unwrap().as_sorted_char_range(), 36..36);
        assert_eq!(done.galley_pos, before.galley_pos);
        draw(key(Key::Z, Modifiers::COMMAND), None);
        assert_eq!(text, "m".repeat(40));
    }
}

#[test]
fn wrapping_preedit_keeps_the_ime_anchor_visible_and_cancellation_restores_the_viewport() {
    for (external, original) in [(false, "a"), (true, "a\nb\nc\nd")] {
        let ctx = Context::default();
        let mut value = original.to_owned();
        let mut state = TextEditState::default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(1))));
        let mut offset = 0.;
        let mut run = |events| {
            let mut layout = None;
            let (response, output) = frame(&ctx, events, |ui| {
                let mut editor = TextField::new(&mut value)
                    .state(&mut state)
                    .width(88.)
                    .max_lines(2);
                if external {
                    editor = editor.scroll_offset(&mut offset);
                }
                ui.add(editor.on_text_layout(|result| layout = Some(result)))
            });
            (response, layout.unwrap(), output.platform_output.ime)
        };
        run(vec![]).0.request_focus();
        let (_, initial, _) = run(vec![]);
        let (_, preview, ime) = run(vec![Event::Ime(ImeEvent::Preedit("abcd".repeat(30)))]);
        assert!(preview.composing && preview.galley.rows.len() > 2);
        let cursor = ime.unwrap().cursor_rect;
        assert_eq!(preview.cursor_rect, Some(cursor));
        assert!(preview.text_clip_rect.y_range().contains(cursor.center().y));
        let (_, restored, _) = run(vec![Event::Ime(ImeEvent::Disabled)]);
        assert!(!restored.composing);
        assert_eq!(restored.galley_pos, initial.galley_pos);
        assert_eq!(restored.text_clip_rect, initial.text_clip_rect);
        assert_eq!(value, original);
    }
}

#[test]
fn submitted_layout_drops_the_caret_and_ime_on_release_or_focus_transfer() {
    for transfer in [false, true] {
        let ctx = Context::default();
        let mut value = "ready".to_owned();
        let mut draw = |events| {
            let mut layout = None;
            let (response, output) = frame(&ctx, events, |ui| {
                let mut editor = TextField::new(&mut value).done(!transfer);
                if transfer {
                    editor = editor.on_keyboard_action(|| {
                        ctx.memory_mut(|m| m.request_focus(Id::new("next")));
                    });
                }
                ui.add(editor.on_text_layout(|result| layout = Some(result)))
            });
            (response, layout.unwrap(), output.platform_output.ime)
        };
        draw(vec![]).0.request_focus();
        assert!(draw(vec![]).1.cursor_rect.is_some());
        let (response, layout, ime) = draw(enter());
        assert!(!response.has_focus() && ime.is_none());
        assert!(layout.cursor_range.is_none() && layout.cursor_rect.is_none());
    }
}

#[test]
fn focusing_a_bounded_multiline_field_reveals_the_native_caret_before_ime_output() {
    let ctx = Context::default();
    let mut value = "one\ntwo\nthree\nfour\nfive".to_owned();
    let mut run = || {
        let mut layout = None;
        let (response, output) = frame(&ctx, vec![], |ui| {
            ui.add(
                TextField::new(&mut value)
                    .label("Notes")
                    .max_lines(2)
                    .text_style(TextStyle::new(18.).line_height(2.))
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        (response, layout.unwrap(), output.platform_output.ime)
    };
    let (field, initial, _) = run();
    assert_eq!(initial.galley_pos.y, initial.text_clip_rect.top());
    field.request_focus();
    let (field, focused, ime) = run();
    assert!(field.has_focus() && !field.changed());
    assert_eq!(
        focused.galley_pos.y + focused.galley.size().y,
        focused.text_clip_rect.bottom()
    );
    let caret = ime.unwrap().cursor_rect;
    assert_eq!(focused.cursor_rect, Some(caret));
    assert!(focused.text_clip_rect.y_range().contains(caret.center().y));
    assert_eq!(run().1.galley_pos, focused.galley_pos);
}

#[test]
fn programmatic_selection_reveals_its_active_end_without_pinning_manual_scroll() {
    let ctx = Context::default();
    let mut value = "a\nb\nc\nd\ne\nf".to_owned();
    let start = CCursor::new(0);
    let end = CCursor::new(value.chars().count());
    let mut state = TextEditState::default();
    let mut offset = 0.;
    let mut run = |selection, scroll: Option<f32>| {
        if let Some(selection) = selection {
            state.cursor.set_char_range(Some(selection));
        }
        if let Some(y) = scroll {
            offset = y;
        }
        let mut layout = None;
        let (response, _) = frame(&ctx, vec![], |ui| {
            ui.add(
                TextField::new(&mut value)
                    .state(&mut state)
                    .max_lines(2)
                    .scroll_offset(&mut offset)
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        assert!(!response.changed());
        (response, offset, layout.unwrap())
    };
    run(Some(CCursorRange::one(start)), None).0.request_focus();
    assert_eq!(run(None, None).1, 0.);
    let forward = CCursorRange::two(start, end);
    let (_, bottom, layout) = run(Some(forward), None);
    assert!(bottom > 0.);
    assert_eq!(layout.cursor_range, Some(forward));
    assert!(
        layout
            .text_clip_rect
            .y_range()
            .contains(layout.cursor_rect.unwrap().center().y)
    );
    assert_eq!(run(None, Some(0.)).1, 0.);
    assert_eq!(run(None, None).1, 0.);
    assert_eq!(run(None, Some(bottom)).1, bottom);
    let reverse = CCursorRange::two(end, start);
    let (_, top, layout) = run(Some(reverse), None);
    assert_eq!(top, 0.);
    assert_eq!(layout.cursor_range, Some(reverse));
    assert!(
        layout
            .text_clip_rect
            .y_range()
            .contains(layout.cursor_rect.unwrap().center().y)
    );
}

#[test]
fn replacing_a_font_can_move_the_caret_without_changing_total_height() {
    use crate::typography::FontWeight;
    let ctx = crate::typography::test_metrics_context(true);
    let install = |name: &str| {
        let mut fonts = egui::FontDefinitions::default();
        let face = fonts.font_data[name].clone();
        fonts.font_data.insert("field".into(), face);
        fonts
            .families
            .insert(FontWeight::Normal.family(), vec!["field".into()]);
        ctx.set_fonts(fonts);
    };
    let id = Id::new("font swap");
    // Ubuntu wraps these paragraphs into 1 + 3 rows. Hack uses 2 + 2.
    // Keep the caret at the beginning of the second paragraph.
    let mut value = "iiiiiiiiii\nmmmmmmmmmm".to_owned();
    let mut state = TextEditState::default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(11))));
    let mut offset = 0.;
    let mut draw = |manual: Option<f32>| {
        if let Some(scroll) = manual {
            offset = scroll;
        }
        let mut layout = None;
        let (_, output) = frame(&ctx, vec![], |ui| {
            ui.memory_mut(|m| m.request_focus(id));
            ui.add(
                TextField::new(&mut value)
                    .id(id)
                    .state(&mut state)
                    .inside_margin(0, 0)
                    .width(66.)
                    .max_lines(2)
                    .text_style(TextStyle::new(17.).line_height(1.5))
                    .scroll_offset(&mut offset)
                    .on_text_layout(|l| layout = Some(l)),
            )
        });
        let layout = layout.unwrap();
        assert_eq!(
            layout.cursor_rect,
            Some(output.platform_output.ime.unwrap().cursor_rect)
        );
        assert_eq!(layout.cursor_range.unwrap().primary.index, 11);
        assert_eq!(layout.galley.rows.len(), 4);
        (layout, offset)
    };
    install("Ubuntu-Light");
    let (before, initial) = draw(None);
    assert_eq!(initial, 0.);
    assert!(before.galley.rows[0].ends_with_newline);
    install("Hack");
    let (after, moved) = draw(None);
    assert_eq!(before.galley.size().y, after.galley.size().y);
    assert!(after.galley.rows[1].ends_with_newline);
    assert!(moved > 0.);
    assert!(
        after
            .text_clip_rect
            .y_range()
            .contains(after.cursor_rect.unwrap().center().y)
    );
    assert_eq!(draw(Some(0.)).1, 0.);
}

#[test]
fn a_soft_wrap_has_two_caret_rows_at_the_same_character_index() {
    let ctx = Context::default();
    let mut value = "word ".repeat(20);
    let mut state = TextEditState::default();
    let mut run = |cursor| {
        state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
        let mut layout = None;
        let (response, _) = frame(&ctx, vec![], |ui| {
            ui.add(
                TextField::new(&mut value)
                    .state(&mut state)
                    .width(112.)
                    .max_lines(1)
                    .on_text_layout(|result| layout = Some(result)),
            )
        });
        (response, layout.unwrap())
    };
    let (field, initial) = run(CCursor::new(0));
    field.request_focus();
    let mut cursor = CCursor::new(initial.galley.rows[0].glyphs.len());
    let (_, before) = run(cursor);
    cursor.prefer_next_row = true;
    let (_, after) = run(cursor);
    assert!(after.galley_pos.y < before.galley_pos.y);
    assert_eq!(
        before.cursor_rect.unwrap().center().y,
        after.cursor_rect.unwrap().center().y
    );
    assert_eq!(after.cursor_range.unwrap().primary.index, cursor.index);
}

// Default 60 Hz RawInput. Compose starts the clock on the next frame and
// samples the critically damped spring at whole milliseconds.
fn decoration_fraction(frame: u32) -> f32 {
    let ms = frame.saturating_sub(1) * 1000 / 60;
    let t = 1500_f32.sqrt() * ms as f32 / 1000.;
    1. - (1. + t) * (-t).exp()
}

#[test]
fn shift_press_keeps_the_anchor_when_shift_is_released_before_redraw() {
    for (glass, rtl) in [(false, false), (true, true)] {
        for paste in [false, true] {
            let ctx = Context::default();
            let mut value = String::from("ab中文cde");
            let mut state = TextEditState::default();
            state
                .cursor
                .set_char_range(Some(CCursorRange::two(CCursor::new(2), CCursor::new(1))));
            let accept = |_: &str, old: CCursorRange, next: &str, _: CCursorRange| {
                old.secondary.index == 2 && old.primary.index == 5 && next == "abXde"
            };
            let mut run = |events| {
                let mut layout = None;
                let (response, _) = frame(&ctx, events, |ui| {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl)),
                    );
                    let report = |l| layout = Some(l);
                    if glass {
                        child.add(
                            GlassTextField::new(&mut value)
                                .single_line(true)
                                .state(&mut state)
                                .accept_edit(accept)
                                .on_text_layout(report),
                        )
                    } else {
                        child.add(
                            TextField::new(&mut value)
                                .single_line(true)
                                .state(&mut state)
                                .accept_edit(accept)
                                .on_text_layout(report),
                        )
                    }
                });
                assert!(!ctx.input(|i| i.modifiers.shift));
                (response, layout.unwrap())
            };
            run(vec![]).0.request_focus();
            let (_, layout) = run(vec![]);
            let point = |i| {
                layout.galley.pos_from_cursor(CCursor::new(i)).center()
                    + layout.galley_pos.to_vec2()
            };
            // Only the press carries Shift. RawInput ends the frame unmodified.
            let pos = point(5);
            let mut events = vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::SHIFT,
                },
            ];
            if paste {
                events.push(Event::Paste("X".into()));
                assert!(run(events).0.changed());
                assert_eq!(value, "abXde");
            } else {
                let pressed = run(events).1.cursor_range.unwrap();
                assert_eq!((pressed.secondary.index, pressed.primary.index), (2, 5));
                let dragged = run(vec![Event::PointerMoved(point(1))])
                    .1
                    .cursor_range
                    .unwrap();
                assert_eq!((dragged.secondary.index, dragged.primary.index), (2, 1));
            }
        }
    }
}

#[test]
fn the_first_tap_reveals_the_caret_and_starts_the_border_on_release() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.visuals.text_cursor.blink = false);
    let mut value = String::new();
    let mut draw = |events| {
        let (response, output) = frame(&ctx, events, |ui| {
            ui.add(TextField::new(&mut value).label("Name"))
        });
        let mut width = 0.;
        let mut caret = false;
        for entry in output.shapes {
            match entry.shape {
                Shape::Path(path) if path.closed && path.stroke.width > 0. => {
                    width = path.stroke.width;
                }
                Shape::LineSegment { stroke, .. } if stroke.color != Color32::TRANSPARENT => {
                    caret = true;
                }
                _ => {}
            }
        }
        (response, width, caret)
    };
    let pos = draw(vec![]).0.rect.center();
    let tap = |pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    for events in [tap(true), vec![]] {
        let (field, border, caret) = draw(events);
        assert!(
            field.has_focus(),
            "the native editor still accepts input on press"
        );
        assert_eq!((border, caret), (0., false));
    }
    for step in 0..=9 {
        let (_, border, caret) = draw(if step == 0 { tap(false) } else { vec![] });
        assert!(caret);
        assert!((border - 2. * decoration_fraction(step)).abs() < 1e-4);
    }
    let (_, border, caret) = draw(tap(true));
    assert!(
        caret && border > 1.9,
        "a second tap keeps the active decoration"
    );
}

#[test]
fn a_wrapping_label_keeps_its_normal_layout_while_floating_and_clearing() {
    let ctx = Context::default();
    let mut value = String::new();
    let label = "State-based (max 20)";
    let mut draw = |events| {
        let (response, output) = frame(&ctx, events, |ui| {
            ui.add(
                TextField::new(&mut value)
                    .label(label)
                    .width(136.)
                    .single_line(true),
            )
        });
        let title = output
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t),
                _ => None,
            })
            .unwrap();
        assert_eq!(title.galley.job.sections[0].format.font_id.size, 17.);
        assert!(!title.galley.elided);
        let rows: Vec<_> = title
            .galley
            .rows
            .iter()
            .map(|row| row.glyphs.len())
            .collect();
        let rect = Rect::from_min_size(title.pos, title.galley.size());
        (response, rows, rect)
    };
    let (field, lines, normal) = draw(vec![]);
    assert!(lines.len() > 1);
    assert_eq!(field.rect.height(), normal.height() + 32.);
    field.request_focus();
    let mut previous = normal;
    for ascending in [true, false] {
        let mut events = if ascending {
            vec![Event::Text("X".into())]
        } else {
            key(Key::Backspace, Modifiers::NONE)
        };
        for step in 0..40 {
            let (hit, rows, title) = draw(std::mem::take(&mut events));
            assert_eq!(rows, lines);
            assert_eq!(hit.rect, field.rect);
            let scale = title.width() / normal.width();
            assert!((scale - title.height() / normal.height()).abs() < 1e-5);
            if matches!(step, 0 | 1 | 3 | 9) {
                let progress = decoration_fraction(step);
                let up = if ascending { progress } else { 1. - progress };
                assert!((scale - (1. - up * 7. / 17.)).abs() < 1e-5);
                assert_eq!(title.top(), normal.top() - (8. * up).round());
            }
            if ascending {
                assert!(title.width() <= previous.width());
                assert!(title.top() <= previous.top());
            } else {
                assert!(title.width() >= previous.width());
                assert!(title.top() >= previous.top());
            }
            previous = title;
        }
        let expected = if ascending { 10. / 17. } else { 1. };
        assert!((previous.width() / normal.width() - expected).abs() < 1e-5);
    }
    assert_eq!(previous, normal);
    assert!(value.is_empty());
}
