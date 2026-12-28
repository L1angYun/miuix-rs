// SPDX-License-Identifier: GPL-3.0-only
// Geometry from BasicComponent in Component.kt, measured through Preference::show.

use super::{Align, Layout, Preference, Rect, TextStyle, Ui, vec2};
use crate::typography::{FontWeight, set_platform_metrics, uses_platform_metrics};
use egui::{
    CentralPanel, Context, Frame, FullOutput, Margin, Pos2, RawInput, Sense, Shape, ViewportId,
};

fn context() -> Context {
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Proportional].clone();
    for weight in [FontWeight::Normal, FontWeight::Medium] {
        fonts.families.insert(weight.family(), stack.clone());
    }
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, true);
    ctx
}

fn frame<T>(
    ctx: &Context,
    width_px: f32,
    scale: f32,
    rtl: bool,
    mut show: impl FnMut(&mut Ui) -> T,
) -> (T, FullOutput) {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            vec2(width_px / scale, 900.),
        )),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    let mut last = None;
    let output = ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            assert!(uses_platform_metrics(ui));
            assert_eq!(ui.pixels_per_point(), scale);
            ui.spacing_mut().item_spacing.y = 0.;
            ui.with_layout(
                Layout::top_down(if rtl { Align::Max } else { Align::Min }),
                |ui| {
                    last = Some(show(ui));
                },
            );
        });
    });
    (last.unwrap(), output)
}

fn stable(out: &FullOutput) {
    assert_eq!(out.platform_output.num_completed_passes, 1);
    assert!(out.platform_output.request_discard_reasons.is_empty());
}

fn action(ui: &mut Ui, width: f32, height: f32) -> Rect {
    let scale = ui.pixels_per_point();
    let snap = |dp: f32| (dp * scale).round() / scale;
    ui.allocate_exact_size(vec2(snap(width), snap(height)), Sense::click())
        .0
}

