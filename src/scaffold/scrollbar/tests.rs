// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Context, Event, Frame, Pos2, RawInput, Shape};

#[derive(Default)]
struct Scene {
    ctx: Context,
    now: f64,
    offset: f32,
}

impl Scene {
    fn step<const H: bool>(
        &mut self,
        bar: ScrollBar<H>,
        span: f32,
        dt: f64,
        events: Vec<Event>,
    ) -> (Response, Option<(Rect, Color32)>) {
        self.now += dt;
        let mut response = None;
        let out = self.ctx.run(
            RawInput {
                time: Some(self.now),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600., 600.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let mut adapter = ScrollOffsetAdapter::new(&mut self.offset, 1000., span);
                        let view = ScrollBar::<H>::bounds(0., 0., span, 120.);
                        response = bar.attach_adapter(ui, Id::new("test"), view, &mut adapter);
                    });
            },
        );
        let thumb = out.shapes.iter().rev().find_map(|s| match &s.shape {
            Shape::Path(p) => Some((Rect::from_points(&p.points), p.fill)),
            _ => None,
        });
        (response.unwrap(), thumb)
    }
}

fn press(pos: Pos2) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        },
    ]
}

#[test]
fn resizing_a_held_thumb_recomputes_the_scale_for_both_axes_and_directions() {
    fn run<const H: bool>(rtl: bool) {
        let mut scene = Scene::default();
        let bar = ScrollBar::<H>::new().right_to_left(rtl).fade(false);
        let at = |moved: f32| {
            if H {
                pos2(if rtl { 180. - moved } else { 20. + moved }, 114.)
            } else {
                pos2(if rtl { 6. } else { 114. }, 20. + moved)
            }
        };
        scene.step(bar, 200., 0., vec![]);
        scene.step(bar, 200., 0.1, press(at(0.)));
        scene.step(bar, 300., 0.01, vec![]);
        scene.step(bar, 300., 0.3, vec![]);
        assert_eq!(scene.offset, 0.);
        scene.step(bar, 300., 0.02, vec![Event::PointerMoved(at(11.))]);
        assert!(
            (scene.offset - 70.).abs() < 0.001,
            "drag offset {}",
            scene.offset
        );
        scene.offset = 110.;
        scene.step(bar, 300., 0.02, vec![]);
        assert_eq!(scene.offset, 110.);
        scene.step(bar, 300., 0.02, vec![Event::PointerMoved(at(22.))]);
        assert!((scene.offset - 180.).abs() < 0.001);
    }
    for rtl in [false, true] {
        run::<true>(rtl);
        run::<false>(rtl);
    }
}

#[test]
fn only_main_axis_padding_shortens_the_track() {
    let padding = Margin {
        left: 20,
        right: 30,
        top: 10,
        bottom: 16,
    };
    for rtl in [false, true] {
        let mut s = Scene::default();
        let bar = VerticalScrollBar::new()
            .right_to_left(rtl)
            .fade(false)
            .track_padding(padding);
        let (r, thumb) = s.step(bar, 300., 0., vec![]);
        let thumb = thumb.unwrap().0;
        assert_eq!((r.rect.top(), r.rect.bottom()), (10., 284.));
        assert_eq!(
            if rtl { r.rect.left() } else { r.rect.right() },
            if rtl { 0. } else { 120. }
        );
        let edge = if rtl {
            thumb.left()
        } else {
            120. - thumb.right()
        };
        assert!((edge - END_PADDING).abs() < 0.001);
        let bar = HorizontalScrollBar::new()
            .right_to_left(rtl)
            .fade(false)
            .track_padding(padding);
        let (r, thumb) = s.step(bar, 300., 0., vec![]);
        let thumb = thumb.unwrap().0;
        assert_eq!((r.rect.left(), r.rect.right()), (20., 270.));
        assert_eq!(r.rect.bottom(), 120.);
        assert!((thumb.bottom() + END_PADDING - 120.).abs() < 0.001);
        assert!((thumb.left() - if rtl { 195. } else { 20. }).abs() < 0.001);
    }
}

#[test]
fn enabling_fade_after_idle_starts_a_fresh_delay() {
    let mut s = Scene::default();
    let bar = VerticalScrollBar::new().thumb_color(Color32::WHITE);
    s.step(bar.fade(false), 200., 0., vec![]);
    assert_eq!(s.step(bar, 200., 5., vec![]).1.unwrap().1.a(), 255);
    assert_eq!(s.step(bar, 200., 0.99, vec![]).1.unwrap().1.a(), 255);
    assert!(s.step(bar, 200., 0.52, vec![]).1.is_none());
}

