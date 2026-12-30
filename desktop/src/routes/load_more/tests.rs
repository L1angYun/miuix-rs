// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{Context, Event, Frame, FullOutput, Modifiers, MouseWheelUnit, Pos2, RawInput, Shape};

struct Scene {
    page: LoadMore,
    ctx: Context,
    out: FullOutput,
    now: f64,
    size: Vec2,
    density: f32,
    show_top: bool,
    glass: bool,
    blur: bool,
}

impl Scene {
    fn new(show_top: bool) -> Self {
        let mut scene = Self {
            page: LoadMore::default(),
            ctx: Context::default(),
            out: FullOutput::default(),
            now: 0.,
            size: vec2(420., 560.),
            density: 1.,
            show_top,
            glass: true,
            blur: true,
        };
        scene.step(vec![]);
        scene
    }

    fn step(&mut self, events: Vec<Event>) -> bool {
        self.now += 0.016;
        let mut back = false;
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.now),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(self.density);
        self.out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    back = self.page.show(
                        ui,
                        Header::unobstructed(self.show_top, self.glass, self.blur),
                    );
                });
        });
        back
    }

    fn wheel(&mut self, down: f32) {
        // Keep each trackpad event below egui's wheel smoothing threshold.
        let packets = (down.abs() / 7.).ceil().max(1.) as usize;
        let mut events = vec![Event::PointerMoved(pos2(200., 300.))];
        events.extend((0..packets).map(|_| Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -down / packets as f32),
            modifiers: Modifiers::NONE,
        }));
        self.step(events);
    }

    fn label(&self, label: &str) -> Option<Pos2> {
        self.out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == label => Some(t.pos),
            _ => None,
        })
    }

    fn rows(&self) -> Rect {
        self.out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Path(path) => {
                    let rect = Rect::from_points(&path.points);
                    (rect.height() > 1000.).then_some(rect)
                }
                _ => None,
            })
            .unwrap()
    }

    fn paints(&self, texture: TextureId) -> bool {
        fn uses(shape: &Shape, texture: TextureId) -> bool {
            match shape {
                Shape::Mesh(m) => m.texture_id == texture,
                Shape::Vec(shapes) => shapes.iter().any(|s| uses(s, texture)),
                _ => false,
            }
        }
        self.out.shapes.iter().any(|s| uses(&s.shape, texture))
    }

    fn fling(&mut self) {
        let start = pos2(140., 450.);
        let end = pos2(140., 150.);
        self.step(vec![Event::PointerMoved(start)]);
        self.step(vec![button(start, true)]);
        self.step(vec![Event::PointerMoved(start.lerp(end, 0.5))]);
        self.step(vec![Event::PointerMoved(end)]);
        self.step(vec![button(end, false)]);
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn a_partial_twenty_eighth_row_triggers_one_footer_and_preserves_the_scroll_position() {
    let mut s = Scene::new(false);
    assert!(s.label(TITLE).is_none());
    assert!(s.label(HINT).is_some());
    assert!(s.label("Items: 30 · Pages loaded: 0").is_some());
    assert!(s.label("Item 1").is_some());
    assert!(s.label("Item 28").is_none());
    let rows = s.rows();
    assert_eq!(rows.left(), 12.);
    let pitch = rows.height() / 30.;
    s.wheel(rows.top() + 27. * pitch - s.size.y - 1.);
    assert!(s.label("Item 27").is_some());
    assert!(s.label("Item 28").is_none());
    assert!(s.page.deadline.is_none());
    s.wheel(2.);
    assert!(s.label("Item 28").is_some());
    let deadline = s.page.deadline.unwrap();
    assert_eq!(deadline, s.now + 0.8);
    s.wheel(220.);
    assert!(s.label("Loading more…").is_some());
    let ring = s
        .out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Circle(c) if c.radius == 9. && c.stroke.width == 2. => Some(c.center),
            _ => None,
        })
        .unwrap();
    assert!(s.out.shapes.iter().any(|s| matches!(&s.shape,
        Shape::Circle(c) if c.radius == 2. && (c.center.distance(ring) - 5.).abs() < 0.01)));
    assert!((s.label("Loading more…").unwrap().x - ring.x - 18.).abs() < 0.1);
    assert!(s.page.motion.over < 0.);
    let offset = s.page.motion.scroll;
    s.now = deadline - 0.017;
    s.step(vec![]);
    assert_eq!(s.page.deadline, Some(deadline));
    assert_eq!(s.page.pages, 0);
    s.step(vec![]);
    assert_eq!(s.page.count(), 50);
    assert!(s.page.deadline.is_none());
    assert!(s.label("Loading more…").is_none());
    assert!(s.label("Item 31").is_some());
    assert_eq!(s.page.motion.scroll, offset);
    assert!(s.page.motion.over < 0.);
    s.wheel(-3000.);
    assert!(s.label("Items: 50 · Pages loaded: 1").is_some());
}

