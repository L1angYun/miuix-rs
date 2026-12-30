// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{ImeEvent, Pos2, RawInput, epaint::Primitive};

mod ime;
mod rendering;

fn raw(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
        events,
        ..Default::default()
    }
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

struct Scene {
    ctx: Context,
    open: bool,
    query: String,
    ime: bool,
}

impl Scene {
    fn new() -> Self {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut scene = Self {
            ctx,
            open: true,
            query: "stale".into(),
            ime: false,
        };
        scene.frame(vec![]);
        scene.frame(vec![]);
        scene
    }

    fn frame(&mut self, events: Vec<Event>) -> Option<GlassSearchResponse<String>> {
        self.with_input(raw(events), |_| {})
    }

    fn with_input(
        &mut self,
        input: RawInput,
        mut before: impl FnMut(&Context),
    ) -> Option<GlassSearchResponse<String>> {
        let mut result = None;
        let out = self.ctx.run(input, |ctx| {
            before(ctx);
            result = GlassSearchOverlay::new("test").show(
                ctx,
                &mut self.open,
                &mut self.query,
                |_, query| query.to_owned(),
            );
        });
        self.ime = out.platform_output.ime.is_some();
        result
    }

    fn click(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
    }
}

fn escape_up() -> Event {
    key_up(Key::Escape)
}

fn key_up(code: Key) -> Event {
    let mut up = key(code);
    if let Event::Key { pressed, .. } = &mut up {
        *pressed = false;
    }
    up
}

#[test]
fn escape_owned_by_a_popup_or_route_never_dismisses_the_revealed_search() {
    for popup in [true, false] {
        let mut s = Scene::new();
        s.frame(vec![Event::Text("keep".into())]);
        let menu = Id::new("outer");
        if popup {
            Popup::open_id(&s.ctx, menu);
        }
        s.with_input(raw(vec![key(Key::Escape)]), |ctx| {
            if ctx.current_pass_index() == 0 {
                assert!(ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)));
                Popup::close_id(ctx, menu);
            }
        });
        // Repeats from the already-held key must not arm a newly exposed layer.
        s.frame(vec![key(Key::Escape)]);
        s.frame(vec![escape_up()]);
        assert!(s.open && s.query == "keep");
        s.frame(vec![key(Key::Escape), escape_up()]);
        assert!(!s.open && s.query.is_empty());
    }
}

#[test]
fn escape_press_is_cancelled_by_popup_focus_loss_or_an_intercepted_release() {
    for interrupt in 0..5 {
        let mut s = Scene::new();
        s.frame(vec![key(Key::Escape)]);
        match interrupt {
            0 => {
                let popup = Id::new("menu");
                s.with_input(raw(vec![]), |ctx| Popup::open_id(ctx, popup));
                Popup::close_id(&s.ctx, popup);
            }
            1 => {
                s.with_input(
                    RawInput {
                        focused: false,
                        ..raw(vec![])
                    },
                    |_| {},
                );
            }
            2 => {
                s.frame(vec![
                    Event::WindowFocused(false),
                    Event::WindowFocused(true),
                ]);
            }
            3 => {
                s.with_input(raw(vec![escape_up()]), |ctx| {
                    ctx.input_mut(|i| i.events.clear());
                });
            }
            _ => {
                s.open = false;
                s.frame(vec![]);
                s.open = true;
                s.frame(vec![]);
            }
        }
        s.frame(vec![escape_up()]);
        assert!(s.open, "interruption {interrupt}");
    }
}

#[test]
fn escape_press_does_not_cross_instances_or_a_missing_frame() {
    for same_id in [false, true] {
        let mut s = Scene::new();
        s.frame(vec![key(Key::Escape)]);
        if same_id {
            let _ = s.ctx.run(raw(vec![]), |_| {});
        }
        let id = if same_id { "test" } else { "different" };
        for events in [vec![], vec![], vec![escape_up()]] {
            let _ = s.ctx.run(raw(events), |ctx| {
                GlassSearchOverlay::new(id).show(ctx, &mut s.open, &mut s.query, |_, _| ());
            });
        }
        assert!(s.open);
    }
}

