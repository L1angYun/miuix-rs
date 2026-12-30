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

#[cfg(target_os = "windows")]
mod windows_wheel {
    use super::*;

    fn line(y: f32) -> Event {
        Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0., y),
            modifiers: Default::default(),
        }
    }

    fn draw(scene: &mut Scene, events: Vec<Event>) -> f32 {
        scene.draw(events, |ui| {
            let out = OverscrollArea::vertical().line_wheel().show(ui, |list| {
                list.set_min_height(3000.);
            });
            assert_eq!(out.overscroll_offset, 0.);
            out.scroll.state.offset.y
        })
    }

    fn start(height: f32) -> Scene {
        let mut scene = Scene::new();
        scene.size.y = height;
        draw(&mut scene, vec![Event::PointerMoved(pos2(80., 80.))]);
        scene
    }

    #[test]
    fn three_lines_and_fractional_lines_use_the_measured_viewport_once() {
        for (height, target) in [(600., 90.), (800., 120.), (1200., 180.)] {
            for amount in [3., 1.5, 0.5] {
                let mut scene = start(height);
                assert_eq!(draw(&mut scene, vec![line(-amount)]), 6.);
                for _ in 0..30 {
                    draw(&mut scene, vec![]);
                }
                let offset = draw(&mut scene, vec![]);
                assert!(
                    (offset - target * amount / 3.).abs() < 0.001,
                    "height={height} lines={amount} offset={offset}"
                );
            }
        }
    }

    #[test]
    fn disabling_stretch_keeps_an_in_flight_line_wheel_animation() {
        let mut scene = start(600.);
        assert_eq!(draw(&mut scene, vec![line(-3.)]), 6.);
        for _ in 0..30 {
            scene.draw(vec![], |ui| {
                let out = OverscrollArea::vertical()
                    .line_wheel()
                    .overscroll_enabled(false)
                    .show(ui, |list| list.set_min_height(3000.));
                assert!(!out.rebounding);
                assert_eq!(out.overscroll_offset, 0.);
            });
        }
        assert!((draw(&mut scene, vec![]) - 90.).abs() < 0.001);
    }

    #[test]
    fn point_input_does_not_replay_the_previous_line_tail() {
        let mut scene = start(600.);
        assert_eq!(draw(&mut scene, vec![line(-1.5)]), 6.);
        let offset = draw(&mut scene, vec![wheel(vec2(0., -3.))]);
        assert!((offset - 9.).abs() < 0.001);
        for _ in 0..30 {
            assert!((draw(&mut scene, vec![]) - 9.).abs() < 0.001);
        }
        // Mixed batches stay native, including egui's default 40 pt/line.
        draw(&mut scene, vec![line(-0.5), wheel(vec2(0., -2.))]);
        for _ in 0..30 {
            draw(&mut scene, vec![]);
        }
        assert!((draw(&mut scene, vec![]) - 31.).abs() < 0.001);

        // At 60 Hz a half-line leaves ~13.63 points in egui. A 14 pt
        // reversal brings the combined residual below its one-point
        // cutoff. Account for the entire reversal even on that last tick.
        let start = draw(&mut scene, vec![line(-0.5)]);
        draw(&mut scene, vec![wheel(vec2(0., 14.))]);
        for _ in 0..30 {
            draw(&mut scene, vec![]);
        }
        assert!((draw(&mut scene, vec![]) - (start - 14.)).abs() < 0.001);

        // The immediate +3 can outweigh the first smoothed part of -4
        // even when both the raw total and the previous line are negative.
        let start = draw(&mut scene, vec![line(-0.5)]);
        let next = draw(&mut scene, vec![line(-0.1), wheel(vec2(0., 3.))]);
        assert!(next < start);
        for _ in 0..30 {
            draw(&mut scene, vec![]);
        }
        assert!((draw(&mut scene, vec![]) - (start + 1.)).abs() < 0.001);
    }

    #[test]
    fn a_later_list_cannot_reverse_wheel_input_spent_by_an_earlier_child() {
        for (direction, partial) in [(-1., false), (1., false), (-1., true), (1., true)] {
            let mut scene = Scene::new();
            scene.ctx.style_mut(|style| style.animation_time = 0.);
            for events in [
                vec![Event::PointerMoved(pos2(80., 80.))],
                vec![line(direction)],
            ] {
                scene.draw(events, |ui| {
                    OverscrollArea::vertical()
                        .id_salt("old")
                        .line_wheel()
                        .scroll_offset(100.)
                        .show(ui, |list| list.set_min_height(1800.));
                });
            }
            let (child, parent) = scene.draw(vec![line(direction)], |ui| {
                let outer = egui::ScrollArea::vertical()
                    .id_salt("parent")
                    .vertical_scroll_offset(100.)
                    .show(ui, |list| {
                        let change = if partial {
                            // A regular Miuix list reaches its limit after 18 pt.
                            let start = if direction > 0. { 18. } else { 100. };
                            list.allocate_ui(vec2(320., 300.), |ui| {
                                OverscrollArea::vertical()
                                    .scroll_offset(start)
                                    .show(ui, |rows| rows.set_min_height(418.))
                                    .wheel_delta
                            })
                            .inner
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("child")
                                .vertical_scroll_offset(100.)
                                .max_height(300.)
                                .show(list, |rows| rows.set_min_size(vec2(320., 900.)))
                                .state
                                .offset
                                .y
                                - 100.
                        };
                        assert_eq!(list.input(|i| i.smooth_scroll_delta.y != 0.), partial);
                        list.allocate_ui(vec2(320., 120.), |below| {
                            OverscrollArea::vertical()
                                .id_salt("later")
                                .line_wheel()
                                .show(below, |rows| rows.set_min_height(300.));
                        });
                        list.set_min_height(1800.);
                        change
                    });
                (outer.inner, outer.state.offset.y)
            });
            assert!(child * direction < 0.);
            assert_eq!(parent, 100.);
        }
    }

    #[test]
    fn nested_list_owns_a_line_only_if_it_can_move() {
        for (content_height, handoff, expected) in [
            (900., false, (45., 0.)),
            (302., false, (2., 0.)),
            (300., false, (0., 90.)),
            (302., true, (2., 30.)),
        ] {
            let mut scene = Scene::new();
            let mut draw = |events| {
                scene.draw(events, |ui| {
                    let outer = OverscrollArea::vertical()
                        .id_salt("outer")
                        .line_wheel()
                        .show(ui, |list| {
                            let rect = Rect::from_min_size(list.min_rect().min, vec2(400., 300.));
                            let mut child = list.new_child(UiBuilder::new().max_rect(rect));
                            let inner = OverscrollArea::vertical()
                                .id_salt("inner")
                                .line_wheel()
                                .show(&mut child, |rows| {
                                    rows.set_min_height(content_height);
                                });
                            list.set_min_height(1800.);
                            inner.scroll.state.offset.y
                        });
                    (outer.scroll.inner, outer.scroll.state.offset.y)
                })
            };
            draw(vec![Event::PointerMoved(pos2(80., 80.))]);
            draw(vec![line(-3.)]);
            if handoff {
                // The child just hit its end. A fresh line on the very
                // next frame uses the parent's 600 pt viewport, even
                // while egui is smoothing the previous child's line.
                assert_eq!(draw(vec![line(-0.5), line(-0.5)]), (2., 6.));
            }
            for _ in 0..30 {
                draw(vec![]);
            }
            let (inner, outer) = draw(vec![]);
            assert!((inner - expected.0).abs() < 0.001, "inner={inner}");
            assert!((outer - expected.1).abs() < 0.001, "outer={outer}");
        }
    }
}

