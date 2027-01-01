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
fn a_pointer_updates_the_hue_without_leaving_a_keyboard_outline() {
    let ctx = Context::default();
    let mut tint = Hsv::new(120., 90., 90.);
    let mut draw = |events| {
        let (hit, out) = frame(&ctx, events, |ui| {
            ui.add(ColorSlider::hsv(&mut tint, HsvChannel::Hue))
        });
        let outline = out.shapes.iter().any(|p| {
            matches!(&p.shape, Shape::Rect(r) if r.rect == hit.rect.expand(2.) && r.stroke.width > 0.)
        });
        (hit, outline)
    };
    let (base, _) = draw(vec![]);
    let (click, ring) = draw(click(base.rect, 0.75));
    assert!(click.has_focus() && click.changed() && !ring);
    let (idle, ring) = draw(vec![]);
    assert!(idle.has_focus() && !ring);
    let (keyboard, ring) = draw(vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    assert!(keyboard.has_focus() && keyboard.changed() && ring);
}

#[test]
fn ok_hsv_picker_resets_external_neutrals_but_keeps_edits_at_black() {
    let ctx = Context::default();
    let draw = |color: &mut Color32, events| {
        frame(&ctx, events, |ui| {
            ui.add(
                crate::ColorPicker::new(color)
                    .color_space(ColorSpace::OkHsv)
                    .show_preview(false)
                    .width(266.),
            )
        })
        .0
    };
    let mut color = Color32::BLUE;
    let rect = draw(&mut color, vec![]).rect;
    let hue = Rect::from_min_size(rect.min, vec2(rect.width(), HEIGHT));
    let step = vec2(0., crate::color::sliders::PITCH);
    let saturation = hue.translate(step);
    let value = saturation.translate(step);

    // A new external black must not inherit blue's saturation.
    color = Color32::BLACK;
    assert!(!draw(&mut color, vec![]).changed());
    assert!(draw(&mut color, click(value, 0.5)).changed());
    assert_eq!(color, OkHsv::new(0., 0., 50.).to_color());

    // Changes to hue and saturation at zero value become visible together.
    assert!(draw(&mut color, click(value, 0.)).changed());
    assert!(!draw(&mut color, click(hue, 0.25)).changed());
    assert!(!draw(&mut color, click(saturation, 0.5)).changed());
    assert_eq!(color, Color32::BLACK);
    assert!(draw(&mut color, click(value, 0.5)).changed());
    assert_eq!(color, OkHsv::new(90., 50., 50.).to_color());

    color = Color32::from_gray(128);
    let gray = OkHsv::from(color);
    assert!(!draw(&mut color, vec![]).changed());
    assert!(draw(&mut color, click(saturation, 1.)).changed());
    assert_eq!(color, OkHsv::new(0., 100., gray.v).to_color());
}

#[test]
fn picker_and_palette_alpha_tracks_share_the_standalone_edge_feedback() {
    use crate::haptic::{HapticFeedbackType::GestureThresholdActivate, take_haptic_events};
    for kind in 0..3 {
        let ctx = Context::default();
        let mut tint = Hsv::new(120., 100., 100.).with_alpha(0.5);
        let mut color = tint.to_color();
        let mut draw = |events, effect| {
            let (hit, _) = frame(&ctx, events, |ui| match kind {
                0 => ui.add(ColorSlider::hsv(&mut tint, HsvChannel::Alpha).haptic_effect(effect)),
                1 => ui.add(
                    crate::ColorPicker::new(&mut color)
                        .show_preview(false)
                        .haptic_effect(effect),
                ),
                _ => ui.add(crate::ColorPalette::grid(&mut color).show_preview(false)),
            });
            let events = take_haptic_events(&ctx)
                .into_iter()
                .map(|e| e.kind)
                .collect::<Vec<_>>();
            (hit, events)
        };
        let edge = SliderHapticEffect::default();
        let (initial, events) = draw(vec![], edge);
        assert!(events.is_empty());
        let alpha = crate::color::sliders::bottom(initial.rect);
        if kind == 2 {
            let grid = Rect::from_min_max(
                initial.rect.min,
                egui::pos2(initial.rect.right(), alpha.top() - 12.),
            );
            assert!(draw(click(grid, 0.3), edge).1.is_empty());
        }
        assert_eq!(draw(click(alpha, 1.), edge).1, [GestureThresholdActivate]);
        assert!(draw(click(alpha, 1.), edge).1.is_empty());
        if kind != 2 {
            let (hit, events) = draw(click(alpha, 0.), SliderHapticEffect::None);
            assert!(hit.changed() && events.is_empty());
        }
    }
}

#[test]
fn batched_color_drag_preserves_edge_reentry_when_the_pointer_returns_to_its_start() {
    use crate::haptic::{HapticFeedbackType::GestureThresholdActivate, take_haptic_events};
    let ctx = Context::default();
    let mut color = Hsv::new(120., 100., 100.).with_alpha(0.25);
    let mut draw = |events| {
        let (hit, _) = frame(&ctx, events, |ui| {
            ui.add(ColorSlider::hsv(&mut color, HsvChannel::Alpha).width(266.))
        });
        (hit, color, take_haptic_events(&ctx))
    };
    let rect = draw(vec![]).0.rect;
    let mut down = click(rect, 0.25);
    down.pop();
    draw(down);
    let mid = rect.center();
    let (hit, previous, events) = draw(vec![Event::PointerMoved(mid)]);
    assert!(hit.changed() && events.is_empty());
    let (hit, after, events) = draw(vec![
        Event::PointerMoved(rect.right_center()),
        Event::PointerMoved(mid),
        Event::PointerMoved(rect.left_center()),
        Event::PointerMoved(mid),
    ]);
    assert!(!hit.changed());
    assert_eq!(after, previous);
    assert_eq!(events.len(), 2);
    assert!(
        events
            .iter()
            .all(|e| e.source == hit.id && e.kind == GestureThresholdActivate)
    );
}

#[test]
fn trailing_slots_keep_the_parents_reading_direction_for_paint_pointer_and_keys() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut color = Hsv::new(0., 100., 0.);
        let mut draw = |events| {
            let (hit, output) = frame(&ctx, events, |ui| {
                let row = egui::UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl));
                ui.scope_builder(row, |ui| {
                    crate::Preference::new("Value")
                        .show(ui, |ui| {
                            // Trailing actions are packed from the end of the row.
                            assert_ne!(ui.layout().prefer_right_to_left(), rtl);
                            ui.add(ColorSlider::hsv(&mut color, HsvChannel::Value).width(146.))
                        })
                        .inner
                })
                .inner
            });
            (hit, output, color.v)
        };
        let (hit, output, _) = draw(vec![]);
        let first = if rtl { Color32::RED } else { Color32::BLACK };
        assert!(output.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Mesh(m) if m.vertices.len() == 4 && m.vertices[0].color == first
        )));
        let selected = draw(click(hit.rect, 0.25)).2;
        assert_eq!(selected, if rtl { 75. } else { 25. });
        let next = draw(vec![key(Key::ArrowRight, Modifiers::NONE)]).2;
        assert!((next - if rtl { 74. } else { 26. }).abs() < 0.001);
    }
}

