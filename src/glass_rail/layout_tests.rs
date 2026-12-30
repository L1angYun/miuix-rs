// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::typography::{FontWeight, TextStyle, set_platform_metrics};
use crate::{GlassShadow, GlassShape};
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
        let capsule_width = GlassNavigationRail::collapsed_width(ctx, id);
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                // The panel aligns its available rectangle to egui's GUI
                // grid before handing it to the rail at fractional density.
                let viewport = ui.available_rect_before_wrap().intersect(ctx.screen_rect());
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
                if !ctx.will_discard() {
                    let measured = capsule_width.unwrap();
                    assert_eq!(start.unwrap(), (viewport.width() - measured) * 0.5);
                    if progress == 0. {
                        assert_eq!(
                            (measured * scale).round(),
                            (response.rect.width() * scale).round()
                        );
                    }
                }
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
    // Check the final physical projection on the same pass as the target.
    // Animated changes are exercised separately with a controlled clock.
    ctx.style_mut(|style| style.animation_time = 0.);
    let id = Id::new("page");
    let other = Id::new("other");
    let (side, _) = frame(&ctx, id, true, 1280., 1.);
    assert_eq!(side.rect.left(), GlassNavigationRail::MARGIN);
    assert_eq!(side.rect.right(), GlassNavigationRail::expanded_inset());
    assert_eq!(side.rect.width(), GlassNavigationRail::EXPANDED_WIDTH);
    assert_eq!(side.rect.bottom(), 800. - GlassNavigationRail::MARGIN);
    assert_eq!(GlassNavigationRail::collapsed_start(&ctx, other), None);
    assert_eq!(GlassNavigationRail::collapsed_width(&ctx, other), None);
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
fn fractional_density_centers_labels_in_pixel_slots_from_the_logical_start() {
    let scale = 1.25;
    let item = GlassNavigationRail::EXPANDED_WIDTH - 2. * MARGIN;
    // Adjacent slot edges are stored as points. Both even and odd spare
    // widths must survive subtracting fractional edges far from the origin.
    for (extra_px, inset_px) in [(42., 21.), (43., 22.)] {
        let mut edge = CAPSULE + 8.;
        for label_px in (12..=108).step_by(6) {
            let label_px = label_px as f32;
            let label = label_px / scale;
            let end = edge + (label_px + extra_px) / scale;
            let slot = end - edge;
            for rtl in [false, true] {
                for (t, expected_px) in [(0., inset_px), (1., LABEL_START * scale)] {
                    let (lead, _) = label_geometry(slot, label, item, t, true, Some(scale));
                    let row =
                        Rect::from_min_size(pos2(edge, 0.), vec2(egui::lerp(slot..=item, t), ROW));
                    let (at, _, _) = row_content(
                        (row, row.width()),
                        lead,
                        t,
                        vec2(label, 18.),
                        (Vec2::ZERO, 0.),
                        rtl,
                        (scale, true, true),
                    );
                    let start = if rtl {
                        row.right() - at.x - label
                    } else {
                        at.x - row.left()
                    };
                    assert!((start * scale - expected_px).abs() < 0.001);
                }
            }
            edge = end;
        }
    }
    // Compressed slots have no spare pixels. Unsnapped egui layouts still
    // keep their fractional insets, even when the gap is odd.
    assert_eq!(label_geometry(40., 76., item, 0., true, Some(scale)).0, 0.);
    assert_eq!(label_geometry(79., 44., item, 0., true, None).0, 17.5);
}

#[test]
fn label_offsets_round_in_the_inner_row_before_rtl_mirroring() {
    let row = Rect::from_min_size(pos2(30., 50.), vec2(180., ROW));
    let text = vec2(32., 18.);
    for rtl in [false, true] {
        let slot = (row, row.width());
        let measure = |scale, primary, lead, t, badge| {
            let (at, _, _) = row_content(slot, lead, t, text, badge, rtl, (scale, true, primary));
            (if rtl {
                row.right() - at.x - text.x
            } else {
                at.x - row.left()
            }) * scale
        };
        let no_badge = (Vec2::ZERO, 0.);
        // At 1.25x the 8 px dot and 5 px gap move the label by -6.5 px.
        // Its 45 px icon column plus the shift rounds to 39 inside the row.
        let dot = (Vec2::splat(8. / 1.25), 1.);
        assert!((measure(1.25, true, 32., 0., dot) - 34.).abs() < 0.001);
        // A resize and expansion can run together. A -42.25 px offset
        // sampled at 25% expansion rounds to -32, not -31.
        let lead = 17.75 / 1.25;
        let x = measure(1.25, true, lead, 0.25, no_badge);
        assert!((x - 28.).abs() < 0.001);
        assert_eq!(native_content_start(lead, 0.25, true, 1.25), -17.);
        // 1.2x yields 14 + 43 in primary rows and 14 + 34 + 10 in secondary.
        assert!((measure(1.2, true, 0., 1., no_badge) - 57.).abs() < 0.001);
        assert!((measure(1.2, false, 0., 1., no_badge) - 58.).abs() < 0.001);
    }
}

