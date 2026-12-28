// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Color32, Context, Modifiers, PointerButton, Pos2, RawInput, Shape, pos2};

#[test]
fn inset_is_density_independent_and_has_a_floor() {
    assert_eq!(glass_press_scale(56., 1.), 0.9);
    assert_eq!(glass_press_scale(200., 1.), 0.95);
    assert_eq!(glass_press_scale(400., 2.), 0.95);
    for invalid in [0., -1., f32::NAN, f32::INFINITY] {
        assert_eq!(glass_press_scale(invalid, 1.), 1.);
        assert_eq!(glass_press_scale(100., invalid), 1.);
    }
}

#[test]
fn early_release_preserves_velocity_then_settles_for_both_springs() {
    for effect in [GlassPress::new(), GlassPress::floating_action_button()] {
        let mut motion = Motion::default();
        let down = vec2(0.1, 1.);
        effect.advance(&mut motion, down, 0.04);
        let before = motion.position.y;
        assert!(before > 0. && before < 1.);
        effect.advance(&mut motion, Vec2::ZERO, 0.001);
        assert!(motion.position.y > before);
        effect.advance(&mut motion, Vec2::ZERO, 1.);
        assert_eq!(motion.position, Vec2::ZERO);
        assert_eq!(motion.velocity, Vec2::ZERO);
    }
}

fn pointer(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

fn frame(ctx: &Context, effect: GlassPress, size: f32, events: Vec<Event>) -> (Response, f32, f32) {
    let mut result = None;
    let _ = ctx.run(
        RawInput {
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let (_, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
                let progress = effect.progress(ui, &response);
                let scale = effect.scale(ui, &response);
                assert_eq!(effect.progress(ui, &response), progress);
                result = Some((response, scale, progress));
            });
        },
    );
    result.unwrap()
}

#[test]
fn tint_and_scale_share_one_animated_step_per_frame() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.15);
    let effect = GlassPress::new().held(true);
    let (_, scale, progress) = frame(&ctx, effect, 200., vec![]);
    assert!(progress > 0. && progress < 1.);
    assert!((scale - (1. - 0.05 * progress)).abs() < 1e-5);
    let (_, next, _) = frame(&ctx, effect, 200., vec![]);
    assert!(next < scale);
}

#[test]
fn idle_buttons_store_no_spring_and_detached_owners_expire() {
    let ctx = Context::default();
    let effect = GlassPress::new();
    let (idle, _, _) = frame(&ctx, effect, 56., vec![]);
    let id = idle.id.with("miuix.glass.press");
    let cached = || ctx.memory_mut(|m| m.caches.cache::<Presses>().get(&id).copied().flatten());
    assert!(cached().is_none());
    frame(&ctx, effect.held(true), 56., vec![]);
    assert!(cached().is_some());
    let _ = ctx.run(RawInput::default(), |_| {});
    assert!(cached().is_none());
    let (_, scale, progress) = frame(&ctx, effect, 56., vec![]);
    assert_eq!((scale, progress), (1., 0.));
}

#[test]
fn cancelled_external_hold_must_be_released_before_it_can_press_again() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let effect = GlassPress::new().held(true);
    assert_eq!(frame(&ctx, effect, 56., vec![]).2, 1.);
    let cancel = Event::WindowFocused(false);
    assert_eq!(frame(&ctx, effect, 56., vec![cancel]).2, 0.);
    for _ in 0..3 {
        assert_eq!(frame(&ctx, effect, 56., vec![]).2, 0.);
    }
    frame(&ctx, effect.held(false), 56., vec![]);
    assert_eq!(frame(&ctx, effect, 56., vec![]).2, 1.);
}

#[test]
fn same_frame_tap_is_visible_once_and_regular_release_never_represses() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let run = |events| frame(&ctx, GlassPress::new(), 56., events);
    let pos = run(vec![]).0.rect.center();
    let (tap, scale, progress) = run(vec![
        Event::PointerMoved(pos),
        pointer(pos, true),
        pointer(pos, false),
        Event::PointerGone,
    ]);
    assert!(tap.clicked());
    assert_eq!((scale, progress), (0.9, 1.));
    let (idle, scale, progress) = run(vec![]);
    assert!(!idle.clicked());
    assert_eq!((scale, progress), (1., 0.));
    assert_eq!(
        run(vec![Event::PointerMoved(pos), pointer(pos, true)]).1,
        0.9
    );
    let (release, scale, progress) = run(vec![pointer(pos, false)]);
    assert!(release.clicked());
    assert_eq!((scale, progress), (1., 0.));
}