fn record_offset(name: char) -> OverscrollObserver {
    OverscrollObserver::new(move |ctx, pixels| {
        // Dispatch must be outside the memory lock.
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Vec<(char, f32)>>(Id::NULL)
                .push((name, pixels))
        });
    })
}

fn offset_log(ctx: &Context) -> Vec<(char, f32)> {
    ctx.data_mut(|d| d.remove_temp(Id::NULL))
        .unwrap_or_default()
}

#[test]
fn pixel_changes_replay_the_last_raw_value_and_reset_old_receivers_once() {
    let mut scene = Scene::new();
    scene.ctx.set_pixels_per_point(2.);
    scene.draw(vec![], |_| ());
    let a = record_offset('a');
    let b = record_offset('b');
    let mut sample = |points, observer: Option<&OverscrollObserver>| {
        scene.draw(vec![], |ui| {
            let mut out = OverscrollArea::vertical().show(ui, |_| ());
            out.overscroll_offset = points;
            out.on_offset_changed(ui, observer);
        });
    };
    sample(0.25, Some(&a)); // 0.5 px ties to zero
    sample(0.875, Some(&a)); // 1.75 px
    sample(1.25, Some(&a.clone())); // 2.5 px still rounds to two
    sample(1., Some(&b));
    sample(1., None);
    sample(1., Some(&a));
    sample(-0.125, Some(&a));
    sample(0., Some(&a)); // subpixel residual must still reset
    sample(0., Some(&b)); // replacement replays even zero
    sample(-1., Some(&b));
    scene.draw(vec![], |_| ());
    scene.draw(vec![], |_| ());
    assert_eq!(
        offset_log(&scene.ctx),
        vec![
            ('a', 1.75),
            ('a', 0.),
            ('b', 1.75),
            ('b', 0.),
            ('a', 1.75),
            ('a', -0.25),
            ('a', 0.),
            ('b', 0.),
            ('b', -2.),
            ('b', 0.)
        ]
    );
}

#[test]
fn disabled_lists_detach_the_old_receiver_and_mount_without_replaying_zero() {
    let mut scene = Scene::new();
    let a = record_offset('a');
    let b = record_offset('b');
    let mut draw = |enabled, offset, observer: &OverscrollObserver| {
        scene.draw(vec![], |ui| {
            let mut out = OverscrollArea::vertical()
                .overscroll_enabled(enabled)
                .show(ui, |_| ());
            out.overscroll_offset = offset;
            out.on_offset_changed(ui, observer);
            out.on_offset_changed(ui, &observer.clone());
        });
    };
    draw(true, 3.25, &a);
    draw(true, 3.1, &a);
    draw(false, 0., &b);
    draw(false, 0., &a);
    draw(true, 0., &b);
    draw(true, 3.25, &b);
    draw(true, 3.1, &b);
    draw(true, 3.1, &a);
    scene.draw(vec![], |_| ());
    scene.draw(vec![], |ui| {
        let mut out = OverscrollArea::vertical().show(ui, |_| ());
        out.overscroll_offset = 3.25;
        out.on_offset_changed(ui, &a);
    });
    assert_eq!(
        offset_log(&scene.ctx),
        [
            ('a', 3.25),
            ('a', 0.),
            ('b', 3.25),
            ('b', 0.),
            ('a', 3.25),
            ('a', 0.),
            ('a', 3.25)
        ]
    );
}

#[test]
fn context_teardown_clears_a_pixel_receiver_only_after_the_last_handle() {
    use std::sync::{Arc, Mutex};
    let log = Arc::new(Mutex::new(Vec::new()));
    let observer = OverscrollObserver::from_pixels({
        let log = log.clone();
        move |pixels| log.lock().unwrap().push(pixels)
    });
    let mut scene = Scene::new();
    for offset in [3., 0.25, 0.1] {
        scene.draw(vec![], |ui| {
            let mut out = OverscrollArea::vertical().show(ui, |_| ());
            out.overscroll_offset = offset;
            out.on_offset_changed(ui, &observer);
        });
    }
    let last = scene.ctx.clone();
    drop(scene);
    assert_eq!(*log.lock().unwrap(), [3., 0.25]);
    drop(last);
    assert_eq!(*log.lock().unwrap(), [3., 0.25, 0.]);
}

#[test]
fn detach_all_uses_the_host_context_once_and_allows_a_new_attachment() {
    let mut scene = Scene::new();
    let observer = record_offset('a');
    for _ in 0..2 {
        scene.draw(vec![], |ui| {
            let mut out = OverscrollArea::vertical().show(ui, |_| ());
            out.overscroll_offset = -5.;
            out.on_offset_changed(ui, &observer);
        });
        OverscrollObserver::detach_all(&scene.ctx);
        OverscrollObserver::detach_all(&scene.ctx);
        assert_eq!(offset_log(&scene.ctx), [('a', -5.), ('a', 0.)]);
    }
}

#[test]
fn replacing_egui_memory_does_not_transfer_the_previous_hosts_observers() {
    let mut scene = Scene::new();
    let observer = record_offset('a');
    let draw = |scene: &mut Scene| {
        scene.draw(vec![], |ui| {
            let mut out = OverscrollArea::vertical().show(ui, |_| ());
            out.overscroll_offset = 2.;
            out.on_offset_changed(ui, &observer);
        });
    };
    draw(&mut scene);
    assert_eq!(offset_log(&scene.ctx), [('a', 2.)]);
    let copy = scene.ctx.memory(Clone::clone);
    let other = Scene::new();
    other.ctx.memory_mut(|m| *m = copy);
    OverscrollObserver::detach_all(&other.ctx);
    assert!(offset_log(&other.ctx).is_empty());
    // Replacing memory in the original context leaves the old end-pass
    // hook responsible for the previous receiver's final reset.
    scene.ctx.memory_mut(|m| m.data.clear());
    draw(&mut scene);
    assert_eq!(offset_log(&scene.ctx), [('a', 0.), ('a', 2.)]);
}

