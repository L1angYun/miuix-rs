// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Context, Id, RawInput, Sense, UiBuilder, pos2, vec2};

#[test]
fn surface_lightness_uses_linearized_srgb_for_oklab() {
    // An Oklab neutral at L=0.5 has linear intensity 0.5³ and sRGB byte 99.
    for (t, gray) in [(0.25, 34), (0.5, 99), (0.75, 174)] {
        assert_eq!(
            mix(Color32::BLACK, Color32::WHITE, t),
            Color32::from_gray(gray)
        );
    }
    assert_eq!(
        mix(
            Color32::from_rgb(25, 27, 31),
            Color32::from_rgb(237, 240, 244),
            0.5
        ),
        Color32::from_rgb(122, 125, 129)
    );
}

#[test]
fn saturated_surfaces_reverse_symmetrically_and_clip_to_srgb() {
    for (a, b, t, expected) in [
        (Color32::RED, Color32::BLUE, 0.25, [198, 73, 109]),
        (Color32::RED, Color32::BLUE, 0.5, [140, 83, 162]),
        (Color32::RED, Color32::GREEN, 0.5, [208, 168, 0]),
        (Color32::CYAN, Color32::BLUE, 0.5, [0, 160, 255]),
    ] {
        let [r, g, b8] = expected;
        assert_eq!(mix(a, b, t), Color32::from_rgb(r, g, b8));
        assert_eq!(mix(a, b, t), mix(b, a, 1. - t));
    }
}

#[test]
fn endpoints_are_exact_and_alpha_interpolates_independently() {
    let a = Color32::from_rgba_unmultiplied(255, 0, 0, 64);
    let b = Color32::from_rgba_unmultiplied(0, 0, 255, 192);
    assert_eq!(mix(a, b, -0.1), a);
    assert_eq!(mix(a, b, 0.), a);
    assert_eq!(mix(a, b, 1.), b);
    assert_eq!(mix(a, b, 1.1), b);
    assert_eq!(mix(a, a, 0.75), a);
    assert_eq!(
        mix(a, b, 0.5),
        Color32::from_rgba_unmultiplied(140, 83, 162, 128)
    );
}

fn host() -> Rect {
    Rect::from_min_size(pos2(20., 50.), vec2(420., 720.))
}

/// Draw the same list item at a new scroll offset and collect the live
/// placement through the real source registration path.
fn capture(
    ctx: &Context,
    y: f32,
    original: Option<&NavTransitionSource>,
) -> Option<NavTransitionSource> {
    capture_with_corners(ctx, y, original, [0., 36., 8., 16.])
}

fn capture_with_corners(
    ctx: &Context,
    y: f32,
    original: Option<&NavTransitionSource>,
    corners: [f32; 4],
) -> Option<NavTransitionSource> {
    let mut result = None;
    let _ = ctx.run(RawInput::default(), |ctx| {
        if let Some(source) = original {
            source.request_live(ctx);
        }
        let mut ui = Ui::new(
            ctx.clone(),
            Id::new("list"),
            UiBuilder::new().max_rect(host()),
        );
        ui.set_clip_rect(host().with_min_y(130.).with_max_y(580.));
        let (_, source) = NavTransitionSource::capture(
            &mut ui,
            NavSourceShape::Corners(corners),
            Color32::RED,
            |ui| {
                let rect = Rect::from_min_size(pos2(80., y), vec2(260., 96.));
                ui.painter().rect_filled(rect, 0., Color32::RED);
                ui.interact(rect, Id::new("item"), Sense::click())
            },
        );
        result = match original {
            None => Some(source),
            Some(original) => original.live(ctx),
        };
    });
    result
}

#[test]
fn retained_texture_ids_can_only_be_replayed_on_their_original_manager() {
    fn image_source(ctx: &Context, color: Color32) -> (egui::TextureId, NavTransitionSource) {
        let mut result = None;
        let _ = ctx.run(RawInput::default(), |ctx| {
            let image = ctx.load_texture(
                "trigger",
                egui::ColorImage::filled([1, 1], color),
                Default::default(),
            );
            let mut ui = Ui::new(
                ctx.clone(),
                Id::new("list"),
                UiBuilder::new().max_rect(host()),
            );
            let (_, source) =
                NavTransitionSource::capture(&mut ui, NavSourceShape::Circle, color, |ui| {
                    let rect = Rect::from_min_size(pos2(80., 150.), vec2(96., 96.));
                    ui.painter().image(
                        image.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                    ui.interact(rect, Id::new("item"), Sense::click())
                });
            result = Some((image.id(), source));
        });
        result.unwrap()
    }
    let first = Context::default();
    let restored = Context::default();
    let (old_id, old) = image_source(&first, Color32::RED);
    let (new_id, new) = image_source(&restored, Color32::BLUE);
    assert_eq!(old_id, new_id);
    let frame = old
        .frame(
            &mut NavLifecycle::default(),
            Id::new("entry"),
            host(),
            0.1,
            false,
            None,
        )
        .unwrap();
    for (ctx, source, expected) in [
        (&first, &old, 1),
        (&restored, &old, 0),
        (&restored, &new, 1),
    ] {
        let output = ctx.run(RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            source.replay(&painter, &frame, |_, _, _, _| {}, false);
        });
        let draws = output
            .shapes
            .iter()
            .filter(|s| s.shape.texture_id() == old_id)
            .count();
        assert_eq!(draws, expected);
    }
}