#[test]
fn only_the_top_search_can_own_escape_even_when_the_other_search_stays_mounted() {
    let mut scene = Scene::new();
    let mut upper = true;
    let mut query = String::new();
    let layer = Modal::default_area(GlassSearchOverlay::new("upper").id).layer();
    let mut draw = |events| {
        let _ = scene.ctx.run(raw(events), |ctx| {
            GlassSearchOverlay::new("test").show(ctx, &mut scene.open, &mut scene.query, |_, _| ());
            GlassSearchOverlay::new("upper").show(ctx, &mut upper, &mut query, |_, _| ());
        });
        (scene.open, upper)
    };
    draw(vec![]);
    draw(vec![]);
    assert_eq!(scene.ctx.memory(|m| m.top_modal_layer()), Some(layer));
    assert_eq!(draw(vec![key(Key::Escape)]), (true, true));
    for _ in 0..4 {
        assert_eq!(draw(vec![key(Key::Escape)]), (true, true));
    }
    assert_eq!(draw(vec![escape_up()]), (true, false));
    draw(vec![]);
    assert_eq!(draw(vec![escape_up()]), (true, false));
    assert_eq!(draw(vec![key(Key::Escape), escape_up()]), (false, false));
}

#[test]
fn the_search_editor_waits_for_the_popup_before_claiming_the_keyboard() {
    let mut scene = Scene::new();
    scene.open = false;
    assert!(scene.frame(vec![]).is_none());
    scene.open = true;
    let menu = Id::new("editor-menu");
    let covered = scene
        .with_input(raw(vec![Event::Text("menu".into())]), |ctx| {
            Popup::open_id(ctx, menu);
        })
        .unwrap();
    assert!(!covered.field.has_focus() && covered.inner.is_empty());
    assert!(!scene.ime);
    Popup::close_id(&scene.ctx, menu);
    assert!(scene.frame(vec![]).unwrap().field.has_focus());
    assert_eq!(
        scene
            .frame(vec![Event::Text("query".into())])
            .unwrap()
            .inner,
        "query"
    );
}

#[test]
fn a_consumed_mouse_back_press_cannot_also_close_search() {
    let mut scene = Scene::new();
    let button = Event::PointerButton {
        pos: pos2(10., 10.),
        button: PointerButton::Extra1,
        pressed: true,
        modifiers: Modifiers::NONE,
    };
    scene.with_input(raw(vec![button]), |ctx| {
        if ctx.current_pass_index() == 0 {
            assert!(SearchEscape::consume_system_back(ctx));
        }
    });
    assert!(scene.open);
}

#[test]
fn temporarily_covering_submitted_search_keeps_the_keyboard_hidden() {
    let mut scene = Scene::new();
    scene.frame(vec![Event::Text("Alarm".into())]);
    assert!(scene.frame(vec![key(Key::Enter)]).unwrap().submitted);
    let popup = Id::new("menu");
    scene.with_input(raw(vec![]), |ctx| Popup::open_id(ctx, popup));
    Popup::close_id(&scene.ctx, popup);
    assert!(scene.frame(vec![]).unwrap().field.has_focus());
    assert!(!scene.ime);
    scene.frame(vec![Event::Text("s".into())]);
    assert!(scene.ime && scene.query == "Alarms");
}

#[test]
fn a_popup_owns_enter_even_when_cancel_was_focused() {
    let mut scene = Scene::new();
    let response = scene.frame(vec![Event::Text("keep".into())]).unwrap();
    response.cancel.request_focus();
    let menu = Id::new("on-top");
    let covered = scene
        .with_input(raw(vec![key(Key::Enter)]), |ctx| Popup::open_id(ctx, menu))
        .unwrap();
    assert!(!covered.cancel.enabled());
    assert!(scene.open && scene.query == "keep");
    Popup::close_id(&scene.ctx, menu);
    assert!(scene.frame(vec![]).unwrap().cancel.enabled());
}

#[test]
fn ordered_escape_events_and_system_back_respect_popups() {
    let mut s = Scene::new();
    s.frame(vec![escape_up(), key(Key::Escape)]);
    assert!(s.open);
    s.frame(vec![escape_up()]);
    assert!(!s.open);
    for back in [
        key(Key::BrowserBack),
        Event::PointerButton {
            button: PointerButton::Extra1,
            pressed: true,
            pos: pos2(20., 20.),
            modifiers: Modifiers::NONE,
        },
    ] {
        let mut s = Scene::new();
        let id = Id::new("menu");
        s.with_input(raw(vec![back.clone()]), |ctx| Popup::open_id(ctx, id));
        assert!(s.open);
        Popup::close_id(&s.ctx, id);
        let mut release = back.clone();
        if let Event::Key { pressed, .. } | Event::PointerButton { pressed, .. } = &mut release {
            *pressed = false;
        }
        s.frame(vec![release]);
        assert!(s.open);
        s.frame(vec![back]);
        assert!(!s.open);
    }
}