#[test]
fn reusing_a_listener_across_axes_resets_before_the_next_report() {
    let mut scene = Scene::new();
    let observer = record_offset('a');
    for horizontal in [false, true, true] {
        scene.draw(vec![], |ui| {
            let mut out = if horizontal {
                OverscrollArea::horizontal()
                    .id_salt("list")
                    .show(ui, |_| ())
            } else {
                OverscrollArea::vertical().id_salt("list").show(ui, |_| ())
            };
            out.overscroll_offset = if horizontal { -2. } else { 2. };
            out.on_offset_changed(ui, &observer);
        });
    }
    assert_eq!(offset_log(&scene.ctx), [('a', 2.), ('a', 0.), ('a', -2.)]);
}

#[test]
fn end_pass_can_register_the_next_observer_with_or_without_detaching_first() {
    use std::sync::{Arc, Mutex};
    for detach in [false, true] {
        let mut scene = Scene::new();
        let log = Arc::new(Mutex::new(Vec::new()));
        let replacement = OverscrollObserver::from_pixels({
            let log = log.clone();
            move |px| log.try_lock().unwrap().push(('b', px))
        });
        let observer = OverscrollObserver::new({
            let log = log.clone();
            move |ctx, px| {
                // A synchronous recursive reset would re-enter this application lock.
                let mut events = log.try_lock().unwrap();
                events.push(('a', px));
                if px != 0. {
                    if detach {
                        OverscrollObserver::detach_all(ctx);
                    }
                    let ui = Ui::new(ctx.clone(), Id::new("rebind"), UiBuilder::new());
                    observed_sample(&ui, "list", 7., &replacement);
                }
            }
        });
        scene.draw(vec![], |ui| observed_sample(ui, "list", 2., &observer));
        assert_eq!(log.lock().unwrap().len(), if detach { 2 } else { 1 });
        scene.draw(vec![], |_| ());
        assert_eq!(*log.lock().unwrap(), [('a', 2.), ('a', 0.), ('b', 7.)]);
        // The context destructor must see the new live sample, not the old owner.
        drop(scene);
        assert_eq!(
            *log.lock().unwrap(),
            [('a', 2.), ('a', 0.), ('b', 7.), ('b', 0.)]
        );
    }
}

fn observed_sample(ui: &Ui, key: &str, pixels: f32, observer: &OverscrollObserver) {
    let out = OverscrollAreaOutput {
        scroll: ScrollAreaOutput {
            inner: (),
            id: Id::new(key),
            state: Default::default(),
            content_size: Vec2::ZERO,
            inner_rect: Rect::NOTHING,
        },
        scrolling: false,
        wheel_delta: 0.,
        overscroll_offset: pixels / ui.pixels_per_point(),
        rebounding: false,
    };
    out.on_offset_changed(ui, observer);
}

#[test]
fn a_reset_can_cancel_a_replacement_before_its_first_notification() {
    let mut scene = Scene::new();
    let observer = OverscrollObserver::new(|ctx, px| {
        ctx.data_mut(|data| {
            data.get_temp_mut_or_default::<Vec<(char, f32)>>(Id::NULL)
                .push(('a', px))
        });
        if px == 0. {
            OverscrollObserver::detach_all(ctx);
        }
    });
    let replacement = record_offset('b');
    scene.draw(vec![], |ui| observed_sample(ui, "list", 2., &observer));
    scene.draw(vec![], |ui| observed_sample(ui, "list", 4., &replacement));
    OverscrollObserver::detach_all(&scene.ctx);
    assert_eq!(offset_log(&scene.ctx), [('a', 2.), ('a', 0.)]);
}

#[test]
fn releasing_a_silent_receiver_can_reenter_the_registry() {
    use std::sync::{Arc, Weak};
    struct Cleanup(Weak<Context>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if let Some(ctx) = self.0.upgrade() {
                OverscrollObserver::detach_all(&ctx);
            }
        }
    }
    let mut scene = Scene::new();
    let host = Arc::new(scene.ctx.clone());
    let cleanup = Cleanup(Arc::downgrade(&host));
    let idle = OverscrollObserver::new(move |_, _| {
        let _keep_alive = &cleanup;
    });
    scene.draw(vec![], |ui| observed_sample(ui, "list", 0., &idle));
    drop(idle);
    // The silent receiver's last reference goes away before the next report.
    let next = record_offset('b');
    scene.draw(vec![], |ui| observed_sample(ui, "list", 4., &next));
    assert_eq!(Arc::weak_count(&host), 0);
    assert!(offset_log(&scene.ctx).is_empty());
}

#[test]
fn detaching_during_delivery_only_resets_already_delivered_values() {
    use std::sync::{Arc, Mutex};
    let mut scene = Scene::new();
    let log = Arc::new(Mutex::new(Vec::new()));
    let observer = OverscrollObserver::new({
        let log = log.clone();
        move |ctx, px| {
            let mut events = log.try_lock().unwrap();
            events.push(px);
            OverscrollObserver::detach_all(ctx);
        }
    });
    scene.draw(vec![], |ui| {
        observed_sample(ui, "first", 3., &observer);
        observed_sample(ui, "second", 5., &observer);
    });
    // Map order is immaterial. The second list has not yet been reported.
    let events = log.lock().unwrap();
    assert_eq!(events.len(), 2);
    assert!([3., 5.].contains(&events[0]));
    assert_eq!(events[1], 0.);
}

#[test]
fn a_closed_child_callback_can_detach_the_root_and_register_its_replacement() {
    use egui::ViewportId;
    let ctx = Context::default();
    let child = ViewportId::from_hash_of("secondary");
    let root = record_offset('r');
    let replacement = record_offset('n');
    let closing = OverscrollObserver::new(move |ctx, pixels| {
        if pixels == 0. {
            OverscrollObserver::detach_all(ctx);
            let ui = Ui::new(ctx.clone(), Id::new("rebind"), UiBuilder::new());
            observed_sample(&ui, "shared", 9., &replacement);
        }
    });
    for (viewport_id, receiver) in [(ViewportId::ROOT, &root), (child, &closing)] {
        let mut raw = RawInput {
            viewport_id,
            ..Default::default()
        };
        raw.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| observed_sample(ui, "shared", 4., receiver));
        });
    }
    let _ = ctx.run(RawInput::default(), |_| {});
    assert_eq!(offset_log(&ctx), [('r', 4.), ('r', 0.), ('n', 9.)]);
}

#[test]
fn discarded_layout_does_not_publish_or_detach() {
    let mut scene = Scene::new();
    let observer = record_offset('a');
    for retry in [false, true] {
        scene.draw(vec![], |ui| {
            if retry && ui.ctx().current_pass_index() == 0 {
                ui.ctx().request_discard("retry without publishing");
                return;
            }
            let mut out = OverscrollArea::vertical().show(ui, |_| ());
            out.overscroll_offset = 3.;
            out.on_offset_changed(ui, &observer);
        });
    }
    assert_eq!(offset_log(&scene.ctx), [('a', 3.)]);
}

