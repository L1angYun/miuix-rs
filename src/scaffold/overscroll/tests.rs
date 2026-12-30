// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{ScrollBoundary, scaffold::damping, take_haptic_events};
use egui::{
    CentralPanel, Context, Event, Frame, MouseWheelUnit, PointerButton, Pos2, RawInput, pos2, vec2,
};

struct Scene {
    ctx: Context,
    size: Vec2,
    now: f64,
}

impl Scene {
    fn new() -> Self {
        Self {
            ctx: Context::default(),
            size: vec2(400., 600.),
            now: 0.,
        }
    }

    fn frame<const H: bool>(&mut self, events: Vec<Event>) -> OverscrollAreaOutput<Pos2> {
        let size = self.size;
        self.draw(events, |ui| {
            OverscrollArea::<H>::default()
                .id_salt("axis")
                .scroll_bar(ScrollBar::<H>::new().fade(false))
                .show(ui, |list| {
                    if H {
                        list.set_min_width(size.x + 80.);
                    } else {
                        list.set_min_height(size.y + 80.);
                    }
                    list.min_rect().min
                })
        })
    }

    fn draw<R>(&mut self, events: Vec<Event>, mut draw: impl FnMut(&mut Ui) -> R) -> R {
        let mut result = None;
        self.now += 1. / 60.;
        let _ = self.ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.now),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    result = Some(draw(ui));
                });
            },
        );
        result.unwrap()
    }

    fn press<const H: bool>(&mut self) {
        self.frame::<H>(vec![]);
        let at = point::<H>(220.);
        self.frame::<H>(vec![Event::PointerMoved(at), button(at, true)]);
    }
}

fn point<const H: bool>(x: f32) -> Pos2 {
    if H { pos2(x, 100.) } else { pos2(100., x) }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Default::default(),
    }
}

fn wheel(delta: Vec2) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta,
        modifiers: Default::default(),
    }
}

#[test]
fn disabling_layer_clipping_preserves_only_cross_axis_decoration() {
    fn check<const H: bool>() {
        let mut s = Scene::new();
        let axis = usize::from(!H);
        let cross = 1 - axis;
        let center = pos2(200., 300.);
        let view = Rect::from_center_size(center, Vec2::splat(120.));
        let parent = view.expand(12.);
        let mut draw = |events, clip: Option<bool>| {
            s.draw(events, |ui| {
                let mut panel = ui.new_child(UiBuilder::new().max_rect(view));
                panel.shrink_clip_rect(parent);
                let mut area = OverscrollArea::<H>::default().id_salt("decoration");
                if let Some(clip) = clip {
                    area = area.clip_to_bounds(clip);
                }
                area.show(&mut panel, |list| {
                    let mut size = view.size();
                    size[axis] *= 3.;
                    list.set_min_size(size);
                    list.clip_rect()
                })
            })
        };
        let clipped = draw(vec![], None);
        assert_eq!(clipped.scroll.inner, view);
        let open = draw(vec![], Some(false));
        let mut expected = view;
        expected.min[cross] = parent.min[cross];
        expected.max[cross] = parent.max[cross];
        assert_eq!(open.scroll.inner, expected);
        draw(
            vec![Event::PointerMoved(center), button(center, true)],
            Some(false),
        );
        let mut pressed = center;
        pressed[axis] += 36.;
        let dragged = draw(vec![Event::PointerMoved(pressed)], Some(false));
        let shift = dragged.overscroll_offset.round_ties_even();
        assert!(shift > 2.);
        expected.min[axis] += shift;
        assert_eq!(dragged.scroll.inner, expected);
        assert_eq!(dragged.scroll.inner_rect, view);
        let clipped = draw(vec![], Some(true));
        assert_eq!(clipped.overscroll_offset, dragged.overscroll_offset);
        assert_eq!(clipped.scroll.inner, expected.intersect(view));
    }
    check::<false>();
    check::<true>();
}