#[test]
fn keyboard_and_ime_commit_do_not_accidentally_close_search() {
    let mut scene = Scene::new();
    assert!(scene.query.is_empty());
    assert!(scene.frame(vec![]).unwrap().field.has_focus());
    scene.frame(vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("mi".into())),
    ]);
    let commit = scene
        .frame(vec![
            Event::Ime(ImeEvent::Commit("米".into())),
            key(Key::Enter),
        ])
        .unwrap();
    assert!(!commit.submitted);
    assert!(commit.field.has_focus());
    assert_eq!(scene.query, "米");
    let held = scene
        .frame(vec![key(Key::Enter), key_up(Key::Enter)])
        .unwrap();
    assert!(!held.submitted && scene.ime);
    let done = scene.frame(vec![key(Key::Enter)]).unwrap();
    assert!(done.submitted && done.field.has_focus());
    assert!(!scene.ime);
    scene.frame(vec![]);
    assert!(!scene.ime);
    scene.click(done.field.rect.center());
    assert!(scene.ime);
    assert_eq!(done.inner, "米");
    assert!(scene.open);
    scene.frame(vec![key(Key::Escape)]);
    assert!(scene.open);
    scene.frame(vec![escape_up()]);
    assert!(!scene.open && scene.query.is_empty());
    assert!(scene.frame(vec![]).is_none());
}

#[test]
fn background_hides_keyboard_clear_refocuses_and_cancel_resets() {
    let mut scene = Scene::new();
    assert_eq!(
        scene
            .frame(vec![Event::Text("Glass".into())])
            .unwrap()
            .inner,
        "Glass"
    );
    scene.click(pos2(130., 310.));
    let result = scene.frame(vec![]).unwrap();
    assert!(scene.open && result.field.has_focus());
    assert!(!scene.ime);
    assert_eq!(result.inner, "Glass");
    scene.click(result.clear.unwrap().rect.center());
    assert!(scene.query.is_empty());
    let result = scene.frame(vec![]).unwrap();
    assert!(result.field.has_focus() && result.clear.is_none());
    assert!(scene.ime);
    scene.frame(vec![Event::Text("again".into())]);
    scene.click(result.cancel.rect.center());
    assert!(!scene.open && scene.query.is_empty());
    scene.open = true;
    scene.query = "old".into();
    scene.frame(vec![]);
    assert!(scene.query.is_empty());
    assert!(scene.frame(vec![]).unwrap().field.has_focus());
}

#[test]
fn dragging_the_results_preserves_focus_and_only_a_background_tap_hides_ime() {
    let mut scene = Scene::new();
    let down = pos2(100., 360.);
    let up = pos2(100., 170.);
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    for events in [
        vec![Event::PointerMoved(down), pointer(down, true)],
        vec![Event::PointerMoved(up)],
        vec![pointer(up, false)],
    ] {
        assert!(scene.frame(events).unwrap().field.has_focus());
        assert!(scene.ime);
    }
    scene.click(up);
    assert!(!scene.ime);
    let field = scene.frame(vec![]).unwrap().field;
    assert!(field.has_focus());
    field.surrender_focus();
    scene.click(down);
    assert!(!scene.frame(vec![]).unwrap().field.has_focus());
}

#[test]
fn tapping_the_trailing_padding_reopens_the_keyboard_without_clearing() {
    let mut scene = Scene::new();
    scene.frame(vec![Event::Text("keep".into())]);
    let done = scene.frame(vec![key(Key::Enter)]).unwrap();
    assert!(done.submitted && !scene.ime);
    assert_eq!(
        scene.ctx.read_response(done.field.id).unwrap().rect,
        done.field.rect
    );
    scene.click(done.field.rect.right_center() - vec2(4., 0.));
    let field = scene.frame(vec![]).unwrap().field;
    assert_eq!(scene.query, "keep");
    assert!(field.has_focus() && scene.ime);
}

#[test]
fn returning_from_cancel_through_the_lens_accepts_text_on_release() {
    let mut scene = Scene::new();
    let result = scene.frame(vec![]).unwrap();
    result.cancel.request_focus();
    let pos = result.field.rect.left_center() + vec2(24., 0.);
    let pointer = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    scene.frame(vec![Event::PointerMoved(pos), pointer(true)]);
    let result = scene
        .frame(vec![pointer(false), Event::Text("s".into())])
        .unwrap();
    assert!(result.field.has_focus() && result.field.changed() && scene.ime);
    assert_eq!(result.inner, "s");
    assert!(result.clear.is_some() && scene.open);
    scene.frame(vec![]);
    assert_eq!(scene.query, "s");
}

