// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Visual checks for TextFieldPreference.kt.

use super::*;
use crate::typography::FontWeight;
use egui::{
    CentralPanel, Color32, Context, FontDefinitions, FontFamily, Frame, Id, Margin, Pos2, RawInput,
    Rect, Shape, UiBuilder, epaint::Primitive, vec2,
};

struct Label {
    anchor: Pos2,
    bounds: Rect,
    lines: usize,
    glyphs: String,
    color: Color32,
}

struct Painted {
    row: Rect,
    title: Label,
    field: Option<Label>,
    cursor: bool,
}

fn palette() -> TextFieldPreferenceColors {
    let mut colors = TextFieldPreferenceColors::from_scheme(crate::Colors::fixed(false));
    colors.text_color = Color32::from_rgb(101, 20, 30);
    colors.disabled_text_color = Color32::from_rgb(102, 40, 50);
    colors.placeholder_color = Color32::from_rgb(103, 60, 70);
    colors.disabled_placeholder_color = Color32::from_rgb(104, 80, 90);
    colors.cursor_color = Color32::from_rgb(105, 100, 110);
    colors
}

fn render(
    width: f32,
    scale: f32,
    rtl: bool,
    title: &str,
    value: &str,
    enabled: bool,
    custom: bool,
) -> Painted {
    let ctx = Context::default();
    // Keep both family names observable using egui's bundled fonts on every OS.
    let mut fonts = FontDefinitions::default();
    let stack = fonts.families[&FontFamily::Proportional].clone();
    for weight in [FontWeight::Normal, FontWeight::Medium] {
        fonts.families.insert(weight.family(), stack.clone());
    }
    ctx.set_fonts(fonts);
    crate::typography::set_platform_metrics(&ctx, true);
    let scheme = crate::Colors::fixed(false);
    scheme.apply(&ctx);
    ctx.style_mut(|s| s.visuals.text_cursor.blink = false);
    let id = Id::new("preference-paint");
    let mut model = value.to_owned();
    let mut row = Rect::NOTHING;
    let mut frame = || {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 720.))),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        ctx.run(input, |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |parent| {
                    let mut ui = parent.new_child(
                        UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl)),
                    );
                    let mut widget = TextFieldPreference::new(title, &mut model)
                        .id(id)
                        .inside_margin(Margin::symmetric(11, 7))
                        .keyboard_type(PreferenceKeyboardType::Number)
                        .placeholder("Enter a phone number")
                        .enabled(enabled);
                    if custom {
                        widget = widget.colors(palette());
                    }
                    row = ui.add(widget).rect;
                });
        })
    };
    let _ = frame();
    if enabled {
        ctx.memory_mut(|m| m.request_focus(id));
    }
    let output = frame();
    assert_eq!(output.pixels_per_point, scale);
    let mut heading = None;
    let mut field = None;
    let mut cursor = false;
    let cursor_color = if custom {
        palette().cursor_color
    } else {
        scheme.primary
    };
    for shape in output.shapes {
        let meshes = ctx.tessellate(vec![shape.clone()], scale);
        let mut ink = meshes
            .iter()
            .filter_map(|primitive| match &primitive.primitive {
                Primitive::Mesh(mesh) => Some(mesh.vertices.iter()),
                Primitive::Callback(_) => None,
            })
            .flatten()
            .map(|vertex| vertex.color);
        let Shape::Text(text) = &shape.shape else {
            cursor |= ink.any(|color| color == cursor_color);
            continue;
        };
        // An empty single-line editor still has a row for its caret.
        if text.galley.text().is_empty()
            || text.galley.is_empty()
            || !shape
                .clip_rect
                .intersect(text.visual_bounding_rect())
                .is_positive()
        {
            continue;
        }
        let rows = &text.galley.rows;
        let bounds = rows
            .iter()
            .fold(Rect::NOTHING, |r, line| r | line.rect())
            .translate(text.pos.to_vec2());
        if text.galley.text() == title && rows.len() > 1 {
            let edge = |rect: Rect| if rtl { rect.right() } else { rect.left() };
            for line in rows.iter().filter(|r| !r.glyphs.is_empty()) {
                let placed = line.rect().translate(text.pos.to_vec2());
                let inset = (edge(placed) - edge(row)).abs() * scale;
                assert!(
                    (inset - (11. * scale).round()).abs() <= 1.01,
                    "{placed:?} in {row:?}"
                );
            }
        }
        let font = &text.galley.job.sections[0].format.font_id;
        assert_eq!(font.family, FontWeight::Medium.family());
        assert_eq!(
            font.size,
            crate::typography::TextStyles::default().headline1.font_size
        );
        let painted = Label {
            anchor: text.pos,
            bounds,
            lines: rows.len(),
            glyphs: rows
                .iter()
                .flat_map(|line| line.glyphs.iter().map(|g| g.chr))
                .collect(),
            color: ink.find(|color| color.a() > 0).expect("no painted glyphs"),
        };
        let slot = if text.galley.text() == title {
            &mut heading
        } else {
            &mut field
        };
        assert!(slot.replace(painted).is_none(), "duplicate text layer");
    }
    Painted {
        row,
        title: heading.expect("missing preference title"),
        field,
        cursor,
    }
}

