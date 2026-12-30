// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Event, PointerButton, Pos2, RawInput, pos2};

struct Scene {
    ctx: Context,
    open: bool,
    body: f32,
    keyboard: f32,
    allow: bool,
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Default::default(),
    }
}

impl Scene {
    fn new(body: f32) -> Self {
        let mut scene = Self {
            ctx: Context::default(),
            open: true,
            body,
            keyboard: 0.,
            allow: true,
        };
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        scene.frame(vec![]);
        scene.frame(vec![]);
        scene
    }

    fn frame(&mut self, events: Vec<Event>) -> BottomSheetResponse<()> {
        let mut result = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 800.))),
            events,
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| {
            result = Some(
                BottomSheet::new("probe")
                    .allow_dismiss(self.allow)
                    .outside_margin(vec2(12., 20.))
                    .window_insets(40., self.keyboard)
                    .show(ctx, &mut self.open, |ui| ui.add_space(self.body)),
            );
        });
        result.unwrap()
    }

    fn state(&self) -> State {
        let key = BottomSheet::new("probe").id.with("motion");
        self.ctx.data(|d| d.get_temp(key)).unwrap()
    }
}

#[test]
fn window_is_requested_on_painted_passes_only_including_exit() {
    for window in [false, true] {
        let ctx = Context::default();
        let frame = |open: &mut bool| {
            let mut response = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 800.))),
                    ..Default::default()
                },
                |ctx| {
                    response = Some(BottomSheet::new("window-sheet").window(window).show(
                        ctx,
                        open,
                        |ui| ui.add_space(360.),
                    ));
                },
            );
            let response = response.unwrap();
            assert_eq!(
                crate::take_window_popup(&ctx),
                window && response.rect.is_some()
            );
            assert!(!crate::take_window_popup(&ctx));
            response
        };
        let mut open = false;
        assert!(frame(&mut open).rect.is_none());
        open = true;
        for _ in 0..60 {
            assert!(frame(&mut open).rect.is_some());
        }
        open = false;
        assert!(frame(&mut open).rect.is_some());
        assert!((0..120).any(|_| frame(&mut open).finished));
        assert!(frame(&mut open).rect.is_none());
    }
}

#[test]
fn keyboard_and_safe_area_bound_height_independently_and_keep_natural_size() {
    let mut s = Scene::new(1200.);
    for (keyboard, height) in [(0., 760.), (300., 500.), (10., 760.), (0., 760.)] {
        s.keyboard = keyboard;
        s.frame(vec![]);
        let panel = s.frame(vec![]).rect.unwrap();
        assert_eq!(panel.size(), vec2(396., height));
        assert_eq!(panel.bottom(), 800. - keyboard);
        assert_eq!(s.state().height(), 760.);
    }
}

#[test]
fn first_layout_above_the_keyboard_uses_measured_height_without_caching_it() {
    let mut s = Scene {
        ctx: Context::default(),
        open: true,
        body: 216.,
        keyboard: 300.,
        allow: true,
    };
    s.ctx.style_mut(|style| style.animation_time = 0.);
    s.frame(vec![]);
    let height = s.frame(vec![]).rect.unwrap().height();
    assert_eq!(s.state().natural_height, None);
    assert_eq!(s.state().height(), height);
    s.keyboard = 0.;
    s.frame(vec![]);
    assert_eq!(s.state().natural_height, Some(height));
}

