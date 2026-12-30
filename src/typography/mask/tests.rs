// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::typography::{FontWeight, TextStyle, set_platform_metrics};
use egui::{CentralPanel, Context, FontDefinitions, FontFamily, RawInput, Shape, Ui};

fn context() -> Context {
    let ctx = Context::default();
    let mut defs = FontDefinitions::default();
    let stack = defs.families[&FontFamily::Proportional].clone();
    for weight in [FontWeight::Normal, FontWeight::Medium, FontWeight::Bold] {
        defs.families.insert(weight.family(), stack.clone());
    }
    ctx.set_fonts(defs);
    ctx
}

fn run(ctx: &Context, scale: f32, mut test: impl FnMut(&Ui)) -> egui::FullOutput {
    let mut input = RawInput::default();
    input
        .viewports
        .get_mut(&input.viewport_id)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| test(ui));
    })
}

#[test]
fn picker_snaps_the_baseline_after_scaling_about_the_layout_center() {
    let ctx = context();
    for density in [1., 1.75, 2.] {
        let _ = run(&ctx, density, |ui| {
            let mut job = TextStyle::new(32.).layout_job(ui, "17", Color32::WHITE, 160.);
            job.halign = egui::Align::Center;
            let line = ui.painter().layout_job(job);
            let row = &line.rows[0];
            let baseline = ((row.pos.y + row.glyphs[0].pos.y) * density).round();
            let offset = baseline - (line.rect.height() * density).round() * 0.5;
            // A rounded logical height must not flip the final device pixel.
            for target in [110.499, 110.501] {
                let center = pos2(103.25, (target - offset * 0.92) / density);
                let layer = scaled_label_layer(center, &line, 0.92);
                let at = layer * pos2(center.x, baseline / density);
                assert!((at.y * density - target.round()).abs() < 0.001);
            }
            // A 67 px upward drag crosses the 1/8 px mouse threshold.
            // Adjacent rows can round in opposite directions in this frame.
            let pitch = 42. * density;
            for index in -2..=2 {
                let dy = index as f32 * pitch - (67. - 0.125);
                let distance = dy.abs() / (2.5 * pitch);
                if distance >= 1. {
                    continue;
                }
                let scale = 1. - 0.2 * distance;
                let center = pos2(103.25, (412. + dy) / density);
                let layer = scaled_label_layer(center, &line, scale);
                let at = layer * pos2(center.x, baseline / density);
                let expected = (412. + dy + offset * scale).round();
                assert!((at.y * density - expected).abs() < 0.001);
                assert!((at.x - center.x).abs() < 0.001);
                assert_eq!(layer.scaling, scale);
            }
        });
    }
}

#[test]
fn heading_reuses_ink_during_translation_and_tint_but_separates_platform_metrics() {
    let ctx = context();
    let draw = |native, x, color| {
        set_platform_metrics(&ctx, native);
        let out = run(&ctx, 1.5, |ui| {
            let line = TextStyle::new(32.).layout_galley(ui, "Header", color, 400.);
            assert!(heading(ui.painter(), &line, pos2(x, 24.)));
        });
        out.shapes
            .into_iter()
            .find_map(|s| match s.shape {
                Shape::Mesh(m) => Some((m.texture_id, m.calc_bounds(), m.vertices[0].color)),
                _ => None,
            })
            .unwrap()
    };
    let (first, a, _) = draw(false, 4., Color32::WHITE);
    let (next, b, tint) = draw(false, 12., Color32::LIGHT_BLUE);
    assert_eq!(first, next);
    assert_eq!(tint, Color32::LIGHT_BLUE);
    assert!((b.left() - a.left() - 8.).abs() < 0.01);
    let (native, _, _) = draw(true, 4., Color32::WHITE);
    assert_ne!(first, native);
    assert_eq!(draw(false, 4., Color32::WHITE).0, first);
}

#[test]
fn masks_leave_ellipsis_fallback_scripts_and_rich_text_to_the_original_galley() {
    let ctx = context();
    set_platform_metrics(&ctx, true);
    run(&ctx, 1.25, |ui| {
        let style = TextStyle::new(32.);
        let fallback = |line: &Galley| {
            assert!(!heading(ui.painter(), line, Pos2::ZERO));
            assert!(!platform_label(
                ui.painter(),
                line,
                pos2(0., 50.),
                Color32::WHITE
            ));
        };
        for text in ["", "Title\nSecond", "设置", "A→B", "🙂"] {
            fallback(&style.layout_galley(ui, text, Color32::WHITE, 400.));
        }
        let mut rich = style.layout_job(ui, "Test", Color32::WHITE, 400.);
        let mut format = rich.sections[0].format.clone();
        format.color = Color32::RED;
        rich.append(" Color", 0., format);
        fallback(&ui.painter().layout_job(rich));
        let mut narrow = style.layout_job(ui, "Overflow", Color32::WHITE, 45.);
        narrow.wrap = egui::text::TextWrapping::truncate_at_width(45.);
        let truncated = ui.painter().layout_job(narrow);
        assert!(truncated.elided);
        fallback(&truncated);
        let small = TextStyle::new(13.).layout_galley(ui, "Tab", Color32::WHITE, 200.);
        assert!(!heading(ui.painter(), &small, Pos2::ZERO));
        assert!(platform_label(
            ui.painter(),
            &small,
            pos2(-0.4, 40.),
            Color32::WHITE
        ));
    });
}