#[test]
fn native_row_metrics_set_the_load_boundary_and_footer_height() {
    for density in [1.25_f32, 1.75] {
        let mut s = Scene::new(false);
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts
            .families
            .insert(miuix::typography::FontWeight::Normal.family(), stack);
        s.ctx.set_fonts(fonts);
        miuix::typography::set_platform_metrics(&s.ctx, true);
        if density == 1.25 {
            // The text, rather than the spinner, can set the footer height.
            let mut styles = TextStyles::default();
            styles.body2 = styles.body2.line_height(2.);
            styles.apply(&s.ctx);
        }
        s.density = density;
        s.size.y = 800.;
        s.step(vec![]);
        let px = |dp: f32| (dp * density).round();
        let line = |label: &str| {
            s.out
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::Text(t) if t.galley.text() == label => {
                        t.galley.job.sections[0].format.line_height
                    }
                    _ => None,
                })
                .unwrap()
        };
        let pitch = 2. * px(14.) + px(line("Item 1"));
        let footer = 2. * px(14.) + px(20.).max(px(line("Items: 30 · Pages loaded: 0")));
        assert_eq!(
            px(s.label("Item 8").unwrap().y - s.label("Item 1").unwrap().y),
            7. * pitch
        );
        let rows = s.rows();
        assert_eq!(px(rows.height()), 30. * pitch);
        let boundary = px(rows.top()) + 27. * pitch - px(s.size.y);
        s.page.motion.scroll = boundary / density;
        s.step(vec![]);
        assert!(s.page.deadline.is_none());
        s.page.motion.scroll = (boundary + 1.) / density;
        s.step(vec![]);
        assert_eq!(s.page.deadline, Some(s.now + 0.8));
        assert_eq!(px(s.rows().height() - rows.height()), footer);
    }
}

#[test]
fn another_fling_after_a_bounce_reaches_the_next_page() {
    let mut s = Scene::new(false);
    s.fling();
    let released = s.page.motion.scroll;
    s.step(vec![]);
    assert!(s.page.motion.scroll > released);
    let mut overscrolled = false;
    for _ in 0..80 {
        s.step(vec![]);
        overscrolled |= s.page.motion.over < -1.;
    }
    assert!(overscrolled);
    assert_eq!(s.page.pages, 1);
    assert_eq!(s.page.motion.over, 0.);
    let before = s.page.motion.scroll;
    s.fling();
    let released = s.page.motion.scroll;
    assert!(released > before);
    s.step(vec![]);
    assert!(s.page.motion.scroll > released);
    for _ in 0..80 {
        s.step(vec![]);
    }
    assert_eq!(s.page.pages, 2);
    assert_eq!(s.page.count(), 70);
}

#[test]
fn leaving_the_threshold_while_loading_neither_cancels_nor_restarts_the_deadline() {
    let mut s = Scene::new(false);
    s.wheel(1200.);
    let deadline = s.page.deadline.unwrap();
    s.wheel(-400.);
    s.wheel(400.);
    assert_eq!(s.page.deadline, Some(deadline));
    s.wheel(-400.);
    let scroll = s.page.motion.scroll;
    for _ in 0..120 {
        s.step(vec![]);
    }
    assert_eq!(s.page.count(), 50);
    assert_eq!(s.page.motion.scroll, scroll);
    assert_eq!(s.page.deadline, None);
}

#[test]
fn the_header_consumes_scroll_once_and_back_is_only_active_when_visible() {
    let mut s = Scene::new(true);
    assert!(s.label(TITLE).is_some());
    let initial = s.label("Item 1").unwrap().y;
    s.wheel(24.);
    let same_frame = s.label("Item 1").unwrap().y;
    assert!((initial - same_frame - 24.).abs() < 0.1);
    s.step(vec![]);
    let moved = initial - s.label("Item 1").unwrap().y;
    assert!((moved - 24.).abs() < 0.1, "shift was {moved}");
    let back = pos2(36., 26.);
    assert!(!s.step(vec![Event::PointerMoved(back), button(back, true)]));
    assert!(s.step(vec![button(back, false)]));
    s.show_top = false;
    s.step(vec![]);
    assert!(s.label(TITLE).is_none());
    assert!(!s.step(vec![button(back, true), button(back, false)]));
}