#[test]
fn fling_notifies_once_after_leaving_the_screen() {
    let mut s = Scene::new(216.);
    let panel = s.frame(vec![]).rect.unwrap();
    let start = panel.center_top() + vec2(0., 12.);
    let end = start + vec2(0., 160.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    s.frame(vec![Event::PointerMoved(end)]);
    for _ in 0..12 {
        s.frame(vec![]);
    }
    assert_eq!(s.state().y, 160.);
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    let released = s.frame(vec![button(end, false)]);
    assert!(!released.dismiss_requested && !released.finished && s.open);
    assert_eq!(s.state().phase, Phase::Fling);
    for _ in 0..60 {
        let r = s.frame(vec![]);
        if r.finished {
            assert!(r.dismiss_requested && !s.open && r.rect.is_none());
            let hidden = s.frame(vec![]);
            assert!(!hidden.dismiss_requested && !hidden.finished);
            return;
        }
        assert!(s.open && !r.dismiss_requested);
        assert!(r.rect.unwrap().top() < 800.);
    }
    panic!("The fling never finished");
}

// Find a visible handle with more than 150 dp of *slide* remaining. Both the
// modal and the controls have been measured before injecting real input.
fn entering_sheet() -> (Scene, Rect) {
    let mut scene = Scene {
        ctx: Context::default(),
        open: true,
        body: 1200.,
        keyboard: 0.,
        allow: true,
    };
    scene.ctx.style_mut(|s| s.animation_time = 0.2);
    for _ in 0..30 {
        let panel = scene.frame(vec![]).rect.unwrap();
        if (300.0..430.0).contains(&scene.state().y) {
            return (scene, panel);
        }
    }
    panic!("The sheet did not animate in");
}

#[test]
fn dismissal_distance_excludes_the_unfinished_entry_slide() {
    for from_body in [false, true] {
        for distance in [24., 150., 151.] {
            let (mut s, panel) = entering_sheet();
            let start = panel.center_top() + vec2(0., if from_body { 100. } else { 12. });
            s.frame(vec![Event::PointerMoved(start), button(start, true)]);
            assert!(s.state().y > 150.);
            let end = start + vec2(0., distance);
            let grabbed = s.frame(vec![Event::PointerMoved(end)]).rect.unwrap();
            assert_eq!(s.state().y, distance);
            assert!(grabbed.top() > distance + 150.);
            let held = s.frame(vec![]).rect.unwrap();
            assert!(
                held.top() < grabbed.top(),
                "the slide must continue under a held drag"
            );
            for _ in 0..12 {
                s.frame(vec![]);
            }
            s.frame(vec![button(end, false)]);
            let dismiss = distance > 150.;
            assert_eq!(s.state().phase == Phase::Fling, dismiss);
            for _ in 0..60 {
                s.frame(vec![]);
            }
            assert_eq!(s.open, !dismiss);
        }
    }
}

#[test]
fn first_upward_scroll_during_entry_belongs_to_the_body() {
    let (mut s, panel) = entering_sheet();
    let start = panel.center_top() + vec2(0., 100.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    s.frame(vec![Event::PointerMoved(start - vec2(0., 32.))]);
    let state = s.state();
    assert_eq!(state.phase, Phase::Opening);
    assert!(
        state.body_offset.is_none(),
        "the slide must not consume list scroll"
    );
    s.frame(vec![Event::PointerMoved(start - vec2(0., 64.))]);
    assert_eq!(s.ctx.dragged_id(), s.state().scroll_drag());
    assert!(s.state().scroll_y > 0.);
}

#[test]
fn reversing_a_close_cannot_resume_the_previous_list_drag() {
    for back in [false, true] {
        let mut s = Scene::new(1200.);
        let start = pos2(160., 350.);
        s.frame(vec![Event::PointerMoved(start), button(start, true)]);
        s.frame(vec![Event::PointerMoved(start - vec2(0., 40.))]);
        s.frame(vec![Event::PointerMoved(start - vec2(0., 60.))]);
        let list = s.state().scroll_drag().unwrap();
        assert_eq!(s.ctx.dragged_id(), Some(list));
        assert!(s.state().drag.is_none());
        let offset = s.state().scroll_y;
        assert!(offset > 0.);

        s.ctx.style_mut(|style| style.animation_time = 0.2);
        let closing = if back {
            s.frame(vec![Event::Key {
                key: egui::Key::BrowserBack,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }])
        } else {
            s.open = false;
            s.frame(vec![])
        };
        assert_eq!(closing.dismiss_requested, back);
        assert!(!s.open && !closing.finished);
        assert_eq!(s.ctx.dragged_id(), None);

        s.open = true;
        let end = start - vec2(0., 120.);
        let reopened = s.frame(vec![Event::PointerMoved(end)]);
        assert!(!reopened.dismiss_requested && !reopened.finished);
        s.frame(vec![button(end, false)]);
        s.frame(vec![]);
        assert_eq!(s.state().scroll_y, offset);
        assert!(s.open);
    }
}

#[test]
fn an_external_close_leaves_another_drag_owner_alone() {
    let mut s = Scene::new(1200.);
    let start = pos2(160., 350.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    let other = Id::new("other pane");
    s.ctx.set_dragged_id(other);
    s.open = false;
    assert!(s.frame(vec![]).finished);
    assert_eq!(s.ctx.dragged_id(), Some(other));
}

#[test]
fn a_new_vertical_drag_can_catch_a_released_sheet_before_it_clears_the_screen() {
    for body in [false, true] {
        let mut s = Scene::new(1200.);
        let panel = s.frame(vec![]).rect.unwrap();
        let start = panel.center_top() + vec2(0., 12.);
        let end = start + vec2(0., 160.);
        s.frame(vec![Event::PointerMoved(start), button(start, true)]);
        s.frame(vec![Event::PointerMoved(end)]);
        for _ in 0..12 {
            s.frame(vec![]);
        }
        s.ctx.style_mut(|style| style.animation_time = 0.2);
        let flight = s.frame(vec![button(end, false)]).rect.unwrap();
        assert_eq!(s.state().phase, Phase::Fling);
        let before = s.state().y;
        let grab = flight.center_top() + vec2(0., if body { 120. } else { 12. });
        s.frame(vec![Event::PointerMoved(grab), button(grab, true)]);
        // A press alone does not interrupt the animation.
        assert!(s.state().y > before);
        let lift = grab - vec2(0., s.state().y - 40.);
        let caught = s.frame(vec![Event::PointerMoved(lift)]);
        assert!(!caught.dismiss_requested && !caught.finished && s.open);
        assert_eq!(s.state().phase, Phase::Settling);
        assert!((s.state().y - 40.).abs() < 0.01);
        assert_eq!(s.state().scroll_y, 0.);
        for _ in 0..12 {
            s.frame(vec![]);
        }
        let released = s.frame(vec![button(lift, false)]);
        assert!(!released.dismiss_requested && !released.finished && s.open);
        for _ in 0..60 {
            let result = s.frame(vec![]);
            assert!(!result.dismiss_requested && !result.finished && s.open);
        }
        assert_eq!(s.frame(vec![]).rect, Some(panel));
    }
}

#[test]
fn scrolled_body_catches_a_released_sheet_before_consuming_the_first_delta() {
    for (distance, phase) in [(96., Phase::Settling), (160., Phase::Fling)] {
        let mut s = Scene::new(1200.);
        let id = s.state().scroll_area.unwrap();
        let mut list = egui::scroll_area::State::load(&s.ctx, id).unwrap();
        list.offset.y = 96.;
        list.store(&s.ctx, id);
        let panel = s.frame(vec![]).rect.unwrap();
        let start = panel.center_top() + vec2(0., 12.);
        let end = start + vec2(0., distance);
        s.frame(vec![Event::PointerMoved(start), button(start, true)]);
        s.frame(vec![Event::PointerMoved(end)]);
        for _ in 0..12 {
            s.frame(vec![]);
        }
        s.ctx.style_mut(|style| style.animation_time = 0.2);
        let flight = s.frame(vec![button(end, false)]).rect.unwrap();
        assert_eq!(s.state().phase, phase);
        let grab = flight.center_top() + vec2(0., 120.);
        s.frame(vec![Event::PointerMoved(grab), button(grab, true)]);
        let held = s.state().y;
        assert!(held > 40. && held != distance);
        assert_eq!(s.state().scroll_y, 96.);

        // The list consumes the whole downward move. The panel stays put.
        let pull = grab + vec2(0., 24.);
        s.frame(vec![Event::PointerMoved(pull)]);
        s.frame(vec![]);
        assert_eq!(s.state().y, held);
        assert_eq!(s.state().scroll_y, 72.);

        // Reversing in this same gesture restores the panel first.
        let lift = pull - vec2(0., held - 40.);
        s.frame(vec![Event::PointerMoved(lift)]);
        assert!((s.state().y - 40.).abs() < 0.01);
        assert_eq!(s.state().scroll_y, 72.);
        for _ in 0..12 {
            s.frame(vec![]);
        }
        s.frame(vec![button(lift, false)]);
        assert_eq!(s.state().phase, Phase::Settling);
        assert!(s.open);
    }
}

#[test]
fn a_scrim_click_requests_dismissal_before_the_exit_animation() {
    let mut s = Scene::new(216.);
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    let outside = pos2(20., 20.);
    s.frame(vec![Event::PointerMoved(outside), button(outside, true)]);
    let r = s.frame(vec![button(outside, false)]);
    assert!(r.dismiss_requested && !r.finished && !s.open);
}

#[test]
fn upward_body_drag_restores_an_interrupted_sheet_before_scrolling_the_remainder() {
    let mut s = Scene::new(1200.);
    let start = pos2(160., 350.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    let mut state = s.state();
    state.phase = Phase::Settling;
    state.y = 40.;
    let key = BottomSheet::new("probe").id.with("motion");
    s.ctx.data_mut(|d| d.insert_temp(key, state));
    s.frame(vec![Event::PointerMoved(start - vec2(0., 10.))]);
    assert_eq!(s.state().y, 30.);
    assert_eq!(s.state().scroll_y, 0.);
    s.frame(vec![Event::PointerMoved(start - vec2(0., 70.))]);
    assert_eq!(s.state().y, 0.);
    assert_eq!(s.state().scroll_y, 30.);
}

#[test]
fn first_post_scroll_locks_eligibility_using_a_half_physical_pixel() {
    let drag = || Drag {
        last: Pos2::ZERO,
        body: true,
        pending: true,
        can_pull: None,
    };
    let mut at_top = drag();
    assert_eq!(at_top.nested_delta(10., 0., 0.125, 2.), 9.875);
    assert_eq!(at_top.nested_delta(10., 0., 3., 2.), 7.);
    let mut in_list = drag();
    assert_eq!(in_list.nested_delta(10., 0., 0.25, 2.), 0.);
    assert_eq!(in_list.nested_delta(20., 0., 0., 2.), 0.);
    let mut upward = drag();
    assert_eq!(upward.nested_delta(-10., 0., 0., 1.), 0.);
    assert_eq!(upward.nested_delta(40., 0., 0., 1.), 0.);
}

#[test]
fn standalone_title_uses_the_main_line_height_and_keeps_all_lines() {
    let ctx = crate::typography::test_metrics_context(true);
    let mut styles = TextStyles::default();
    styles.main = styles.main.line_height(1.5);
    styles.title4 = crate::typography::TextStyle::new(16.5).line_height(2.);
    styles.apply(&ctx);
    for label in ["First\nSecond", "A longer title that needs several lines"] {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(120., 480.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let colors = Colors::of(ui);
                        BottomSheet::new("wrapped title")
                            .title(label)
                            .title_and_handle(
                                ui,
                                Id::new("handle"),
                                colors,
                                &mut HeaderMotion::default(),
                                false,
                                None,
                            );
                    });
            },
        );
        let (text, clip) = output
            .shapes
            .into_iter()
            .find_map(|command| match command.shape {
                Shape::Text(t) if t.galley.text() == label => Some((t, command.clip_rect)),
                _ => None,
            })
            .unwrap();
        let format = &text.galley.job.sections[0].format;
        assert_eq!(format.font_id.size, 16.5);
        assert_eq!(format.line_height, Some(16.5 * 1.5));
        assert_eq!(text.galley.job.halign, Align::Center);
        assert!(!text.galley.elided);
        assert!(text.galley.rows.len() >= 2);
        assert!(clip.height() + 0.5 >= text.galley.size().y);
    }
}

#[test]
fn platform_title_centers_the_ink_inside_the_measured_box() {
    let ctx = crate::typography::test_metrics_context(true);
    for width in [360., 361.] {
        let mut expected = 0.;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 160.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let title = "Panel";
                        let measured = TextStyles::of(ui)
                            .title4
                            .medium()
                            .single_line_width(ui, title)
                            .unwrap();
                        expected = ((width - measured) * 0.5).round() + measured * 0.5;
                        let colors = Colors::of(ui);
                        BottomSheet::new("centered title")
                            .title(title)
                            .title_and_handle(
                                ui,
                                Id::new("handle"),
                                colors,
                                &mut HeaderMotion::default(),
                                true,
                                None,
                            );
                    });
            },
        );
        let title = output
            .shapes
            .into_iter()
            .find_map(|shape| match shape.shape {
                Shape::Text(t) if t.galley.text() == "Panel" => Some(t),
                _ => None,
            })
            .unwrap();
        assert_eq!(title.galley.job.halign, Align::Center);
        assert!((title.pos.x + title.galley.rect.center().x - expected).abs() < 0.01);
    }
}