#[test]
fn focused_bar_fades_after_hover_and_keyboard_changes_reveal_it_again() {
    let mut s = Scene::default();
    let bar = VerticalScrollBar::new().thumb_color(Color32::WHITE);
    let (r, thumb) = s.step(bar, 200., 0., vec![]);
    assert!(thumb.is_none());
    r.request_focus();
    s.step(bar, 200., 0.02, vec![Event::PointerMoved(pos2(115., 40.))]);
    s.step(bar, 200., 0.3, vec![Event::PointerGone]);
    let (_, thumb) = s.step(bar, 200., 1.25, vec![]);
    let (r, after) = s.step(bar, 200., 0.3, vec![]);
    assert!(r.has_focus(), "focus must remain on the scrollbar");
    assert!(
        after.is_none(),
        "thumb after fade: {after:?}, midpoint {thumb:?}"
    );
    assert!((55..=59).contains(&thumb.unwrap().1.a()));
    let (r, thumb) = s.step(
        bar,
        200.,
        0.1,
        vec![Event::Key {
            key: Key::End,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    assert!(r.changed());
    assert_eq!(s.offset, 800.);
    assert_eq!(thumb.unwrap().1.a(), 255);
}

#[test]
fn length_follows_the_150ms_tween_and_snaps_subpixel_changes() {
    let mut s = Scene::default();
    let bar = VerticalScrollBar::new().fade(false);
    s.step(bar, 200., 0., vec![]);
    let (_, thumb) = s.step(bar, 201., 0.01, vec![]);
    assert!((thumb.unwrap().0.height() - 40.401).abs() < 0.002);
    s.step(bar, 300., 0.01, vec![]);
    let (_, thumb) = s.step(bar, 300., 0.075, vec![]);
    let expected = 40.401 + (90. - 40.401) * 0.77556;
    assert!((thumb.unwrap().0.height() - expected).abs() < 0.02);
}

#[test]
fn adapter_clamps_and_reverses_offsets() {
    let mut x = 20.;
    let mut adapter = ScrollOffsetAdapter::new(&mut x, 500., 100.).reverse_layout(true);
    assert_eq!(adapter.max_scroll_offset(), 400.);
    assert_eq!(adapter.scroll_offset(), 380.);
    adapter.scroll_to(150.);
    assert_eq!(adapter.scroll_offset(), 150.);
    adapter.scroll_to(-10.);
    assert_eq!(x, 400.);
}

#[test]
fn invalid_or_fitting_content_has_no_scroll_range() {
    for (content, viewport) in [
        (50., 100.),
        (100., 0.),
        (f32::INFINITY, 10.),
        (100., f32::NAN),
    ] {
        let mut x = 0.;
        let mut adapter = ScrollOffsetAdapter::new(&mut x, content, viewport);
        assert_eq!(adapter.max_scroll_offset(), 0.);
        adapter.scroll_to(30.);
        assert_eq!(x, 0.);
    }
}

#[test]
fn residual_distance_is_in_track_pixels_while_the_thumb_length_changes() {
    let track = Track {
        start: 0.,
        span: 200.,
        length: 40.,
        max: 800.,
        rtl: false,
    };
    let (mut drag, mut offset) = track.grab(180., 800., false).unwrap();
    offset = drag.target(210., track, offset);
    assert_eq!(offset, 800.);
    let resized = Track {
        span: 300.,
        length: 90.,
        max: 700.,
        ..track
    };
    assert_eq!(drag.target(190., resized, 700.), 700.);
    // 30 overshot, 20 returned. Only 11 of the next 21 can scroll.
    assert_eq!(drag.target(169., resized, 700.), 630.);
}

#[test]
fn drag_updates_come_from_move_events_not_the_lift_coordinate() {
    let mut s = Scene::default();
    let bar = VerticalScrollBar::new().fade(false);
    s.step(bar, 200., 0., vec![]);
    s.step(bar, 200., 0.02, press(pos2(114., 20.)));
    s.step(bar, 200., 0.02, vec![Event::PointerMoved(pos2(114., 40.))]);
    let lift = Event::PointerButton {
        pos: pos2(114., 53.),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    };
    s.step(
        bar,
        200.,
        0.02,
        vec![Event::PointerMoved(pos2(114., 50.)), lift],
    );
    assert_eq!(s.offset, 150.);
}

#[test]
fn cancellation_stops_a_drag_until_a_new_press() {
    let mut s = Scene::default();
    let bar = VerticalScrollBar::new().fade(false);
    s.step(bar, 200., 0., vec![]);
    s.step(bar, 200., 0.02, press(pos2(114., 20.)));
    s.step(bar, 200., 0.02, vec![Event::PointerMoved(pos2(114., 40.))]);
    assert_eq!(s.offset, 100.);
    s.step(
        bar,
        200.,
        0.02,
        vec![
            Event::WindowFocused(false),
            Event::PointerMoved(pos2(114., 60.)),
        ],
    );
    s.step(
        bar,
        200.,
        0.02,
        vec![
            Event::WindowFocused(true),
            Event::PointerMoved(pos2(114., 80.)),
        ],
    );
    assert_eq!(s.offset, 100.);
}

#[test]
fn a_thumb_longer_than_its_original_span_consumes_no_scroll_or_delayed_jump() {
    let track = Track {
        start: 0.,
        span: 200.,
        length: 40.,
        max: 800.,
        rtl: false,
    };
    let (mut drag, offset) = track.grab(20., 0., false).unwrap();
    let resized = Track {
        span: 500.,
        length: 250.,
        max: 500.,
        ..track
    };
    assert_eq!(drag.target(100., resized, offset), 0.);
    assert_eq!(drag.target(105., track, offset), 25.);
}

#[test]
fn track_click_centers_and_touch_requires_the_thumb() {
    let track = Track {
        start: 10.,
        span: 200.,
        length: 40.,
        max: 800.,
        rtl: false,
    };
    assert!(track.grab(110., 0., true).is_none());
    let (mut drag, offset) = track.grab(110., 0., false).unwrap();
    assert_eq!(drag.target(110., track, offset), 400.);
    assert_eq!(drag.target(250., track, 400.), 800.);
    assert_eq!(drag.target(200., track, 800.), 800.);
    assert_eq!(drag.target(180., track, 800.), 750.);

    let rtl = Track { rtl: true, ..track };
    assert_eq!(rtl.thumb_start(0.), 170.);
    assert_eq!(rtl.thumb_start(800.), 10.);
    let (mut drag, offset) = rtl.grab(180., 0., true).unwrap();
    assert_eq!(drag.target(160., rtl, offset), 100.);
}
