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