#[test]
fn pending_taps_keep_the_down_geometry_and_thumb_hit_across_reflow() {
    for on_thumb in [false, true] {
        let ctx = Context::default();
        let draw = |events, left, width, value| {
            let mut color = Hsv::new(0., 100., value);
            let (hit, _) = frame(&ctx, events, |ui| {
                let area = Rect::from_min_size(egui::pos2(left, 0.), vec2(width, HEIGHT));
                let mut row = ui.new_child(egui::UiBuilder::new().max_rect(area));
                row.add(ColorSlider::hsv(&mut color, HsvChannel::Value))
            });
            (hit, color.v)
        };
        let initial = if on_thumb { 25. } else { 0. };
        let rect = draw(vec![], 0., 266., initial).0.rect;
        let mut down = click(rect, 0.25);
        let up = down.pop().unwrap();
        assert!(!draw(down, 0., 266., initial).0.changed());
        let (hit, value) = draw(vec![up], if on_thumb { 20. } else { 0. }, 146., 80.);
        assert_eq!(hit.changed(), !on_thumb);
        assert_eq!(value, if on_thumb { 80. } else { 25. });
    }
}

#[test]
fn cancelled_touch_cannot_replay_a_click_and_releases_its_press_data() {
    let ctx = Context::default();
    let mut color = Hsv::new(120., 20., 50.);
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            ui.add(ColorSlider::hsv(&mut color, HsvChannel::Saturation))
        })
        .0
    };
    let initial = draw(vec![]);
    let key = initial.id.with("slider-down-value");
    // SliderGesture stores the press value and its geometry together. The
    // color slider's value is the optional tap target captured at down.
    let held = || ctx.data(|d| d.get_temp::<(Option<f32>, Rect)>(key));
    let mut down = click(initial.rect, 0.5);
    let up = down.pop().unwrap();
    assert!(!draw(down).changed());
    assert!(held().is_some_and(|(target, _)| target == Some(0.5)));
    let cancelled = draw(vec![Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase: egui::TouchPhase::Cancel,
        pos: initial.rect.center(),
        force: None,
    }]);
    assert!(!cancelled.clicked() && !cancelled.changed());
    assert!(held().is_none());
    let stale = draw(vec![up]);
    assert!(!stale.clicked() && !stale.changed() && held().is_none());
    let fresh = draw(click(initial.rect, 0.5));
    assert!(fresh.clicked() && fresh.changed() && held().is_none());
    assert_eq!(color.s, 50.);
}

#[test]
fn narrow_slots_never_expand_or_reverse_thumb_travel() {
    for (available, requested, width) in [
        (0., None, 0.),
        (12., Some(160.), 12.),
        (160., Some(20.), 20.),
        (HEIGHT, None, HEIGHT),
        (32., None, 32.),
        (51., None, 51.),
    ] {
        let ctx = Context::default();
        let mut color = Hsv::new(0., 100., 80.);
        let mut draw = |events| {
            let (hit, output) = frame(&ctx, events, |ui| {
                let area = Rect::from_min_size(Pos2::ZERO, vec2(available, HEIGHT));
                let mut row = ui.new_child(egui::UiBuilder::new().max_rect(area));
                let mut slider = ColorSlider::hsv(&mut color, HsvChannel::Value);
                if let Some(width) = requested {
                    slider = slider.width(width);
                }
                row.add(slider)
            });
            for shape in ctx.tessellate(output.shapes, output.pixels_per_point) {
                if let egui::epaint::Primitive::Mesh(m) = shape.primitive {
                    assert!(m.is_valid() && m.vertices.iter().all(|v| v.pos.is_finite()));
                }
            }
            (hit, color.v)
        };
        let (hit, value) = draw(vec![]);
        assert_eq!(hit.rect.width(), width);
        assert_eq!(value, 80.);
        if width == 0. {
            assert!(!hit.sense.is_focusable());
            continue;
        }
        let mut down = click(hit.rect, 0.5);
        let _ = down.pop();
        draw(down);
        let beyond = hit.rect.right_center() + vec2(30., 0.);
        let (hit, value) = draw(vec![Event::PointerMoved(beyond)]);
        assert!(hit.changed());
        assert_eq!(value, if width <= HEIGHT { 0. } else { 100. });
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