#[test]
fn held_resize_retargets_scale_and_a_new_source_does_not_inherit_the_pointer() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let first = GlassPress::new().source(Id::new("first"));
    let pos = frame(&ctx, first, 56., vec![]).0.rect.center();
    let press = vec![Event::PointerMoved(pos), pointer(pos, true)];
    assert_eq!(frame(&ctx, first, 56., press).1, 0.9);
    assert_eq!(frame(&ctx, first, 200., vec![]).1, 0.95);
    let second = first.source(Id::new("second"));
    assert_eq!(frame(&ctx, second, 200., vec![]).1, 1.);
    assert_eq!(frame(&ctx, second, 200., vec![pointer(pos, false)]).2, 0.);
    let floating = GlassPress::floating_action_button().held(true);
    assert_eq!(frame(&ctx, floating, 200., vec![]).1, 0.9);
    assert_eq!(frame(&ctx, floating.enabled(false), 200., vec![]).1, 1.);
}

#[test]
fn centered_scale_preserves_hit_rect_and_parent_clip() {
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(40., 40.), vec2(200., 100.));
    let mut clip = Rect::NOTHING;
    let out = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            ui.style_mut().animation_time = 0.;
            clip = ui.clip_rect();
            let r = GlassPress::new().held(true).show(ui, |ui| {
                ui.painter().rect_filled(rect, 0., Color32::RED);
                ui.interact(rect, ui.id().with("surface"), Sense::click())
            });
            assert_eq!(r.rect, rect);
        });
    });
    let (painted, painted_clip) = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Rect(r) if r.fill == Color32::RED => Some((r.rect, s.clip_rect)),
            _ => None,
        })
        .unwrap();
    assert_eq!(painted_clip, clip);
    assert!(painted.center().distance(rect.center()) < 1e-4);
    assert!((painted.size() - rect.size() * 0.9).length() < 1e-4);
}

#[test]
fn viewport_clipping_invalidates_a_press_until_the_next_down() {
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(40., 40.), Vec2::splat(60.));
    let pos = rect.center();
    let run = |clipped, events| {
        let mut clicked = false;
        let _ = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    if clipped {
                        ui.shrink_clip_rect(rect.translate(vec2(0., 100.)));
                    }
                    let guard = remember_visibility_press_guard(ui, Id::new("scroll-button"), true);
                    let hit = guard.interact(ui, rect, Sense::click());
                    if clipped {
                        assert!(hit.is_none());
                    }
                    clicked |= hit.is_some_and(|r| r.clicked());
                });
            },
        );
        clicked
    };
    let down = || vec![Event::PointerMoved(pos), pointer(pos, true)];
    run(false, vec![]);
    run(false, down());
    run(true, vec![]);
    assert!(!run(false, vec![pointer(pos, false)]));
    run(false, down());
    assert!(run(false, vec![pointer(pos, false)]));
}

#[test]
fn hide_and_reenter_without_motion_cancels_the_old_gesture_only() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let rect = Rect::from_min_size(pos2(40., 40.), Vec2::splat(60.));
    let pos = rect.center();
    let run = |visible, hide_again, events| {
        let mut clicked = false;
        let _ = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let under = ui.interact(rect, Id::new("under"), Sense::click());
                    let id = Id::new("button");
                    if hide_again {
                        assert!(!remember_visibility_press_guard(ui, id, false).allows_press());
                    }
                    clicked = remember_visibility_press_guard(ui, id, visible)
                        .interact(ui, rect, Sense::click())
                        .is_some_and(|r| r.clicked());
                    assert!(!under.clicked(), "a hidden control leaked its gesture");
                });
            },
        );
        clicked
    };
    let down = || vec![Event::PointerMoved(pos), pointer(pos, true)];
    let up = || vec![pointer(pos, false), Event::PointerGone];
    run(true, false, vec![]);
    run(true, false, down());
    run(false, false, vec![]);
    assert!(!run(true, false, up()));
    run(false, false, down());
    assert!(!run(true, false, up()));
    let tap = || [down(), up()].concat();
    assert!(!run(true, true, tap()));
    assert!(run(true, false, tap()));
}