#[test]
fn window_focus_preserves_the_keyboard_state_without_publishing_an_inactive_cursor() {
    for submitted in [false, true] {
        let mut scene = Scene::new();
        scene.frame(vec![Event::Text("keep".into())]);
        if submitted {
            assert!(scene.frame(vec![key(Key::Enter)]).unwrap().submitted);
        }
        let focus = |focused| RawInput {
            focused,
            ..raw(vec![Event::WindowFocused(focused)])
        };
        scene.with_input(focus(false), |_| {});
        assert!(!scene.ime);
        let result = scene.with_input(focus(true), |_| {}).unwrap();
        assert!(result.field.has_focus());
        assert_eq!(scene.ime, !submitted);
        assert_eq!(result.inner, "keep");
        scene.click(result.cancel.rect.center());
        assert!(!scene.open && scene.query.is_empty() && !scene.ime);
    }
}

#[test]
fn dismissal_releases_keyboard_focus_from_the_cancel_action() {
    let mut scene = Scene::new();
    let cancel = scene.frame(vec![]).unwrap().cancel;
    cancel.request_focus();
    let result = scene.frame(vec![key(Key::Enter)]).unwrap();
    assert!(!scene.open && !result.submitted);
    assert!(!cancel.has_focus() && !scene.ime);
}

#[test]
fn narrow_overlays_keep_the_clear_target_on_the_trailing_side() {
    for rtl in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        let mut query = String::new();
        let mut draw = |events| {
            let mut result = None;
            let _ = ctx.run(raw(events), |ctx| {
                result = GlassSearchOverlay::new("narrow")
                    .right_to_left(rtl)
                    .horizontal_insets(120., 120.)
                    .show(ctx, &mut open, &mut query, |_, q| q.to_owned());
            });
            result.unwrap()
        };
        draw(vec![]);
        draw(vec![]);
        let typed = draw(vec![Event::Text("x".into())]);
        assert_eq!(typed.field.rect.width(), 102.);
        let target = typed.clear.unwrap().rect;
        assert_eq!(target.size(), Vec2::splat(24.));
        let field = typed.field.rect;
        let padding = if rtl {
            target.left() - field.left()
        } else {
            field.right() - target.right()
        };
        assert_eq!(padding, 16.);
        let pos = target.center();
        for pressed in [true, false] {
            let result = draw(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
            assert_eq!(result.inner, if pressed { "x" } else { "" });
        }
        assert!(draw(vec![]).field.has_focus());
    }
}

#[test]
fn geometry_is_reversible_and_respects_safe_insets_and_direction() {
    let screen = Rect::from_min_size(pos2(5., 11.), vec2(420., 840.));
    let overlay = GlassSearchOverlay::new("test")
        .top_inset(24.)
        .search_top_padding(8.);
    let (full, hidden) = overlay.rectangles(screen, 0., 1.);
    assert_eq!(full.size(), vec2(396., 44.));
    assert_eq!(full.min, pos2(17., 23.));
    assert!(!hidden.is_positive());
    let (field, cancel) = overlay.rectangles(screen, 1., 1.);
    assert_eq!(field.size(), vec2(342., 44.));
    assert_eq!(field.min, pos2(17., 47.));
    assert_eq!(cancel.left() - field.right(), 10.);
    assert_eq!(overlay.content_top(), 84.);
    let (rtl, action) = overlay.right_to_left(true).rectangles(screen, 1., 1.);
    assert_eq!(rtl.left() - action.right(), 10.);
    assert_eq!(action.left(), field.left());
    let mut transition = Transition::default();
    transition.switch(true, 0., true);
    let sample = transition.sample(0.08, true);
    assert!(sample.progress > 0. && sample.progress < 1.);
    assert_eq!(sample.cancel, 0.);
    assert_eq!(transition.sample(0.4, true).progress, 1.);
    transition.switch(false, 0.08, true);
    assert_eq!(transition.sample(0.08, true).progress, sample.progress);
    assert_eq!(transition.sample(0.5, true).progress, 0.);
}