#[test]
fn rtl_mirrors_the_row_and_logical_offset_but_keeps_physical_stretch() {
    let mut s = Scene::new();
    let mut draw = |events| {
        s.draw(events, |ui| {
            crate::scaffold::Scaffold::new()
                .right_to_left(true)
                .show(ui, |ui| {
                    OverscrollArea::horizontal()
                        .scroll_bar(ScrollBar::new().fade(false))
                        .show(ui, |row| {
                            assert!(row.layout().prefer_right_to_left());
                            row.set_min_width(480.);
                            row.min_rect().right()
                        })
                })
                .inner
        })
    };
    assert_eq!(draw(vec![]).scroll.inner, 400.);
    let at = pos2(150., 100.);
    let wheel = draw(vec![Event::PointerMoved(at), wheel(vec2(4., 0.))]);
    assert_eq!(wheel.scroll.state.offset, vec2(4., 0.));
    assert_eq!(draw(vec![button(at, true)]).scroll.inner, 404.);
    let held = draw(vec![Event::PointerMoved(at + vec2(40., 0.))]);
    assert_eq!(held.scroll.state.offset, vec2(44., 0.));
    assert_eq!(held.scroll.inner, 444.);
    let held = draw(vec![Event::PointerMoved(at - vec2(44., 0.))]);
    assert_eq!(held.scroll.state.offset, Vec2::ZERO);
    assert_eq!(held.overscroll_offset, -damping(40., 400.));
    assert_eq!(
        held.scroll.inner,
        400. + held.overscroll_offset.round_ties_even()
    );
}

#[test]
fn a_nested_row_and_refresh_list_commit_to_one_axis_for_the_whole_drag() {
    use crate::scaffold::PullToRefresh;

    let at = pos2(200., 120.);
    for (first, last, expected) in [
        (pos2(165., 118.), pos2(165., 40.), vec2(35., 0.)),
        (pos2(198., 80.), pos2(95., 80.), vec2(0., 40.)),
    ] {
        let mut s = Scene::new();
        let mut draw = |events| {
            s.draw(events, |ui| {
                let mut refreshing = false;
                let out = PullToRefresh::new(&mut refreshing)
                    .scroll_bar(None)
                    .show(ui, |list| {
                        let row = list.allocate_ui(vec2(400., 240.), |ui| {
                            OverscrollArea::horizontal().show(ui, |row| row.set_min_width(800.))
                        });
                        list.set_min_height(1000.);
                        row.inner.scroll.state.offset.x
                    });
                assert_eq!(out.state.phase, RefreshState::Idle);
                vec2(out.scroll.inner, out.scroll.state.offset.y)
            })
        };
        draw(vec![]);
        draw(vec![Event::PointerMoved(at), button(at, true)]);
        let moved = draw(vec![Event::PointerMoved(first), Event::PointerMoved(last)]);
        assert_eq!(moved, expected);
        assert_eq!(draw(vec![button(last, false)]), expected);
    }
}

#[test]
fn a_full_size_nested_row_handles_sideways_motion_even_when_the_parent_wins_hit_testing() {
    let mut s = Scene::new();
    let mut draw = |events| {
        s.draw(events, |ui| {
            let out = OverscrollArea::vertical().show(ui, |list| {
                OverscrollArea::horizontal().show(list, |row| row.set_min_width(800.))
            });
            assert_eq!(out.overscroll_offset, 0.);
            out.scroll.inner.scroll.state.offset.x
        })
    };
    let at = pos2(180., 120.);
    draw(vec![]);
    draw(vec![Event::PointerMoved(at), button(at, true)]);
    assert_eq!(draw(vec![Event::PointerMoved(pos2(80., 128.))]), 100.);
}

#[test]
fn nested_rebound_only_stops_when_its_axis_takes_over() {
    for horizontal in [false, true] {
        let mut scene = Scene::new();
        let mut draw = |events| {
            scene.draw(events, |ui| {
                let list = OverscrollArea::vertical().show(ui, |list| {
                    let row = list.allocate_ui(vec2(400., 240.), |ui| {
                        OverscrollArea::horizontal().show(ui, |row| row.set_min_width(800.))
                    });
                    list.set_min_height(1000.);
                    row.inner
                });
                (list.scroll.state.offset.y, list.scroll.inner)
            })
        };
        let start = pos2(160., 120.);
        let edge = pos2(230., 120.);
        draw(vec![]);
        draw(vec![Event::PointerMoved(start), button(start, true)]);
        draw(vec![Event::PointerMoved(edge)]);
        for _ in 0..8 {
            draw(vec![]);
        }
        let (_, released) = draw(vec![button(edge, false)]);
        assert!(released.rebounding);
        draw(vec![button(edge, true)]);
        for _ in 0..3 {
            draw(vec![]);
        }
        let (_, held) = draw(vec![]);
        assert!(held.rebounding);
        assert!((8.0..released.overscroll_offset).contains(&held.overscroll_offset));
        if horizontal {
            // A late reversal must start at the visible position, not the
            // larger offset from the initial press.
            let (y, row) = draw(vec![Event::PointerMoved(edge - vec2(8., 0.))]);
            assert_eq!(y, 0.);
            assert!(row.scrolling && !row.rebounding);
            assert!((0.0..held.overscroll_offset).contains(&row.overscroll_offset));
        } else {
            let (y, row) = draw(vec![Event::PointerMoved(edge - vec2(0., 40.))]);
            assert_eq!(y, 40.);
            assert!(row.rebounding && !row.scrolling);
            assert!(row.overscroll_offset < held.overscroll_offset);
            for _ in 0..80 {
                draw(vec![]);
            }
            let (y, row) = draw(vec![]);
            assert_eq!((y, row.overscroll_offset), (40., 0.));
            assert!(!row.rebounding);
        }
        assert!(take_haptic_events(&scene.ctx).is_empty());
    }
}