#[test]
fn a_short_entering_sheet_measures_offscreen_without_painting() {
    let ctx = Context::default();
    let mut open = true;
    let mut hidden_passes = 0;
    let mut visible_passes = 0;
    for frame in 0..75 {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(420., 800.));
        let mut result = None;
        let out = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                time: Some(frame as f64 / 60.),
                ..Default::default()
            },
            |ctx| {
                result = Some(BottomSheet::new("short-enter").title("Title").show(
                    ctx,
                    &mut open,
                    |ui| {
                        ui.add_space(80.);
                        ui.is_visible()
                    },
                ));
            },
        );
        let result = result.unwrap();
        let rect = result.rect.unwrap();
        assert!(rect.height() >= 80.);
        if rect.top() > screen.bottom() {
            assert_eq!(result.inner, Some(false));
            hidden_passes += 1;
        } else if result.inner == Some(true) {
            visible_passes += 1;
        }
        if frame == 74 {
            assert!(
                !out.viewport_output[&egui::ViewportId::ROOT]
                    .repaint_delay
                    .is_zero()
            );
        }
    }
    assert!(hidden_passes > 0 && visible_passes > 0);
}

#[test]
fn surface_receives_separate_clipped_overscroll_and_the_active_scrim() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut open = true;
    let mut frame = |events, dim, back| {
        let mut seen = Vec::new();
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 800.))),
                events,
                ..Default::default()
            },
            |ctx| {
                seen.clear();
                BottomSheet::new("custom sheet")
                    .corner_radius(21.)
                    .dim_color(Color32::from_black_alpha(160))
                    .enable_window_dim(dim)
                    .back_progress(back)
                    .surface_with_overscroll(|scope| {
                        seen.push(scope);
                        let fill = if scope.is_overscroll {
                            Color32::BLUE
                        } else {
                            Color32::RED
                        };
                        Shape::rect_filled(scope.rect, 0., fill)
                    })
                    .show(ctx, &mut open, |ui| ui.add_space(160.));
            },
        );
        for s in &seen {
            let fill = if s.is_overscroll {
                Color32::BLUE
            } else {
                Color32::RED
            };
            assert!(out.shapes.iter().any(|entry| matches!(&entry.shape,
                Shape::Rect(r) if r.rect == s.rect && r.fill == fill && entry.clip_rect.bottom() <= s.rect.bottom())));
        }
        seen
    };
    frame(vec![], true, 0.);
    let rest = frame(vec![], true, 0.);
    assert_eq!(rest.len(), 1);
    assert!(!rest[0].is_overscroll);
    assert_eq!(rest[0].corner_radius, 21.);
    assert_eq!(rest[0].scrim_color.a(), 160);
    let start = rest[0].rect.center_top() + vec2(0., 12.);
    let end = start - vec2(0., 160.);
    frame(
        vec![Event::PointerMoved(start), button(start, true)],
        true,
        0.,
    );
    let held = frame(vec![Event::PointerMoved(end)], true, 0.);
    assert_eq!(held.len(), 2);
    assert_eq!(held[0].rect.height(), rest[0].rect.height());
    assert!(!held[0].is_overscroll && held[1].is_overscroll);
    assert_eq!(held[1].corner_radius, 0.);
    assert_eq!(held[1].scrim_color, held[0].scrim_color);
    assert_eq!(held[1].rect.top(), held[0].rect.bottom());
    assert_eq!(held[1].rect.bottom(), rest[0].rect.bottom());
    let released = frame(vec![button(end, false)], false, 0.);
    assert_eq!(released.len(), 1);
    assert_eq!(released[0].scrim_color, Color32::TRANSPARENT);
    let back = frame(vec![], true, 0.5);
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].scrim_color.a(), 80);
}