#[test]
fn badge_anchor_follows_the_label_wrapper_when_text_can_measure_wider() {
    let mut capsule = resize::Capsule::default();
    capsule.update((0., 98.), &[0., 98.], &[32.], (1., true), 0., false);
    capsule.update((0., 130.), &[0., 130.], &[64.], (1., true), 1., true);
    // New text can measure all 64 pixels immediately. The width reported
    // to the enclosing row still animates from 32 to 64.
    assert_eq!(capsule.label(0, 226., 0., 1.), (33., 166., 32.));
    assert_eq!(capsule.label(0, 226., 0., 1.5), (33., 166., 64.));
    let scale = 1.375;
    capsule.update((0., 130.), &[0., 130.], &[64.], (scale, true), 2., false);
    let (_, measure, available) = capsule.label(0, 226., 1., 2.);
    assert_eq!((measure * scale).round(), 228.);
    assert_eq!((available * scale).round(), 227.);
}

#[test]
fn measured_label_and_badge_round_inside_the_moving_content_row() {
    for rtl in [false, true] {
        // A 32 px caption gets a 98 px slot including the badge reservation.
        // Halfway, the inner offset rounds from -7.5 to -7 and the badge's
        // local x from 41.5 to 42. Rounding their sum loses one pixel.
        for (t, caption, count) in [(0., 23., 59.), (0.5, 36., 47.), (1., 48., 28.)] {
            let row = Rect::from_min_size(pos2(30., 50.), vec2(egui::lerp(98.0..=226., t), ROW));
            let text = vec2(32., 18.);
            let (at, _, badge) = row_content(
                (row, row.width()),
                33.,
                t,
                text,
                (Vec2::splat(16.), 1.),
                rtl,
                (1., true, true),
            );
            let start = |r: Rect| {
                if rtl {
                    row.right() - r.right()
                } else {
                    r.left() - row.left()
                }
            };
            assert_eq!(start(Rect::from_min_size(at, text)), caption);
            assert_eq!(start(badge), count);
        }
    }
}

#[test]
fn rounded_dots_and_counts_use_their_own_icon_overlaps_in_both_directions() {
    for scale in [1.0_f32, 1.25, 1.375, 1.5, 1.625, 1.75, 2.] {
        let px = |dp: f32| (dp * scale).round();
        let row = Rect::from_min_size(pos2(0., 76.), vec2(220., px(ROW) / scale));
        for rtl in [false, true] {
            let dot = px(6.);
            for (size_px, horizontal, vertical) in [
                (Vec2::splat(dot), 6., 6.),
                (Vec2::splat(px(16.)), 12., 14.),
                // A custom badge can be as narrow as the dot. One physical
                // pixel of extra height already selects the content offsets.
                (vec2(dot, dot + 1.), 12., 14.),
                (vec2(px(4.), px(18.)), 12., 14.),
            ] {
                let badge = size_px / scale;
                let (_, _, bounds) = row_content(
                    (row, row.width()),
                    12.,
                    1.,
                    vec2(44., 20.),
                    (badge, 1.),
                    rtl,
                    (scale, true, true),
                );
                let start = if rtl {
                    row.right() - bounds.right()
                } else {
                    bounds.left()
                };
                let end = px(CONTENT_PADDING) + px(28.);
                assert_eq!(px(start), end - px(horizontal));
                let top = (px(ROW) - px(28.)) * 0.5 - size_px.y + px(vertical);
                assert_eq!(px(bounds.top() - row.top()), top.round());
            }
        }
    }
}

