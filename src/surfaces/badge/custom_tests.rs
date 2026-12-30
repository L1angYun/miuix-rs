// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::text::Text;
use egui::{CentralPanel, Context, Event, PointerButton, RawInput};

#[test]
fn built_in_and_custom_text_merge_the_scoped_footnote_with_capped_em_leading() {
    let ctx = Context::default();
    let mut colors = Colors::fixed(false);
    // A provided content color can equal the global egui ink. It should
    // still take precedence over Text's default on-background color.
    colors.on_error = colors.on_surface;
    colors.on_background = Color32::BLUE;
    colors.apply(&ctx);
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let outer = TextStyles::of(ui);
            let scoped = TextStyles {
                main: TextStyle::new(17.).bold(),
                footnote2: TextStyle::new(13.).line_height(3.),
                ..outer
            };
            scoped.scope(ui, |ui| {
                for scale in [0.8_f32, 1., 1.2, 1.5, 2.] {
                    let badge = Badge::new("88").font_scale(scale);
                    let prepared = badge.prepare(ui);
                    let text = prepared.text.unwrap();
                    let format = &text.job.sections[0].format;
                    let expected_size = 13. * scale.min(1.2);
                    assert_eq!(format.font_id.size, expected_size);
                    assert_eq!(format.line_height, Some(expected_size * 1.3));
                    assert_eq!(format.color, colors.on_error);
                    badge.show(ui, vec2(60., 24.), |slot| {
                        let styles = TextStyles::of(slot);
                        assert_eq!(styles.main.font_weight, FontWeight::Bold);
                        assert_eq!(styles.main.line_height_em, Some(1.3));
                        assert_eq!(styles.footnote2, scoped.footnote2);
                        let label = Text::new("88").show(slot).layout;
                        assert_eq!(label.font_size, expected_size);
                        assert_eq!(label.line_count(), 1);
                        assert_eq!(label.galley.job.sections[0].format, *format);
                    });
                }
                assert_eq!(TextStyles::of(ui), scoped);
                assert_eq!(crate::text::content_color(ui), colors.on_background);
            });
            assert_eq!(TextStyles::of(ui), outer);
        });
    });
}

#[test]
fn tall_custom_content_is_centered_and_explicit_type_keeps_its_line_height() {
    super::tests::scene(1., |ui| {
        let styles = TextStyles {
            main: TextStyle::new(17.).bold(),
            footnote2: TextStyle::new(20.).medium(),
            ..TextStyles::of(ui)
        };
        styles.scope(ui, |ui| {
            let badge = Badge::new("1");
            assert_eq!(badge.prepare(ui).size, Vec2::splat(26.));
            let custom = badge.show(ui, vec2(16., 26.), |slot| TextStyles::of(slot).main);
            assert_eq!(custom.inner, TextStyle::new(20.).medium().line_height(1.3));
            assert_eq!(custom.response.rect.size(), Vec2::splat(26.));
        });
        let result = Badge::dot()
            .font_scale(2.)
            .show(ui, vec2(16., 26.), |slot| {
                let center = slot.max_rect().center();
                let label = Text::new("1").font_size(20.).show(slot).layout;
                assert_eq!(label.font_size, 20.);
                assert_eq!(label.line_count(), 1);
                assert_eq!(label.galley.job.sections[0].format.line_height, Some(26.));
                assert!(!label.has_visual_overflow());
                center
            });
        assert_eq!(result.response.rect.size(), Vec2::splat(26.));
        assert_eq!(result.inner, result.response.rect.center());

        let anchor = Rect::from_min_size(pos2(100., 80.), Vec2::splat(25.));
        let cursor = ui.cursor();
        let row = Badge::dot().show_on(ui, anchor, vec2(4., 32.), |slot| slot.max_rect());
        assert_eq!(row.response.rect.size(), Vec2::splat(32.));
        assert_eq!(row.inner.size(), vec2(4., 32.));
        assert_eq!(row.inner.center(), row.response.rect.center());
        assert_eq!(row.response.rect.left(), anchor.right() - 12.);
        assert_eq!(row.response.rect.bottom(), anchor.top() + 14.);
        assert_eq!(ui.cursor(), cursor);
    });
}

#[test]
fn custom_overlay_keeps_the_row_unconstrained_by_its_anchor_and_respects_both_rulers() {
    let ctx = Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let anchor = Rect::from_min_size(pos2(100., 40.), Vec2::splat(8.));
            let rulers = Rect::from_min_max(pos2(70., 39.), pos2(130., 90.));
            for rtl in [false, true] {
                let layout = if rtl {
                    Layout::right_to_left(Align::Center)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                let mut row = ui.new_child(UiBuilder::new().layout(layout).max_rect(anchor));
                let cursor = row.cursor();
                let mut calls = 0;
                let intrinsic = vec2(44., 18.);
                let badge =
                    Badge::dot()
                        .bounds(rulers)
                        .show_on(&mut row, anchor, intrinsic, |slot| {
                            calls += 1;
                            assert_eq!(slot.spacing().item_spacing.x, 0.);
                            assert_eq!(slot.layout().prefer_right_to_left(), rtl);
                            assert_eq!(slot.max_rect().size(), intrinsic);
                            assert_eq!(Text::new("99+").show(slot).layout.line_count(), 1);
                            slot.max_rect().center()
                        });
                assert_eq!(calls, 1);
                assert_eq!(row.cursor(), cursor);
                let rect = badge.response.rect;
                assert_eq!(rect.size(), vec2(52., 18.));
                assert_eq!(rect.top(), rulers.top());
                assert_eq!(
                    rect.left(),
                    if rtl {
                        rulers.left()
                    } else {
                        rulers.right() - rect.width()
                    }
                );
                assert_eq!(badge.inner, rect.center());
                assert!(!badge.response.sense.interactive());
            }
        });
    });
}

#[test]
fn text_badges_are_readable_and_custom_labels_leave_the_anchor_clickable() {
    let ctx = Context::default();
    ctx.options_mut(|o| o.screen_reader = true);
    let frame = |events| {
        let mut result = None;
        let _ = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let count = ui.add(Badge::new("12"));
                    assert!(count.sense.is_focusable());
                    assert!(!count.sense.interactive());
                    assert!(!ui.add(Badge::dot()).sense.is_focusable());
                    let (rect, hit) = ui.allocate_exact_size(vec2(80., 40.), Sense::click());
                    let badge =
                        Badge::dot().show_on(ui, rect, Vec2::splat(16.), |slot| slot.label("8"));
                    assert!(!badge.inner.sense.interactive());
                    result = Some((hit.clicked(), badge.response.rect.center()));
                });
            },
        );
        result.unwrap()
    };
    let (_, pos) = frame(vec![]);
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    assert!(frame(vec![Event::PointerMoved(pos), button(true), button(false)]).0);
}
