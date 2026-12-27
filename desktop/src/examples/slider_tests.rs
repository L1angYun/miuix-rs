// SPDX-License-Identifier: GPL-3.0-only
// SliderSection.kt samples, including the continuous Custom column.
use super::*;
use egui::{CentralPanel, Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};

#[test]
fn slider_examples_keep_disabled_labels_and_vertical_geometry_in_sync() {
    let ctx = Context::default();
    let mut sliders = Sliders::default();
    let mut run = |events| {
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 1200.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    sliders.show(ui);
                });
            },
        )
    };
    let output = run(vec![]);
    let labels = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect::<Vec<_>>();
    for sample in [
        "30%",
        "3/8",
        "20% - 80%",
        "2 - 6",
        "Custom\n50%",
        "Disabled\n70%",
    ] {
        assert!(labels.contains(&sample), "{sample:?} not in {labels:?}");
    }
    assert!(!labels.contains(&"50%") && !labels.contains(&"30% - 70%"));
    let tracks = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Path(path) => {
                let rect = Rect::from_points(&path.points);
                ((rect.size() - vec2(25., 160.)).length() < 0.01).then_some(rect)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(tracks.len(), 5);
    let custom = tracks[3];
    let pos = custom.center_bottom() - vec2(0., 12.5 + 135. * 0.35);
    for pressed in [true, false] {
        run(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            },
        ]);
    }
    assert!((sliders.vertical[3] - 35.).abs() < 0.01);
    assert_eq!(sliders.vertical[4], 0.7);
}

#[test]
fn custom_preference_preserves_lower_keyboard_step_while_snapping_upper_pointer() {
    let ctx = Context::default();
    let mut preferences = Preferences::default();
    let mut run = |events| {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 4800.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    preferences.show(ui, false);
                });
            },
        );
        (preferences.custom_range, out)
    };
    let (_, out) = run(vec![]);
    let row = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "Custom Range Points" => {
                Some(t.visual_bounding_rect().center().y)
            }
            _ => None,
        })
        .unwrap();
    let track = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Path(p) => {
                let rect = Rect::from_points(&p.points);
                (rect.top() > row && rect.width() > 340. && (rect.height() - 28.).abs() < 0.01)
                    .then_some(rect)
            }
            _ => None,
        })
        .unwrap();
    let tap = |t: f32| {
        let pos = track.left_center() + vec2(14. + (track.width() - 28.) * t, 0.);
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            })
            .into()
    };
    run(tap(0.2));
    let right = [true, false]
        .map(|pressed| Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .into();
    assert_eq!(run(right).0, [21., 80.]);
    assert_eq!(run(tap(0.61)).0, [21., 60.]);
}