#[test]
fn closing_a_child_resets_only_that_viewports_observer() {
    use egui::ViewportId;
    let ctx = Context::default();
    let child = ViewportId::from_hash_of("second window");
    let root_observer = record_offset('r');
    let child_observer = record_offset('c');
    let draw = |viewport_id, child_open, observer: &OverscrollObserver| {
        let mut input = RawInput {
            viewport_id,
            ..Default::default()
        };
        if child_open {
            input.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
        }
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let mut list = OverscrollArea::vertical()
                    .id_salt("shared")
                    .show(ui, |_| ());
                list.overscroll_offset = 4.;
                list.on_offset_changed(ui, observer);
            });
        });
    };
    draw(ViewportId::ROOT, true, &root_observer);
    draw(child, true, &child_observer);
    draw(ViewportId::ROOT, true, &root_observer);
    assert_eq!(offset_log(&ctx), [('r', 4.), ('c', 4.)]);
    draw(ViewportId::ROOT, false, &root_observer);
    assert_eq!(offset_log(&ctx), [('c', 0.)]);
}

#[test]
fn observed_drag_and_spring_follow_physical_displacement_on_both_axes() {
    fn check<const H: bool>() {
        let mut scene = Scene::new();
        let observer = record_offset('x');
        let mut draw = |events| {
            scene.draw(events, |ui| {
                let out = OverscrollArea::<H>::default().show(ui, |list| {
                    list.set_min_size(if H {
                        vec2(500., 200.)
                    } else {
                        vec2(300., 720.)
                    });
                });
                out.on_offset_changed(ui, &observer);
                out.overscroll_offset
            })
        };
        let start = point::<H>(100.);
        let end = point::<H>(162.);
        draw(vec![]);
        draw(vec![Event::PointerMoved(start), button(start, true)]);
        let drag = draw(vec![Event::PointerMoved(end)]);
        for _ in 0..5 {
            draw(vec![]);
        }
        draw(vec![button(end, false)]);
        for _ in 0..80 {
            draw(vec![]);
        }
        let log = offset_log(&scene.ctx);
        assert_eq!(log[0], ('x', drag));
        assert!(log.iter().any(|&(_, px)| px > 0. && px < drag));
        assert_eq!(log.last(), Some(&('x', 0.)));
    }
    check::<false>();
    check::<true>();
}

#[test]
fn disabling_a_rebound_keeps_the_list_and_resets_its_observer_once() {
    fn check<const H: bool>() {
        let mut scene = Scene::new();
        let ctx = scene.ctx.clone();
        let observer = record_offset('x');
        let axis = usize::from(!H);
        let mut size = scene.size;
        size[axis] += 80.;
        let mut draw = |enabled, events| {
            scene.draw(events, |ui| {
                let out = OverscrollArea::<H>::default()
                    .overscroll_enabled(enabled)
                    .show(ui, |list| {
                        list.set_min_size(size);
                        OverscrollState::of(list).is_active(list)
                    });
                out.on_offset_changed(ui, &observer);
                out
            })
        };
        let start = point::<H>(220.);
        let end = point::<H>(80.);
        let id = draw(true, vec![]).scroll.id;
        draw(true, vec![Event::PointerMoved(start), button(start, true)]);
        draw(true, vec![Event::PointerMoved(end)]);
        for _ in 0..4 {
            draw(true, vec![]);
        }
        draw(true, vec![button(end, false)]);
        let spring = draw(true, vec![]);
        assert!(spring.rebounding && spring.scroll.inner);
        assert!(offset_log(&ctx).last().unwrap().1 < 0.);

        let stopped = draw(false, vec![]);
        assert_eq!(stopped.scroll.id, id);
        assert_eq!(stopped.scroll.state.offset[axis], 80.);
        assert_eq!(stopped.overscroll_offset, 0.);
        assert!(!stopped.scroll.inner && !stopped.rebounding);
        let mut delta = Vec2::ZERO;
        delta[axis] = 3.;
        let rolled = draw(false, vec![Event::PointerMoved(end), wheel(delta)]);
        assert_eq!(rolled.wheel_delta, -3.);
        let restored = draw(true, vec![]);
        assert_eq!(restored.scroll.state.offset[axis], 77.);
        assert!(!restored.rebounding && !restored.scroll.inner);
        assert_eq!(offset_log(&ctx), vec![('x', 0.)]);
    }
    check::<false>();
    check::<true>();
}

#[test]
fn disabling_during_drag_forgets_stretch_even_with_multiple_moves_per_frame() {
    let mut scene = Scene::new();
    let mut draw = |enabled, events| {
        scene.draw(events, |ui| {
            OverscrollArea::vertical()
                .overscroll_enabled(enabled)
                .show(ui, |list| list.set_min_height(680.))
        })
    };
    let at = point::<false>;
    let moved = |y| Event::PointerMoved(at(y));
    draw(true, vec![]);
    draw(true, vec![moved(220.), button(at(220.), true)]);
    assert!(draw(true, vec![moved(270.)]).overscroll_offset > 0.);
    for (a, b, expected) in [(280., 252., 28.), (80., 95., 65.)] {
        let out = draw(false, vec![moved(a), moved(b)]);
        assert_eq!(out.scroll.state.offset.y, expected);
        assert_eq!(out.overscroll_offset, 0.);
        assert!(out.scrolling && !out.rebounding);
    }
    // Only the newly unconsumed ten points stretch after re-enabling.
    let out = draw(true, vec![moved(70.)]);
    assert_eq!(out.overscroll_offset, -damping(10., 600.));
    let up = draw(false, vec![moved(50.), button(at(50.), false)]);
    assert_eq!(up.scroll.state.offset.y, 80.);
    assert_eq!(up.overscroll_offset, 0.);
    assert!(!up.rebounding && !up.scrolling);
}

#[test]
fn disabling_during_mouse_or_touch_inertia_preserves_travel_but_discards_impact() {
    use egui::TouchPhase::{End, Move, Start};
    for touch in [false, true] {
        let mut scene = Scene::new();
        let mut contacts = vec![];
        let mut draw = |enabled, events| {
            let out = scene.draw(events, |ui| {
                OverscrollArea::vertical()
                    .touch_slop(0.)
                    .overscroll_enabled(enabled)
                    .show(ui, |list| list.set_min_height(680.))
            });
            // Requests expire after the next frame. Drain each completed
            // frame, including the collision and the idle frames after it.
            for event in take_haptic_events(&scene.ctx) {
                assert!(!enabled && !out.scrolling && !out.rebounding);
                assert_eq!(out.scroll.state.offset.y, 80.);
                contacts.push((event.kind, event.boundary));
            }
            out
        };
        let contact = |pos, phase| {
            let mut events = vec![];
            if touch {
                events.push(Event::Touch {
                    device_id: egui::TouchDeviceId(1),
                    id: egui::TouchId(1),
                    phase,
                    pos,
                    force: None,
                });
            }
            events.push(Event::PointerMoved(pos));
            if phase != Move {
                events.push(button(pos, phase == Start));
            }
            if touch && phase == End {
                events.push(Event::PointerGone);
            }
            events
        };
        draw(true, vec![]);
        draw(true, contact(point::<false>(220.), Start));
        draw(true, contact(point::<false>(205.), Move));
        let up = draw(true, contact(point::<false>(190.), End));
        assert!(up.scrolling);
        let coast = draw(false, vec![]);
        assert!(coast.scroll.state.offset.y > up.scroll.state.offset.y);
        for _ in 0..8 {
            let out = draw(false, vec![]);
            assert_eq!(out.overscroll_offset, 0.);
            assert!(!out.rebounding);
        }
        let end = draw(true, vec![]);
        assert_eq!(end.scroll.state.offset.y, 80.);
        assert!(!end.scrolling && !end.rebounding);
        assert_eq!(
            contacts,
            [(
                crate::HapticFeedbackType::TextHandleMove,
                Some(ScrollBoundary::Bottom)
            )],
            "touch={touch}"
        );
    }
}