#[test]
fn tall_custom_badge_clamps_to_the_animated_slot_in_both_directions() {
    let row = Rect::from_min_size(pos2(30., 50.), vec2(32., ROW));
    for rtl in [false, true] {
        // An animated slot is clipped at 33 px but limits the badge using
        // the unrounded 32.75 px. Rounding early moves it one pixel out.
        let clip = Rect::from_min_size(row.min, vec2(33., ROW));
        let (_, _, clamped) = row_content(
            (clip, 32.75),
            4.5,
            0.,
            vec2(24., 18.),
            (vec2(5., 24.), 1.),
            rtl,
            (1., true, true),
        );
        let start = if rtl {
            clip.right() - clamped.right()
        } else {
            clamped.left() - clip.left()
        };
        assert_eq!(start, 24.);
        for t in [0., 0.5, 1.] {
            let (_, _, badge) = row_content(
                (row, row.width()),
                4.,
                t,
                vec2(24., 18.),
                (vec2(5., 24.), 1.),
                rtl,
                (1., true, true),
            );
            let gap = if rtl {
                badge.left() - row.left()
            } else {
                row.right() - badge.right()
            };
            assert_eq!(gap, BADGE_SPACING);
            assert_eq!(badge.size(), vec2(5., 24.));
            if t == 1. {
                assert_eq!(badge.top(), row.top());
            }
        }
    }
}

struct ResizeSample {
    panel: Rect,
    second: Rect,
    start: f32,
    width: f32,
    selected: usize,
}

fn resize_frame(
    ctx: &Context,
    time: f64,
    (pixels, scale): (f32, f32),
    labels: &[&str],
    events: Vec<egui::Event>,
) -> ResizeSample {
    let id = Id::new("resizing rail");
    let mut input = RawInput {
        time: Some(time),
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(pixels, 768.) / scale)),
        events,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    let mut result = None;
    let _ = ctx.run(input, |ctx| {
        // The host queries the target before the overlay paints, potentially
        // causing an egui retry. The tween must not advance on that retry.
        let start = GlassNavigationRail::collapsed_start(ctx, id);
        let width = GlassNavigationRail::collapsed_width(ctx, id);
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                let mut selected = usize::MAX;
                let mut expanded = false;
                let hit = ui.add(
                    GlassNavigationRail::new(&mut selected, labels, &[])
                        .id(id)
                        .expanded(&mut expanded)
                        .overlay(true),
                );
                if !ctx.will_discard() {
                    result = Some(ResizeSample {
                        panel: hit.rect,
                        second: ctx.read_response(id.with(1_usize)).unwrap().rect,
                        start: start.unwrap(),
                        width: width.unwrap(),
                        selected,
                    });
                }
            });
    });
    result.unwrap()
}

#[test]
fn ordinary_captions_and_window_start_retarget_without_restarting_the_width_clock() {
    let ctx = context();
    let short = ["Home", "Icon"];
    let long = ["Home and library", "Icon"];
    let sample =
        |time, width, labels: &[&str]| resize_frame(&ctx, time, (width, 1.), labels, vec![]);
    let initial = sample(0., 900., &short);
    let changed = sample(0.1, 900., &long);
    assert_eq!(changed.panel, initial.panel);
    assert_eq!(changed.second, initial.second);
    assert!(changed.width > initial.width);
    assert!(changed.start < initial.start);
    let half = sample(0.25, 900., &long);
    let width = egui::lerp(initial.width..=changed.width, easing(0.5));
    assert_eq!(half.panel.width(), width.round());
    assert_eq!(half.panel.left(), ((900. - width) * 0.5).round());
    let retargeted = sample(0.25, 1000., &long);
    assert_eq!(retargeted.panel, half.panel);
    assert_eq!(retargeted.start, changed.start + 50.);
    let full = sample(0.41, 1000., &long);
    assert_eq!(full.panel.width(), changed.width.round());
    assert!(full.panel.left() > half.panel.left() && full.panel.left() < full.start);
    let settled = sample(0.56, 1000., &long);
    assert_eq!(settled.panel.left(), settled.start.round());
    assert!(half.second.left() > initial.second.left());
    assert!(half.second.left() < settled.second.left());
}

