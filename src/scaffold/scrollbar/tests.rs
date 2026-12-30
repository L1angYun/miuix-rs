// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Context, Event, Frame, Pos2, RawInput, Shape};

#[derive(Default)]
struct Scene {
    ctx: Context,
    now: f64,
    offset: f32,
    reverse: bool,
    occupied: Option<Rect>,
    clip: Option<Rect>,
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
                        if let Some(clip) = self.clip {
                            ui.shrink_clip_rect(clip);
                        }
                        if let Some(rect) = self.occupied {
                            ui.interact(rect, Id::new("other"), Sense::drag());
                        }
                        let mut adapter = ScrollOffsetAdapter::new(&mut self.offset, 1000., span)
                            .reverse_layout(self.reverse);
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

#[derive(Default)]
struct SnappingList {
    offset: f32,
    landing: f32,
    seeks: usize,
}

impl ScrollBarAdapter for SnappingList {
    fn scroll_offset(&self) -> f32 {
        self.offset
    }
    fn viewport_size(&self) -> f32 {
        200.
    }
    fn content_size(&self) -> f32 {
        1000.
    }
    fn scroll_to(&mut self, _: f32) {
        self.seeks += 1;
        self.offset = self.landing;
    }
}

fn scrub(
    ctx: &Context,
    time: f64,
    events: Vec<Event>,
    title: &mut crate::TopAppBarState,
    adapter: &mut dyn ScrollBarAdapter,
) {
    let mut input = RawInput {
        time: Some(time),
        events,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(120., 200.))),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(2.);
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                title.advance(ui);
                let view = ui.max_rect();
                let response = VerticalScrollBar::new()
                    .fade(false)
                    .right_to_left(true)
                    .attach_adapter_with_top_app_bar(ui, Id::new("title"), view, adapter, title)
                    .unwrap();
                if response.changed() {
                    ctx.request_discard("verify that a title relayout cannot seek twice");
                }
            });
    });
}

fn lift(pos: Pos2) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }
}

#[test]
fn dragging_tracks_real_row_landings_and_does_not_restart_the_title_spring() {
    let ctx = Context::default();
    let mut bar = crate::TopAppBarState::new(64.);
    let mut list = SnappingList::default();
    let at = |y| pos2(6., y);
    scrub(&ctx, 0., vec![], &mut bar, &mut list);
    scrub(&ctx, 0.01, press(at(20.)), &mut bar, &mut list);
    assert_eq!(list.seeks, 0);
    list.landing = 4.;
    scrub(
        &ctx,
        0.02,
        vec![Event::PointerMoved(at(40.))],
        &mut bar,
        &mut list,
    );
    assert_eq!(list.seeks, 1);
    assert_eq!(bar.content_offset(), -4.);
    assert!(bar.is_snapping());
    list.landing = 8.;
    scrub(
        &ctx,
        0.07,
        vec![Event::PointerMoved(at(60.))],
        &mut bar,
        &mut list,
    );
    assert_eq!(list.seeks, 2);
    scrub(&ctx, 0.12, vec![], &mut bar, &mut list);
    let expected = 64. * (1. - 3. * (-2_f32).exp());
    assert!((bar.height_offset() + expected).abs() < 1e-4);
    scrub(&ctx, 1., vec![], &mut bar, &mut list);
    assert_eq!((bar.height_offset(), bar.content_offset()), (-64., -8.));
    assert_eq!(bar.scroll_offset(), 72.);

    // Exactly half a physical pixel counts as the start, even on a 2x display.
    list.landing = 0.25;
    scrub(
        &ctx,
        1.01,
        vec![Event::PointerMoved(at(20.)), lift(at(14.))],
        &mut bar,
        &mut list,
    );
    assert_eq!(list.seeks, 3);
    assert_eq!(bar.content_offset(), 0.);
    assert!(bar.is_snapping());
    scrub(&ctx, 1.06, vec![], &mut bar, &mut list);
    assert!((bar.height_offset() + 64. * 2. * (-1_f32).exp()).abs() < 1e-4);
    scrub(&ctx, 2., vec![], &mut bar, &mut list);
    assert_eq!(bar.scroll_offset(), 0.);
    assert!(!bar.is_snapping());
    assert_eq!(bar.settle_deadline(), None);
}

