// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from OverlayContentUpdateTest.kt at 9584eaf (Apache-2.0).

use egui::{CentralPanel, Context, Frame, Id, Pos2, RawInput, Rect, Sense, Shape, Ui, vec2};
use miuix::{Dialog, OverlayBottomSheet, OverlayListPopup, PopupLayout, Scaffold};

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