#[test]
fn short_scroll_reveals_the_header_and_material_only_after_overlap() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let (glass, band) = (TextureId::User(700), TextureId::User(701));
    let mut open = true;
    let mut query = String::new();
    let mut draw = |offset, enabled| {
        let output = ctx.run(raw(vec![]), |ctx| {
            GlassSearchOverlay::new("results")
                .backdrop_texture(glass)
                .progressive_texture(band)
                .progressive_capture(|ui, texture| egui::PaintCallback {
                    rect: ui.max_rect().intersect(ui.clip_rect()),
                    callback: std::sync::Arc::new(texture),
                })
                .scroll_offset(offset)
                .scroll_material_threshold(12.)
                .ime_inset(176.)
                .blur_enabled(enabled)
                .show(ctx, &mut open, &mut query, |ui, _| {
                    assert_eq!(ui.max_rect().height(), 664.);
                    ui.painter().rect_filled(ui.max_rect(), 0., Color32::BLACK);
                });
        });
        let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
        let has = |id| {
            meshes
                .iter()
                .any(|m| matches!(&m.primitive, Primitive::Mesh(mesh) if mesh.texture_id == id))
        };
        let marker = meshes.iter().position(|job| match &job.primitive {
            Primitive::Callback(callback)
                if callback.callback.downcast_ref::<TextureId>() == Some(&band) =>
            {
                assert_eq!(callback.rect.height(), 664.);
                true
            }
            _ => false,
        });
        assert_eq!(marker.is_some(), has(band));
        if let Some(i) = marker {
            assert!(matches!(&meshes[i + 1].primitive, Primitive::Mesh(m) if m.texture_id == band));
        }
        (has(glass), has(band))
    };
    draw(0., true);
    assert_eq!(draw(0., true), (false, false));
    assert_eq!(draw(1., true), (false, true));
    assert_eq!(draw(14., true), (true, true));
    assert_eq!(draw(14., false), (false, false));
    assert_eq!(draw(0., true), (false, false));
}

#[test]
fn the_header_uses_the_top_bar_band_and_the_body1_text_role() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    TextStyles {
        body1: crate::typography::TextStyle::new(19.),
        ..Default::default()
    }
    .apply(&ctx);
    let band = TextureId::User(505);
    let mut open = true;
    let mut query = String::new();
    let mut draw = || {
        ctx.run(raw(vec![]), |ctx| {
            GlassSearchOverlay::new("header")
                .progressive_texture(band)
                .top_inset(21.)
                .search_top_padding(7.)
                .scroll_offset(1.)
                .show(ctx, &mut open, &mut query, |_, _| {});
        })
    };
    draw();
    let out = draw();
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if t.galley.job.text == "Search" && t.galley.job.sections[0].format.font_id.size == 19.))
    );
    let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
    let rect = jobs.iter().find_map(|s| match &s.primitive {
        Primitive::Mesh(m) if m.texture_id == band => Some(m.calc_bounds()),
        _ => None,
    });
    assert_eq!(rect.unwrap().height(), 21. + 7. + 44. + 8. + 18.);
    assert_eq!(GlassSearchOverlay::PROGRESSIVE_BLUR_RADIUS, 20.);
}

#[test]
fn progressive_tint_follows_the_blur_ramp_and_fades_as_one_layer() {
    let screen = Rect::from_min_size(pos2(5., 9.), vec2(320., 720.));
    let band = Rect::from_min_size(screen.min, vec2(320., 80.));
    for (alpha, parent) in [(1., 1.), (0.6, 0.75)] {
        let [image, tint] = header_meshes(
            screen,
            band,
            TextureId::User(101),
            Color32::WHITE,
            alpha,
            parent,
        );
        assert_eq!(image.calc_bounds(), band);
        assert_eq!(tint.calc_bounds(), band);
        for (row, strength) in [(0, 1.), (4, 0.84375), (8, 0.5), (12, 0.15625), (16, 0.)] {
            let source = f32::from(image.vertices[row * 2].color.a()) * parent / 255.;
            let overlay = f32::from(tint.vertices[row * 2].color.a()) * parent / 255.;
            let target = alpha * parent;
            assert!((overlay - target * 0.3 * strength).abs() <= 1. / 255.);
            assert!((source * (1. - overlay) + overlay - target).abs() <= 1. / 255.);
        }
    }
}

