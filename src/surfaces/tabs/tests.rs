// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{CentralPanel, Context, Event, Frame, PointerButton, RawInput, pos2};

const LABELS: [&str; 6] = ["One", "Two", "Three", "Four", "Five", "Six"];

struct Scene {
    ctx: Context,
    width: f32,
    selected: usize,
    contour: bool,
    rtl: bool,
}

impl Default for Scene {
    fn default() -> Self {
        let ctx = Context::default();
        Palette::LIGHT.apply(&ctx);
        Self {
            ctx,
            width: 300.,
            selected: 0,
            contour: true,
            rtl: false,
        }
    }
}
impl Scene {
    fn frame(&mut self, time: f64, events: Vec<Event>) -> (Response, State) {
        let mut response = None;
        let _ = self.ctx.run(
            RawInput {
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let dir = if self.rtl {
                        Layout::right_to_left(Align::Min)
                    } else {
                        Layout::left_to_right(Align::Min)
                    };
                    ui.with_layout(dir, |ui| {
                        let mut row = TabRow::new(&mut self.selected, &LABELS).width(self.width);
                        if !self.contour {
                            row = row.plain();
                        }
                        response = Some(ui.add(row));
                    });
                });
            },
        );
        let hit = response.unwrap();
        let state = self.ctx.data(|d| d.get_temp::<State>(hit.id)).unwrap();
        (hit, state)
    }
}

#[test]
fn minimum_width_makes_the_contour_row_scroll_and_resize_recenters() {
    let mut scene = Scene {
        selected: 4,
        ..Default::default()
    };
    let (hit, initial) = scene.frame(0., vec![]);
    assert_eq!(initial.layout.item, 62.);
    assert_eq!(initial.layout.max_scroll(), 107.);
    assert_eq!(initial.offset, 107.);
    assert_eq!(hit.rect.size(), vec2(300., 45.));
    scene.width = 420.;
    let (hit, wide) = scene.frame(0.1, vec![]);
    assert_eq!(wide.offset, 0.);
    assert!((wide.layout.extent() - 410.).abs() < 0.001);
    assert_eq!(hit.rect.width(), 420.);
    scene.width = 260.;
    scene.selected = 2;
    let (_, narrow) = scene.frame(0.2, vec![]);
    assert_eq!(narrow.offset, 40.);
}

#[test]
fn only_contour_indicator_animates_and_retargeting_keeps_the_current_position() {
    for contour in [true, false] {
        let mut scene = Scene {
            contour,
            ..Default::default()
        };
        scene.frame(0., vec![]);
        scene.selected = 4;
        let (_, start) = scene.frame(1., vec![]);
        assert_eq!(start.indicator, if contour { 0. } else { 4. });
        let (_, half) = scene.frame(1.1, vec![]);
        assert_eq!(half.indicator, if contour { 2. } else { 4. });
        scene.selected = 1;
        let (_, reversed) = scene.frame(1.1, vec![]);
        assert_eq!(reversed.indicator, if contour { 2. } else { 1. });
        let (_, end) = scene.frame(1.3, vec![]);
        assert_eq!(end.indicator, 1.);
    }
}

#[test]
fn key_navigation_can_reveal_the_last_item_and_rtl_arrows_follow_the_screen() {
    for rtl in [false, true] {
        let mut scene = Scene {
            rtl,
            ..Default::default()
        };
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        let (hit, start) = scene.frame(0., vec![]);
        assert_eq!(start.offset, if rtl { 107. } else { 0. });
        let key = |key| Event::Key {
            key,
            pressed: true,
            repeat: false,
            physical_key: None,
            modifiers: Modifiers::NONE,
        };
        scene
            .ctx
            .memory_mut(|m| m.request_focus(hit.id.with(0_usize)));
        scene.frame(0.05, vec![]);
        scene.frame(0.1, vec![key(Key::End)]);
        assert_eq!(scene.selected, 5);
        let (_, last) = scene.frame(0.15, vec![]);
        assert_eq!(last.offset, if rtl { 0. } else { 107. });
        scene.frame(
            0.2,
            vec![key(if rtl { Key::ArrowRight } else { Key::ArrowLeft })],
        );
        assert_eq!(scene.selected, 4);
    }
}

#[test]
fn drag_scrolls_the_strip_without_selecting_the_tab_under_the_finger() {
    let mut scene = Scene::default();
    let (hit, _) = scene.frame(0., vec![]);
    let start = pos2(hit.rect.right() - 20., hit.rect.center().y);
    let end = start - vec2(95., 0.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    scene.frame(0.1, vec![Event::PointerMoved(start), button(start, true)]);
    scene.frame(0.15, vec![Event::PointerMoved(end)]);
    let (_, state) = scene.frame(0.2, vec![button(end, false)]);
    assert!(state.offset > 0.);
    assert_eq!(scene.selected, 0);
}