#[test]
fn clipped_hints_leave_the_galley_cache_untouched() {
    let ctx = crate::typography::test_metrics_context(true);
    let mut value = String::new();
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let mut hidden = ui.new_child(UiBuilder::new());
            hidden.shrink_clip_rect(Rect::from_min_size(Pos2::new(0., 400.), vec2(300., 80.)));
            let count = || ctx.fonts(|fonts| fonts.num_galleys_in_cache());
            hidden.add(TextFieldPreference::new("Router", &mut value));
            let before = count();
            let hint = "192.168.1.1";
            hidden.add(TextFieldPreference::new("Router", &mut value).placeholder(hint));
            assert_eq!(count(), before);
            ui.add(TextFieldPreference::new("Router", &mut value).placeholder(hint));
            assert!(count() > before);
        });
    });
}

#[test]
fn explicit_line_break_ends_even_a_short_hint() {
    let ctx = crate::typography::test_metrics_context(true);
    for hint in ["24\n999", "24\r\n999"] {
        let mut value = String::new();
        let out = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.add(TextFieldPreference::new("Prefix", &mut value).placeholder(hint));
            });
        });
        let glyphs: String = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text().starts_with("24") => Some(t),
                _ => None,
            })
            .flat_map(|text| &text.galley.rows)
            .flat_map(|row| row.glyphs.iter().map(|g| g.chr))
            .collect();
        assert!(
            glyphs.starts_with("24") && !glyphs.contains(['\r', '\n', '9']),
            "{glyphs:?}"
        );
        assert!(value.is_empty());
    }
}

#[test]
fn numeric_input_and_its_hint_follow_the_row_direction_at_each_density() {
    for scale in [1., 1.75, 2.] {
        for rtl in [false, true] {
            for value in ["", "123"] {
                let painted = render(340., scale, rtl, "Mobile", value, true, false);
                let field = painted.field.unwrap();
                assert_eq!(
                    field.glyphs,
                    if value.is_empty() {
                        "Enter a phone number"
                    } else {
                        value
                    }
                );
                let (left, right) = if rtl {
                    (field.bounds, painted.title.bounds)
                } else {
                    (painted.title.bounds, field.bounds)
                };
                let margin = (11. * scale).round();
                if value.is_empty() {
                    // The rasterizer must receive the actual end coordinate,
                    // not a pre-rounded start derived from integer glyphs.
                    let edge = if rtl {
                        painted.row.left()
                    } else {
                        painted.row.right()
                    };
                    assert!(((field.anchor.x - edge).abs() * scale - margin).abs() <= 1.);
                }
                assert!(((left.left() - painted.row.left()) * scale - margin).abs() <= 1.);
                assert!(((painted.row.right() - right.right()) * scale - margin).abs() <= 1.);
                assert!((right.left() - left.right()) * scale >= (13. * scale).round() - 1.);
                assert!((painted.row.width() - 340.).abs() * scale <= 1.);
                assert!((painted.row.height() - 56.).abs() * scale <= 1.);
            }
        }
    }
}

#[test]
fn multiline_height_survives_fractional_point_rounding() {
    for scale in [1.25, 1.5, 1.75] {
        let painted = render(
            340.,
            scale,
            false,
            "One\nTwo\nThree\nFour",
            "24",
            true,
            false,
        );
        assert_eq!(painted.title.lines, 4);
        let lines = (painted.title.bounds.height() * scale).round();
        let padding = 2. * (7. * scale).round();
        assert_eq!((painted.row.height() * scale).round(), lines + padding);
    }
}

#[test]
fn wrapping_title_owns_at_most_half_the_row_and_the_hint_ellipsizes() {
    for rtl in [false, true] {
        let painted = render(
            176.,
            1.75,
            rtl,
            "Primary mobile phone number",
            "",
            true,
            false,
        );
        let title = painted.title;
        let field = painted.field.unwrap();
        assert!(title.lines > 1 && painted.row.height() > 56.);
        assert!(title.bounds.width() <= painted.row.width() * 0.5 + 1.);
        assert!(painted.row.height() >= title.bounds.height() + 13.);
        assert_eq!(field.lines, 1);
        assert!(field.glyphs.ends_with('…'), "{}", field.glyphs);
        assert!((title.bounds.center().y - field.bounds.center().y).abs() <= 1.5);
        let gap = if rtl {
            title.bounds.left() - field.bounds.right()
        } else {
            field.bounds.left() - title.bounds.right()
        };
        assert!(gap >= 12.);
        let narrow = render(32., 1.75, rtl, "ID", "", true, false);
        assert!(narrow.row.is_finite() && narrow.row.width() <= 33.);
        assert!(narrow.field.is_none());
    }
}