#[test]
fn default_surface_extends_once_to_the_keyboard_without_resizing_content() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut open = true;
    let mut frame = |events| {
        let mut seen = Vec::new();
        let mut body = Rect::NOTHING;
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 800.))),
                events,
                ..Default::default()
            },
            |ctx| {
                seen.clear();
                body = BottomSheet::new("joined")
                    .window_insets(40., 120.)
                    // Compose passes the configured radius to the painter,
                    // even when it exceeds half the current panel width.
                    .corner_radius(250.)
                    .dim_color(Color32::from_black_alpha(160))
                    .surface(|s| {
                        seen.push(s);
                        Shape::rect_filled(s.rect, 0., Color32::RED)
                    })
                    .show(ctx, &mut open, |ui| ui.add_space(160.))
                    .rect
                    .unwrap();
            },
        );
        for s in &seen {
            assert!(out.shapes.iter().any(|entry| matches!(&entry.shape,
                Shape::Rect(r) if r.rect == s.rect && r.fill == Color32::RED
                    && entry.clip_rect.bottom() == 680.)));
        }
        (body, seen)
    };
    frame(vec![]);
    let (rest, _) = frame(vec![]);
    assert_eq!(rest.bottom(), 680.);
    let start = rest.center_top() + vec2(0., 12.);
    let end = start - vec2(0., 160.);
    frame(vec![Event::PointerMoved(start), button(start, true)]);
    let (held, seen) = frame(vec![Event::PointerMoved(end)]);
    assert!(held.bottom() < rest.bottom());
    assert_eq!(held.height(), rest.height());
    let strip = ctx
        .read_response(BottomSheet::new("joined").id.with("overscroll"))
        .unwrap();
    assert!(strip.sense.senses_click());
    assert_eq!(strip.rect.top(), held.bottom());
    assert_eq!(strip.rect.bottom(), rest.bottom());
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].rect, held.union(strip.rect));
    assert!(!seen[0].is_overscroll);
    assert_eq!(seen[0].corner_radius, 250.);
    assert_eq!(seen[0].scrim_color.a(), 160);
    let (released, seen) = frame(vec![button(end, false)]);
    assert_eq!(released, rest);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].rect, rest);
}

