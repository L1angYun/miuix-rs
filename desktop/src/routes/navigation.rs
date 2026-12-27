// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavigateTestPage.kt, Component.kt and ArrowPreference.kt (Apache-2.0).

use egui::{
    Align, CursorIcon, Frame, Margin, Rect, Response, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use miuix::{
    Card, Colors, SmallTitle, Symbol, Text, TextLayoutResult,
    geometry::fill_squircle,
    nav::{NavSourceShape, NavTransitionSource},
    typography::TextStyles,
};

pub(super) fn section<R>(ui: &mut Ui, title: &str, rows: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add(SmallTitle::new(title));
    let out = Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| Card::new().show(ui, rows).inner);
    ui.add_space(12.);
    out.inner
}

/// The clicked row is the source of the next expansion. Keep laying out all
/// siblings on the click frame so the scroll range and card bounds stay fixed.
pub(super) fn continuous(ui: &mut Ui) -> Option<(usize, NavTransitionSource)> {
    section(ui, "Continuous depth", |ui| {
        let color = Colors::of(ui).surface_container;
        let mut action = None;
        for (steps, corners, title, summary) in [
            (
                1,
                [16., 16., 0., 0.],
                "Push another Navigation page",
                "Single push (animatedTop N -> N+1)",
            ),
            (
                3,
                [0.; 4],
                "Push three pages at once",
                "Continuous multi-push (N -> N+3, one shared spring)",
            ),
            (
                0,
                [0., 0., 16., 16.],
                "Pop all Navigation pages",
                "Continuous multi-pop back to the entry",
            ),
        ] {
            let (response, source) =
                NavTransitionSource::capture(ui, NavSourceShape::Corners(corners), color, |ui| {
                    row(ui, title, summary, false, Some(&[]))
                });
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
                "them. The gesture drives the same animatedTop spring."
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
        ui.painter_at(rect).galley(
            rect.min + layout.offset,
            layout.galley,
            ui.visuals().text_color(),
        );
    }
}

// The regular Preference uses a single-line label. The layout examples need
// BasicComponent's intrinsic start, capped trailing actions and multiline center.
pub(super) fn row(
    ui: &mut Ui,
    title: &str,
    summary: &str,
    start: bool,
    actions: Option<&[&str]>,
) -> Response {
    let colors = Colors::of(ui);
    let styles = TextStyles::default();
    let width = ui.available_width();
    let inset = 16.0_f32.min(width * 0.5);
    let inner = (width - 2. * inset).max(0.);
    let measure = |text: Text<'_>, limit: f32| text.layout(ui, vec2(limit.max(0.), f32::INFINITY));
    let start = start.then(|| measure(Text::new("Start"), inner));
    let leading = start.as_ref().map_or(0., |s| s.size.x + 8.);
    let available = (inner - leading).max(0.);
    let ppp = ui.pixels_per_point();
    let cap = ((available - 8.).max(0.) * ppp * 0.6).floor() / ppp;
    let arrow = if actions.is_some() {
        10.0_f32.min(cap)
    } else {
        0.
    };
    let mut trailing = arrow;
    let mut labels = Vec::new();
    let mut action_height = start.as_ref().map_or(0., |s| s.size.y);
    for &label in actions.unwrap_or_default() {
        let layout = measure(Text::new(label).text_align(Align::Max), cap - trailing - 8.);
        trailing += 8. + layout.size.x;
        action_height = action_height.max(layout.size.y);
        labels.push(layout);
    }
    let center = if trailing > 0. {
        available - trailing - 8.
    } else {
        available
    };
    let heading = measure(
        Text::new(title)
            .style(styles.headline1)
            .color(colors.on_background),
        center,
    );
    let body = measure(
        Text::new(summary)
            .style(styles.body2)
            .color(colors.on_surface_variant_summary),
        center,
    );
    let text_height = heading.size.y + body.size.y;
    let height = (text_height.max(action_height) + 32.).max(56.);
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
        if response.hovered() || response.is_pointer_button_down_on() {
            let alpha = if response.is_pointer_button_down_on() {
                0.09
            } else {
                0.04
            };
            fill_squircle(
                ui.painter(),
                bounds,
                16.,
                colors.on_surface_container.gamma_multiply(alpha),
            );
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                bounds.shrink(3.),
                12.,
                (1.5, colors.primary),
                egui::StrokeKind::Inside,
            );
        }
    }
    let cy = bounds.center().y;
    let left = bounds.left() + inset;
    let right = bounds.right() - inset;
    if let Some(start) = start {
        let top = cy - start.size.y * 0.5;
        paint(ui, start, left, top);
    }
    let top = cy - text_height * 0.5;
    let summary_y = top + heading.size.y;
    paint(ui, heading, left + leading, top);
    paint(ui, body, left + leading, summary_y);
    let mut x = right - trailing;
    for layout in labels {
        let top = cy - layout.size.y * 0.5;
        let advance = layout.size.x + 8.;
        paint(ui, layout, x, top);
        x += advance;
    }
    if arrow > 0. {
        Symbol::Next.paint_weighted(
            ui.painter(),
            Rect::from_center_size(pos2(right - arrow * 0.5, cy), vec2(12., 32.)),
            colors.on_surface_variant_actions,
            250.,
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Context, Event, Modifiers, PointerButton, Pos2, RawInput, Shape, Vec2,
    };

    fn frame(
        ctx: &Context,
        width: f32,
        events: Vec<Event>,
    ) -> (Option<(usize, NavTransitionSource)>, egui::FullOutput) {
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
                    result = continuous(ui);
                    details(ui);
                });
            },
        );
        (result, output)
    }

    #[test]
    fn each_command_returns_its_own_full_width_anchor() {
        let ctx = Context::default();
        let (_, initial) = frame(&ctx, 390., vec![]);
        let mut anchors = std::collections::HashSet::new();
        for (title, expected, corners) in [
            ("Push another Navigation page", 1, [16., 16., 0., 0.]),
            ("Push three pages at once", 3, [0.; 4]),
            ("Pop all Navigation pages", 0, [0., 0., 16., 16.]),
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
                frame(&ctx, 390., vec![Event::PointerMoved(pos), button(true)])
                    .0
                    .is_none()
            );
            let (action, output) = frame(&ctx, 390., vec![button(false)]);
            let (steps, source) = action.unwrap();
            assert_eq!(steps, expected);
            assert!(anchors.insert(source.anchor));
            assert!(matches!(source.shape, NavSourceShape::Corners(radii) if radii == corners));
            let rect = source.bounds.full;
            assert_eq!((rect.left(), rect.right()), (12., 378.));
            assert!(rect.contains(pos));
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
        let (_, output) = frame(&Context::default(), 320., vec![]);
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
}
