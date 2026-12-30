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

fn centered_number(ui: &Ui) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::simple(
        "15".into(),
        egui::FontId::monospace(32.),
        Color32::WHITE,
        160.,
    );
    job.halign = egui::Align::Center;
    ui.painter().layout_job(job)
}

#[test]
fn scaled_picker_masks_match_target_outlines_at_fractional_anchors() {
    // Use the bundled monospace face to exercise the rasterizer on all hosts.
    let ctx = Context::default();
    let defs = FontDefinitions::default();
    let face = &defs.font_data["Hack"];
    let font = FontRef::try_from_slice_and_index(&face.font, face.index).unwrap();
    let units = font.units_per_em().unwrap();
    let _ = run(&ctx, 1.75, |ui| {
        let line = centered_number(ui);
        for (em, outline_em) in [
            (49., 49.),
            (52.5, 52.5),
            (55.50651, 55.50651),
            (55.50651, 56. * 1015. / 1024.),
        ] {
            let size = font.height_unscaled() * outline_em / units;
            let advance = font.h_advance_unscaled(font.glyph_id('1')) * em / units;
            for phase in [-0.5_f32, -0.25, 0., 0.1, 0.25, 0.42] {
                let mut bounds = Rect::NOTHING;
                let outlines = [('1', phase - advance), ('5', phase)].map(|(ch, left)| {
                    let pen = (left * 4. + 0.5).floor() * 0.25;
                    let glyph = font
                        .glyph_id(ch)
                        .with_scale_and_position(size, point(pen, 0.));
                    let outline = font.outline_glyph(glyph).unwrap();
                    let bb = outline.px_bounds();
                    bounds = bounds.union(Rect::from_min_max(
                        pos2(bb.min.x, bb.min.y),
                        pos2(bb.max.x, bb.max.y),
                    ));
                    outline
                });
                let expected = desktop::rasterize(face, &outlines, bounds, outline_em, 0).unwrap();
                let actual =
                    atlas::scaled_bitmap(&ctx, face, &line, em, outline_em, phase, 0).unwrap();
                assert_eq!(actual.1, expected.1, "{em}, phase {phase}");
                assert_eq!(actual.0.size, expected.0.size);
                assert_eq!(actual.0.pixels, expected.0.pixels, "{em}, phase {phase}");
            }
        }
    });
}

#[test]
fn picker_reuses_only_matching_size_phase_and_ink_and_keeps_the_source_label() {
    use crate::typography::MeshLabels;
    let ctx = Context::default();
    let defs = FontDefinitions::default();
    let face = &defs.font_data["Hack"];
    set_platform_metrics(&ctx, true);
    let draw = |x: f32, scale: f32, color: Color32| {
        let mut source = None;
        let (out, labels) = MeshLabels::capture(|| {
            run(&ctx, 1.75, |ui| {
                let line = centered_number(ui);
                let center = pos2(x / 1.75, 80.);
                // A non-MiSans default stack must preserve the existing fallback.
                assert!(!paint_scaled_line(
                    ui.painter(),
                    center,
                    &line,
                    scale,
                    color
                ));
                assert!(paint_scaled_mask(
                    ui.painter(),
                    center,
                    &line,
                    scale,
                    color,
                    face.clone()
                ));
                source = Some(line);
            })
        });
        let source = source.unwrap();
        let mut rows = out.shapes.iter().filter_map(|item| {
            if let Shape::Mesh(mesh) = &item.shape
                && let Some(galley) = labels.get(mesh)
            {
                assert!(std::ptr::eq(galley, source.as_ref()));
                Some(mesh)
            } else {
                None
            }
        });
        let mesh = rows.next().unwrap();
        assert!(rows.next().is_none());
        assert_eq!(mesh.vertices.len(), 4);
        for vertex in &mesh.vertices {
            assert_eq!(vertex.color, color);
            let px = vertex.pos * 1.75;
            assert!((px - px.round()).length() < 0.001);
        }
        let id = mesh.texture_id;
        let uploaded = out.textures_delta.set.iter().any(|(key, _)| *key == id);
        (id, uploaded)
    };
    let first = draw(192., 0.875, Color32::BLACK);
    assert!(first.1);
    assert_eq!(
        draw(193., 0.875, Color32::from_black_alpha(128)),
        (first.0, false)
    );
    for (x, scale, tint) in [
        (192.1, 0.875, Color32::BLACK),
        (192., 0.9375, Color32::BLACK),
        (192., 0.875, Color32::WHITE),
    ] {
        let (id, uploaded) = draw(x, scale, tint);
        assert_ne!(id, first.0);
        assert!(uploaded);
    }
    assert_eq!(draw(192., 0.875, Color32::BLACK), (first.0, false));

    let _ = run(&ctx, 1.75, |ui| {
        let line = centered_number(ui);
        for step in 0..CACHE_SIZE + 2 {
            assert!(paint_scaled_mask(
                ui.painter(),
                pos2(100., 80.),
                &line,
                0.8 + step as f32 / 200.,
                Color32::WHITE,
                face.clone(),
            ));
        }
        let id = Id::new("miuix::picker::scaled-lines");
        let masks = ctx.data(|d| d.get_temp::<Vec<Mask>>(id)).unwrap();
        assert_eq!(masks.len(), CACHE_SIZE);
        assert!(masks.iter().map(|m| m.texture.byte_size()).sum::<usize>() <= CACHE_BYTES);
    });
}

