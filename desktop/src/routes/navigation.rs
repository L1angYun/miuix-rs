// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavigateTestPage.kt, Component.kt, ArrowPreference.kt and MiuixIndication.kt (Apache-2.0).

use egui::{
    Align, CursorIcon, Frame, Margin, Rect, Response, Sense, Ui, Vec2, WidgetInfo, WidgetType,
    pos2, vec2,
};
use miuix::{
    Card, Colors, SmallTitle, Symbol, Text, TextLayoutResult,
    geometry::fill_squircle,
    nav::{NavSourceShape, NavTransitionSource},
    typography::{FontWeight, TextStyles, paint_galley, uses_platform_metrics},
};

pub(super) fn section<R>(ui: &mut Ui, title: &str, rows: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add(SmallTitle::new(title));
    let out = Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| Card::new().show(ui, rows).inner);
    ui.add_space(12.);
    out.inner
}

type ContinuousAction = (usize, Option<NavTransitionSource>);

/// Only the single push has a matching navTransitionSource in NavigateTestPage.
/// Keep laying out all siblings on the click frame so card bounds stay fixed.
pub(super) fn continuous(ui: &mut Ui, expand_rows: bool) -> Option<ContinuousAction> {
    section(ui, "Continuous depth", |ui| {
        let mut action = None;
        for (steps, title, summary) in [
            (
                1,
                "Push another Navigation page",
                "Single push (animatedTop N -> N+1)",
            ),
            (
                3,
                "Push three pages at once",
                "Continuous multi-push (N -> N+3, one shared spring)",
            ),
            (
                0,
                "Pop all Navigation pages",
                "Continuous multi-pop back to the entry",
            ),
        ] {
            let draw = |ui: &mut Ui| row(ui, title, summary, false, Some(&[]));
            let (response, source) = if expand_rows && steps == 1 {
                let color = Colors::of(ui).surface_container;
                let (hit, source) = NavTransitionSource::capture(
                    ui,
                    NavSourceShape::Corners([16., 16., 0., 0.]),
                    color,
                    draw,
                );
                (hit, Some(source))
            } else {
                (draw(ui), None)
            };
            if response.clicked() {
                action = Some((steps, source));
            }
        }
        action
    })
}

pub(super) fn details(ui: &mut Ui) {
    section(ui, "Gesture back", |ui| {
        row(
            ui,
            "Swipe to go back",
            concat!(
                "Turn on \"Enable Swipe Back\" in Settings, then swipe a pushed page to ",
                "pop it. Stack several pages with continuous push above and drag back through ",
                "them; the gesture drives the same animatedTop spring."
            ),
            false,
            None,
        );
    });
    section(ui, "Layout test", |ui| {
        const TITLE: &str = "Long Long Long Long Long Title";
        const SUMMARY: &str = "Long Long Long Long Long Summary";
        const PAIR: &[&str] = &["End1", "End2"];
        const LONG: &[&str] = &["Long Long Long Long Long End"];
        // These seven examples intentionally keep the same order and repeated
        // last case as NavigateTestPage. They demonstrate layout only.
        for (title, summary, start, end) in [
            (TITLE, "Summary", true, PAIR),
            ("Title", SUMMARY, true, PAIR),
            ("Title", "Summary", true, LONG),
            (TITLE, "Summary", true, LONG),
            ("Title", SUMMARY, false, LONG),
            (TITLE, "Summary", false, LONG),
            ("Title", SUMMARY, false, LONG),
        ] {
            row(ui, title, summary, start, Some(end));
        }
    });
}

fn paint(ui: &Ui, layout: TextLayoutResult, x: f32, top: f32) {
    let rect = Rect::from_min_size(pos2(x, top), layout.size);
    if rect.is_positive() && ui.is_rect_visible(rect) {
        paint_galley(
            &ui.painter_at(rect),
            rect.min + layout.offset,
            layout.galley,
            ui.visuals().text_color(),
        );
    }
}

// ArrowPreference places an unbounded Image in the action slot, then
// ContentScale.Fit aligns the painter inside the Image. Both alignments
// round independently, including negative slack from the overhang.
fn arrow_image(slot: Rect, density: f32) -> Rect {
    let frame = (vec2(12., 32.) * density).round();
    let ratio = Symbol::Next.width_ratio();
    let height = frame.y.min(frame.x / ratio);
    let size = vec2(height * ratio, height).round();
    let half = |slack: Vec2| ((slack + Vec2::splat(1.)) * 0.5).floor();
    let offset = half((slot.size() * density).round() - frame) + half(frame - size);
    Rect::from_min_size(slot.min + offset / density, size / density)
}

