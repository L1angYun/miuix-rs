// SPDX-License-Identifier: GPL-3.0-only
// Physical paint bounds shared by Button and TabRow.
use super::*;
use crate::typography::{FontWeight, set_platform_metrics};
use egui::{CentralPanel, Context, Frame, FullOutput, Pos2, RawInput, ViewportId};

const SCALE: f32 = 1.75;

fn desktop() -> Context {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts.families.insert(FontWeight::Normal.family(), stack);
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, true);
    ctx
}

fn draw(ctx: &Context, time: f64, mut show: impl FnMut(&mut Ui)) -> FullOutput {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 400.))),
        time: Some(time),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(SCALE);
    ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            assert!(uses_platform_metrics(ui));
            ui.add_space(0.25);
            show(ui);
        });
    })
}

fn fill(output: &FullOutput, color: Color32) -> Rect {
    output
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            Shape::Path(path) if path.fill == color => Some(Rect::from_points(&path.points)),
            _ => None,
        })
        .expect("missing surface")
}

#[test]
fn desktop_button_fills_snap_independently_of_enabled_state_and_hit_box() {
    let mut hits = [Rect::NOTHING; 2];
    let out = draw(&desktop(), 0., |ui| {
        for (hit, enabled) in hits.iter_mut().zip([true, false]) {
            let button = Button::new("OK").primary().width(111.25);
            let response = ui.add_enabled(enabled, button);
            assert_eq!(response.enabled(), enabled);
            *hit = response.rect;
        }
    });
    let palette = Palette::LIGHT;
    for (hit, ink) in hits
        .into_iter()
        .zip([palette.primary, palette.disabled_primary])
    {
        let expected = hit.round_to_pixels(SCALE);
        assert_ne!(hit, expected);
        assert_eq!(fill(&out, ink), expected);
    }
}

#[test]
fn plain_tab_outline_keeps_its_half_dp_inset_after_alignment() {
    let mut hit = Rect::NOTHING;
    let out = draw(&desktop(), 0., |ui| {
        let mut selected = 0;
        hit = ui
            .add(
                TabRow::new(&mut selected, &["First", "Second"])
                    .width(304.)
                    .plain(),
            )
            .rect;
    });
    let stroke = out
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            Shape::Path(path) if path.stroke.width == 1. => Some(Rect::from_points(&path.points)),
            _ => None,
        })
        .expect("missing 1dp border");
    let expected = hit.round_to_pixels(SCALE).shrink(0.5);
    assert!((stroke.top() - expected.top()).abs() < 1e-4);
    assert!((stroke.bottom() - expected.bottom()).abs() < 1e-4);
    assert!((stroke.right() - expected.right()).abs() < 1e-4);
}

#[test]
fn contour_indicator_keeps_fractional_travel_between_aligned_tabs() {
    let ctx = desktop();
    let frame = |time, mut selected| {
        let mut ink = Color32::TRANSPARENT;
        let out = draw(&ctx, time, |ui| {
            ink = Colors::of(ui).surface_container;
            ui.add(TabRow::new(&mut selected, &["First", "Second"]).width(300.));
        });
        fill(&out, ink).left() * SCALE
    };
    let start = frame(0., 0);
    frame(1., 1);
    let quarter = frame(1.05, 1);
    let end = frame(1.3, 1);
    assert!((quarter - quarter.round()).abs() > 0.1);
    assert!((quarter - egui::lerp(start..=end, 0.25)).abs() < 1e-3);
}

#[test]
fn compact_and_subpixel_surfaces_keep_their_geometry() {
    let row = Rect::from_min_size(egui::pos2(0.25, 1.), vec2(130., 46.5));
    assert_eq!(surface_bounds(row, SCALE, false), row);
    let tiny = Rect::from_min_size(Pos2::ZERO, vec2(0.125, 42.));
    assert_eq!(surface_bounds(tiny, SCALE, true), tiny);
}