#[test]
fn short_standard_surface_fits_top_corners_and_keeps_the_bottom_square() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = true;
    let mut body = Rect::NOTHING;
    let mut frame = || {
        ctx.run(RawInput::default(), |ctx| {
            body = BottomSheet::new("short")
                .background_color(Color32::RED)
                .corner_radius(90.)
                .show(ctx, &mut open, |ui| ui.add_space(8.))
                .rect
                .unwrap();
        })
    };
    let _ = frame();
    let out = frame();
    let radius = body.height() * 0.5;
    assert!(radius < 90.);
    let points = squircle_points_with_corners(body, [radius, radius, 0., 0.], DEFAULT_EXTENSION);
    assert!(points.contains(&body.left_bottom()) && points.contains(&body.right_bottom()));
    assert!(out.shapes.iter().any(|entry| matches!(&entry.shape,
        Shape::Path(path) if path.fill == Color32::RED && path.points == points)));
}

#[test]
fn overscroll_shields_the_extended_strip_without_growing_the_body_or_ticking_at_rest() {
    let mut s = Scene::new(160.);
    let panel = s.frame(vec![]).rect.unwrap();
    let elapsed = s.state().elapsed;
    s.frame(vec![]);
    assert_eq!(s.state().elapsed, elapsed);
    let start = panel.center_top() + vec2(0., 12.);
    let end = start - vec2(0., 160.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    let raised = s.frame(vec![Event::PointerMoved(end)]).rect.unwrap();
    let state = s.state();
    assert!(!state.moving());
    assert_eq!(raised.height(), panel.height());
    assert_eq!(state.height(), panel.height());
    assert!(raised.bottom() < panel.bottom());
    let tail_id = BottomSheet::new("probe").id.with("overscroll");
    let tail = s.ctx.read_response(tail_id).unwrap();
    assert!(tail.sense.senses_click());
    assert_eq!(tail.rect.top(), raised.bottom());
    assert_eq!(tail.rect.bottom(), panel.bottom());
    s.frame(vec![]);
    assert_eq!(s.state().elapsed, state.elapsed);
    assert_eq!(s.state().y, state.y);
    s.frame(vec![button(end, false)]);
    assert_eq!(s.state().y, 0.);
}

#[test]
fn default_body_releases_its_scroll_state_after_both_immediate_and_animated_exits() {
    for duration in [0., 0.2] {
        let mut s = Scene::new(1200.);
        let scroll = s.state().scroll_area.unwrap();
        let mut saved = egui::scroll_area::State::load(&s.ctx, scroll).unwrap();
        saved.offset.y = 120.;
        saved.store(&s.ctx, scroll);
        s.frame(vec![]);
        assert!(s.state().scroll_y > 0.);
        s.ctx.style_mut(|style| style.animation_time = duration);
        s.open = false;
        assert!((0..80).any(|_| s.frame(vec![]).finished));
        assert!(egui::scroll_area::State::load(&s.ctx, scroll).is_none());
        s.open = true;
        s.frame(vec![]);
        assert_eq!(s.state().scroll_y, 0.);
    }
}

#[test]
fn hiding_on_a_keyed_page_releases_only_the_default_scroll() {
    use egui::scroll_area::State as ScrollState;

    for unmount in [false, true] {
        let mut scene = Scene::new(1200.);
        let default = scene.state().scroll_area.unwrap();
        let mut saved = ScrollState::load(&scene.ctx, default).unwrap();
        saved.offset.y = 120.;
        saved.store(&scene.ctx, default);
        scene.frame(vec![]);
        assert_eq!(scene.state().scroll_y, 120.);

        let _ = scene.ctx.run(RawInput::default(), |ctx| {
            BottomSheet::new("probe")
                .body_scroll_id("details")
                .show(ctx, &mut scene.open, |ui| ui.add_space(1200.));
        });
        let keyed = scene.state().scroll_area.unwrap();
        assert_ne!(keyed, default);
        let mut saved = ScrollState::load(&scene.ctx, keyed).unwrap();
        saved.offset.y = 70.;
        saved.store(&scene.ctx, keyed);
        if unmount {
            let _ = scene.ctx.run(RawInput::default(), |_| {});
        } else {
            // Closing without a page key must not erase the last keyed page.
            scene.open = false;
            assert!(scene.frame(vec![]).finished);
        }
        assert!(ScrollState::load(&scene.ctx, default).is_none());
        assert_eq!(ScrollState::load(&scene.ctx, keyed).unwrap().offset.y, 70.);
        scene.open = true;
        scene.frame(vec![]);
        assert_eq!(scene.state().scroll_y, 0.);
    }
}

#[test]
fn nested_pre_scroll_can_restore_a_locked_sheet_but_cannot_pull_it_down() {
    let mut s = Scene::new(1200.);
    s.allow = false;
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    let mut state = s.state();
    state.phase = Phase::Settling;
    state.y = 40.;
    let key = BottomSheet::new("probe").id.with("motion");
    s.ctx.data_mut(|d| d.insert_temp(key, state));
    let start = pos2(160., 350.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    let remaining = s.state().y;
    assert!(remaining > 0.);
    s.frame(vec![Event::PointerMoved(start - vec2(0., 80.))]);
    assert_eq!(s.state().y, 0.);
    assert!((s.state().scroll_y - (80. - remaining)).abs() < 1.);
    let end = start + vec2(0., 200.);
    s.frame(vec![Event::PointerMoved(end)]);
    s.frame(vec![button(end, false)]);
    assert!(s.open);
    assert_eq!(s.state().y, 0.);
}

#[test]
fn horizontal_drag_does_not_pull_the_sheet_on_the_first_diagonal_move() {
    let mut s = Scene::new(1200.);
    let start = pos2(260., 320.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    for delta in [vec2(-2., 1.), vec2(-90., 28.), vec2(-170., 42.)] {
        s.frame(vec![Event::PointerMoved(start + delta)]);
        assert_eq!(s.state().y, 0.);
    }
    s.frame(vec![button(start + vec2(-170., 42.), false)]);
    assert!(s.open);
}

#[test]
fn nested_direction_survives_batched_moves_and_release() {
    for (first, dismiss) in [
        (vec2(0., -40.), false),
        (vec2(-90., 28.), false),
        (vec2(0., -1.), true), // below slop, so the downward pull wins
    ] {
        for (batch_moves, batch_up) in [(false, false), (true, false), (true, true)] {
            let mut s = Scene::new(1200.);
            let start = pos2(160., 320.);
            let end = start + vec2(0., 180.);
            s.frame(vec![Event::PointerMoved(start), button(start, true)]);
            let mut events = vec![Event::PointerMoved(start + first)];
            if !batch_moves {
                s.frame(std::mem::take(&mut events));
            }
            events.push(Event::PointerMoved(end));
            if batch_up {
                events.push(button(end, false));
            }
            let mut result = s.frame(events);
            if !batch_up {
                assert_eq!(s.state().y, if dismiss { 180. } else { 0. });
                result = s.frame(vec![button(end, false)]);
            }
            assert_eq!(result.dismiss_requested, dismiss);
            assert_eq!(s.open, !dismiss);
        }
    }
}

#[test]
fn nested_pull_past_the_window_dismisses_without_waiting_for_release() {
    let mut s = Scene::new(1200.);
    let start = pos2(160., 300.);
    s.frame(vec![Event::PointerMoved(start), button(start, true)]);
    let end = start + vec2(0., 820.);
    let dismissed = s.frame(vec![Event::PointerMoved(end)]);
    assert!(dismissed.dismiss_requested && dismissed.finished && !s.open);
    let release = s.frame(vec![button(end, false)]);
    assert!(!release.dismiss_requested && !release.finished);
}

// NumberPicker.kt owns a vertical draggable even when clamping to the end of
// its range. The surrounding scroll area participates only on a fresh press.
struct PickerPanel {
    ctx: Context,
    glass: bool,
    open: bool,
    value: i32,
}

impl PickerPanel {
    fn new(glass: bool, value: i32) -> Self {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut panel = Self {
            ctx,
            glass,
            open: true,
            value,
        };
        panel.frame(vec![]);
        panel
    }

    fn frame(&mut self, events: Vec<Event>) -> BottomSheetResponse<Rect> {
        let mut output = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 800.))),
            time: Some(self.ctx.cumulative_frame_nr() as f64 / 60.),
            events,
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| {
            let content = |ui: &mut Ui| {
                let wheel = ui.add(
                    crate::NumberPicker::new(&mut self.value, 0..=50)
                        .item_height(42.)
                        .click_to_select(false),
                );
                ui.add_space(1200.);
                wheel.rect
            };
            output = Some(if self.glass {
                crate::GlassBottomSheet::new("picker").show(ctx, &mut self.open, content)
            } else {
                BottomSheet::new("picker").show(ctx, &mut self.open, content)
            });
        });
        output.unwrap()
    }
}