#[test]
fn scroll_tweens_reverse_at_the_current_opacity_and_use_the_full_duration() {
    for duration in [0.1, 0.45] {
        let mut state = None;
        let mut sample = |visible, t, motion| {
            HeaderFade::update(&mut state, visible, t * duration, duration, motion)
        };
        assert_eq!(sample(false, 0., true), 0.);
        assert_eq!(sample(true, 0., true), 0.);
        assert_eq!(sample(true, 0.5, true), 0.5);
        assert_eq!(sample(false, 0.5, true), 0.5);
        assert_eq!(sample(false, 1., true), 0.25);
        assert_eq!(sample(false, 1.6, true), 0.);
        assert_eq!(sample(true, 1.6, false), 1.);
        assert_eq!(sample(true, 1.6, true), 1.);
    }
}

#[test]
fn aborted_cancel_and_held_escape_do_not_dismiss_a_reopened_search() {
    for mid_exit in [false, true] {
        let mut scene = Scene::new();
        let ready = scene.frame(vec![Event::Text("old".into())]).unwrap();
        scene.ctx.style_mut(|s| s.animation_time = 0.2);
        let draw = |scene: &mut Scene, time, events| {
            scene
                .with_input(
                    RawInput {
                        time: Some(time),
                        ..raw(events)
                    },
                    |_| {},
                )
                .unwrap()
        };
        let pos = ready.cancel.rect.center();
        let away = pos + vec2(0., 120.);
        let pointer = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let press = || vec![Event::PointerMoved(pos), pointer(pos, true)];
        let pressed = draw(&mut scene, 0.30, press());
        assert!(scene.open && pressed.cancel.is_pointer_button_down_on());
        assert!(!pressed.field.has_focus() && !scene.ime);
        draw(&mut scene, 0.34, vec![Event::PointerMoved(away)]);
        let aborted = draw(&mut scene, 0.38, vec![pointer(away, false)]);
        assert!(scene.open && !aborted.cancel.clicked());
        assert_eq!(aborted.inner, "old");
        assert!(!aborted.field.has_focus() && !scene.ime);

        // Hold Escape across a successful Cancel, then release it only
        // after the host has requested a new session with the same ID.
        draw(&mut scene, 0.45, vec![key(Key::Escape)]);
        draw(&mut scene, 0.60, press());
        draw(&mut scene, 0.65, vec![pointer(pos, false)]);
        assert!(!scene.open && scene.query.is_empty() && !scene.ime);
        let progress = if mid_exit {
            draw(&mut scene, 0.70, vec![]);
            let closing = draw(&mut scene, 0.78, vec![]);
            assert!(!closing.cancel.enabled() && closing.inner.is_empty());
            assert!(closing.progress > 0. && closing.progress < 1.);
            closing.progress
        } else {
            1.
        };
        scene.open = true;
        let next = draw(
            &mut scene,
            0.78,
            vec![escape_up(), Event::Text("new".into())],
        );
        assert!((next.progress - progress).abs() < 1e-5);
        assert!(scene.open && next.field.has_focus() && scene.ime);
        assert_eq!(next.inner, "new");
        let settled = draw(&mut scene, 1.20, vec![]);
        assert_eq!(settled.progress, 1.);
        assert_eq!(settled.field.rect, ready.field.rect);
        assert_eq!(settled.inner, "new");
        draw(&mut scene, 1.25, vec![key(Key::BrowserBack)]);
        assert!(!scene.open && scene.query.is_empty() && !scene.ime);
    }
}

#[test]
fn closing_keeps_the_modal_shield_until_the_fade_finishes() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut frame = |time, showing| {
        let mut open = showing;
        let mut active = false;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..raw(vec![])
            },
            |ctx| {
                active = GlassSearchOverlay::new("fade")
                    .show(ctx, &mut open, &mut query, |_, _| {})
                    .is_some();
            },
        );
        active
    };
    assert!(frame(0., true));
    assert!(frame(0.5, true));
    assert!(frame(0.55, false));
    assert!(frame(0.63, false));
    assert!(ctx.memory(|m| m.top_modal_layer().is_some()));
    assert!(!frame(1., false));
}