#[test]
fn a_controlled_list_keeps_momentum_until_an_external_jump() {
    let mut s = Scene::new();
    let mut draw = |offset, events| {
        s.draw(events, |ui| {
            OverscrollArea::vertical()
                .scroll_offset(offset)
                .show(ui, |list| {
                    list.set_min_height(1600.);
                    list.min_rect().top()
                })
        })
    };
    let at = pos2(100., 320.);
    let end = at - vec2(0., 40.);
    draw(100., vec![]);
    draw(100., vec![Event::PointerMoved(at), button(at, true)]);
    let released = draw(100., vec![Event::PointerMoved(end), button(end, false)]);
    assert_eq!(released.scroll.inner, -140.);
    assert!(released.scrolling);
    let coast = draw(released.scroll.state.offset.y, vec![]);
    assert!(coast.scroll.state.offset.y > released.scroll.state.offset.y);
    assert!(coast.scrolling);
    let jump = draw(20., vec![]);
    assert_eq!(jump.scroll.inner, -20.);
    assert!(!jump.scrolling);
    let moved = draw(20., vec![wheel(vec2(0., -3.))]);
    assert_eq!(moved.wheel_delta, 3.);
    assert_eq!(moved.scroll.inner, -20.);
    assert_eq!(moved.scroll.state.offset.y, 23.);
}

#[test]
fn a_hidden_fling_stops_before_the_first_impact() {
    let mut s = Scene::new();
    s.press::<false>();
    let end = point::<false>(180.);
    s.frame::<false>(vec![Event::PointerMoved(end), button(end, false)]);
    for _ in 0..5 {
        let hidden = s.draw(vec![], |ui| {
            ui.shrink_clip_rect(Rect::from_min_max(pos2(0., 700.), pos2(400., 900.)));
            OverscrollArea::vertical()
                .id_salt("axis")
                .scroll_bar(ScrollBar::new())
                .show(ui, |list| list.set_min_height(680.))
        });
        assert_eq!(hidden.scroll.state.offset.y, 40.);
        assert!(!hidden.rebounding);
    }
    assert!(take_haptic_events(&s.ctx).is_empty());
    assert!(!s.ctx.has_requested_repaint());
    assert_eq!(s.frame::<false>(vec![]).scroll.state.offset.y, 40.);
}

#[test]
fn nested_wheel_returns_only_unused_distance_and_keeps_the_other_axis() {
    let mut s = Scene::new();
    s.ctx
        .style_mut(|style| style.always_scroll_the_only_direction = true);
    let mut draw = |events| {
        s.draw(events, |ui| {
            let outer = OverscrollArea::vertical().show(ui, |list| {
                let inner = list.allocate_ui(vec2(400., 200.), |ui| {
                    OverscrollArea::vertical().show(ui, |child| child.set_min_height(202.))
                });
                list.set_min_height(1000.);
                inner.inner.scroll.state.offset.y
            });
            (
                outer.scroll.inner,
                outer.scroll.state.offset.y,
                ui.input(|i| i.smooth_scroll_delta),
            )
        })
    };
    draw(vec![]);
    let after = draw(vec![
        Event::PointerMoved(pos2(100., 100.)),
        wheel(vec2(-3., -5.)),
    ]);
    assert_eq!(after, (2., 3., vec2(-3., 0.)));
}

#[test]
fn a_descendant_control_keeps_its_drag_and_refresh_blocks_the_nested_row() {
    use crate::scaffold::PullToRefresh;
    for busy in [false, true] {
        let mut s = Scene::new();
        s.ctx.style_mut(|style| style.animation_time = 0.);
        let mut draw = |events| {
            s.draw(events, |ui| {
                let mut refreshing = busy;
                let out = PullToRefresh::new(&mut refreshing)
                    .scroll_bar(None)
                    .show(ui, |list| {
                        let result = list.allocate_ui(vec2(400., 240.), |ui| {
                            OverscrollArea::horizontal().show(ui, |row| {
                                row.set_min_width(800.);
                                !busy
                                    && row
                                        .allocate_response(vec2(280., 160.), Sense::drag())
                                        .dragged()
                            })
                        });
                        list.set_min_height(1000.);
                        result.inner
                    });
                assert_eq!(out.scroll.state.offset, Vec2::ZERO);
                assert_eq!(out.scroll.inner.scroll.state.offset, Vec2::ZERO);
                out.scroll.inner.scroll.inner
            })
        };
        let at = pos2(160., 120.);
        draw(vec![]);
        draw(vec![Event::PointerMoved(at), button(at, true)]);
        let moved = draw(vec![Event::PointerMoved(pos2(90., 90.))]);
        assert_eq!(moved, !busy);
    }
}