#[test]
fn a_picker_at_its_limit_does_not_transfer_a_held_drag_to_the_sheet() {
    for glass in [false, true] {
        let mut panel = PickerPanel::new(glass, 2);
        let initial = panel.frame(vec![]);
        let wheel = initial.inner.unwrap();
        let start = wheel.center();
        panel.frame(vec![Event::PointerMoved(start), button(start, true)]);
        // Cross two rows, then keep pulling beyond both the wheel's bounds
        // and the sheet's dismissal threshold without starting a new press.
        for (dy, selected) in [(42., 1), (84., 0), (210., 0)] {
            let row = panel.frame(vec![Event::PointerMoved(start + vec2(0., dy))]);
            assert_eq!(panel.value, selected);
            assert_eq!(row.rect, initial.rect);
            assert_eq!(row.inner.unwrap().top(), wheel.top());
            assert!(!row.dismiss_requested && panel.open);
        }
        let released = panel.frame(vec![button(start + vec2(0., 210.), false)]);
        assert_eq!(released.rect, initial.rect);
        assert!(!released.dismiss_requested && panel.open);
        // The next press on the body must still reach nested scrolling.
        let body = wheel.center_bottom() + vec2(0., 40.);
        let end = body + vec2(0., 180.);
        panel.frame(vec![Event::PointerMoved(body), button(body, true)]);
        let pulled = panel.frame(vec![Event::PointerMoved(end)]);
        assert_eq!(
            pulled.rect.unwrap().top(),
            initial.rect.unwrap().top() + 180.
        );
        let closed = panel.frame(vec![button(end, false)]);
        assert!(closed.dismiss_requested && closed.finished && !panel.open);
        assert_eq!(panel.value, 0);
    }
}