#[test]
fn track_jumps_use_visual_offsets_and_leave_pinned_titles_alone() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut offset = 800.;
    let mut list = ScrollOffsetAdapter::new(&mut offset, 1000., 200.).reverse_layout(true);
    let mut title = crate::TopAppBarState::new(64.);
    scrub(&ctx, 0., vec![], &mut title, &mut list);
    let middle = pos2(6., 100.);
    let mut click = press(middle);
    click.push(lift(middle));
    scrub(&ctx, 0.02, click, &mut title, &mut list);
    assert_eq!(list.scroll_offset(), 400.);
    assert_eq!(
        (title.height_offset(), title.content_offset()),
        (-64., -400.)
    );
    assert!(!title.is_snapping());
    title.set_travel(0.);
    let top = pos2(6., 10.);
    scrub(&ctx, 0.04, press(top), &mut title, &mut list);
    scrub(&ctx, 0.06, vec![lift(top)], &mut title, &mut list);
    assert_eq!(list.scroll_offset(), 0.);
    assert_eq!(title.content_offset(), -400.);
}

#[test]
fn a_quantized_seek_can_update_the_title_without_changing_the_list() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut title = crate::TopAppBarState::new(64.);
    // 0.75 physical pixels is already away from the top.
    let mut list = SnappingList {
        offset: 0.375,
        landing: 0.375,
        seeks: 0,
    };
    scrub(&ctx, 0., vec![], &mut title, &mut list);
    assert_eq!(title.height_offset(), 0.);
    scrub(&ctx, 0.02, press(pos2(6., 100.)), &mut title, &mut list);
    assert_eq!(list.seeks, 1);
    assert_eq!(
        (title.height_offset(), title.content_offset()),
        (-64., -0.375)
    );
}

#[test]
fn release_without_motion_settles_once_but_focus_loss_does_not() {
    for cancelled in [false, true] {
        let ctx = Context::default();
        let mut bar = crate::TopAppBarState::from_scroll_offset(64., 20.);
        let mut list = SnappingList::default();
        let top = pos2(6., 20.);
        scrub(&ctx, 0., vec![], &mut bar, &mut list);
        scrub(&ctx, 0.02, press(top), &mut bar, &mut list);
        let end = if cancelled {
            Event::WindowFocused(false)
        } else {
            lift(top)
        };
        scrub(&ctx, 0.04, vec![end], &mut bar, &mut list);
        assert_eq!(bar.settle_deadline(), (!cancelled).then_some(0.04));
        scrub(&ctx, 0.05, vec![], &mut bar, &mut list);
        scrub(&ctx, 1., vec![], &mut bar, &mut list);
        assert_eq!(bar.scroll_offset(), if cancelled { 20. } else { 0. });
        assert_eq!(list.seeks, 0);
    }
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
fn rtl_scrollbars_follow_the_slider_in_a_left_packed_popup() {
    for density in [1.25, 1.75, 2.] {
        let ctx = Context::default();
        let draw = |events, force_ltr| {
            let mut raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(240., 320.))),
                events,
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut sample = None;
            // A wheel event can trigger a second layout in this frame.
            let mut x = 400.;
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        // PopupLayout forwards its owner's direction without changing
                        // the detached Ui's default left-aligned packing.
                        let mut popup = ui.new_child(
                            egui::UiBuilder::new()
                                .ui_stack_info(crate::menus::direction_info(true)),
                        );
                        let ui = &mut popup;
                        let mut out =
                            crate::OverscrollArea::vertical()
                                .line_wheel()
                                .show(ui, |list| {
                                    list.set_min_height(1000.);
                                    list.add_space(72.);
                                    let label = list.label("Volume").rect;
                                    let mut value = 0.25;
                                    let slider =
                                        list.add(crate::Slider::new(&mut value, 0.0..=1.)).rect;
                                    (label.top(), slider.top())
                                });
                        let view = out.scroll.inner_rect;
                        let mut vertical = VerticalScrollBar::new().fade(false);
                        let mut horizontal = HorizontalScrollBar::new().fade(false);
                        if force_ltr {
                            vertical = vertical.right_to_left(false);
                            horizontal = horizontal.right_to_left(false);
                        }
                        let hit = vertical.attach(ui, &mut out.scroll).unwrap().rect;
                        if force_ltr {
                            assert_eq!(hit.right(), view.right());
                        } else {
                            assert_eq!(hit.left(), view.left());
                        }
                        let mut adapter = HorizontalScrollAdapter::new(&mut x, 1000., 200.);
                        horizontal
                            .attach_adapter(ui, Id::new("horizontal"), view, &mut adapter)
                            .unwrap()
                            .request_focus();
                        sample = Some((out.scroll.inner, x));
                    });
            });
            sample.unwrap()
        };
        let arrow = Event::Key {
            key: Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let ((label, slider), _) = draw(vec![Event::PointerMoved(pos2(120., 160.))], false);
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0., -1.),
            modifiers: Default::default(),
        };
        assert_eq!(draw(vec![wheel, arrow.clone()], false).1, 420.);
        let ((moved_label, moved_slider), _) = draw(vec![], false);
        assert!(moved_label < label);
        assert!(((label - moved_label) - (slider - moved_slider)).abs() * density <= 1.);
        assert_eq!(draw(vec![arrow], true).1, 380.);
    }
}