#[test]
fn platform_baseline_rounds_independently_of_the_derived_line_box() {
    let ctx = context();
    set_platform_metrics(&ctx, true);
    for density in [1., 1.25, 1.5, 1.75, 2.] {
        run(&ctx, density, |ui| {
            let s = TextStyle::new(17.);
            assert_eq!(s.font_id(ui), s.control_font_id(ui));
            let face = super::super::face_metrics(ui.ctx(), &s.font_id(ui)).unwrap();
            assert_eq!(
                s.line_height_for(ui),
                (17. * face.height * density).round() / density
            );
            let line = s.layout_galley(ui, "Hello world", Color32::WHITE, 200.);
            let baseline = s.galley_offset(ui, &line).y + line.rows[0].glyphs[0].pos.y;
            assert!((baseline * density - (17. * face.ascent * density).round()).abs() < 0.01);
            assert_eq!(s.line_height(1.5).line_height_for(ui), 25.5);
        });
    }
}

#[test]
fn popup_labels_replay_one_texture_pixel_per_destination_pixel() {
    let ctx = context();
    set_platform_metrics(&ctx, true);
    let ppp = 1.75;
    let draw = |layer: TSTransform, first_label: &str, uploads: usize| {
        let output = run(&ctx, ppp, |ui| {
            for (label, y) in [(first_label, 40.), ("Created", 84.), ("Title", 128.)] {
                let line =
                    TextStyle::new(16.)
                        .medium()
                        .layout_galley(ui, label, Color32::WHITE, 136.);
                assert!(platform_line(
                    ui.painter(),
                    &line,
                    pos2(20., y),
                    Color32::WHITE,
                    false,
                    0,
                    Some(layer)
                ));
            }
        });
        let mut textures = Vec::new();
        for shape in output.shapes {
            if let Shape::Mesh(mesh) = shape.shape {
                let bounds = layer * mesh.calc_bounds();
                let size = ctx.tex_manager().read().meta(mesh.texture_id).unwrap().size;
                assert!(
                    (bounds.size() * ppp - egui::vec2(size[0] as f32, size[1] as f32)).length()
                        < 0.001
                );
                let min = bounds.min.to_vec2() * ppp;
                assert!((min - min.round()).length() < 0.001);
                textures.push(mesh.texture_id);
            }
        }
        assert_eq!(textures.len(), 3);
        // Font atlas updates are independent of the popup's whole-line masks.
        let updated = output
            .textures_delta
            .set
            .iter()
            .filter(|(id, _)| textures.contains(id))
            .count();
        assert_eq!(updated, uploads);
        textures
    };
    let offset = egui::vec2(0.5, 0.25) / ppp;
    let mid = TSTransform::new(offset, 0.77);
    let first = draw(mid, "Updated", 3);
    assert_eq!(first, draw(mid, "Updated", 0));
    let changed = draw(mid, "Modified", 1);
    assert_ne!(first[0], changed[0]);
    assert_eq!(first[1..], changed[1..]);
    let settled = draw(TSTransform::from_translation(offset), "Updated", 3);
    assert_ne!(first, settled);
    assert_eq!(
        settled,
        draw(
            TSTransform::from_translation(offset + egui::vec2(4., 3.) / ppp),
            "Updated",
            0
        )
    );
    // Only horizontal phase affects the bitmap. A new phase needs new masks.
    draw(
        TSTransform::from_translation(offset + egui::vec2(0., 0.5) / ppp),
        "Updated",
        0,
    );
    draw(
        TSTransform::from_translation(offset + egui::vec2(0.25, 0.) / ppp),
        "Updated",
        3,
    );
    assert_eq!(first, draw(mid, "Updated", 0));
}

#[test]
fn cached_label_must_still_fit_the_current_slot() {
    let ctx = context();
    set_platform_metrics(&ctx, true);
    run(&ctx, 2., |ui| {
        let line = TextStyle::new(16.)
            .bold()
            .layout_galley(ui, "Settings", Color32::WHITE, 320.);
        let draw = |g: &Galley| platform_label(ui.painter(), g, pos2(80., 40.), Color32::WHITE);
        assert!(draw(&line));
        let mut narrow = (*line).clone();
        Arc::make_mut(&mut narrow.job).wrap.max_width = 18.;
        assert!(!draw(&narrow));
        assert!(draw(&line));
    });
}