#[test]
fn page_input_mounts_search_immediately_and_starts_all_tracks_on_the_next_frame() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut draw = |time, mut open, triggered| {
        let mut page = (0., 0., 0.);
        let mut progress = None;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..raw(vec![])
            },
            |ctx| {
                let search = GlassSearchOverlay::new("page-input");
                page = search.page_transition(ctx);
                let initial_pass = triggered && ctx.current_pass_index() == 0;
                progress = search
                    .defer_entry(initial_pass)
                    .show(ctx, &mut open, &mut query, |_, _| ())
                    .map(|r| r.progress);
                if initial_pass {
                    ctx.request_discard("relayout after handling the page click");
                }
            },
        );
        (progress, page)
    };
    let closed = (1., 1., 0.);
    assert_eq!(draw(0., false, false), (None, closed));
    assert_eq!(draw(0.1, true, true), (Some(0.), closed));
    assert!(ctx.has_requested_repaint());
    // A slow frame must not eat into the transition or desynchronize the
    // page, which is sampled before the overlay is drawn.
    assert_eq!(draw(0.17, true, false), (Some(0.), closed));
    let (progress, (alpha, scale, blur)) = draw(0.21, true, false);
    let expected = geometry(0.04 / Transition::DURATION);
    assert!((progress.unwrap() - expected).abs() < 1e-5);
    assert!((scale - (1. - 0.1 * expected)).abs() < 1e-5);
    assert!((alpha - (1. - page_easing(0.04 / 0.15, true))).abs() < 1e-5);
    assert!((blur - 0.04 / 0.15).abs() < 1e-5);
    assert_eq!(draw(0.6, true, false), (Some(1.), (0., 0.9, 1.)));

    ctx.style_mut(|style| style.animation_time = 0.);
    draw(0.7, false, false);
    assert_eq!(draw(0.8, true, true).0, Some(1.));
}

#[test]
fn cancel_releases_focus_now_and_starts_the_exit_tracks_together_next_frame() {
    let mut scene = Scene::new();
    let ready = scene.frame(vec![Event::Text("keep".into())]).unwrap();
    let pos = ready.cancel.rect.center();
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    scene.ctx.style_mut(|s| s.animation_time = 0.2);
    let draw = |scene: &mut Scene, time, events, retry| {
        let mut page = (0., 0., 0.);
        let overlay = scene.with_input(
            RawInput {
                time: Some(time),
                ..raw(events)
            },
            |ctx| {
                page = GlassSearchOverlay::new("test").page_transition(ctx);
                if retry && ctx.current_pass_index() == 0 {
                    ctx.request_discard("Reflow on Cancel release");
                }
            },
        );
        (page, overlay)
    };
    draw(
        &mut scene,
        0.9,
        vec![Event::PointerMoved(pos), button(true)],
        false,
    );
    let (page, released) = draw(&mut scene, 1., vec![button(false)], true);
    let covered = (0., 0.9, 1.);
    assert_eq!(page, covered);
    assert!(!scene.open && scene.query.is_empty() && !scene.ime);
    assert!(!released.unwrap().field.has_focus());
    assert!(scene.ctx.has_requested_repaint());
    // An irregular first interval is not part of the animation duration.
    let (page, first) = draw(&mut scene, 1.09, vec![], false);
    let first = first.unwrap();
    assert_eq!(page, covered);
    assert_eq!(first.progress, 1.);
    assert_eq!(first.field.rect, ready.field.rect);
    assert!(!first.cancel.enabled() && !first.field.has_focus());
    let ((alpha, scale, blur), moving) = draw(&mut scene, 1.14, vec![], false);
    let moving = moving.unwrap();
    let p = 1. - geometry(0.05 / Transition::DURATION);
    assert!((moving.progress - p).abs() < 1e-5);
    assert!(moving.field.rect.width() > first.field.rect.width());
    assert!((alpha - page_easing(0.05 / 0.15, false)).abs() < 1e-5);
    assert!((scale - (1. - 0.1 * p)).abs() < 1e-5);
    assert!((blur - (1. - 0.05 / 0.12)).abs() < 1e-5);
    let (page, gone) = draw(&mut scene, 1.5, vec![], false);
    assert!(gone.is_none() && !scene.ime);
    assert_eq!(page, (1., 1., 0.));
}

#[test]
fn interrupted_search_restores_the_page_after_the_shield_is_gone_and_then_idles() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut draw = |time, mut open| {
        let mut visible = false;
        let mut page = (0., 0., 0.);
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..raw(vec![])
            },
            |ctx| {
                visible = GlassSearchOverlay::new("interrupt")
                    .show(ctx, &mut open, &mut query, |_, _| ())
                    .is_some();
                page = GlassSearchOverlay::new("interrupt").page_transition(ctx);
            },
        );
        (visible, page)
    };
    draw(0., false);
    draw(0.1, true);
    // The spring has barely moved but the 150 ms page tween already has.
    assert!(!draw(0.103, false).0);
    for time in [0.12, 0.14, 0.16] {
        let (visible, (opacity, scale, blur)) = draw(time, false);
        assert!(!visible && opacity < 1. && scale < 1. && blur > 0.);
        assert!(ctx.has_requested_repaint());
    }
    for time in [0.55, 0.56, 0.57] {
        assert_eq!(draw(time, false), (false, (1., 1., 0.)));
    }
    assert!(!ctx.has_requested_repaint());

    draw(1., true);
    ctx.style_mut(|style| style.animation_time = 0.);
    assert_eq!(draw(1.05, true), (true, (0., 0.9, 1.)));
    ctx.style_mut(|style| style.animation_time = 0.2);
    assert_eq!(draw(1.06, true), (true, (0., 0.9, 1.)));
}