#[test]
fn picker_slots_pin_hits_and_recordings_and_restore_the_clamped_edge() {
    use crate::icon::RecordedTextures;

    let ctx = Context::default();
    let face = FontDefinitions::default().font_data["Hack"].clone();
    let draw = |keys: &[usize]| {
        run(&ctx, 1., |ui| {
            for &key in keys {
                let em = 32. + key as f32 * 0.25;
                let run = Run {
                    face: face.clone(),
                    label: "15",
                    em,
                    half: false,
                    ink: Some(0),
                    origin: pos2(34., 30.),
                    color: Color32::WHITE,
                    cache_id: Id::new("miuix::picker::scaled-lines"),
                };
                assert!(run.paint_at_phase(
                    ui.painter(),
                    0.,
                    None,
                    Some(picker_slot::Use::new(&ctx, em)),
                    |_, _| true,
                    |_| {
                        let size = if key < CACHE_SIZE { [8, 8] } else { [5, 6] };
                        let mut image = ColorImage::filled(size, Color32::from_gray(key as u8));
                        image[(4, 5)] = Color32::WHITE;
                        Some((image, egui::vec2(-2., -3.)))
                    }
                ));
            }
        })
    };
    let ids = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Mesh(m) => Some(m.texture_id),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let first = draw(&(0..CACHE_SIZE).collect::<Vec<_>>());
    let all = ids(&first);
    assert_eq!(all.len(), CACHE_SIZE);
    let held = RecordedTextures::capture(
        &ctx,
        &[first
            .shapes
            .iter()
            .find(|s| s.shape.texture_id() == all[0])
            .unwrap()
            .clone()],
    );
    // The oldest ID is recorded, the next oldest was hit earlier in this
    // pass. Neither may be chosen for subsequent misses.
    let next = draw(&[1, CACHE_SIZE, CACHE_SIZE + 1]);
    assert_eq!(ids(&next), [all[1], all[2], all[3]]);
    let mut patches = 0;
    for (id, delta) in &next.textures_delta.set {
        if !all.contains(id) {
            continue;
        }
        let key = CACHE_SIZE + patches;
        assert_eq!(*id, all[2 + patches]);
        assert_eq!(delta.pos, Some([0, 0]));
        let egui::ImageData::Color(pixels) = &delta.image;
        assert_eq!(pixels.size, [6, 7]);
        for y in 0..7 {
            for x in 0..6 {
                let expected = if x >= 4 && y >= 5 {
                    Color32::WHITE
                } else {
                    Color32::from_gray(key as u8)
                };
                assert_eq!(pixels[(x, y)], expected);
            }
        }
        patches += 1;
    }
    assert_eq!(patches, 2);
    assert!(next.textures_delta.free.is_empty());
    let mesh = next
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Mesh(m) if m.texture_id == all[2] => Some(m),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        mesh.calc_bounds(),
        Rect::from_min_max(pos2(32., 27.), pos2(37., 33.))
    );
    assert_eq!(mesh.vertices[3].uv, pos2(5. / 8., 6. / 8.));
    drop(held);
    assert_eq!(ids(&draw(&[CACHE_SIZE + 2])), [all[0]]);

    // All slots touched. Further misses require distinct IDs even when a
    // texture has no extra handle yet. Spill handles expire at pass end.
    let overflow = draw(&(100..100 + CACHE_SIZE + 2).collect::<Vec<_>>());
    let seen = ids(&overflow);
    assert_eq!(
        seen.iter().collect::<std::collections::HashSet<_>>().len(),
        CACHE_SIZE + 2
    );
    assert!(overflow.textures_delta.free.contains(&seen[0]));
    assert!(overflow.textures_delta.free.contains(&seen[1]));
    let last = *seen.last().unwrap();
    for pass in 1..=GRACE_PASSES {
        assert_eq!(
            draw(&[]).textures_delta.free.contains(&last),
            pass == GRACE_PASSES
        );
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
