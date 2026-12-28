// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    Align, CentralPanel, Color32, Context, Event, Frame, FullOutput, Key, Layout, Modifiers,
    PointerButton, Pos2, RawInput, Rect, Shape, TextureId,
};

fn frame(
    ctx: &Context,
    events: Vec<Event>,
    mut build: impl FnMut(&mut Ui) -> Response,
) -> (Response, FullOutput) {
    let mut response = None;
    let output = ctx.run(
        RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 240.))),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.style_mut().animation_time = 0.;
                response = Some(build(ui));
            });
        },
    );
    (response.unwrap(), output)
}

fn click(rect: Rect, position: f32) -> Vec<Event> {
    let pos = rect.left_center() + vec2(HEIGHT * 0.5 + position * (rect.width() - HEIGHT), 0.);
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    vec![Event::PointerMoved(pos), button(true), button(false)]
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn all_standalone_channels_use_the_picker_gradient_and_only_edit_the_bound_field() {
    let hsv = [
        HsvChannel::Hue,
        HsvChannel::Saturation,
        HsvChannel::Value,
        HsvChannel::Alpha,
    ];
    let lab = [
        OkLabChannel::Lightness,
        OkLabChannel::A,
        OkLabChannel::B,
        OkLabChannel::Alpha,
    ];
    let lch = [
        OkLchChannel::Hue,
        OkLchChannel::Lightness,
        OkLchChannel::Chroma,
        OkLchChannel::Alpha,
    ];
    let ctx = Context::default();
    for space in ColorSpace::ALL {
        for index in 0..=ALPHA {
            // All four sets correspond to the same track positions.
            let mut h = Hsv::new(144., 25., 50.).with_alpha(0.3);
            let mut o = OkHsv::new(144., 25., 50.).with_alpha(0.3);
            let mut a = OkLab::new(40., -37.5, 0.).with_alpha(0.3);
            let mut c = OkLch::new(25., 50., 144.).with_alpha(0.3);
            let mut build = |ui: &mut Ui| {
                ui.add(match space {
                    ColorSpace::Hsv => ColorSlider::hsv(&mut h, hsv[index]),
                    ColorSpace::OkHsv => ColorSlider::ok_hsv(&mut o, hsv[index]),
                    ColorSpace::OkLab => ColorSlider::ok_lab(&mut a, lab[index]),
                    ColorSpace::OkLch => ColorSlider::ok_lch(&mut c, lch[index]),
                })
            };
            let (initial, output) = frame(&ctx, vec![], &mut build);
            assert!(!initial.changed());
            assert_eq!(initial.rect.height(), HEIGHT);
            let stops = space.gradient(index, [0.4, 0.25, 0.5]);
            let mut found = false;
            let mut checker = false;
            for item in output.shapes {
                if let Shape::Mesh(mesh) = item.shape {
                    checker |= mesh.texture_id != TextureId::default();
                    found |= mesh.vertices.len() == 2 * stops.len()
                        && mesh
                            .vertices
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .zip(&stops)
                            .all(|(pair, &color)| pair.iter().all(|v| v.color == color));
                }
            }
            assert!(found, "{space:?} track {index}");
            assert_eq!(checker, index == ALPHA);

            let (edited, _) = frame(&ctx, click(initial.rect, 0.75), build);
            assert!(edited.changed());
            let actual = match space {
                ColorSpace::Hsv => [h.h, h.s, h.v, h.alpha],
                ColorSpace::OkHsv => [o.h, o.s, o.v, o.alpha],
                ColorSpace::OkLab => [a.l, a.a, a.b, a.alpha],
                ColorSpace::OkLch => [c.h, c.l, c.c, c.alpha],
            };
            let (mut expected, target) = if space == ColorSpace::OkLab {
                ([40., -37.5, 0., 0.3], [75., 37.5, 37.5, 0.75])
            } else {
                ([144., 25., 50., 0.3], [270., 75., 75., 0.75])
            };
            expected[index] = target[index];
            assert_eq!(actual, expected, "{space:?} track {index}");
        }
    }
}

#[test]
fn batching_keys_respects_order_shift_rtl_and_hidden_hue() {
    let ctx = Context::default();
    let mut color = Hsv::new(124.125, 0., 0.).with_alpha(0.);
    let mut draw = |events| {
        let (hit, _) = frame(&ctx, events, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.add(ColorSlider::hsv(&mut color, HsvChannel::Hue).width(230.))
            })
            .inner
        });
        (hit, color)
    };
    let (initial, _) = draw(vec![]);
    assert_eq!(initial.rect.width(), 230.);
    let (hit, selected) = draw(click(initial.rect, 0.25));
    assert!(hit.changed());
    assert_eq!(selected, Hsv::new(270., 0., 0.).with_alpha(0.));
    assert_eq!(selected.to_color(), Color32::TRANSPARENT);
    let (hit, edited) = draw(vec![
        key(Key::End, Modifiers::NONE),
        key(Key::Home, Modifiers::NONE),
        key(Key::ArrowLeft, Modifiers::SHIFT),
        key(Key::ArrowUp, Modifiers::NONE),
    ]);
    assert!(hit.changed());
    assert!((edited.h - 39.6).abs() < 0.001);
    let (ignored, after) = draw(vec![key(Key::ArrowLeft, Modifiers::CTRL)]);
    assert!(!ignored.changed());
    assert_eq!(after, edited);
}

#[test]
fn alpha_drag_is_continuous_and_preserves_the_source_at_zero() {
    let ctx = Context::default();
    let original = OkLch::new(46.75, 23.125, 249.5).with_alpha(0.);
    let mut color = original;
    let mut draw = |events| {
        let (hit, _) = frame(&ctx, events, |ui| {
            ui.add(ColorSlider::ok_lch(&mut color, OkLchChannel::Alpha))
        });
        (hit, color)
    };
    let rect = draw(vec![]).0.rect;
    let start = rect.left_center() + vec2(HEIGHT * 0.5, 0.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    let (hit, value) = draw(vec![Event::PointerMoved(start), button(start, true)]);
    assert!(!hit.changed());
    assert_eq!(value, original);
    for (pos, alpha) in [
        (rect.center(), 0.5),
        (rect.right_center() + vec2(10., 0.), 1.),
        (start, 0.),
    ] {
        let (hit, value) = draw(vec![Event::PointerMoved(pos)]);
        assert!(hit.changed());
        assert_eq!(value, original.with_alpha(alpha));
    }
    let (hit, value) = draw(vec![button(start, false)]);
    assert!(!hit.changed());
    assert_eq!(value, original);
}

#[test]
fn disabled_and_idle_sliders_preserve_unclipped_oklab_values() {
    let ctx = Context::default();
    let mut color = OkLab::new(43.123, -2.34, -81.25).with_alpha(0.001);
    let initial = color;
    let mut draw = |enabled, events| {
        frame(&ctx, events, |ui| {
            ui.add_enabled(enabled, ColorSlider::ok_lab(&mut color, OkLabChannel::B))
        })
        .0
    };
    let rect = draw(false, vec![]).rect;
    assert!(!draw(false, click(rect, 0.5)).changed());
    assert!(!draw(true, vec![]).changed());
    assert_eq!(color, initial);
}