#[test]
fn toolbar_material_and_back_follow_both_style_switches() {
    let blur_band = TextureId::User(u64::MAX - 3);
    let mut s = Scene::new(true);
    s.wheel(260.);
    let before = s.page.motion.scroll;
    for glass in [true, false] {
        for blur in [true, false] {
            s.glass = glass;
            s.blur = blur;
            for _ in 0..25 {
                s.step(vec![]);
            }
            assert_eq!(s.paints(blur_band), glass && blur);
            assert_eq!(s.paints(crate::gpu::NAV_BLUR), !glass && blur);
            let back = pos2(34., 34.);
            assert!(!s.step(vec![Event::PointerMoved(back), button(back, true)]));
            assert!(s.step(vec![button(back, false)]));
            assert_eq!(s.page.motion.scroll, before);
            assert_eq!(s.page.count(), 30);
        }
    }
}

#[test]
fn partial_wheel_scroll_snaps_only_after_the_last_idle_delay() {
    let mut s = Scene::new(true);
    let expansion = s.page.motion.expansion;
    assert!(expansion > 0.);
    s.wheel(0.2 * expansion);
    for _ in 0..9 {
        s.step(vec![]);
    }
    s.wheel(0.1 * expansion);
    for _ in 0..11 {
        s.step(vec![]);
    }
    assert!((s.page.motion.scroll - 0.3 * expansion).abs() < 0.01);
    for _ in 0..20 {
        s.step(vec![]);
    }
    assert_eq!(s.page.motion.scroll, 0.);
    s.wheel(0.75 * expansion);
    for _ in 0..35 {
        s.step(vec![]);
    }
    assert_eq!(s.page.motion.scroll, expansion);
    assert!((s.rows().top() - 64. - s.page.motion.first_row).abs() < 0.1);
}

#[test]
fn a_width_change_reflows_the_hint_without_moving_the_visible_rows() {
    let mut s = Scene::new(true);
    s.wheel(640.);
    let before = s.rows().top();
    let old_card = s.page.motion.first_row;
    assert!(before < 0.);
    s.size.x = 920.;
    s.step(vec![]);
    assert_eq!(s.page.motion.expansion, 0.);
    assert!(s.page.motion.first_row < old_card);
    assert!((before - s.rows().top()).abs() < 0.1);
    s.size.x = 420.;
    s.step(vec![]);
    assert!(s.page.motion.expansion > 0.);
    assert!((before - s.rows().top()).abs() < 0.1);
    assert!((s.page.motion.scroll - 640.).abs() < 0.1);
}

#[test]
fn last_drag_sample_on_release_is_applied_once() {
    let mut s = Scene::new(false);
    s.ctx.style_mut(|style| style.animation_time = 0.);
    let at = pos2(160., 360.);
    s.step(vec![Event::PointerMoved(at), button(at, true)]);
    s.step(vec![Event::PointerMoved(at - vec2(0., 30.))]);
    let end = at - vec2(0., 85.);
    s.step(vec![Event::PointerMoved(end), button(end, false)]);
    assert_eq!(s.page.motion.scroll, 85.);
    s.step(vec![]);
    assert_eq!(s.page.motion.scroll, 85.);
}

#[test]
fn hover_after_lift_in_the_same_input_batch_never_reverses_a_fling() {
    let mut s = Scene::new(false);
    let start = pos2(160., 300.);
    let end = pos2(160., 200.);
    s.step(vec![Event::PointerMoved(start), button(start, true)]);
    s.step(vec![Event::PointerMoved(pos2(160., 250.))]);
    s.step(vec![
        Event::PointerMoved(end),
        button(end, false),
        Event::PointerMoved(pos2(160., 430.)),
    ]);
    assert_eq!(s.page.motion.scroll, 100.);
    assert_eq!(s.page.motion.over, 0.);
    assert!(s.page.motion.fling < 0.);
    s.step(vec![]);
    assert!(s.page.motion.scroll > 100.);
}