#[test]
fn default_overscroll_state_is_visible_during_list_layout_and_rebound() {
    fn check<const H: bool>() {
        let mut scene = Scene::new();
        let mut draw = |events| {
            scene.draw(events, |ui| {
                let shared = OverscrollState::of(ui);
                assert_eq!(shared, OverscrollState::default());
                let out = OverscrollArea::<H>::default().show(ui, |list| {
                    list.set_min_size(if H {
                        vec2(500., 200.)
                    } else {
                        vec2(300., 720.)
                    });
                    assert_eq!(OverscrollState::of(list), shared);
                    OverscrollState::of(list).is_active(list)
                });
                let active = shared.is_active(ui);
                assert_eq!(active, out.scroll.inner);
                assert_eq!(
                    active,
                    out.overscroll_offset.abs() * ui.pixels_per_point() > 1.
                );
                (active, out.rebounding)
            })
        };
        let start = point::<H>(100.);
        let end = point::<H>(162.);
        assert_eq!(draw(vec![]), (false, false));
        draw(vec![Event::PointerMoved(start), button(start, true)]);
        assert_eq!(draw(vec![Event::PointerMoved(end)]), (true, false));
        for _ in 0..5 {
            draw(vec![]);
        }
        assert_eq!(draw(vec![button(end, false)]), (true, true));
        for _ in 0..80 {
            draw(vec![]);
        }
        assert_eq!(draw(vec![]), (false, false));
    }
    check::<false>();
    check::<true>();
}

#[test]
fn refresh_publishes_bottom_stretch_but_excludes_header_travel() {
    for down in [false, true] {
        let mut scene = Scene::new();
        let mut draw = |events| {
            scene.draw(events, |ui| {
                let mut refreshing = false;
                let out = crate::PullToRefresh::new(&mut refreshing)
                    .scroll_bar(None)
                    .show_with_state(ui, |list, state| {
                        list.set_min_height(600.);
                        let active = OverscrollState::of(list).is_active(list);
                        assert_eq!(active, state.overscroll_offset().abs() > 1.);
                        active
                    });
                assert_eq!(out.scroll.inner, OverscrollState::of(ui).is_active(ui));
                (out.scroll.inner, out.state.phase)
            })
        };
        let start = pos2(100., 120.);
        draw(vec![]);
        draw(vec![Event::PointerMoved(start), button(start, true)]);
        let end = start + vec2(0., if down { 40. } else { -40. });
        let sample = draw(vec![Event::PointerMoved(end)]);
        if down {
            assert_eq!(sample, (false, RefreshState::Pulling));
        } else {
            assert_eq!(sample, (true, RefreshState::Idle));
        }
    }
}

#[test]
fn nested_canvas_publishes_to_the_nearest_state_only() {
    let outer = OverscrollState::new("outer");
    let canvas = OverscrollState::new("map");
    let mut scene = Scene::new();
    let mut offset = Vec2::ZERO;
    let mut draw = |events| {
        scene.draw(events, |ui| {
            outer.scope(ui, |ui| {
                let list = OverscrollArea::vertical().show(ui, |list| {
                    list.set_min_height(1000.);
                    assert_eq!(OverscrollState::of(list), outer);
                    canvas.scope(list, |child| {
                        let drag = child.allocate_response(vec2(260., 200.), Sense::drag());
                        let pan =
                            OverscrollEffect::apply(child, &drag, Vec2::splat(900.), &mut offset);
                        let state = OverscrollState::of(child);
                        assert_eq!(state, canvas);
                        assert_eq!(state.is_active(child), pan.in_progress);
                    });
                    assert_eq!(OverscrollState::of(list), outer);
                });
                assert_eq!(list.overscroll_offset, 0.);
            });
            assert_eq!(OverscrollState::of(ui), OverscrollState::default());
            assert!(!outer.is_active(ui) && !OverscrollState::of(ui).is_active(ui));
            canvas.is_active(ui)
        })
    };
    let start = pos2(100., 120.);
    assert!(!draw(vec![]));
    assert!(!draw(vec![Event::PointerMoved(start), button(start, true)]));
    assert!(draw(vec![Event::PointerMoved(start + vec2(28., 42.))]));
    assert!(!scene.draw(vec![], |ui| canvas.is_active(ui)));
}

#[test]
fn scoped_activity_respects_pixel_threshold_idle_siblings_and_discarded_passes() {
    let pane = OverscrollState::new("pane");
    let mut scene = Scene::new();
    let mut passes = 0;
    scene.draw(vec![], |ui| {
        assert!(!pane.is_active(ui));
        pane.scope(ui, |ui| {
            let px = 1. / ui.pixels_per_point();
            assert!(!OverscrollState::report(ui, vec2(px, -px)));
            assert!(!pane.is_active(ui));
            if passes == 0 {
                assert!(OverscrollState::report(ui, vec2(0., -1.1 * px)));
                assert!(!OverscrollState::report(ui, Vec2::ZERO));
                assert!(pane.is_active(ui));
            }
        });
        let child = ui.new_child(pane.attach(UiBuilder::new()));
        assert_eq!(OverscrollState::of(&child).is_active(&child), passes == 0);
        assert!(!OverscrollState::of(ui).is_active(ui));
        if passes == 0 {
            ui.ctx()
                .request_discard("detach the first pass's active child");
        }
        passes += 1;
    });
    assert_eq!(passes, 2);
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
fn free_pan_tracks_diagonal_reversals_once_per_frame() {
    let mut scene = Scene::new();
    let mut offset = vec2(20., 40.);
    let mut draw = |events| {
        let mut samples = Vec::new();
        let result = scene.draw(events, |ui| {
            let drag = ui.allocate_response(ui.available_size(), Sense::drag());
            let effect = OverscrollEffect::apply(ui, &drag, vec2(600., 800.), &mut offset);
            samples.push((offset, effect.overscroll_offset));
            if samples.len() == 1 {
                ui.ctx().request_discard("retry canvas layout");
            }
            (offset, effect)
        });
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0], samples[1]);
        result
    };
    let start = pos2(100., 100.);
    let _ = draw(vec![]);
    let _ = draw(vec![Event::PointerMoved(start), button(start, true)]);
    let (pos, both) = draw(vec![Event::PointerMoved(pos2(200., 200.))]);
    assert_eq!(pos, Vec2::ZERO);
    let x = damping(80., 400.);
    let y = damping(60., 600.);
    assert_eq!(both.overscroll_offset, vec2(x, y));
    assert_eq!(
        both.translation,
        vec2(x.round_ties_even(), y.round_ties_even())
    );
    let view = Rect::from_min_size(Pos2::ZERO, vec2(400., 600.));
    assert_eq!(
        both.clip_rect(view),
        Rect::from_min_max(view.min + both.translation, view.max)
    );
    assert!(both.in_progress);
    let (pos, vertical) = draw(vec![Event::PointerMoved(pos2(90., 160.))]);
    assert_eq!(pos, vec2(30., 0.));
    assert_eq!(vertical.overscroll_offset, vec2(0., damping(20., 600.)));
    let (pos, inside) = draw(vec![Event::PointerMoved(pos2(100., 130.))]);
    assert_eq!(pos, vec2(20., 10.));
    assert!(!inside.in_progress);
}