#[test]
fn opening_uses_the_full_source_and_return_tracks_the_scrolled_visible_part() {
    let ctx = Context::default();
    let mut life = NavLifecycle::default();
    let id = Id::new("entry");
    let source = capture(&ctx, 100., None).unwrap();
    let opening = source
        .frame(&mut life, id, host(), 0., false, None)
        .unwrap();
    assert_eq!(source.bounds.visible.top(), 130.);
    assert_eq!(opening.bounds, source.bounds.full);
    assert_eq!(opening.moving_radius, 36.);
    assert_eq!(opening.color_fraction, 0.);
    let mid = source
        .frame(&mut life, id, host(), 0.52, false, None)
        .unwrap();
    assert_eq!(
        mix(source.color, Color32::BLUE, mid.color_fraction),
        Color32::from_rgb(140, 83, 162)
    );
    let open = source
        .frame(&mut life, id, host(), 1., false, None)
        .unwrap();
    assert_eq!(open.bounds, host());
    assert_eq!(open.color_fraction, 1.);

    let moved = capture(&ctx, 540., Some(&source)).unwrap();
    let returning = source
        .frame(&mut life, id, host(), 0.52, true, Some(&moved))
        .unwrap();
    assert_eq!(returning.color_fraction, mid.color_fraction);
    assert_eq!(returning.source_bounds, Some(moved.bounds.full));
    assert_eq!(returning.origin, moved.bounds.full.with_max_y(580.));
    let missing = capture(&ctx, 800., Some(&source));
    assert!(missing.is_none());
    let cached = source
        .frame(&mut life, id, host(), 0.125, true, missing.as_ref())
        .unwrap();
    assert_eq!(cached.origin, returning.origin);
    assert!(cached.has_source && !cached.source_visible);
    assert_eq!(cached.container_alpha, 0.5);
    let restored = capture(&ctx, 210., Some(&source)).unwrap();
    let closed = source
        .frame(&mut life, id, host(), 0., true, Some(&restored))
        .unwrap();
    assert!(closed.source_visible);
    assert_eq!(closed.bounds, restored.bounds.full);
}

#[test]
fn moving_radius_follows_live_corners_on_push_and_pop() {
    let ctx = Context::default();
    let mut life = NavLifecycle::default();
    let id = Id::new("entry");
    let source = capture(&ctx, 100., None).unwrap();
    let live = capture_with_corners(&ctx, 180., Some(&source), [0., 4., 46., 0.]).unwrap();
    let opening = source
        .frame(&mut life, id, host(), 0.5, false, Some(&live))
        .unwrap();
    assert_eq!(opening.origin, source.bounds.full);
    assert_eq!(opening.corner_radius, 46.);

    // A partly clipped source can become square when regrouped. The
    // transition minimum now wins over the original 36-point corner.
    let square = capture_with_corners(&ctx, 540., Some(&source), [0.; 4]).unwrap();
    let returning = source
        .frame(&mut life, id, host(), 0.5, true, Some(&square))
        .unwrap();
    assert_eq!(returning.origin, square.bounds.visible);
    assert_eq!(returning.moving_radius, 28.);
    assert_eq!(returning.corner_radius, 28.);
}

#[test]
fn offscreen_at_return_start_locks_fallback_until_cancellation() {
    let ctx = Context::default();
    let mut life = NavLifecycle::default();
    let id = Id::new("entry");
    let source = capture(&ctx, 200., None).unwrap();
    let missing = capture(&ctx, 800., Some(&source));
    assert!(missing.is_none());
    let fallback = source
        .frame(&mut life, id, host(), 0.8, true, missing.as_ref())
        .unwrap();
    assert!(!fallback.has_source);
    assert_eq!(fallback.origin.center(), host().center());
    let moved = capture(&ctx, 280., Some(&source)).unwrap();
    let locked = source
        .frame(&mut life, id, host(), 0.125, true, Some(&moved))
        .unwrap();
    assert_eq!(locked.origin, fallback.origin);
    assert_eq!(locked.source_transform(), None);
    assert_eq!(locked.color_fraction, 1.);
    assert_eq!(locked.container_alpha, 0.5);
    source
        .frame(&mut life, id, host(), 1., false, None)
        .unwrap();
    let retry = source
        .frame(&mut life, id, host(), 0.8, true, Some(&moved))
        .unwrap();
    assert_eq!(retry.origin, moved.bounds.full);
    assert!(retry.source_visible);
}

#[test]
fn losing_a_pressed_source_keeps_its_geometry_and_fades_the_recording() {
    let ctx = Context::default();
    let mut life = NavLifecycle::default();
    let id = Id::new("detached");
    let source = capture(&ctx, 200., None).unwrap();
    let detached = source
        .frame(&mut life, id, host(), 0.125, false, None)
        .unwrap();
    assert_eq!(detached.origin, source.bounds.full);
    assert!(detached.has_source && !detached.source_visible);
    assert_eq!(detached.container_alpha, 0.5);
    let live = capture(&ctx, 210., Some(&source)).unwrap();
    let attached = source
        .frame(&mut life, id, host(), 0.125, false, Some(&live))
        .unwrap();
    assert_eq!(attached.bounds, detached.bounds);
    assert_eq!(attached.container_alpha, 1.);
}