#[test]
fn fractional_track_padding_clears_a_tall_pinned_header() {
    let padding = MarginF32 {
        top: 302.25,
        bottom: 82.5,
        ..Default::default()
    };
    let mut s = Scene::default();
    let bar = VerticalScrollBar::new()
        .fade(false)
        .track_padding_f32(padding);
    let (r, _) = s.step(bar, 600., 0., vec![]);
    assert_eq!((r.rect.top(), r.rect.bottom()), (302.25, 517.5));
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
fn a_scrolled_thumb_sleeps_until_the_fade_deadline() {
    for predicted_dt in [1. / 30., 1. / 60., 1. / 144.] {
        let ctx = Context::default();
        let delay = |time, mut offset| {
            let input = RawInput {
                time: Some(time),
                predicted_dt,
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                let mut ui = Ui::new(ctx.clone(), Id::new("list"), egui::UiBuilder::new());
                let mut adapter = ScrollOffsetAdapter::new(&mut offset, 1000., 200.);
                let view = VerticalScrollBar::bounds(0., 0., 200., 120.);
                VerticalScrollBar::new()
                    .attach_adapter(&mut ui, Id::new("thumb"), view, &mut adapter)
                    .unwrap();
            });
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        for _ in 0..4 {
            delay(0., 0.);
        }
        assert_eq!(delay(0., 0.), Duration::MAX);
        assert_eq!(delay(0., 20.), Duration::from_secs(1));
        assert_eq!(delay(0.995, 20.), Duration::from_millis(5));
        assert_eq!(delay(1., 20.), Duration::ZERO);
        delay(1.5, 20.);
        assert_eq!(delay(1.6, 20.), Duration::MAX);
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
fn thumb_tween_clamps_elapsed_time_before_retargeting() {
    egui::__run_test_ui(|ui| {
        let mut tween = Tween::at(0.);
        assert_eq!(tween.sample(ui, 0., 1., 0., None), 0.);
        assert_eq!(
            tween.sample(ui, 0.075, 1., 0., None),
            crate::fast_out_slow_in(0.5)
        );
        assert_eq!(tween.sample(ui, 0.3, 0., 0., None), 1.);
    });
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

// One item size per layout pass, all within a single rendered frame.
fn lazy_thumb(ctx: &Context, time: f64, reverse: bool, passes: &[f32]) -> f32 {
    let mut pass = 0;
    let out = ctx.run(
        RawInput {
            time: Some(time),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    let sizes = [passes[pass]; 10];
                    let mut offset = 0.;
                    let mut adapter = LazyListScrollAdapter::new(&mut offset, 200., &sizes)
                        .reverse_layout(reverse);
                    let view = Rect::from_min_size(Pos2::ZERO, vec2(120., 200.));
                    VerticalScrollBar::new()
                        .fade(false)
                        .attach_adapter(ui, Id::new("length"), view, &mut adapter)
                        .unwrap();
                });
            pass += 1;
            if pass < passes.len() {
                ctx.request_discard("measure the rows again");
            }
        },
    );
    assert_eq!(pass, passes.len());
    let thumb = out
        .shapes
        .iter()
        .rev()
        .find_map(|s| match &s.shape {
            Shape::Path(p) => Some(Rect::from_points(&p.points)),
            _ => None,
        })
        .unwrap();
    if reverse {
        assert!((thumb.bottom() - 200.).abs() < 0.001);
    } else {
        assert!(thumb.top().abs() < 0.001);
    }
    thumb.height()
}

#[test]
fn lazy_list_length_starts_on_the_next_frame_clock_even_after_relayout() {
    for reverse in [false, true] {
        let ctx = Context::default();
        let frame = |time, passes: &[f32]| lazy_thumb(&ctx, time, reverse, passes);
        assert!((frame(0., &[100.]) - 40.).abs() < 0.001);
        assert!((frame(0.01, &[50., 50.]) - 40.).abs() < 0.001);
        // A long wait for the next frame does not consume animation time.
        assert!((frame(0.25, &[50., 50.]) - 40.).abs() < 0.001);
        let halfway = 40. + 40. * 0.77556;
        assert!((frame(0.325, &[50.]) - halfway).abs() < 0.02);
        // A reversal starts from the displayed length, with its own clock.
        assert!((frame(0.325, &[100.]) - halfway).abs() < 0.02);
        assert!((frame(0.36, &[100.]) - halfway).abs() < 0.02);
        let back = halfway + (40. - halfway) * 0.77556;
        assert!((frame(0.435, &[100.]) - back).abs() < 0.02);
        assert!((frame(0.52, &[100.]) - 40.).abs() < 0.001);
    }
}

#[test]
fn lazy_list_retarget_discards_intermediate_estimates_and_respects_reduced_motion() {
    let ctx = Context::default();
    let frame = |time, passes: &[f32]| lazy_thumb(&ctx, time, false, passes);
    frame(0., &[100.]);
    frame(0.01, &[50.]);
    // A second estimate supersedes the first before it can advance.
    assert!((frame(0.03, &[75., 80.]) - 40.).abs() < 0.001);
    assert!((frame(0.08, &[80.]) - 40.).abs() < 0.001);
    assert!((frame(0.24, &[80.]) - 50.).abs() < 0.001);
    frame(0.25, &[100.]);
    ctx.style_mut(|style| style.animation_time = 0.);
    assert!((frame(0.26, &[100.]) - 40.).abs() < 0.001);
    assert!((frame(0.27, &[50.]) - 80.).abs() < 0.001);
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
fn lazy_list_includes_rows_under_padding_but_anchors_after_it() {
    let sizes = [40., 80., 20., 100., 10., 90.];
    for reverse in [false, true] {
        let mut offset = 55.;
        let mut adapter = LazyListScrollAdapter::new(&mut offset, 100., &sizes)
            .content_padding(20., 15.)
            .item_spacing(5.)
            .reverse_layout(reverse);
        // Complete sizes of the three visible rows average 46 pixels.
        // Row zero ends 5 pixels into the viewport, but row one anchors
        // the indicator at 10 pixels into its estimated 51-pixel stride.
        assert_eq!(adapter.content_size(), 336.);
        assert_eq!(adapter.viewport_size(), 100.);
        assert_eq!(adapter.scroll_offset(), if reverse { 175. } else { 61. });
        adapter.scroll_to(if reverse { 145. } else { 91. });
        // Nearby drags scroll by the logical delta. The new visible set
        // changes both the estimated range and the displayed position.
        assert_eq!(adapter.content_size(), 456.);
        assert_eq!(adapter.scroll_offset(), if reverse { 245. } else { 111. });
        assert_eq!(offset, 85.);
    }
}

#[test]
fn lazy_list_averages_in_physical_pixels_and_excludes_the_far_boundary() {
    let sizes = [21.5, 11., 40.5, 55., 84.];
    let mut offset = 0.5;
    let mut adapter = LazyListScrollAdapter::new(&mut offset, 32., &sizes).pixels_per_point(2.);
    // The third item starts at exactly the viewport's far edge. The
    // integer mean of the first two (43 and 22 px) is 32 px, not 33.
    assert_eq!(adapter.content_size(), 80.);
    assert_eq!(adapter.scroll_offset(), 0.5);
    adapter.scroll_to(1.);
    assert_eq!(adapter.content_size(), 120.);
    assert_eq!(adapter.scroll_offset(), 1.);
}

#[test]
fn lazy_list_thumb_uses_the_full_viewport_on_an_inset_track() {
    let sizes = [80., 160., 40., 200., 20., 180.];
    let mut offset = 110.;
    let ctx = Context::default();
    let mut frame = |events| {
        let out = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let mut adapter = LazyListScrollAdapter::new(&mut offset, 200., &sizes)
                            .content_padding(40., 30.)
                            .item_spacing(10.);
                        let track = Rect::from_min_max(pos2(0., 40.), pos2(120., 170.));
                        VerticalScrollBar::new()
                            .fade(false)
                            .attach_adapter(ui, Id::new("lazy-list"), track, &mut adapter)
                            .unwrap();
                    });
            },
        );
        out.shapes
            .iter()
            .rev()
            .find_map(|s| match &s.shape {
                Shape::Path(p) => Some(Rect::from_points(&p.points)),
                _ => None,
            })
            .unwrap()
    };
    let thumb = frame(vec![]);
    // content = 93 * 6 + 10 * 5 + 70, indicator offset = 93 + 10 + 20.
    assert!((thumb.top() - (40. + 130. * 123. / 678.)).abs() < 0.001);
    assert!((thumb.height() - 130. * 200. / 678.).abs() < 0.001);
    // A centered track click scrolls by 116. The newly visible rows
    // average 133 px. The thumb's length animates, its offset changes now.
    let moved = frame(press(pos2(114., 105.)));
    assert!((offset - 226.).abs() < 0.001);
    let expected = 40. + (130. - thumb.height()) * 279. / 718.;
    assert!((moved.top() - expected).abs() < 0.001);
}