#[test]
fn a_narrow_numeric_editor_keeps_the_digit_at_the_visible_end() {
    for scale in [1., 1.75, 2.] {
        let roomy = render(300., scale, false, "ID", "7", true, false);
        let padding = (11. * scale).round();
        let title = (roomy.title.bounds.width() * scale).ceil();
        let digit = (roomy.field.unwrap().bounds.width() * scale).ceil();
        let slot = digit + 2.;
        assert!(slot < 24. * scale);
        let width = (padding * 2. + title + (13. * scale).round() + slot) / scale;
        for rtl in [false, true] {
            let narrow = render(width, scale, rtl, "ID", "7", true, false);
            let label = narrow.field.expect("digit clipped out of the editor");
            let inset = if rtl {
                label.bounds.left() - narrow.row.left()
            } else {
                narrow.row.right() - label.bounds.right()
            };
            assert!((inset * scale - padding).abs() <= 1.);
        }
    }
}

#[test]
fn title_width_cap_includes_the_horizontal_padding() {
    // Derive a boundary from actual metrics. Half the outer width has
    // space for this label, while half the padded content does not.
    let title = "Account name";
    let usual = render(400., 1.75, false, title, "7", true, false);
    let width = 2. * (usual.title.bounds.width() + 3.).ceil();
    let fits = render(width, 1.75, false, title, "7", true, false);
    assert_eq!(fits.title.lines, 1);
    assert!(fits.field.is_some());
    let wraps = render(width - 16., 1.75, false, title, "7", true, false);
    assert!(wraps.title.lines > 1);
}

#[test]
fn entering_the_hint_keeps_each_glyph_on_its_baseline() {
    for scale in [1., 1.75] {
        let ctx = crate::typography::test_metrics_context(true);
        let mut styles = TextStyles::default();
        let draw = |hint: &str, mut model: String| {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 180.))),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.add(
                        TextFieldPreference::new("Prefix", &mut model)
                            .keyboard_type(PreferenceKeyboardType::Number)
                            .placeholder(hint),
                    );
                });
            });
            let text = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == hint => Some(t),
                    _ => None,
                })
                .unwrap();
            let row = &text.galley.rows[0];
            let y = text.pos.y + row.pos.y;
            let glyph = row.glyphs.last().unwrap();
            (y + glyph.pos.y, y + row.visuals.mesh_bounds.top())
        };
        for height in [1., 1.8] {
            styles.headline1 = styles.headline1.line_height(height);
            styles.apply(&ctx);
            for value in ["24", "⌘24"] {
                let hint = draw(value, String::new());
                let typed = draw(value, value.to_owned());
                assert!((hint.0 - typed.0).abs() * scale < 0.1);
                assert!((hint.1 - typed.1).abs() * scale < 0.1);
            }
        }
    }
}

#[test]
fn disabled_and_custom_colors_reach_the_painted_glyphs_and_caret() {
    let scheme = crate::Colors::fixed(false);
    let defaults = TextFieldPreferenceColors::from_scheme(scheme);
    assert_eq!(defaults.text_color, scheme.on_background);
    assert_eq!(
        defaults.disabled_text_color,
        scheme.disabled_on_secondary_variant
    );
    assert_eq!(
        defaults.disabled_placeholder_color,
        scheme.disabled_on_secondary_variant
    );
    assert_eq!(
        defaults.placeholder_color,
        scheme.on_background.gamma_multiply(0.5)
    );
    assert_eq!(defaults.cursor_color, scheme.primary);
    for custom in [false, true] {
        let colors = if custom {
            palette()
        } else {
            TextFieldPreferenceColors::from_scheme(scheme)
        };
        for enabled in [false, true] {
            for value in ["", "123"] {
                let painted = render(340., 1.75, false, "Mobile", value, enabled, custom);
                let expected = match (enabled, value.is_empty()) {
                    (true, false) => colors.text_color,
                    (true, true) => colors.placeholder_color,
                    (false, false) => colors.disabled_text_color,
                    (false, true) => colors.disabled_placeholder_color,
                };
                assert_eq!(painted.field.unwrap().color, expected);
                assert_eq!(
                    painted.title.color,
                    if enabled {
                        scheme.on_background
                    } else {
                        scheme.disabled_on_secondary_variant
                    }
                );
                assert_eq!(painted.cursor, enabled);
            }
        }
    }
}