#[test]
fn reversals_unwind_raw_distance_before_scrolling_to_the_other_edge() {
    fn check<const H: bool>() {
        let mut s = Scene::new();
        let axis = usize::from(!H);
        let range = s.size[axis];
        let bounds = Rect::from_min_size(Pos2::ZERO, s.size);
        s.press::<H>();
        for (x, offset, stretch) in [
            (260., 0., damping(40., range)),
            (240., 0., damping(20., range)),
            (200., 20., 0.),
            (80., 80., -damping(60., range)),
        ] {
            let out = s.frame::<H>(vec![Event::PointerMoved(point::<H>(x))]);
            assert_eq!(out.scroll.inner_rect, bounds);
            assert_eq!(out.scroll.state.offset[axis], offset);
            assert_eq!(out.scroll.state.offset[1 - axis], 0.);
            assert_eq!(out.overscroll_offset, stretch);
            assert_eq!(out.scroll.inner[axis], stretch.round_ties_even() - offset);
            assert_eq!(out.scroll.inner[1 - axis], 0.);
            assert!(!out.rebounding);
        }
        for _ in 0..4 {
            s.frame::<H>(vec![]);
        }
        let released = s.frame::<H>(vec![button(point::<H>(80.), false)]);
        assert!(released.rebounding);
        for _ in 0..80 {
            s.frame::<H>(vec![]);
            assert!(take_haptic_events(&s.ctx).is_empty());
        }
        let idle = s.frame::<H>(vec![]);
        assert_eq!(idle.overscroll_offset, 0.);
        assert!(!idle.rebounding);
        assert!(!s.ctx.has_requested_repaint());
    }
    check::<true>();
    check::<false>();
}

#[test]
fn fling_starts_one_spring_and_only_vertical_lists_emit_boundary_feedback() {
    fn check<const H: bool>() {
        let mut s = Scene::new();
        s.press::<H>();
        let at = point::<H>(180.);
        s.frame::<H>(vec![Event::PointerMoved(at), button(at, false)]);
        let mut contacts = vec![];
        let mut bounced = false;
        for _ in 0..80 {
            let out = s.frame::<H>(vec![]);
            bounced |= out.overscroll_offset < 0.;
            contacts.extend(take_haptic_events(&s.ctx));
        }
        assert!(bounced);
        if H {
            assert!(contacts.is_empty());
        } else {
            assert_eq!(contacts.len(), 1);
            assert_eq!(contacts[0].boundary, Some(ScrollBoundary::Bottom));
        }
    }
    check::<true>();
    check::<false>();
}

#[test]
fn resizing_updates_damping_and_switching_axis_drops_a_running_rebound() {
    let mut s = Scene::new();
    s.press::<true>();
    let pos = point::<true>(300.);
    let first = s.frame::<true>(vec![Event::PointerMoved(pos)]);
    assert_eq!(first.overscroll_offset, damping(80., 400.));
    s.size.x = 800.;
    let second = s.frame::<true>(vec![]);
    assert_eq!(second.overscroll_offset, damping(80., 800.));
    assert!(second.overscroll_offset > first.overscroll_offset);
    assert!(s.frame::<true>(vec![button(pos, false)]).rebounding);
    let vertical = s.frame::<false>(vec![]);
    assert_eq!(vertical.overscroll_offset, 0.);
    let restored = s.frame::<true>(vec![]);
    assert_eq!(restored.overscroll_offset, 0.);
    assert!(!restored.rebounding);
}

#[test]
fn wheels_scroll_the_content_without_ever_stretching_it() {
    fn check<const H: bool>() {
        let mut s = Scene::new();
        s.frame::<H>(vec![]);
        let axis = usize::from(!H);
        for (amount, expected) in [(4., 0.), (-4., 4.)] {
            let mut delta = Vec2::ZERO;
            delta[axis] = amount;
            let out = s.frame::<H>(vec![
                Event::PointerMoved(point::<H>(100.)),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta,
                    modifiers: Default::default(),
                },
            ]);
            assert_eq!(out.overscroll_offset, 0.);
            assert_eq!(out.scroll.state.offset[axis], expected);
            assert!(!out.rebounding);
        }
    }
    check::<true>();
    check::<false>();
}