#[test]
fn long_cjk_labels_animate_the_capped_width_in_dp_and_the_slots_in_pixels() {
    let ctx = context();
    let labels = ["这是一个需要省略显示的超长中文导航项目名称"; 4];
    let sample = |time, scale| resize_frame(&ctx, time, (1024., scale), &labels, vec![]);
    let initial = sample(0., 1.25);
    let changed = sample(0.1, 1.5);
    for (frame, scale) in [(&initial, 1.25), (&changed, 1.5)] {
        assert!((frame.width - (1024. / scale - 162.)).abs() < 0.51);
        assert_eq!(frame.start, 81.);
    }
    assert!((changed.panel.width() * 1.5 - (initial.width * 1.5).round()).abs() < 0.001);
    let px = |sample: &ResizeSample, scale: f32| (sample.second.width() * scale).round();
    assert_eq!(px(&initial, 1.25), px(&changed, 1.5));
    let half = sample(0.25, 1.5);
    let end = sample(0.41, 1.5);
    let width = egui::lerp(initial.width..=changed.width, easing(0.5));
    assert!((half.panel.width() * 1.5 - (width * 1.5).round()).abs() < 0.001);
    let slot = egui::lerp(px(&initial, 1.25)..=px(&end, 1.5), easing(0.5));
    assert_eq!(px(&half, 1.5), slot.round());
    assert!((end.panel.width() - end.width).abs() < 0.51);
    let interrupted = sample(0.5, 1.25);
    assert!((interrupted.panel.width() - end.width).abs() < 0.51);
    ctx.style_mut(|style| style.animation_time = 0.);
    let reduced = sample(0.52, 1.25);
    assert_eq!(reduced.panel, initial.panel);
    assert_eq!(reduced.second, initial.second);
}

#[test]
fn a_press_uses_the_animated_slot_and_stays_with_that_item_as_it_moves() {
    use egui::{Event, Modifiers, PointerButton};
    let ctx = context();
    let short = ["I", "Icon"];
    let long = ["A much longer first destination label", "Icon"];
    let sample =
        |time, labels: &[&str], events| resize_frame(&ctx, time, (960., 1.), labels, events);
    let initial = sample(0., &short, vec![]);
    let changed = sample(0.1, &long, vec![]);
    let pos = initial.second.center();
    assert!(changed.second.contains(pos));
    let press = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    let down = sample(0.11, &long, vec![Event::PointerMoved(pos), press(true)]);
    assert_eq!(down.selected, usize::MAX);
    let up = sample(0.41, &long, vec![press(false)]);
    assert!(!up.second.contains(pos));
    assert_eq!(up.selected, 1);
}

#[test]
fn native_icon_columns_round_placement_in_pixels_on_both_sides() {
    let row = Rect::from_min_size(pos2(20., 40.), vec2(200., ROW));
    let scale = 1.5;
    for rtl in [false, true] {
        let start = |r: Rect| {
            if rtl {
                row.right() - r.right()
            } else {
                r.left() - row.left()
            }
        };
        let primary = native_icon_bounds(row, 18., 1., true, rtl, scale);
        let secondary = native_icon_bounds(row, 18., 1., false, rtl, scale);
        for rect in [primary, secondary] {
            assert_eq!(start(rect), CONTENT_PADDING);
            assert!((rect.size() * scale - Vec2::splat(42.)).length() < 0.001);
        }
        // 63 px row, 42 px glyph. The two placements split 21 px differently.
        assert_eq!(((primary.top() - row.top()) * scale).round(), 10.);
        assert_eq!(((secondary.top() - row.top()) * scale).round(), 11.);
        let halfway = native_icon_bounds(row, 18., 0.5, true, rtl, scale);
        // The inner row starts at -45 px. -22.5 px rounds to -22 px.
        assert_eq!((start(halfway) * scale).round(), 18. - 22.);
    }
}

#[test]
fn icon_only_rows_keep_the_native_half_dp_divider_between_sections() {
    for rtl in [false, true] {
        let ctx = context();
        let mut panel = Rect::NOTHING;
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let layout = if rtl {
                            egui::Layout::right_to_left(egui::Align::Min)
                        } else {
                            egui::Layout::left_to_right(egui::Align::Min)
                        };
                        ui.with_layout(layout, |ui| {
                            let mut selected = usize::MAX;
                            panel = ui
                                .add(
                                    GlassNavigationRail::new(
                                        &mut selected,
                                        &["", "", ""],
                                        &[Symbol::HomeFill, Symbol::Book, Symbol::Settings],
                                    )
                                    .secondary_start(2)
                                    .show_toggle(false)
                                    .overlay(true),
                                )
                                .rect;
                        });
                    });
            },
        );
        assert!(!out.shapes.iter().any(|s| matches!(s.shape, Shape::Text(_))));
        let points = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Path(path) if path.stroke.width == 0.5 && path.points.len() == 2 => {
                    Some(&path.points)
                }
                _ => None,
            })
            .unwrap();
        // Canvas top is rounded first, then its 0.5 dp line is centered.
        let y = panel.top() + 164. + 0.25;
        assert_eq!(points[0], pos2(panel.left() + 24., y));
        assert_eq!(points[1], pos2(panel.right() - 24., y));
    }
}

