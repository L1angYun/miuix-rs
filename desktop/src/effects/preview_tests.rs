// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{FontFamily, Pos2, RawInput, Shape};
use miuix::typography::{FontWeight, set_platform_metrics};

#[test]
fn wallpaper_waits_for_visibility_and_is_released_after_the_last_consumer() {
    let ctx = Context::default();
    let mut preview = Effects::default();
    let mut glass = Effects::default();
    let mut frame = |clip_top: Option<f32>, other: bool| {
        let mut layout = Rect::NOTHING;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 920.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let clip = ui.clip_rect();
                        if let Some(top) = clip_top {
                            ui.set_clip_rect(Rect::from_min_max(pos2(0., top), clip.max));
                            preview.show(ui, "Progressive Blur");
                            layout = ui.min_rect();
                            ui.set_clip_rect(clip);
                        }
                        if other {
                            // GlassPage paints its optional background directly.
                            glass.background(ui, ui.max_rect().expand(5.));
                        }
                    });
            },
        );
        let textures: Vec<_> = ctx
            .tex_manager()
            .read()
            .allocated()
            .filter_map(|(id, meta)| (meta.name == "blur_test").then_some(*id))
            .collect();
        (output, layout, textures)
    };
    let (hidden, layout, ids) = frame(Some(280.), false);
    assert!(ids.is_empty());
    assert!(!hidden.shapes.iter().any(|s| matches!(&s.shape,
        Shape::Callback(cb) if cb.callback.is::<Preview>())));
    let (first, entered, ids) = frame(Some(279.), false);
    assert_eq!(layout, entered);
    assert_eq!(ids.len(), 1);
    let id = ids[0];
    let drawn = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, Shape::Mesh(mesh) if mesh.texture_id == id))
            .count()
    };
    assert_eq!(drawn(&first), 1);
    assert_eq!(
        first
            .textures_delta
            .set
            .iter()
            .filter(|(key, _)| *key == id)
            .count(),
        1
    );
    for (clip, other, count) in [
        (Some(310.), false, 0),
        (Some(0.), false, 1),
        (Some(0.), true, 2),
        (None, true, 1),
    ] {
        let (out, _, ids) = frame(clip, other);
        assert_eq!(ids, [id]);
        assert_eq!(drawn(&out), count);
        assert!(!out.textures_delta.set.iter().any(|(key, _)| *key == id));
        assert!(!out.textures_delta.free.contains(&id));
    }
    let (gone, _, ids) = frame(None, false);
    assert!(ids.is_empty());
    assert!(gone.textures_delta.free.contains(&id));
}

#[test]
fn crop_rounds_both_extents_and_centers_the_overhang_in_pixels() {
    // Check both crop axes, including half-pixel ties, fractional density,
    // a non-integer scaled extent, even overhang, and the exact-fit case.
    for (container, density, native, scaled, inset) in [
        ([14., 10.], 1., [3., 2.], [15., 10.], [0., 0.]),
        ([8., 8.], 1.25, [2., 3.], [10., 15.], [0., 2.]),
        ([8., 4.], 1.75, [4., 3.], [14., 11.], [0., 2.]),
        ([8., 6.], 1., [10., 6.], [10., 6.], [1., 0.]),
        ([6., 4.], 1.5, [3., 2.], [9., 6.], [0., 0.]),
    ] {
        let size = egui::Vec2::from(container) * density;
        let uv = crop_uv(size, native.into());
        let image = egui::Vec2::from(scaled);
        assert!((uv.min.to_vec2() * image - egui::Vec2::from(inset)).length() < 1e-4);
        assert!((uv.size() * image - size).length() < 1e-4);
    }
}

#[test]
fn synthetic_stroke_preserves_coverage_under_overlap() {
    let mut ink = [0; 25];
    ink[11] = 240;
    ink[13] = 180;
    let half = expand_coverage(&ink, [5, 5], 0.5);
    assert_eq!(half[(0, 2)].a(), 120);
    assert_eq!(half[(1, 2)].a(), 240);
    assert_eq!(half[(2, 2)].a(), 120);
    assert_eq!(half[(4, 2)].a(), 90);
    assert_eq!(half[(0, 0)].a(), 0);
    let full = expand_coverage(&ink, [5, 5], 1.);
    assert_eq!(full[(2, 2)].a(), 240);
    assert_eq!(full[(3, 2)].a(), 180);
    assert!(full.pixels.iter().all(|p| p.a() <= 240));
}