// MiuixTheme supplies onBackground as the indication color. The background's
// luminance, including any custom palette, determines the state opacities.
fn indication(colors: &Colors, hover: bool, focus: bool, press: bool) -> egui::Color32 {
    let [r, g, b, _] = egui::Rgba::from(colors.background).to_rgba_unmultiplied();
    let dark = 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5;
    let mut alpha = 0.;
    if hover {
        alpha += if dark { 0.06 } else { 0.08 };
    }
    if focus {
        alpha += if dark { 0.12 } else { 0.08 };
    }
    if press {
        alpha += if dark { 36. / 255. } else { 20. / 255. };
    }
    colors.on_background.gamma_multiply(alpha)
}

// The layout examples exercise BasicComponent's intrinsic start, capped
// trailing actions and multiline center.
pub(super) fn row(
    ui: &mut Ui,
    title: &str,
    summary: &str,
    start: bool,
    actions: Option<&[&str]>,
) -> Response {
    let colors = Colors::of(ui);
    let styles = TextStyles::of(ui);
    let platform = uses_platform_metrics(ui);
    let ppp = ui.pixels_per_point();
    let dp = |v: f32| if platform { (v * ppp).round() / ppp } else { v };
    let width = ui.available_width();
    let padding = dp(16.);
    let inset = padding.min(width * 0.5);
    let gap = dp(8.);
    let inner = dp((width - 2. * inset).max(0.));
    let measure = |text: Text<'_>, limit: f32| {
        let mut layout = text.layout(ui, vec2(limit.max(0.), f32::INFINITY));
        if platform {
            let size = (layout.size * ppp).round() / ppp;
            layout.offset.x += (size.x - layout.size.x) * layout.galley.job.halign.to_factor();
            layout.size = size;
        }
        layout
    };
    let start = start.then(|| measure(Text::new("Start"), inner));
    let leading = start.as_ref().map_or(0., |s| s.size.x + gap);
    let available = (inner - leading).max(0.);
    let remaining = (available - gap).max(0.) * ppp;
    let cap = if platform {
        (remaining.round() * 6. / 10.).floor() / ppp
    } else {
        (remaining * 0.6).floor() / ppp
    };
    let arrow = if actions.is_some() {
        dp(10.).min(cap)
    } else {
        0.
    };
    let mut trailing = arrow;
    let end_actions = actions.unwrap_or_default();
    let mut labels = Vec::with_capacity(end_actions.len());
    let start_height = start.as_ref().map_or(0., |s| s.size.y);
    let arrow_height = dp(16.);
    let mut end_height = if arrow > 0. { arrow_height } else { 0. };
    for &label in end_actions {
        let layout = measure(
            Text::new(label).text_align(Align::Max),
            cap - trailing - gap,
        );
        trailing += gap + layout.size.x;
        end_height = end_height.max(layout.size.y);
        labels.push(layout);
    }
    let center = if trailing > 0. {
        available - trailing - gap
    } else {
        available
    };
    // BasicComponent takes only the sizes from headline1 and body2. Both
    // inherit the local main style, with a Medium override for the title.
    let heading = measure(
        Text::new(title)
            .font_size(styles.headline1.font_size)
            .font_weight(FontWeight::Medium)
            .color(colors.on_background),
        center,
    );
    let body = measure(
        Text::new(summary)
            .font_size(styles.body2.font_size)
            .color(colors.on_surface_variant_summary),
        center,
    );
    let text_height = heading.size.y + body.size.y;
    let header = text_height.max(start_height).max(end_height);
    let height = (header + 2. * padding).max(dp(56.));
    let clickable = actions.is_some();
    let (bounds, mut response) = ui.allocate_exact_size(
        vec2(width, height),
        if clickable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| {
        WidgetInfo::labeled(
            if clickable {
                WidgetType::Button
            } else {
                WidgetType::Label
            },
            response.enabled(),
            format!("{title}. {summary}"),
        )
    });
    if !ui.is_rect_visible(bounds) {
        return response;
    }
    if clickable {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
        if response.enabled()
            && (response.hovered() || response.has_focus() || response.is_pointer_button_down_on())
        {
            let tint = indication(
                &colors,
                response.hovered(),
                response.has_focus(),
                response.is_pointer_button_down_on(),
            );
            fill_squircle(ui.painter(), bounds, 16., tint);
        }
    }
    let cy = bounds.center().y;
    let left = bounds.left() + inset;
    let right = bounds.right() - inset;
    // Column centers the whole header with half-up rounding. Inside the
    // header, BasicComponent uses integer division to place each child.
    let slot_top = |h: f32| {
        if platform {
            let extra = ((height - 2. * padding - header) * ppp).round();
            let slack = ((header - h) * ppp).round();
            bounds.top() + padding + ((0.5 * extra).round() + (0.5 * slack).floor()) / ppp
        } else {
            cy - h * 0.5
        }
    };
    if let Some(start) = start {
        paint(ui, start, left, slot_top(start_height));
    }
    let top = slot_top(text_height);
    let summary_y = top + heading.size.y;
    paint(ui, heading, left + leading, top);
    paint(ui, body, left + leading, summary_y);
    let mut x = right - trailing;
    let end_top = slot_top(end_height);
    for layout in labels {
        let top = if platform {
            end_top
        } else {
            slot_top(layout.size.y)
        };
        let advance = layout.size.x + gap;
        paint(ui, layout, x, top);
        x += advance;
    }
    if arrow > 0. {
        let image = if platform {
            let slack = ((end_height - arrow_height) * ppp).round();
            let top = end_top + (slack * 0.5).round() / ppp;
            arrow_image(
                Rect::from_min_size(pos2(right - arrow, top), vec2(arrow, arrow_height)),
                ppp,
            )
        } else {
            Rect::from_center_size(pos2(right - arrow * 0.5, cy), vec2(12., 32.))
        };
        Symbol::Next.paint_weighted(ui.painter(), image, colors.on_surface_variant_actions, 250.);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Color32, Context, Event, FontFamily, FontId, Modifiers, PointerButton, Pos2,
        RawInput, Shape, Vec2,
    };
    use miuix::typography::TextStyle;

    fn frame(
        ctx: &Context,
        width: f32,
        expand_rows: bool,
        events: Vec<Event>,
    ) -> (Option<ContinuousAction>, egui::FullOutput) {
        let mut result = None;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 2200.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    result = continuous(ui, expand_rows);
                    details(ui);
                });
            },
        );
        (result, output)
    }

    #[test]
    fn navigation_and_preference_draw_the_same_arrow_on_fractional_screens() {
        for density in [1.25, 1.5, 1.75, 2.] {
            let ctx = Context::default();
            let mut fonts = egui::FontDefinitions::default();
            let stack = fonts.families[&FontFamily::Proportional].clone();
            for weight in [FontWeight::Normal, FontWeight::Medium] {
                fonts.families.insert(weight.family(), stack.clone());
            }
            ctx.set_fonts(fonts);
            miuix::typography::set_platform_metrics(&ctx, true);
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(384., 400.))),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut rows = [Rect::NOTHING; 2];
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    assert!(uses_platform_metrics(ui));
                    ui.spacing_mut().item_spacing.y = 0.;
                    rows[0] = row(ui, "Open", "First\nSecond", false, Some(&[])).rect;
                    rows[1] = ui
                        .add(miuix::ArrowPreference::new("Open").summary("First\nSecond"))
                        .rect;
                });
            });
            let arrows: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                        Some((m.texture_id, m.calc_bounds()))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(arrows.len(), 2);
            assert_eq!(arrows[0].0, arrows[1].0, "same mask at {density}x");
            let offset = |i: usize| ((arrows[i].1.min - rows[i].right_top()) * density).round();
            assert_eq!(offset(0), offset(1), "same placement at {density}x");
        }
    }

    #[test]
    fn only_single_push_in_expansion_mode_records_a_full_width_anchor() {
        let ctx = Context::default();
        let (_, initial) = frame(&ctx, 390., false, vec![]);
        for (title, expected, expand_rows) in [
            ("Push another Navigation page", 1, false),
            ("Push another Navigation page", 1, true),
            ("Push three pages at once", 3, true),
            ("Pop all Navigation pages", 0, true),
        ] {
            let pos = initial
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == title => Some(s.clip_rect.center()),
                    _ => None,
                })
                .unwrap();
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            assert!(
                frame(
                    &ctx,
                    390.,
                    expand_rows,
                    vec![Event::PointerMoved(pos), button(true)]
                )
                .0
                .is_none()
            );
            let (action, output) = frame(&ctx, 390., expand_rows, vec![button(false)]);
            let (steps, source) = action.unwrap();
            assert_eq!(steps, expected);
            assert_eq!(source.is_some(), expand_rows && steps == 1);
            if let Some(source) = source {
                assert!(
                    matches!(source.shape, NavSourceShape::Corners(r) if r == [16., 16., 0., 0.])
                );
                let rect = source.bounds.full;
                assert_eq!((rect.left(), rect.right()), (12., 378.));
                assert!(rect.contains(pos));
            }
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| { matches!(&s.shape, Shape::Text(t) if t.galley.text() == title) })
            );
        }
    }

    #[test]
    fn narrow_screen_keeps_every_action_and_wraps_long_text() {
        let (_, output) = frame(&Context::default(), 320., false, vec![]);
        let mut starts = 0;
        let mut long_ends = 0;
        let mut pairs = 0;
        for item in output.shapes {
            let Shape::Text(t) = item.shape else { continue };
            assert!(!t.galley.elided);
            match t.galley.text() {
                "Start" => starts += 1,
                "End1" | "End2" => pairs += 1,
                "Long Long Long Long Long End" => {
                    assert!(t.galley.rows.len() > 1);
                    long_ends += 1;
                }
                _ => {}
            }
        }
        assert_eq!((starts, pairs, long_ends), (4, 4, 5));
    }

    #[test]
    fn local_theme_supplies_sizes_and_main_style_without_recoloring_action_slots() {
        let ctx = Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let face = fonts.families[&FontFamily::Proportional].clone();
        for weight in [FontWeight::Normal, FontWeight::Medium, FontWeight::Bold] {
            fonts.families.insert(weight.family(), face.clone());
        }
        ctx.set_fonts(fonts);
        let mut colors = Colors::fixed(false);
        colors.on_background = Color32::from_rgb(20, 30, 40);
        colors.on_surface_variant_summary = Color32::from_rgb(70, 80, 90);
        colors.on_surface_container = Color32::from_rgb(110, 120, 130);
        colors.apply(&ctx);
        let local = TextStyles {
            main: TextStyle::new(16.).bold().line_height(1.5),
            headline1: TextStyle::new(24.).line_height(3.),
            body2: TextStyle::new(18.).medium(),
            ..Default::default()
        };
        let out = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.set_width(540.);
                Card::new().show(ui, |ui| {
                    local.scope(ui, |ui| {
                        let hit = row(ui, "Inside", "Summary", true, Some(&["End"]));
                        assert_eq!(hit.rect.height(), 32. + 36. + 27.);
                    });
                    row(ui, "Outside", "Default", false, None);
                });
            });
        });
        for (label, size, weight, color) in [
            ("Inside", 24., FontWeight::Medium, colors.on_background),
            (
                "Summary",
                18.,
                FontWeight::Bold,
                colors.on_surface_variant_summary,
            ),
            ("Start", 16., FontWeight::Bold, colors.on_surface_container),
            ("End", 16., FontWeight::Bold, colors.on_surface_container),
            ("Outside", 17., FontWeight::Medium, colors.on_background),
            (
                "Default",
                14.,
                FontWeight::Normal,
                colors.on_surface_variant_summary,
            ),
        ] {
            let format = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == label => {
                        Some(&t.galley.job.sections[0].format)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            assert_eq!(
                format.font_id,
                FontId::new(size, weight.family()),
                "{label}"
            );
            assert_eq!(format.color, color, "{label}");
        }
    }

    #[test]
    fn indication_combines_hover_focus_and_press_using_actual_background_luminance() {
        let mut colors = Colors::fixed(false);
        colors.on_background = Color32::from_rgb(55, 120, 220);
        for (background, hover, focus, press) in [
            (Color32::WHITE, 0.08, 0.08, 20. / 255.),
            (Color32::BLACK, 0.06, 0.12, 36. / 255.),
        ] {
            colors.background = background;
            for (h, f, p, alpha) in [
                (false, false, false, 0.),
                (true, false, false, hover),
                (false, true, false, focus),
                (false, false, true, press),
                (true, true, true, hover + focus + press),
            ] {
                assert_eq!(
                    indication(&colors, h, f, p),
                    colors.on_background.gamma_multiply(alpha)
                );
            }
        }
    }
}