#[test]
fn a_picker_fling_commits_before_back_closes_its_sheet_in_the_same_frame() {
    for glass in [false, true] {
        let mut panel = PickerPanel::new(glass, 0);
        let initial = panel.frame(vec![]);
        let wheel = initial.inner.unwrap();
        let start = wheel.center();
        panel.ctx.style_mut(|style| style.animation_time = 0.2);
        panel.frame(vec![Event::PointerMoved(start), button(start, true)]);
        for dy in [21., 42., 63., 84.] {
            let moved = panel.frame(vec![Event::PointerMoved(start - vec2(0., dy))]);
            assert_eq!(moved.rect, initial.rect);
            assert_eq!(moved.inner.unwrap().top(), wheel.top());
        }
        let dragged = panel.value;
        assert!(dragged > 0);
        let closed = panel.frame(vec![
            button(start - vec2(0., 84.), false),
            Event::Key {
                key: egui::Key::BrowserBack,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        assert!(closed.dismiss_requested && !closed.finished && !panel.open);
        let target = panel.value;
        assert!(target > dragged);
        // Input is locked while the outgoing sheet is still being drawn.
        // Its disabled picker must not publish an older preview.
        assert!(!panel.frame(vec![]).finished);
        assert_eq!(panel.value, target);
        panel.ctx.style_mut(|style| style.animation_time = 0.);
        assert!(panel.frame(vec![]).finished);
        assert_eq!(panel.value, target);
    }
}