#[test]
fn a_held_overscroll_can_resume_into_the_appended_rows_without_a_reset() {
    let mut s = Scene::new(false);
    let initial = s.rows();
    s.wheel(1_120.);
    let start = pos2(160., 400.);
    s.step(vec![Event::PointerMoved(start), button(start, true)]);
    let at = start - vec2(0., 100.);
    s.step(vec![Event::PointerMoved(at)]);
    let offset = s.page.motion.scroll;
    let stretched = s.page.motion.over;
    assert!(stretched < 0.);
    assert!(s.label("Loading more…").is_some());
    let pending = s.rows();
    for _ in 0..55 {
        s.step(vec![]);
    }
    let loaded = s.rows();
    assert_eq!(s.page.count(), 50);
    assert_eq!(s.page.motion.scroll, offset);
    assert_eq!(s.page.motion.over, stretched);
    assert!(s.label("Item 31").is_some());
    assert!(s.label("Loading more…").is_none());
    assert_eq!(loaded.top(), pending.top());
    assert!((pending.height() - initial.height() - 48.).abs() < 0.1);
    let pitch = initial.height() / 30.;
    assert!((loaded.height() - 50. * pitch).abs() < 0.1);
    s.step(vec![Event::PointerMoved(at - vec2(0., 190.))]);
    assert_eq!(s.page.motion.scroll, offset + 190.);
    assert!(s.page.motion.over.abs() < 0.01);
}

#[test]
fn a_touch_starts_at_its_own_origin_and_cancel_cannot_launch_a_fling() {
    let mut s = Scene::new(false);
    s.step(vec![Event::PointerMoved(pos2(160., 460.))]);
    let touch = |phase, pos| Event::Touch {
        device_id: egui::TouchDeviceId(2),
        id: egui::TouchId(3),
        phase,
        pos,
        force: None,
    };
    let start = pos2(160., 300.);
    s.step(vec![
        touch(egui::TouchPhase::Start, start),
        Event::PointerMoved(start),
        button(start, true),
    ]);
    assert_eq!(s.page.motion.scroll, 0.);
    let end = pos2(160., 220.);
    s.step(vec![
        touch(egui::TouchPhase::Move, end),
        Event::PointerMoved(end),
    ]);
    assert_eq!(s.page.motion.scroll, 80.);
    s.step(vec![touch(egui::TouchPhase::Cancel, end)]);
    s.step(vec![button(end, false)]);
    for _ in 0..8 {
        s.step(vec![]);
    }
    assert_eq!(s.page.motion.scroll, 80.);
}

#[test]
fn near_full_stretch_preserves_the_finger_position_until_reversal() {
    let mut s = Scene::new(false);
    let start = pos2(180., 1.);
    s.step(vec![Event::PointerMoved(start), button(start, true)]);
    s.step(vec![Event::PointerMoved(pos2(start.x, 559.75))]);
    assert!((s.page.motion.over - s.size.y / 3.).abs() < 0.001);
    s.step(vec![Event::PointerMoved(start - vec2(0., 12.))]);
    assert_eq!(s.page.motion.over, 0.);
    assert_eq!(s.page.motion.scroll, 12.);
}

#[test]
fn dragging_back_from_the_upper_bounce_spends_stretch_before_scrolling() {
    let mut s = Scene::new(false);
    let start = pos2(180., 260.);
    s.step(vec![Event::PointerMoved(start), button(start, true)]);
    let pull = start + vec2(0., 70.);
    s.step(vec![Event::PointerMoved(pull)]);
    assert_eq!(s.page.motion.scroll, 0.);
    assert!((s.page.motion.over - 61.61458).abs() < 0.01);
    s.step(vec![Event::PointerMoved(pull - vec2(0., 32.))]);
    assert_eq!(s.page.motion.scroll, 0.);
    s.step(vec![Event::PointerMoved(start - vec2(0., 30.))]);
    assert!((s.page.motion.scroll - 30.).abs() < 0.01);
    assert!(s.page.motion.over.abs() < 0.01);
}

#[test]
fn a_fast_touch_up_with_pointer_gone_keeps_the_last_sample_then_coasts() {
    let mut s = Scene::new(false);
    let start = pos2(160., 400.);
    let end = start - vec2(0., 80.);
    s.step(vec![Event::PointerMoved(start), button(start, true)]);
    s.step(vec![
        Event::PointerMoved(end),
        button(end, false),
        Event::PointerGone,
    ]);
    assert_eq!(s.page.motion.scroll, 80.);
    assert!(s.page.motion.fling < 0.);
    s.step(vec![]);
    assert!(s.page.motion.scroll > 80.);
}

#[test]
fn last_segment_reversal_wins_over_older_velocity_and_a_pause_clears_it() {
    let mut s = Scene::new(false);
    s.wheel(320.);
    let start = pos2(160., 400.);
    let turn = start - vec2(0., 180.);
    let end = turn + vec2(0., 60.);
    s.step(vec![Event::PointerMoved(start), button(start, true)]);
    s.step(vec![Event::PointerMoved(turn)]);
    s.step(vec![Event::PointerMoved(end)]);
    s.step(vec![button(end, false)]);
    let released = s.page.motion.scroll;
    assert!((released - 440.).abs() < 0.01);
    assert!(s.page.motion.fling > 0.);
    s.step(vec![]);
    assert!(s.page.motion.scroll < released);

    s.step(vec![Event::PointerMoved(start), button(start, true)]);
    s.step(vec![Event::PointerMoved(end)]);
    let held = s.page.motion.scroll;
    for _ in 0..10 {
        s.step(vec![]);
    }
    s.step(vec![button(end, false)]);
    s.step(vec![]);
    assert_eq!(s.page.motion.scroll, held);
    assert_eq!(s.page.motion.fling, 0.);
}