#[test]
fn grabbing_one_pan_axis_leaves_the_other_spring_running() {
    let mut scene = Scene::new();
    let mut offset = Vec2::ZERO;
    let mut draw = |events| {
        scene.draw(events, |ui| {
            let drag = ui.allocate_response(ui.available_size(), Sense::drag());
            OverscrollEffect::apply(ui, &drag, vec2(800., 960.), &mut offset)
        })
    };
    let start = pos2(100., 100.);
    let end = pos2(170., 180.);
    let _ = draw(vec![]);
    let _ = draw(vec![Event::PointerMoved(start), button(start, true)]);
    let _ = draw(vec![Event::PointerMoved(end)]);
    for _ in 0..8 {
        let _ = draw(vec![]);
    }
    let released = draw(vec![button(end, false)]);
    assert_eq!(released.rebounding, [true, true]);
    let _ = draw(vec![button(end, true)]);
    let held = draw(vec![Event::PointerMoved(end - vec2(12., 0.))]);
    assert_eq!(held.rebounding, [false, true]);
    assert!(held.overscroll_offset.y < released.overscroll_offset.y);
    for _ in 0..80 {
        let _ = draw(vec![]);
    }
    let settled = draw(vec![]);
    assert_eq!(
        settled.overscroll_offset,
        vec2(held.overscroll_offset.x, 0.)
    );
    assert_eq!(settled.rebounding, [false, false]);
    assert!(!draw(vec![Event::WindowFocused(false)]).in_progress);
}

#[test]
fn pan_consumes_wheel_distance_per_axis_without_stretch() {
    let mut scene = Scene::new();
    let mut offset = vec2(0., 2.);
    let mut draw = |events| {
        scene.draw(events, |ui| {
            let drag = ui.allocate_response(ui.available_size(), Sense::drag());
            let pan = OverscrollEffect::apply(ui, &drag, vec2(401., 620.), &mut offset);
            assert_eq!(pan.overscroll_offset, Vec2::ZERO);
            (offset, ui.input(|i| i.smooth_scroll_delta))
        })
    };
    let _ = draw(vec![]);
    let result = draw(vec![
        Event::PointerMoved(pos2(50., 50.)),
        wheel(vec2(-3., 5.)),
    ]);
    assert_eq!(result, (vec2(1., 0.), vec2(-2., 3.)));
}

#[test]
fn pan_touch_spends_one_slop_along_the_drag_vector() {
    use egui::TouchPhase::{Move, Start};
    for (first, expected) in [(vec2(6., 8.), vec2(3., 4.)), (vec2(10., 0.), vec2(5., 0.))] {
        let mut scene = Scene::new();
        scene
            .ctx
            .options_mut(|o| o.input_options.max_click_dist = 5.);
        let mut offset = Vec2::ZERO;
        let mut draw = |events| {
            scene.draw(events, |ui| {
                let drag = ui.allocate_response(ui.available_size(), Sense::drag());
                let _ = OverscrollEffect::apply(ui, &drag, Vec2::splat(1000.), &mut offset);
                offset
            })
        };
        let touch = |pos, phase| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase,
            pos,
            force: None,
        };
        let at = pos2(100., 100.);
        let moved = at - first;
        let turned = moved - vec2(0., 1.);
        draw(vec![]);
        draw(vec![
            touch(at, Start),
            Event::PointerMoved(at),
            button(at, true),
        ]);
        assert_eq!(
            draw(vec![touch(moved, Move), Event::PointerMoved(moved)]),
            expected
        );
        assert_eq!(
            draw(vec![touch(turned, Move), Event::PointerMoved(turned)]),
            expected + vec2(0., 1.)
        );
    }
}

#[test]
fn a_pan_inside_a_list_owns_its_drag_but_forwards_leftover_wheel_distance() {
    let mut scene = Scene::new();
    let mut offset = Vec2::ZERO;
    let mut draw = |events| {
        scene.draw(events, |ui| {
            let list = OverscrollArea::vertical().show(ui, |ui| {
                let drag = ui.allocate_response(vec2(320., 200.), Sense::drag());
                ui.set_min_height(1000.);
                OverscrollEffect::apply(ui, &drag, drag.rect.size() + vec2(1., 2.), &mut offset)
            });
            assert_eq!(list.overscroll_offset, 0.);
            (
                offset,
                list.scroll.state.offset.y,
                ui.input(|i| i.smooth_scroll_delta),
                list.scroll.inner.overscroll_offset,
            )
        })
    };
    let at = pos2(120., 100.);
    draw(vec![]);
    assert_eq!(
        draw(vec![Event::PointerMoved(at), wheel(vec2(-3., -5.))]),
        (vec2(1., 2.), 3., vec2(-2., 0.), Vec2::ZERO)
    );
    draw(vec![button(at, true)]);
    let (pos, parent, _, stretch) = draw(vec![Event::PointerMoved(at + vec2(20., 40.))]);
    assert_eq!((pos, parent), (Vec2::ZERO, 3.));
    assert_eq!(stretch, vec2(damping(19., 400.), damping(38., 600.)));
}