// Use the bundled face for these labels. The family registrations mirror
// gallery::fonts without requiring local MiSans files or changing the process
// environment in a concurrent test.
fn fonts(explicit: bool) -> egui::FontDefinitions {
    let mut defs = egui::FontDefinitions::default();
    let regular = defs.families[&FontFamily::Proportional].clone();
    let data = defs.font_data[&regular[0]].clone();
    for name in ["MiSans-Heavy", "MiSans-Bold"] {
        defs.font_data.insert(name.into(), data.clone());
    }
    defs.families
        .insert(FontWeight::Normal.family(), regular.clone());
    defs.families
        .insert(FontWeight::Bold.family(), vec!["MiSans-Bold".into()]);
    defs.families.insert(
        foreground_family(),
        if explicit {
            regular
        } else {
            vec!["MiSans-Heavy".into()]
        },
    );
    defs
}

#[test]
fn platform_mask_is_cached_at_its_density_and_respects_explicit_fonts() {
    let ctx = Context::default();
    ctx.set_fonts(fonts(false));
    set_platform_metrics(&ctx, true);
    let colors = miuix::Colors::fixed(true);
    colors.apply(&ctx);
    let mut effects = Effects::default();
    let render_at = |effects: &mut Effects, scale, width| {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 500.))),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    effects.show(ui, "Foreground Blur");
                });
        })
    };
    let render = |effects: &mut Effects, scale| render_at(effects, scale, 440.);
    let first = render(&mut effects, 1.);
    let mask = effects.black.as_ref().expect("synthesized platform mask");
    let id = mask.texture.id();
    assert_eq!(
        mask.source.job.sections[0].format.font_id.family,
        FontWeight::Bold.family()
    );
    assert!(first.shapes.iter().any(|s| matches!(
        &s.shape, Shape::Mesh(m) if m.texture_id == id &&
            m.vertices.iter().all(|v| v.color.a() == colors.on_surface_container.a())
    )));
    let next = render(&mut effects, 1.);
    assert_eq!(effects.black.as_ref().unwrap().texture.id(), id);
    assert!(!next.textures_delta.set.iter().any(|(key, _)| *key == id));
    // The same centered lines can fit in either width without rewrapping.
    // An odd physical width needs a separate, reusable mask.
    assert_eq!(effects.black.as_ref().unwrap().phase_x, 0.);
    let _ = render_at(&mut effects, 1., 441.);
    let odd = effects.black.as_ref().unwrap();
    assert_eq!(odd.phase_x, 0.5);
    let odd_id = odd.texture.id();
    assert_ne!(odd_id, id);
    let _ = render_at(&mut effects, 1., 441.);
    assert_eq!(effects.black.as_ref().unwrap().texture.id(), odd_id);
    let _ = render(&mut effects, 1.75);
    let resized = effects.black.as_ref().unwrap();
    assert_eq!(resized.source.pixels_per_point, 1.75);
    assert_ne!(resized.texture.id(), id);

    // DstIn keeps the same paint opacity. The desktop transfer function
    // still depends on the original ink color used to draw the text.
    let previous = resized.texture.id();
    let mut recolored = colors;
    recolored.on_surface_container = Color32::from_black_alpha(colors.on_surface_container.a());
    recolored.apply(&ctx);
    let _ = render(&mut effects, 1.75);
    let next = effects.black.as_ref().unwrap();
    assert_eq!(next.ink, recolored.on_surface_container);
    assert_ne!(previous, next.texture.id());

    ctx.set_fonts(fonts(true));
    let custom = render(&mut effects, 1.75);
    assert!(effects.black.is_none());
    assert!(custom.shapes.iter().any(|s| matches!(
        &s.shape, Shape::Text(t) if t.galley.text() == "Foreground Blur\nMiuix Demo"
            && t.galley.job.sections[0].format.font_id.family == foreground_family()
    )));
}