#[test]
fn pointer_loss_without_release_cancels_the_old_contact_and_its_stretch() {
    let mut s = Scene::new(false);
    let start = pos2(160., 200.);
    let pull = start + vec2(0., 80.);
    s.step(vec![Event::PointerMoved(start), button(start, true)]);
    s.step(vec![Event::PointerMoved(pull)]);
    assert!(s.page.motion.over > 0.);
    s.step(vec![Event::PointerGone]);
    assert_eq!(s.page.motion.over, 0.);
    assert!(s.page.motion.contact.is_none());
    let returned = pos2(160., 100.);
    s.step(vec![Event::PointerMoved(returned)]);
    s.step(vec![button(returned, false)]);
    s.step(vec![]);
    assert_eq!(s.page.motion.scroll, 0.);
    assert_eq!(s.page.motion.fling, 0.);
    assert_eq!(s.page.motion.velocity, 0.);
}

#[test]
fn a_page_inserted_during_rebound_keeps_the_layer_clip_and_goes_idle() {
    let mut s = Scene::new(false);
    s.wheel(3000.);
    let offset = s.page.motion.scroll;
    s.now = s.page.deadline.unwrap();
    s.step(vec![]);
    assert_eq!(s.page.count(), 50);
    assert_eq!(s.page.motion.scroll, offset);
    assert!(s.page.motion.over < -100.);
    // Only the old bottom padding has room for a new row. The spring
    // translates its clip with the content, not the logical visible range.
    assert!(s.label("Item 31").is_some());
    assert!(s.label("Item 32").is_none());
    for _ in 0..100 {
        s.step(vec![]);
    }
    assert_eq!(s.page.motion.over, 0.);
    assert_eq!(s.page.motion.velocity, 0.);
    assert!(!s.ctx.has_requested_repaint());
}

#[test]
fn fast_boundary_handoff_and_reverse_use_the_factory_velocities_once() {
    let mut motion = Motion {
        scroll: 90.,
        ..Default::default()
    };
    motion.release(-10_000., 1.);
    motion.advance(0.016, 100., 1.);
    assert_eq!(motion.scroll, 100.);
    assert_eq!(motion.fling, 0.);
    assert_eq!(motion.over, 0.);
    assert_eq!(motion.velocity, -9984. / 1.53333);
    assert_eq!(motion.frequency, TAU / 0.55);
    motion.advance(0.016, 100., 1.);
    assert!(motion.over < -1.);
    motion.release(1200., 1.);
    assert_eq!(motion.fling, 1200. / 2.13333);
    assert_eq!(motion.velocity, 1200.);
    assert_eq!(motion.frequency, TAU / 0.4);
    motion.advance(0.016, 100., 1.);
    assert!(motion.scroll < 100.);
}

#[test]
fn only_stretch_above_one_physical_pixel_consumes_a_reversal() {
    for (density, consumed) in [(1., 0.), (2., 0.75)] {
        let mut motion = Motion::default();
        motion.shift(0.75, 120., 560., density);
        motion.shift(-8., 120., 560., density);
        assert_eq!(motion.scroll, 8. - consumed);
        motion.release(0., density);
        assert_eq!(motion.over, 0.);
        assert_eq!(motion.velocity, 0.);
    }
}

#[test]
fn fractional_scroll_well_inside_a_long_list_never_starts_a_spring() {
    let mut motion = Motion {
        scroll: 1_000_000.,
        ..Default::default()
    };
    motion.shift(-0.1, 2_000_000., 560., 1.);
    assert_eq!(motion.over, 0.);
    assert_eq!(motion.raw_drag, Some(0.));
}

#[test]
fn a_line_height_change_preserves_the_first_visible_item_and_its_offset() {
    let mut motion = Motion::default();
    motion.resize(60., 125., 48.);
    motion.scroll = 60. + 125. + 12. * 48. + 10.;
    motion.resize(0., 90., 54.);
    assert_eq!(motion.scroll, 90. + 12. * 54. + 10.);
    motion.resize(60., 125., 48.);
    assert_eq!(motion.scroll, 60. + 125. + 12. * 48. + 10.);
}
