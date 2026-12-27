// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::typography::{FontWeight, TextStyle, set_platform_metrics};
use egui::{Context, Frame, FullOutput, Id, RawInput, ViewportId};

const LABELS: [&str; 5] = ["Home", "Icon", "Color", "TextStyle", "Settings"];

fn context() -> Context {
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts.families.insert(FontWeight::Normal.family(), stack);
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, true);
    ctx
}

struct Sample {
    progress: f32,
    start: f32,
    rect: Rect,
    toggle: Rect,
}

fn frame(
    ctx: &Context,
    id: Id,
    mut expanded: bool,
    width: f32,
    scale: f32,
) -> (Sample, FullOutput) {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 800.) / scale)),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    let mut sample = None;
    let out = ctx.run(input, |ctx| {
        // Read the same geometry the page and title need before the overlay
        // has been laid out. A first measurement may request a second pass.
        let progress = GlassNavigationRail::layout_progress(ctx, id, expanded);
        let start = GlassNavigationRail::collapsed_start(ctx, id);
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                let mut selected = usize::MAX;
                let response = ui.add(
                    GlassNavigationRail::new(&mut selected, &LABELS, &[])
                        .id(id)
                        .expanded(&mut expanded)
                        .overlay(true),
                );
                assert_eq!(selected, usize::MAX);
                assert!(!response.changed());
                assert_eq!(
                    progress,
                    GlassNavigationRail::layout_progress(ctx, id, expanded)
                );
                sample = start.map(|start| Sample {
                    progress,
                    start,
                    rect: response.rect,
                    toggle: ctx.read_response(id.with("toggle")).unwrap().rect,
                });
            });
    });
    (sample.expect("page received a same-frame start"), out)
}

#[test]
fn overlay_measurement_is_per_id_and_reflows_only_when_the_start_changes() {
    let ctx = context();
    let id = Id::new("page");
    let other = Id::new("other");
    let (side, _) = frame(&ctx, id, true, 1280., 1.);
    assert_eq!(side.rect.left(), GlassNavigationRail::MARGIN);
    assert_eq!(side.rect.right(), GlassNavigationRail::expanded_inset());
    assert_eq!(side.rect.width(), GlassNavigationRail::EXPANDED_WIDTH);
    assert_eq!(side.rect.bottom(), 800. - GlassNavigationRail::MARGIN);
    assert_eq!(GlassNavigationRail::collapsed_start(&ctx, other), None);
    for (width, scale) in [(1024., 1.25), (995., 1.25), (1301., 1.75), (1260., 2.)] {
        let (sample, _) = frame(&ctx, other, false, width, scale);
        assert_eq!(sample.progress, 0.);
        assert_eq!(
            (sample.rect.left() * scale).round(),
            (sample.start * scale).round()
        );
        assert_eq!(
            (sample.rect.width() * scale).round(),
            (width - 2. * sample.start * scale).round()
        );
        let (_, settled) = frame(&ctx, other, false, width, scale);
        assert_eq!(settled.platform_output.num_completed_passes, 1);
        assert_eq!(
            GlassNavigationRail::collapsed_start(&ctx, id),
            Some(side.start)
        );
    }
}

#[test]
fn nested_toggle_boxes_round_the_hit_target_and_odd_icon_independently() {
    let ctx = context();
    let id = Id::new("capsule");
    for scale in [1.25, 1.5, 1.75, 2.] {
        let (sample, out) = frame(&ctx, id, false, 1024., scale);
        let button = sample.toggle;
        let glyph = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Mesh(m)
                    if m.texture_id != TextureId::default()
                        && m.calc_bounds().contains(button.center()) =>
                {
                    Some(m.calc_bounds())
                }
                _ => None,
            })
            .expect("sidebar icon");
        let px = |n: f32| (n * scale).round() as i32;
        let inset = (px(44.) - px(38.) + 1) / 2;
        let inner = (px(38.) - px(28.) + 1) / 2;
        assert_eq!(px(button.left() - sample.rect.left()), px(6.) + inset);
        assert_eq!(px(button.top() - sample.rect.top()), inset);
        assert_eq!(px(button.width()), px(38.));
        assert_eq!(px(glyph.left() - button.left()), inner);
        assert_eq!(px(glyph.top() - button.top()), inner);
        assert_eq!(px(glyph.width()), px(28.));
    }
}

#[test]
fn page_and_panel_follow_one_clock_through_an_interrupted_morph() {
    let ctx = context();
    let id = Id::new("flight");
    let (capsule, _) = frame(&ctx, id, false, 960., 1.);
    let mut last = 0.;
    for (expanded, frames) in [(true, 7), (false, 4), (true, 24), (false, 24)] {
        for _ in 0..frames {
            let (sample, out) = frame(&ctx, id, expanded, 960., 1.);
            assert_eq!(out.platform_output.num_completed_passes, 1);
            let value = sample.progress;
            assert!(if expanded {
                value >= last
            } else {
                value <= last
            });
            let width = egui::lerp(
                capsule.rect.width()..=GlassNavigationRail::EXPANDED_WIDTH,
                value,
            );
            assert!((sample.rect.width() - width).abs() <= 0.51);
            last = value;
        }
        if frames < 20 {
            assert!(last > 0. && last < 1.);
        } else {
            assert_eq!(last, f32::from(expanded));
        }
    }
}

#[test]
fn label_advance_uses_the_full_run_and_rejects_unsupported_measurements() {
    use ab_glyph::{Font, FontRef};
    let ctx = context();
    let style = TextStyle::new(16.);
    let definitions = egui::FontDefinitions::default();
    let key = &definitions.families[&egui::FontFamily::Proportional][0];
    let data = &definitions.font_data[key];
    let face = FontRef::try_from_slice_and_index(&data.font, data.index).unwrap();
    let advance = face.h_advance_unscaled(face.glyph_id('M')) / face.units_per_em().unwrap();
    let _ = ctx.run(RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for size in [13., 16., 21.] {
                let expected = (advance * size * 4.).ceil();
                assert_eq!(
                    TextStyle::new(size).single_line_width(ui, "MMMM"),
                    Some(expected)
                );
            }
            for text in ["", "a\nb", "a\rb", "\t", "a\u{2028}b", "\u{10ffff}"] {
                assert_eq!(style.single_line_width(ui, text), None);
            }
            set_platform_metrics(ctx, false);
            assert_eq!(style.single_line_width(ui, "Home"), None);
        });
    });
}

#[test]
fn hollow_float_shadow_preserves_the_soft_edge_and_leaves_the_panel_clear() {
    let rect = Rect::from_min_size(pos2(12., 12.), vec2(250., 776.));
    let path = GlassShape::new(20.).contour(rect, false);
    let filled = GlassShadow::FLOAT.mesh(&path, 1., 1.);
    let hollow = GlassShadow::FLOAT.hollow_mesh(&path, 1., 1.);
    assert!(hollow.is_valid());
    assert_eq!(filled.vertices, hollow.vertices);
    assert!(hollow.indices.len() < filled.indices.len());
    let covers_center = |mesh: &egui::Mesh| {
        mesh.indices.as_chunks::<3>().0.iter().any(|idx| {
            let [a, b, c] = [idx[0], idx[1], idx[2]].map(|i| mesh.vertices[i as usize].pos);
            let sides =
                [(a, b), (b, c), (c, a)].map(|(p, q)| (q - p).rot90().dot(rect.center() - p));
            sides.iter().all(|s| *s >= 0.) || sides.iter().all(|s| *s <= 0.)
        })
    };
    assert!(covers_center(&filled));
    assert!(!covers_center(&hollow));
}
