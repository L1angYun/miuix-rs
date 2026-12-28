// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{Button, Preference, SmallTitle};
use egui::{CentralPanel, Context, Frame, FullOutput, Rect, Shape};

#[test]
fn intrinsic_width_uses_physical_advances_and_respects_the_constraint() {
    let ctx = context(true);
    let mut raw = egui::RawInput::default();
    raw.viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(1.75);
    let _ = ctx.run(raw, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let text = crate::Text::new("End2").font_size(14.);
            let measured = text.layout(ui, Vec2::INFINITY);
            let width = TextStyle::new(14.).single_line_width(ui, "End2").unwrap();
            assert_eq!(measured.size.x, width);
            assert_eq!(width * 1.75, (width * 1.75).ceil());
            let narrow = text.layout(ui, vec2(width * 0.8, 100.));
            assert!(narrow.size.x <= width * 0.8);
        });
    });
}

#[test]
fn a_trailing_space_can_hang_but_not_a_letter_or_nonbreaking_space() {
    let ctx = context(true);
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let style = TextStyle::new(16.);
            let text = "One a sample";
            let full = style.layout_galley(ui, text, Color32::WHITE, f32::INFINITY);
            let boundary = full.rows[0].glyphs[4].max_x();
            let layout = style.layout_galley(ui, text, Color32::WHITE, boundary);
            let row = |g: &Galley| g.rows[0].glyphs.iter().map(|x| x.chr).collect::<String>();
            assert_eq!(row(&layout), "One a ");
            assert_eq!(layout.text(), text);
            assert!(layout.size().x <= boundary);
            let short = style.layout_galley(ui, text, Color32::WHITE, boundary - 2.);
            assert_eq!(row(&short), "One ");
            let nbsp = style.layout_galley(ui, "One a\u{a0}sample", Color32::WHITE, boundary);
            assert_eq!(row(&nbsp), "One ");
        });
    });
}

fn context(platform: bool) -> Context {
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let regular = fonts.families[&FontFamily::Proportional].clone();
    for weight in [FontWeight::Normal, FontWeight::Medium, FontWeight::Bold] {
        fonts.families.insert(weight.family(), regular.clone());
    }
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, platform);
    ctx
}

fn label<'a>(out: &'a FullOutput, text: &str, size: f32, weight: FontWeight) -> &'a Galley {
    let galley = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == text => Some(t.galley.as_ref()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing label {text:?}"));
    assert_eq!(
        galley.job.sections[0].format.font_id,
        FontId::new(size, weight.family())
    );
    galley
}

#[test]
fn text_styles_measure_the_button_role_and_allow_explicit_overrides() {
    for platform in [false, true] {
        let ctx = context(platform);
        let global = TextStyles {
            main: TextStyle::new(12.),
            button: TextStyle::new(20.).line_height(2.),
            ..Default::default()
        };
        global.apply(&ctx);
        let mut wrapped = Rect::NOTHING;
        let out = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let local = TextStyles {
                    button: TextStyle::new(24.).bold().line_height(1.5),
                    ..TextStyles::of(ui)
                };
                let button = Button::new("Save changes").width(120.);
                local.scope(ui, |ui| {
                    wrapped = ui.add(button).rect;
                    let style = TextStyle::new(16.).medium().line_height(2.);
                    let explicit = ui.add_enabled(false, Button::new("Cancel").text_style(style));
                    assert_eq!(explicit.rect.height(), 58.);
                    assert!(!explicit.enabled());
                });
                assert_eq!(ui.add(Button::new("Apply")).rect.height(), 66.);
            });
        });
        let save = label(&out, "Save changes", 24., FontWeight::Bold);
        assert!(save.rows.len() > 1 && !save.elided);
        assert_eq!(wrapped.height(), save.rows.len() as f32 * 36. + 26.);
        label(&out, "Cancel", 16., FontWeight::Medium);
        label(&out, "Apply", 20., FontWeight::Normal);
    }
}

#[test]
fn text_styles_remeasure_group_labels_without_changing_adjacent_rows() {
    const TITLE: &str = "Choose a default timeout";
    const SUMMARY: &str = "First\nSecond";
    for platform in [false, true] {
        let ctx = context(platform);
        let custom = TextStyles {
            main: TextStyle::new(30.).bold().line_height(1.5),
            headline1: TextStyle::new(24.).line_height(3.),
            body2: TextStyle::new(18.).medium(),
            subtitle: TextStyle::new(22.).medium().line_height(2.),
            ..Default::default()
        };
        let mut row = Rect::NOTHING;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(232., 800.))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                assert_eq!(ui.available_width(), 232.);
                ui.spacing_mut().item_spacing.y = 0.;
                let before = Preference::new("Before").show(ui, |_| ()).response.rect;
                custom.scope(ui, |ui| {
                    assert_eq!(ui.add(SmallTitle::new("Display")).rect.height(), 60.);
                    let pref = Preference::new(TITLE).summary(SUMMARY).show(ui, |ui| {
                        assert_eq!(TextStyles::of(ui), custom);
                        ui.allocate_exact_size(vec2(20., 18.), egui::Sense::hover())
                            .0
                    });
                    row = pref.response.rect;
                });
                let after = Preference::new("After").show(ui, |_| ()).response.rect;
                assert_eq!(after.height(), before.height());
                assert_eq!(after.top(), row.bottom());
            });
        });
        label(&out, "Display", 22., FontWeight::Medium);
        let heading = label(&out, TITLE, 24., FontWeight::Medium);
        let summary = label(&out, SUMMARY, 18., FontWeight::Bold);
        assert!(heading.rows.len() > 1);
        assert_eq!(summary.rows.len(), 2);
        assert_eq!(
            row.height(),
            32. + heading.rows.len() as f32 * 36. + 2. * 27.
        );
        label(&out, "After", 17., FontWeight::Medium);
    }
}

#[test]
fn text_styles_scale_compact_lines_when_only_role_sizes_change() {
    let ctx = context(false);
    let large = TextStyles {
        headline1: TextStyle::new(34.),
        body2: TextStyle::new(21.),
        ..Default::default()
    };
    let row = |ui: &mut Ui| {
        Preference::new("Title")
            .summary("First\nSecond")
            .show(ui, |_| ())
            .response
            .rect
            .height()
    };
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            assert_eq!(large.scope(ui, row).inner, 32. + 48. + 2. * 30.);
            assert_eq!(row(ui), 32. + 24. + 2. * 20.);
        });
    });
}