#[test]
fn idle_phases_expire_while_a_visible_title_keeps_its_texture() {
    let ctx = context();
    let draw = |phases: &[u8]| {
        run(&ctx, 1.75, |ui| {
            let line = TextStyle::new(16.).layout_galley(ui, "Settings", Color32::WHITE, 320.);
            for &phase in phases {
                assert!(platform_layer_title(
                    ui.painter(),
                    &line,
                    pos2(24., 60.),
                    Color32::WHITE,
                    f32::from(phase) / 8.,
                ));
            }
        })
    };
    let textures = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Mesh(m) => Some(m.texture_id),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let first = textures(&draw(&[0, 3]));
    let [active, idle] = first[..] else {
        panic!("expected one mesh per title");
    };
    assert_ne!(active, idle);
    for pass in 1..=GRACE_PASSES {
        let output = draw(&[0]);
        assert_eq!(textures(&output), [active]);
        assert!(
            !output
                .textures_delta
                .set
                .iter()
                .any(|(id, _)| *id == active)
        );
        assert!(!output.textures_delta.free.contains(&active));
        assert_eq!(
            output.textures_delta.free.contains(&idle),
            pass == GRACE_PASSES
        );
    }
    let reloaded = textures(&draw(&[0, 3]));
    assert_eq!(reloaded[0], active);
    assert_ne!(reloaded[1], idle);
}

#[test]
fn invisible_titles_skip_mask_build_and_upload() {
    let ctx = context();
    let _ = ctx.run(Default::default(), |ctx| {
        let defs = FontDefinitions::default();
        let mut invisible = ctx.debug_painter();
        invisible.set_invisible();
        let mut transparent = ctx.debug_painter();
        transparent.set_opacity(0.);
        let empty = ctx.debug_painter().with_clip_rect(Rect::NOTHING);
        for painter in [invisible, transparent, empty] {
            let title = Run {
                face: defs.font_data["Hack"].clone(),
                label: "Title",
                em: 16.,
                half: false,
                ink: None,
                origin: Pos2::ZERO,
                color: Color32::WHITE,
                cache_id: Id::new("invisible"),
            };
            assert!(title.paint(&painter, |_, _| true, |_| panic!("hidden title")));
        }
        assert!(ctx.data(|d| d.get_temp::<ActiveCaches>(Id::NULL).is_none()));
    });
}

#[cfg(windows)]
#[test]
fn preference_editor_matches_the_hint_mask_and_keeps_native_selection() {
    use crate::typography::{MeshLabels, face_metrics};
    use egui::text::{CCursor, CCursorRange};

    // Exercise the mask path without requiring a system installation of MiSans.
    let mut fonts = FontDefinitions::default();
    for weight in [FontWeight::Normal, FontWeight::Medium] {
        fonts.families.insert(weight.family(), vec!["Hack".into()]);
    }
    let ctx = Context::default();
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, true);
    let id = Id::new("device");
    let label = "Text24";
    let draw = |align: egui::Align, source: &str, read_only: bool, selected: bool| {
        let mut value = source.to_owned();
        let mut state = egui::text_edit::TextEditState::default();
        if selected {
            state
                .cursor
                .set_char_range(Some(CCursorRange::two(CCursor::new(1), CCursor::new(3))));
        }
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(320., 180.))),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(1.75);
        let (output, labels) = MeshLabels::capture(|| {
            ctx.run(input, |ctx| {
                CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let font = TextStyle::new(17.).medium().font_id(ui);
                        let mut face = face_metrics(ctx, &font).unwrap();
                        face.subpixel_masks = true;
                        ctx.data_mut(|d| {
                            d.insert_temp(Id::new(("miuix::face-metrics", &font.family)), face)
                        });
                        if !read_only {
                            ui.memory_mut(|m| m.request_focus(id));
                        }
                        ui.with_layout(egui::Layout::top_down(align), |ui| {
                            ui.add(
                                crate::TextFieldPreference::new("Device", &mut value)
                                    .id(id)
                                    .placeholder(label)
                                    .read_only(read_only)
                                    .state(&mut state),
                            );
                        });
                    });
            })
        });
        assert_eq!(value, source);
        assert_eq!(output.platform_output.ime.is_some(), !read_only);
        let mut positions = Vec::new();
        let mut native = 0;
        for command in output.shapes {
            match command.shape {
                Shape::Mesh(mesh) if labels.get(&mesh).is_some_and(|g| g.text() == label) => {
                    positions.extend(mesh.vertices.iter().map(|v| v.pos));
                }
                Shape::Text(t) if t.galley.text() == label => native += 1,
                _ => {}
            }
        }
        assert_eq!(native, usize::from(selected));
        positions
    };
    for align in [egui::Align::Min, egui::Align::Max] {
        let hint = draw(align, "", true, false);
        assert!(!hint.is_empty());
        assert_eq!(draw(align, label, true, false), hint);
        assert_eq!(draw(align, label, false, false), hint);
        assert!(draw(align, label, false, true).is_empty());
    }
}