fn text<'a>(out: &'a FullOutput, value: &str) -> (Rect, &'a egui::Galley) {
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == value => Some((s.clip_rect, t.galley.as_ref())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing label {value:?}"))
}

#[test]
fn custom_center_uses_the_remaining_width_and_tracks_the_tallest_slot() {
    for rtl in [false, true] {
        let ctx = context();
        let draw = |height| {
            frame(&ctx, 400., 1., rtl, |ui| {
                let mut leading = Rect::NOTHING;
                let mut center = Rect::NOTHING;
                let mut footer = Rect::NOTHING;
                let row = Preference::new("Accessible")
                    .summary("Replaced")
                    .start_action(|ui| leading = action(ui, 28., height))
                    .content(|ui| {
                        let w = ui.available_width();
                        let a = action(ui, w, 14.);
                        let b = action(ui, w, 20.);
                        assert_eq!(a.bottom(), b.top());
                        center = a.union(b);
                    })
                    .bottom_action(|ui| footer = action(ui, 10., 10.))
                    .show(ui, |ui| action(ui, 54., 12.));
                (row.response.rect, leading, center, row.inner, footer)
            })
        };
        for height in [60., 18.] {
            draw(height);
            let ((row, leading, center, trailing, footer), out) = draw(height);
            stable(&out);
            assert!(!out.shapes.iter().any(|s| matches!(s.shape, Shape::Text(_))));
            assert_eq!(center.height(), 34.);
            assert_eq!(center.center().y, leading.center().y);
            assert_eq!(center.center().y, trailing.center().y);
            let (left, right) = if rtl {
                (trailing, leading)
            } else {
                (leading, trailing)
            };
            assert_eq!(center.left() - left.right(), 8.);
            assert_eq!(right.left() - center.right(), 8.);
            assert_eq!(footer.top(), row.top() + 16. + height.max(34.) + 8.);
        }
    }
}

#[test]
fn identical_sibling_titles_keep_independent_slots_and_settle_after_a_resize() {
    let ctx = context();
    for scale in [1., 1.25, 1.75, 2.] {
        let px = |dp: f32| (dp * scale).round() as i32;
        // One changing action, surrounded by shorter and taller siblings.
        for middle in [39., 79., 15., 39.] {
            let heights = [11., middle, 57.];
            for pass in 0..3 {
                let ((line, rows), out) = frame(&ctx, 711., scale, false, |ui| {
                    let line = TextStyle::new(17.).medium().line_height_for(ui);
                    let rows = heights.map(|height| {
                        let mut start = Rect::NOTHING;
                        let response = Preference::new("Same")
                            .start_action(|ui| start = action(ui, 17., 13.))
                            .show(ui, |ui| action(ui, 25., height));
                        (response.response.rect, start, response.inner)
                    });
                    (line, rows)
                });
                if pass > 0 {
                    stable(&out);
                }
                let mut top = 0;
                for ((row, leading, trailing), height) in rows.into_iter().zip(heights) {
                    let header = px(line).max(px(height)).max(px(13.));
                    let intrinsic = 2 * px(16.) + header;
                    let outer = intrinsic.max(px(56.));
                    // Arrangement.Center rounds the group's inset. The inner
                    // Layout divides integer spare space by two for each slot.
                    let y = top + px(16.) + (outer - intrinsic + 1) / 2;
                    assert_eq!(px(row.top()), top);
                    assert_eq!(px(row.height()), outer);
                    assert_eq!(px(leading.top()), y + (header - px(13.)) / 2);
                    assert_eq!(px(trailing.top()), y + (header - px(height)) / 2);
                    assert_eq!(px(trailing.height()), px(height));
                    top += outer;
                }
            }
        }
    }
}

#[test]
fn soft_wrap_and_hard_summary_breaks_are_remeasured_after_width_changes() {
    const TITLE: &str = "Display timeout while charging";
    const SUMMARY: &str = "First line\nSecond line";
    let ctx = context();
    for scale in [1.25, 1.75, 2.] {
        let px = |dp: f32| (dp * scale).round() as i32;
        for width in [480., 206., 480.] {
            for pass in 0..2 {
                let ((title, summary, row, end), out) =
                    frame(&ctx, px(width) as f32, scale, false, |ui| {
                        let row = Preference::new(TITLE)
                            .summary(SUMMARY)
                            .show(ui, |ui| action(ui, 29., 23.));
                        (
                            TextStyle::new(17.).medium().line_height_for(ui),
                            TextStyle::new(14.).line_height_for(ui),
                            row.response.rect,
                            row.inner,
                        )
                    });
                if pass > 0 {
                    stable(&out);
                }
                let (clip, heading) = text(&out, TITLE);
                let (summary_clip, detail) = text(&out, SUMMARY);
                assert_eq!(clip, summary_clip);
                assert!(!heading.elided && !detail.elided);
                assert_eq!(heading.rows.len() > 1, width < 300.);
                assert_eq!(detail.rows.len(), 2);
                let header = px(title) * heading.rows.len() as i32 + 2 * px(summary);
                assert_eq!(px(clip.height()), header);
                assert_eq!(px(row.height()), header + 2 * px(16.));
                assert_eq!(px(end.top() - row.top()), px(16.) + (header - px(23.)) / 2);
                assert_eq!(px(end.left() - clip.right()), px(8.));
            }
        }
    }
}

#[test]
fn relative_placement_mirrors_slots_and_bounds_the_end_after_measuring_start() {
    let ctx = context();
    for scale in [1.25, 1.5, 1.75, 2.] {
        let px = |dp: f32| (dp * scale).round() as i32;
        for rtl in [false, true] {
            let ((start, end), out) = frame(&ctx, 713., scale, rtl, |ui| {
                let mut start = Rect::NOTHING;
                let response = Preference::new("Label")
                    .start_action(|ui| start = action(ui, 27., 41.))
                    .show(ui, |ui| action(ui, ui.available_width(), 26.));
                (start, response.inner)
            });
            let (center, title) = text(&out, "Label");
            let (left, right, align) = if rtl {
                (end, start, Align::Max)
            } else {
                (start, end, Align::Min)
            };
            assert_eq!(title.job.halign, align);
            assert_eq!(px(left.left()), px(16.));
            assert_eq!(px(right.right()), 713 - px(16.));
            assert_eq!(px(center.left() - left.right()), px(8.));
            assert_eq!(px(right.left() - center.right()), px(8.));
            let room = 713 - 2 * px(16.) - px(27.) - 2 * px(8.);
            assert_eq!(px(end.width()), room * 6 / 10);
            assert_eq!(px(end.top() - start.top()), (px(41.) - px(26.)) / 2);
        }
    }
}

#[test]
fn bottom_action_follows_the_tallest_slot_and_centers_with_the_whole_column() {
    let ctx = context();
    for scale in [1., 1.25, 1.75, 2.] {
        let px = |dp: f32| (dp * scale).round() as i32;
        for (margin, end_height, bottom_height) in [
            (16, 47., 29.),
            (2, 13., 7.),
            // With no side actions, changing just the bottom slot must
            // still recenter both children and settle in the same frame.
            (2, 0., 13.),
            (2, 0., 41.),
            (2, 0., 7.),
        ] {
            for pass in 0..2 {
                let ((row, end, bottom, title), out) = frame(&ctx, 717., scale, false, |ui| {
                    let mut bottom = Rect::NOTHING;
                    let result = Preference::new("Bottom")
                        .inside_margin(Margin::same(margin))
                        .bottom_action(|ui| {
                            bottom = action(ui, ui.available_width(), bottom_height)
                        })
                        .show(ui, |ui| {
                            (end_height > 0.).then(|| action(ui, 37., end_height))
                        });
                    (
                        result.response.rect,
                        result.inner,
                        bottom,
                        TextStyle::new(17.).medium().line_height_for(ui),
                    )
                });
                if pass > 0 {
                    stable(&out);
                }
                let pad = px(margin as f32);
                let header = px(title).max(px(end_height));
                let content = 2 * pad + header + px(8.) + px(bottom_height);
                let outer = content.max(px(56.));
                let top = pad + (outer - content + 1) / 2;
                assert_eq!(px(row.height()), outer);
                assert_eq!(px(bottom.left()), pad);
                assert_eq!(px(bottom.right()), 717 - pad);
                assert_eq!(px(bottom.top() - row.top()), top + header + px(8.));
                let (clip, _) = text(&out, "Bottom");
                assert_eq!(px(clip.top() - row.top()), top);
                assert_eq!(px(bottom.top() - clip.bottom()), px(8.));
                if let Some(end) = end {
                    assert_eq!(
                        px(end.top() - row.top()),
                        top + (header - px(end_height)) / 2
                    );
                }
            }
        }
    }
}
