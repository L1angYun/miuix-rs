// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from OverlayContentUpdateTest.kt at ad63f88 (Apache-2.0).

use egui::{CentralPanel, Context, Frame, Id, Pos2, RawInput, Rect, Sense, Shape, Ui, vec2};
use miuix::{Dialog, OverlayBottomSheet, OverlayListPopup, PopupLayout, Scaffold};
use std::time::Duration;

#[test]
fn bottom_sheet_title_updates_during_and_after_opening() {
    check_opening_update(|ui, open, label| {
        OverlayBottomSheet::new("details")
            .title(label)
            .show_in_ui(ui, open, |ui| ui.label("Details"));
    });
}

#[test]
fn dialog_title_updates_during_and_after_opening() {
    check_opening_update(|ui, open, label| {
        Dialog::new(label)
            .id(Id::new("details"))
            .show_in_ui(ui, open, |ui| ui.label("Details"));
    });
}

#[test]
fn list_popup_content_updates_during_and_after_opening() {
    check_opening_update(|ui, open, label| {
        let anchor = ui.allocate_response(vec2(64., 64.), Sense::click());
        let row = OverlayListPopup::new_in(ui, &anchor)
            .visible(*open)
            .show(|ui| {
                ui.label(label);
                label
            });
        assert_eq!(row.map(|r| r.inner), (*open).then_some(label));
    });
}

#[test]
fn popup_layout_updates_with_and_without_input() {
    for interactive in [true, false] {
        check_opening_update(|ui, open, label| {
            let result = PopupLayout::new("details")
                .content_interactive(interactive)
                .show(ui, open, |ui| {
                    ui.label(label);
                    label
                });
            assert_eq!(result, (*open).then_some(label));
        });
    }
}

#[test]
fn conditional_popup_layout_remount_with_same_state_updates_content() {
    let ctx = Context::default();
    let draw = |time: f64, mounted: &mut bool, label: &str| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 800.))),
            time: Some(time),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                Scaffold::new().show(ui, |ui| {
                    if *mounted {
                        PopupLayout::new("conditional")
                            .enable_window_dim(false)
                            .enable_back_handler(false)
                            .enable_touch_blocking(false)
                            .content_fade(Duration::ZERO, Duration::ZERO)
                            .show(ui, mounted, |ui| {
                                ui.label(label);
                            });
                    }
                });
            });
        });
        popup_texts(&output, &["First", "Second"])
    };

    let mut mounted = true;
    assert_eq!(draw(0., &mut mounted, "First"), ["First"]);

    // Unmount for a frame, then remount with the same boolean and new content
    // before the host's deferred cleanup can retire the popup state.
    mounted = false;
    assert!(draw(0.016, &mut mounted, "First").is_empty());
    mounted = true;
    assert_eq!(draw(0.132, &mut mounted, "Second"), ["Second"]);
}

#[test]
fn dismissing_popup_layout_retains_exit_animation_and_allows_reopen() {
    let ctx = Context::default();
    let draw = |time: f64, visible: &mut bool| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 800.))),
            time: Some(time),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                Scaffold::new().show(ui, |ui| {
                    PopupLayout::new("dismissing")
                        .enable_window_dim(false)
                        .enable_back_handler(false)
                        .enable_touch_blocking(false)
                        .content_fade(Duration::from_millis(100), Duration::from_millis(200))
                        .show(ui, visible, |ui| {
                            ui.label("Animated");
                        });
                });
            });
        });
        popup_texts(&output, &["Animated"])
    };

    // Open and close before the first animated frame: nothing is retained.
    let toggled = std::cell::Cell::new(false);
    toggled.set(true);
    toggled.set(false);
    let mut visible = toggled.get();
    assert!(draw(0., &mut visible).is_empty());
    assert!(draw(0.1, &mut visible).is_empty());

    // Opening animates in; begin entering at the first sample.
    visible = true;
    let _ = draw(0.1, &mut visible);
    assert_eq!(draw(0.3, &mut visible), ["Animated"]);

    // Exit keeps the recorded content through the 200ms fade.
    visible = false;
    let _ = draw(0.3, &mut visible);
    assert_eq!(draw(0.348, &mut visible), ["Animated"]);

    // A new dismissal cancels a queued reopen without restarting the fade.
    visible = true;
    assert_eq!(draw(0.372, &mut visible), ["Animated"]);
    visible = false;
    assert_eq!(draw(0.448, &mut visible), ["Animated"]);
    assert!(draw(0.512, &mut visible).is_empty());
    assert!(draw(0.648, &mut visible).is_empty());

    visible = true;
    assert!(draw(0.65, &mut visible).is_empty());
    assert_eq!(draw(0.85, &mut visible), ["Animated"]);
}

fn popup_texts(output: &egui::FullOutput, candidates: &[&str]) -> Vec<String> {
    output
        .shapes
        .iter()
        .filter_map(|entry| {
            let Shape::Text(text) = &entry.shape else {
                return None;
            };
            let label = text.galley.text();
            (candidates.contains(&label)
                && text.opacity_factor > 0.
                && entry
                    .clip_rect
                    .intersect(text.visual_bounding_rect())
                    .is_positive())
            .then(|| label.to_owned())
        })
        .collect()
}

fn check_opening_update(show: impl Fn(&mut Ui, &mut bool, &str)) {
    let draw = |ctx: &Context, frame: u32, label: &str| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 800.))),
            time: Some(f64::from(frame) * 0.016),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                Scaffold::new().show(ui, |ui| {
                    let mut open = frame != 0;
                    show(ui, &mut open, label);
                });
            });
        });
        output
            .shapes
            .into_iter()
            .filter_map(|entry| {
                let Shape::Text(t) = entry.shape else {
                    return None;
                };
                let text = t.galley.text();
                (matches!(text, "Loading" | "Ready" | "Complete")
                    && t.opacity_factor > 0.
                    && entry
                        .clip_rect
                        .intersect(t.visual_bounding_rect())
                        .is_positive())
                .then(|| text.to_owned())
            })
            .collect::<Vec<_>>()
    };

    // egui measures and clips each overlay differently. Use a second host
    // displaying Ready throughout to find its first visible frame without
    // assuming a fixed number of Compose or egui layout passes.
    let reference = Context::default();
    let changing = Context::default();
    let first = (0..32)
        .find(|&frame| {
            let expected = draw(&reference, frame, "Ready");
            let label = if expected.is_empty() {
                "Loading"
            } else {
                "Ready"
            };
            let painted = draw(&changing, frame, label);
            assert_eq!(painted, expected, "frame {frame}");
            if expected.is_empty() {
                return false;
            }
            assert_eq!(painted, ["Ready"]);
            true
        })
        .expect("the overlay never became visible");
    assert!(first > 1, "the opening frame should still be hidden");
    assert_eq!(draw(&changing, 96, "Ready"), ["Ready"]);
    assert_eq!(draw(&changing, 97, "Complete"), ["Complete"]);
}