#[test]
fn a_closed_mount_clears_once_and_disposes_after_a_gap() {
    let mut scene = Scene {
        ctx: Context::default(),
        open: false,
        query: "stale".into(),
        ime: false,
    };
    assert!(scene.frame(vec![]).is_none());
    assert!(scene.query.is_empty());
    scene.query = "hoisted".into();
    assert!(scene.frame(vec![]).is_none());
    assert_eq!(scene.query, "hoisted");
    let _ = scene.ctx.run(raw(vec![]), |_| {});
    assert!(scene.frame(vec![]).is_none());
    assert!(scene.query.is_empty());
}

#[test]
fn first_character_and_clear_have_no_frame_of_stale_results() {
    let mut scene = Scene::new();
    let first = scene.frame(vec![Event::Text("x".into())]).unwrap();
    assert_eq!(first.inner, "x");
    let pos = first.clear.unwrap().rect.center();
    for pressed in [true, false] {
        let result = scene
            .frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ])
            .unwrap();
        assert_eq!(result.inner, if pressed { "x" } else { "" });
        assert_eq!(result.field.changed(), !pressed);
    }
}

#[test]
fn physical_end_spacing_truncates_after_scaling() {
    let overlay = GlassSearchOverlay::new("rounding");
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(720., 1563.) / 1.75);
    for (progress, expected) in [(0., 678.), (0.5, 631.), (1., 584.)] {
        let (bar, _) = overlay.rectangles(screen, progress, 1.75);
        assert!((bar.width() * 1.75 - expected).abs() < 0.001);
    }
}

#[test]
fn threshold_material_keeps_its_base_fill_under_the_glass() {
    let ctx = Context::default();
    let mut fill = Color32::TRANSPARENT;
    let output = ctx.run(raw(vec![]), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            fill = Colors::of(ui).surface_container_high;
            GlassSearchOverlay::new("base")
                .scroll_material_threshold(12.)
                .backdrop_texture(TextureId::User(101))
                .pill(
                    ui,
                    Rect::from_min_size(pos2(20., 20.), vec2(200., 44.)),
                    1.,
                    fill,
                );
        });
    });
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Path(p) if p.fill == fill))
    );
    assert!(ctx.tessellate(output.shapes, output.pixels_per_point).iter()
        .any(|j| matches!(&j.primitive, Primitive::Mesh(m) if m.texture_id == TextureId::User(101))));
}

#[test]
fn cancel_accepts_input_during_delay_and_blurs_the_whole_layer_in_pixels() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut open = true;
    let mut frame = |time| {
        let mut enabled = false;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..raw(vec![])
            },
            |ctx| {
                let out = GlassSearchOverlay::new("filter")
                    .foreground_filter(|painter, slot, _, alpha, radius| {
                        assert!(painter.ctx().graphics_mut(|g| {
                            g.entry(painter.layer_id()).next_idx().0 > slot.0 + 1
                        }));
                        painter
                            .ctx()
                            .data_mut(|d| d.insert_temp(Id::new("sample"), (alpha, radius)));
                    })
                    .show(ctx, &mut open, &mut query, |_, _| {})
                    .unwrap();
                enabled = out.cancel.enabled() && out.cancel.rect.intersects(ctx.screen_rect());
            },
        );
        enabled
    };
    frame(0.);
    assert!(frame(0.09));
    assert!(
        ctx.data(|d| d.get_temp::<(f32, f32)>(Id::new("sample")))
            .is_none()
    );
    assert!(frame(0.115));
    let (alpha, radius) = ctx
        .data(|d| d.get_temp::<(f32, f32)>(Id::new("sample")))
        .unwrap();
    assert!((alpha - 0.1).abs() < 0.001);
    assert!((radius - 45.).abs() < 0.001);
}