#[test]
fn a_wheel_cancels_only_the_corresponding_pan_fling_before_it_coasts() {
    let mut scene = Scene::new();
    let mut offset = Vec2::splat(100.);
    let mut draw = |events| {
        scene.draw(events, |ui| {
            let drag = ui.allocate_response(ui.available_size(), Sense::drag());
            let pan = OverscrollEffect::apply(ui, &drag, Vec2::splat(1600.), &mut offset);
            assert_eq!(pan.overscroll_offset, Vec2::ZERO);
            offset
        })
    };
    let start = pos2(200., 250.);
    let end = start - vec2(20., 30.);
    draw(vec![]);
    draw(vec![Event::PointerMoved(start), button(start, true)]);
    let released = draw(vec![Event::PointerMoved(end), button(end, false)]);
    assert_eq!(released, vec2(120., 130.));
    let wheel_frame = draw(vec![wheel(vec2(0., 4.))]);
    assert!(wheel_frame.x > released.x);
    assert_eq!(wheel_frame.y, released.y - 4.);
    let next = draw(vec![]);
    assert!(next.x > wheel_frame.x);
    assert_eq!(next.y, wheel_frame.y);
}

#[test]
fn a_pan_fling_at_both_edges_has_no_vertical_list_haptic() {
    let mut scene = Scene::new();
    let ctx = scene.ctx.clone();
    let mut offset = Vec2::ZERO;
    let mut draw = |events| {
        scene.draw(events, |ui| {
            let drag = ui.allocate_response(ui.available_size(), Sense::drag());
            OverscrollEffect::apply(ui, &drag, drag.rect.size() + Vec2::splat(45.), &mut offset)
        })
    };
    let at = pos2(120., 100.);
    let end = at - Vec2::splat(40.);
    let _ = draw(vec![]);
    let _ = draw(vec![Event::PointerMoved(at), button(at, true)]);
    let _ = draw(vec![Event::PointerMoved(end), button(end, false)]);
    let mut saw_both = false;
    for _ in 0..80 {
        let pan = draw(vec![]);
        saw_both |= pan.overscroll_offset.x < 0. && pan.overscroll_offset.y < 0.;
        assert!(take_haptic_events(&ctx).is_empty());
    }
    assert!(saw_both);
    assert_eq!(draw(vec![]).rebounding, [false, false]);
    assert_eq!(offset, Vec2::splat(45.));
}