#[test]
fn lazy_list_far_jumps_seek_by_the_unrounded_mean_then_use_real_item_starts() {
    let sizes = [40., 80., 20., 100., 10., 90.];
    for reverse in [false, true] {
        let mut offset = 55.;
        let mut adapter = LazyListScrollAdapter::new(&mut offset, 100., &sizes)
            .content_padding(20., 15.)
            .item_spacing(5.)
            .reverse_layout(reverse);
        // 211 / (140 / 3 + 5) seeks item four plus 4 whole pixels.
        adapter.scroll_to(if reverse { 25. } else { 211. });
        assert_eq!(offset, 264.);
        let mut adapter = LazyListScrollAdapter::new(&mut offset, 100., &sizes)
            .content_padding(20., 15.)
            .item_spacing(5.)
            .reverse_layout(reverse);
        adapter.scroll_to(if reverse {
            adapter.max_scroll_offset()
        } else {
            0.
        });
        assert_eq!(offset, 0.);
    }
}

#[test]
fn lazy_list_does_not_scroll_invalid_or_fitting_content() {
    for sizes in [&[][..], &[25., 25.], &[100., f32::NAN], &[100., -2.]] {
        let mut offset = 0.;
        let mut adapter = LazyListScrollAdapter::new(&mut offset, 100., sizes)
            .content_padding(20., 10.)
            .reverse_layout(true);
        assert_eq!(adapter.max_scroll_offset(), 0.);
        adapter.scroll_to(10.);
        assert_eq!(offset, 0.);
    }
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
fn a_first_move_batched_with_the_lift_still_scrolls_the_held_thumb() {
    let mut s = Scene::default();
    let bar = VerticalScrollBar::new().fade(false);
    s.step(bar, 200., 0., vec![]);
    s.step(bar, 200., 0.02, press(pos2(114., 20.)));
    let (response, _) = s.step(
        bar,
        200.,
        0.02,
        vec![
            Event::PointerMoved(pos2(114., 50.)),
            Event::PointerButton {
                pos: pos2(114., 53.),
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
            Event::PointerMoved(pos2(114., 100.)),
        ],
    );
    assert!(response.changed());
    assert_eq!(s.offset, 150.);
    s.step(bar, 200., 0.02, vec![]);
    assert_eq!(s.offset, 150.);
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
fn hover_stays_inside_the_padded_strip_despite_egui_hit_slop() {
    fn check<const H: bool>(rtl: bool) {
        let mut scene = Scene::default();
        let bar = ScrollBar::<H>::new()
            .right_to_left(rtl)
            .track_padding(Margin::same(16));
        let at = |along, from_edge| {
            if H {
                pos2(along, 120. - from_edge)
            } else {
                pos2(if rtl { from_edge } else { 120. - from_edge }, along)
            }
        };
        scene.step(bar, 200., 0., vec![]);
        // All three miss by less than egui's default interaction radius.
        for p in [at(100., 14.), at(14., 6.), at(186., 6.)] {
            let (response, thumb) = scene.step(bar, 200., 0.02, vec![Event::PointerMoved(p)]);
            assert!(!response.hovered() && thumb.is_none());
        }
        let (response, thumb) =
            scene.step(bar, 200., 0.02, vec![Event::PointerMoved(at(100., 6.))]);
        assert!(response.hovered() && thumb.is_some());
    }
    for rtl in [false, true] {
        check::<true>(rtl);
        check::<false>(rtl);
    }
}

#[test]
fn track_press_requires_visibility_or_a_mouse_enter_and_respects_the_clip() {
    let bar = VerticalScrollBar::new();
    let pos = pos2(114., 100.);
    for (visible, enter, clipped, expected) in [
        (false, false, false, 0.),
        (false, true, false, 400.),
        (true, false, false, 400.),
        (true, true, true, 0.),
    ] {
        let mut scene = Scene::default();
        let bar = bar.fade(!visible);
        scene.step(bar, 200., 0., vec![]);
        if clipped {
            scene.clip = Some(Rect::from_min_max(Pos2::ZERO, pos2(120., 98.)));
        }
        let mut events = press(pos);
        if !enter {
            events.remove(0);
        }
        scene.step(bar, 200., 0.02, events);
        assert_eq!(scene.offset, expected);
    }
}

fn touch_packet(pos: Pos2, down: bool) -> Vec<Event> {
    let mut events = vec![Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase: if down {
            egui::TouchPhase::Start
        } else {
            egui::TouchPhase::Move
        },
        pos,
        force: None,
    }];
    if down {
        events.extend(press(pos));
    } else {
        events.push(Event::PointerMoved(pos));
    }
    events
}

#[test]
fn a_first_touch_uses_the_full_thumb_strip_in_both_layout_directions() {
    fn check<const H: bool>(rtl: bool, reverse: bool) {
        let mut scene = Scene {
            reverse,
            ..Default::default()
        };
        let bar = ScrollBar::<H>::new().fade(false).right_to_left(rtl);
        let at = |moved: f32| {
            let along = if reverse { 180. - moved } else { 20. + moved };
            if H {
                pos2(if rtl { 200. - along } else { along }, 98.)
            } else {
                pos2(if rtl { 22. } else { 98. }, along)
            }
        };
        scene.step(bar, 200., 0., vec![]);
        // 22 points from the outer edge lies beyond even the expanded
        // mouse search radius but inside the 24-point touch target.
        scene.step(bar, 200., 0.02, touch_packet(at(0.), true));
        scene.step(bar, 200., 0.02, touch_packet(at(20.), false));
        assert!((scene.offset - 100.).abs() < 0.001);
        // Once captured, leaving the strip on the cross axis does not drop the drag.
        let mut outside = at(40.);
        outside[ScrollBar::<H>::CROSS] = 60.;
        scene.step(bar, 200., 0.02, touch_packet(outside, false));
        assert!((scene.offset - 200.).abs() < 0.001);
    }
    for rtl in [false, true] {
        for reverse in [false, true] {
            check::<true>(rtl, reverse);
            check::<false>(rtl, reverse);
        }
    }
}

#[test]
fn a_touch_outside_the_visible_thumb_or_owned_elsewhere_does_not_scrub() {
    for (pos, visible, occupied) in [
        (pos2(95., 20.), true, false),
        (pos2(98., 80.), true, false),
        (pos2(98., 20.), false, false),
        (pos2(98., 20.), true, true),
    ] {
        let mut scene = Scene {
            occupied: occupied.then(|| Rect::from_center_size(pos, vec2(8., 8.))),
            ..Default::default()
        };
        let bar = VerticalScrollBar::new().fade(!visible);
        scene.step(bar, 200., 0., vec![]);
        scene.step(bar, 200., 0.02, touch_packet(pos, true));
        scene.step(bar, 200., 0.02, touch_packet(pos + vec2(0., 20.), false));
        assert_eq!(scene.offset, 0.);
    }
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