#[test]
fn nested_toggle_boxes_round_the_hit_target_and_odd_icon_independently() {
    let ctx = context();
    ctx.style_mut(|style| style.animation_time = 0.);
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
fn primary_measurements_are_reused_until_the_run_or_font_environment_changes() {
    let ctx = context();
    let mut measurements = RailMeasurements::default();
    let mut measure = |label: &str, size, scale| {
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut changed = false;
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let style = TextStyle::new(size);
                changed |= measurements.measure(
                    ui,
                    &[label],
                    &style.font_id(ui),
                    style,
                    crate::typography::uses_platform_metrics(ui),
                );
            });
        });
        (changed, measurements.widths[0])
    };
    let (changed, first) = measure("MMMM", 16., 1.);
    assert!(changed && first > 0.);
    assert_eq!(measure("MMMM", 16., 1.), (false, first));
    assert!(measure("MMMM", 16., 1.25).0);
    assert!(measure("MMMM", 20., 1.25).1 > first);
    let (changed, narrow) = measure("iiii", 20., 1.25);
    assert!(changed && narrow < first);
    // Re-register the same family name with a different face and no style change.
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Monospace].clone();
    fonts.families.insert(FontWeight::Normal.family(), stack);
    ctx.set_fonts(fonts);
    let (changed, mono) = measure("iiii", 20., 1.25);
    assert!(changed && mono > narrow);
    assert_eq!(measure("iiii", 20., 1.25), (false, mono));
    set_platform_metrics(&ctx, false);
    assert!(measure("iiii", 20., 1.25).0);
}

#[test]
fn clipped_native_labels_reuse_layout_while_selection_changes_the_ink() {
    let ctx = context();
    let render = |mut selected| {
        let mut expected = None;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
        let out = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.style_mut().animation_time = 0.;
                        let palette = Palette::of(ui);
                        let row = Rect::from_min_size(
                            pos2(2. * MARGIN, MARGIN + row_top(1, 3)),
                            vec2(GlassNavigationRail::EXPANDED_WIDTH - 2. * MARGIN, ROW),
                        );
                        // Keep the entire viewport available for layout but clip painting to one row.
                        let clip = row.shrink2(vec2(0., 1.));
                        ui.shrink_clip_rect(clip);
                        expected = Some((
                            clip,
                            if selected == 1 {
                                palette.primary
                            } else {
                                palette.on_surface
                            },
                        ));
                        ui.add(
                            GlassNavigationRail::new(
                                &mut selected,
                                &["Home", "Library", "More"],
                                &[],
                            )
                            .show_toggle(false)
                            .dynamic_color(true)
                            .overlay(true),
                        );
                    });
            },
        );
        let (clip, color) = expected.unwrap();
        // The test font uses egui's fallback path. It must receive the
        // same clipped origin and tint as the desktop glyph atlas.
        let mut labels = out.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Text(t) => Some((s.clip_rect, t)),
            _ => None,
        });
        let (actual, text) = labels.next().unwrap();
        assert!(labels.next().is_none());
        assert_eq!(actual, clip);
        assert_eq!(text.galley.text(), "Library");
        assert_eq!(text.pos.x, clip.left() + LABEL_START);
        assert!(clip.contains(text.visual_bounding_rect().center()));
        assert_eq!(text.fallback_color, color);
        assert!(
            text.galley
                .job
                .sections
                .iter()
                .all(|s| s.format.color == Color32::PLACEHOLDER)
        );
        text.galley.clone()
    };
    let active = render(1);
    let resting = render(0);
    assert!(std::sync::Arc::ptr_eq(&active, &resting));
}

#[test]
fn scoped_body_style_sizes_both_the_caption_and_its_collapsed_slot() {
    use crate::typography::TextStyles;
    for ctx in [Context::default(), context()] {
        let measure = |size| {
            let mut width = None;
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 500.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let local = TextStyles {
                            body1: TextStyle::new(size),
                            ..TextStyles::of(ui)
                        };
                        local.scope(ui, |ui| {
                            ui.style_mut().animation_time = 0.;
                            let mut expanded = false;
                            let mut selected = 0;
                            let hit = ui.add(
                                GlassNavigationRail::new(&mut selected, &["Library"], &[])
                                    .expanded(&mut expanded)
                                    .show_toggle(false)
                                    .overlay(true),
                            );
                            width = Some(hit.rect.width());
                        });
                    });
                },
            );
            let text = out
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    Shape::Text(text) if text.galley.text() == "Library" => Some(text),
                    _ => None,
                })
                .unwrap();
            assert_eq!(text.galley.job.sections[0].format.font_id.size, size);
            width.unwrap()
        };
        assert!(measure(22.) > measure(14.));
    }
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