#[test]
fn a_busy_refresh_ancestor_locks_both_canvas_axes() {
    let mut scene = Scene::new();
    let mut offset = Vec2::splat(100.);
    let mut draw = |events| {
        scene.draw(events, |ui| {
            let mut refreshing = true;
            let list = crate::PullToRefresh::new(&mut refreshing).show(ui, |ui| {
                let drag = ui.allocate_response(vec2(320., 200.), Sense::drag());
                OverscrollEffect::apply(ui, &drag, Vec2::splat(1600.), &mut offset)
            });
            assert_eq!(list.state.phase, RefreshState::Refreshing);
            assert_eq!(offset, Vec2::splat(100.));
            assert_eq!(list.scroll.inner.overscroll_offset, Vec2::ZERO);
            assert_eq!(ui.input(|i| i.smooth_scroll_delta), Vec2::ZERO);
        });
    };
    let at = pos2(120., 100.);
    draw(vec![]);
    draw(vec![Event::PointerMoved(at), wheel(vec2(-3., -5.))]);
    draw(vec![button(at, true)]);
    draw(vec![Event::PointerMoved(at + vec2(20., 40.))]);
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

mod title_handoff {
    use super::*;
    use egui::TouchPhase::{self, End, Move, Start};

    fn touch_events(batch: &[(TouchPhase, f32)]) -> Vec<Event> {
        let mut events = Vec::new();
        for &(phase, y) in batch {
            let pos = pos2(100., y);
            events.push(Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase,
                pos,
                force: None,
            });
            if phase == End {
                events.extend([button(pos, false), Event::PointerGone]);
            } else {
                events.push(Event::PointerMoved(pos));
                if phase == Start {
                    events.push(button(pos, true));
                }
            }
        }
        events
    }

    // At 1 px/point return (logical travel, painted travel, clipped bottom).
    fn trace() -> impl FnMut(&[(TouchPhase, f32)]) -> (f32, f32, f32) {
        let mut scene = Scene::new();
        let mut offset = 0.;
        let mut draw = move |batch: &[(TouchPhase, f32)]| {
            let events = touch_events(batch);
            let out = scene.draw(events, |ui| {
                OverscrollArea::vertical()
                    .scroll_offset(offset)
                    .touch_slop(18.)
                    .collapsing_header(74.)
                    .show(ui, |list| {
                        list.set_min_height(1600.);
                        (-list.min_rect().top(), list.clip_rect().bottom())
                    })
                    .scroll
            });
            offset = out.state.offset.y;
            (offset, out.inner.0, out.inner_rect.bottom() - out.inner.1)
        };
        draw(&[]);
        draw(&[(Start, 300.)]);
        draw
    }

    #[test]
    fn measuring_again_changes_only_the_pending_title_padding_through_impact() {
        let replay = |mut offset: f32, retry: bool| {
            let mut scene = Scene::new();
            let mut draw = |batch: &[(TouchPhase, f32)], repeat: bool| {
                let mut passes = Vec::new();
                scene.draw(touch_events(batch), |ui| {
                    let out = OverscrollArea::vertical()
                        .scroll_offset(offset)
                        .touch_slop(0.)
                        .collapsing_header(74.)
                        .show(ui, |list| {
                            list.set_min_height(1600.);
                            -list.min_rect().top()
                        });
                    offset = out.scroll.state.offset.y;
                    passes.push((offset, out.scroll.inner, out.scrolling, out.rebounding));
                    if repeat && passes.len() == 1 {
                        ui.ctx().request_discard("measure with the updated title");
                    }
                });
                passes
            };
            draw(&[], false);
            draw(&[(Start, 40.)], false);
            let up = draw(&[(Move, 60.), (End, 60.)], false);
            let mut frames = Vec::new();
            for _ in 0..12 {
                let passes = draw(&[], retry);
                let hit = passes[0].3;
                frames.push(passes);
                if hit {
                    break;
                }
            }
            (up.last().unwrap().0, frames)
        };
        // The same movement either stays inside the title or starts in the body.
        for (start, handoff) in [(72., false), (80., true)] {
            let (mut previous, single) = replay(start, false);
            let (release, repeated) = replay(start, true);
            assert_eq!(previous, release);
            assert_eq!(single.len(), repeated.len());
            assert!(single.len() > 2 && single.last().unwrap()[0].3);
            for (i, (a, b)) in single.iter().zip(&repeated).enumerate() {
                assert_eq!(a.len(), 1);
                assert_eq!(b.len(), 2);
                assert_eq!(a[0], b[0]);
                let (target, painted, moving, hit) = a[0];
                let expected = if handoff && i > 0 { target } else { previous };
                // The terminal sample no longer has a spline, so the first
                // placement can retain the previous fractional position.
                let expected = if hit { expected } else { expected.round() };
                assert!((painted - expected).abs() < 0.04);
                assert_eq!(b[1], (target, target.round(), moving, hit));
                previous = target;
            }
        }
    }

    #[test]
    fn a_dormant_title_remainder_reports_rebound_only_after_impact() {
        for (end, hits_top) in [(48.3, false), (54.3, true)] {
            let mut scene = Scene::new();
            let mut offset = 80.;
            let mut draw = |scene: &mut Scene, batch: &[(TouchPhase, f32)]| {
                let out = scene.draw(touch_events(batch), |ui| {
                    OverscrollArea::vertical()
                        .scroll_offset(offset)
                        .touch_slop(0.)
                        .collapsing_header(74.)
                        .show(ui, |list| list.set_min_height(1600.))
                });
                offset = out.scroll.state.offset.y;
                out
            };
            draw(&mut scene, &[]);
            draw(&mut scene, &[(Start, 40.)]);
            // Six pixels of body, then the title. Its reported consumption
            // leaves a negative rounding remainder in both touch paths.
            let up = draw(&mut scene, &[(Move, end), (End, end)]);
            assert!(up.scrolling && !up.rebounding);
            assert!(up.overscroll_offset < 0. && up.overscroll_offset > -1.);
            let coast = draw(&mut scene, &[]);
            assert!(coast.scrolling && !coast.rebounding);
            assert!(coast.scroll.state.offset.y < up.scroll.state.offset.y);
            assert_eq!(coast.overscroll_offset, up.overscroll_offset);

            // Skip past the end of the decay. Contact queues a spring even
            // before its first integration step. An in-range stop stays idle.
            scene.now += 1.;
            let late = draw(&mut scene, &[]);
            assert!(!late.scrolling);
            assert_eq!(late.scroll.state.offset.y == 0., hits_top);
            assert_eq!(late.rebounding, hits_top);
            assert_eq!(draw(&mut scene, &[]).rebounding, hits_top);
            let settled = draw(&mut scene, &[]);
            assert!(!settled.rebounding);
            assert_eq!(settled.overscroll_offset, 0.);
        }
    }

    #[test]
    fn reversing_a_downward_fling_defers_only_the_first_body_padding_change() {
        for ppp in [1., 1.75] {
            let mut scene = Scene::new();
            scene.ctx.set_pixels_per_point(ppp);
            scene.draw(vec![], |_| ());
            let travel = 74. / ppp;
            let mut state = crate::TopAppBarState::new(travel);
            // Downward decay has just returned to the title from the body.
            let from = 52.498;
            scene.draw(vec![], |ui| {
                state.record(ui, 52.596 / ppp, crate::TopAppBarScroll::Active);
                let out = OverscrollArea::vertical()
                    .collapsing_header(travel)
                    .scroll_offset(from / ppp)
                    .show(ui, |list| list.set_min_height(1600.));
                state.record_overscroll(ui, &out);
            });
            // Title offsets use the original 2500 stiffness and clock. The
            // body's first upward measure retains the reversal point even
            // if the host asks for a second layout pass on that frame.
            for (step, expected, painted) in [
                (0, from, from),
                (1, 56.868, from),
                (2, 63.170, 63.170),
                (3, 67.822, 67.822),
            ] {
                scene.draw(vec![], |ui| {
                    let offset = state.advance(ui);
                    let out = OverscrollArea::vertical()
                        .collapsing_header(travel)
                        .scroll_offset(offset)
                        .show(ui, |list| {
                            list.set_min_height(1600.);
                            -list.min_rect().top() * ppp
                        });
                    assert!((offset * ppp - expected).abs() < 0.01);
                    assert!((out.scroll.inner - painted).abs() < 0.04);
                    assert_eq!(out.scroll.state.offset.y, offset);
                    state.record_overscroll(ui, &out);
                    assert_eq!(-state.height_offset(), offset);
                    if step == 1 && ui.ctx().current_pass_index() == 0 {
                        ui.ctx().request_discard("repeat the reversal measure");
                    }
                });
            }
        }
    }

    #[test]
    fn settled_title_list_keeps_pixel_placement_and_fractional_scroll_state() {
        let mut scene = Scene::new();
        let ppp = 1.75;
        scene.ctx.set_pixels_per_point(ppp);
        // The first frame after changing the zoom uses the previous viewport's
        // dimensions. Establish this scene's own viewport before measuring it.
        scene.draw(vec![], |_| {});
        for (travel, target_px, painted_px) in [
            (74., 306.4933, 306.),
            (74., 306.5067, 307.),
            (74., 53.375, 53.375),
            (0., 306.4933, 306.4933),
        ] {
            let target = target_px / ppp;
            let scroll = scene.draw(vec![], |ui| {
                OverscrollArea::vertical()
                    .scroll_offset(target)
                    .collapsing_header(travel / ppp)
                    .show(ui, |list| {
                        list.set_min_height(1600.);
                        -list.min_rect().top() * ppp
                    })
                    .scroll
            });
            assert_eq!(scroll.state.offset.y, target);
            // egui can round UI coordinates to the nearest 1/32 point.
            assert!((scroll.inner - painted_px).abs() < 0.04);
        }
    }

    #[test]
    fn batch_spends_one_packet_on_the_title_then_scrolls_the_body() {
        let mut draw = trace();
        let (logical, painted, _) = draw(&[(Move, 210.)]);
        assert_eq!((logical, painted), (72., 0.));
        let (logical, painted, _) = draw(&[(Move, 201.), (Move, 192.)]);
        assert_eq!((logical, painted), (83., 81.));
        assert_eq!(draw(&[]).1, 83.);
        // A 15-point reversal unwinds 9 from the body and 6 from the title.
        let (logical, painted, _) = draw(&[(Move, 207.)]);
        assert_eq!((logical, painted), (68., 74.));
        assert_eq!(draw(&[]).1, 68.);
        let (logical, painted, _) = draw(&[(Move, 197.), (Move, 191.), (End, 191.)]);
        assert_eq!((logical, painted), (80., 74.));
    }

    #[test]
    fn reopening_the_title_does_not_clip_the_bottom_of_a_long_list() {
        let mut draw = trace();
        draw(&[(Move, 210.)]);
        assert_eq!(draw(&[]).2, 0.);
        let (logical, painted, clipped) = draw(&[(Move, 260.)]);
        assert_eq!((logical, painted), (22., 72.));
        assert_eq!(clipped, 0.);
    }

    #[test]
    fn an_explicit_return_move_before_up_still_counts_for_velocity() {
        for same_frame in [false, true] {
            let mut draw = trace();
            draw(&[(Move, 276.)]);
            draw(&[(Move, 252.)]);
            let mut reverse = vec![(Move, 236.), (Move, 252.)];
            if same_frame {
                reverse.push((End, 252.));
            }
            assert_eq!(draw(&reverse).0, 30.);
            if !same_frame {
                assert_eq!(draw(&[(End, 252.)]).0, 30.);
            }
            let next = draw(&[]).0;
            assert!(next <= 30., "same_frame={same_frame}, next={next}");
        }
    }
}
