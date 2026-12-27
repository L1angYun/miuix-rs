// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Frame, RawInput, pos2, vec2};

fn bounds() -> Rect {
    Rect::from_min_size(pos2(40.0, 60.0), vec2(160.0, 64.0))
}

#[test]
fn asymmetric_corners_follow_reading_direction_and_preserve_winding() {
    let rect = bounds();
    let shape = GlassShape::corners(0.0, 8.0, 20.0, 12.0);
    let ltr = shape.contour(rect, false);
    let rtl = shape.contour(rect, true);
    assert!(ltr.contains(&rect.left_top()) && !ltr.contains(&rect.right_top()));
    assert!(rtl.contains(&rect.right_top()) && !rtl.contains(&rect.left_top()));
    assert_eq!(shape.absolute().contour(rect, true), ltr);
    for path in [ltr, rtl, GlassShape::CAPSULE.contour(rect, false)] {
        let n = path.len();
        for i in 0..n {
            let a = path[(i + 1) % n] - path[i];
            let b = path[(i + 2) % n] - path[(i + 1) % n];
            assert!(a.length_sq() > 0.0 && a.x * b.y >= a.y * b.x - 1e-4);
        }
    }
    assert_eq!(
        GlassShape::new(20.0).extension(f32::NAN),
        GlassShape::new(20.0)
    );
    assert_eq!(
        GlassShape::new(20.0).extension(3.0),
        GlassShape::new(20.0).extension(2.0)
    );
}

#[test]
fn offset_and_dispersion_match_the_shadow_profile_in_design_units() {
    let rect = bounds();
    let points = GlassShape::RECTANGLE.contour(rect, false);
    let shadow = GlassShadow {
        color: Color32::BLACK,
        offset: vec2(6.0, 9.0),
        radius: 24.0,
        dispersion: 0.5,
    };
    for density in [1.0, 2.0] {
        let mesh = shadow.mesh(&points, density, 1.0);
        assert!(mesh.is_valid());
        assert_eq!(
            mesh.calc_bounds(),
            rect.translate(vec2(2.0, 3.0)).expand(8.0)
        );
        assert_eq!(mesh.vertices[0].color.a(), 255);
        assert_eq!(mesh.vertices[4].color.a(), 64);
        assert_eq!(mesh.vertices[8].color.a(), 0);
        let softer = GlassShadow {
            dispersion: 1.0,
            ..shadow
        }
        .mesh(&points, density, 1.0);
        assert!(softer.vertices[4].color.a() > mesh.vertices[4].color.a());
    }
}

#[test]
fn changing_a_light_moves_the_highlight_without_moving_the_geometry() {
    let rect = bounds();
    let points = GlassShape::new(16.0).contour(rect, false);
    let draw = |x| {
        let mut s = EdgeStroke::middle(false);
        s.peak = EdgePeak::Axial;
        s.primary = EdgeLightSource::new(x, 0.7, 0.0, 1.0);
        s.primary.color = Color32::RED;
        s.secondary.intensity = 0.0;
        s.color = Color32::TRANSPARENT;
        light::lighting(&points, rect, 2.0, 1.0, Some(s), None)
    };
    let left = draw(0.0);
    let right = draw(1.0);
    assert!(left.is_valid() && right.is_valid());
    assert_eq!(left.indices, right.indices);
    assert!(
        left.vertices
            .iter()
            .zip(&right.vertices)
            .all(|(a, b)| a.pos == b.pos)
    );
    for (mesh, on_left) in [(&left, true), (&right, false)] {
        let bright = mesh.vertices.iter().max_by_key(|v| v.color.r()).unwrap();
        assert_eq!(bright.pos.x < rect.center().x, on_left);
        assert!(bright.color.r() > 0 && bright.color.b() == 0 && bright.color.a() == 0);
    }
}

#[test]
fn shaded_body_uses_screen_uvs_and_composites_color_layers_in_order() {
    let ctx = Context::default();
    let screen = Rect::from_min_size(pos2(12.0, 24.0), vec2(320.0, 240.0));
    let plain = TextureId::User(1);
    let refracted = TextureId::User(2);
    let effect = || {
        GlassEffect::new()
            .backdrop_texture(plain)
            .shaded_backdrop_texture(refracted)
    };
    assert_eq!(effect().shading(false).texture(), Some(plain));
    let out = ctx.run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                effect()
                    .shape(GlassShape::corners(4.0, 0.0, 20.0, 12.0))
                    .material([
                        GlassColorLayer::SrcOver(Color32::RED),
                        GlassColorLayer::PlusLighter(Color32::BLUE),
                    ])
                    .tint(Color32::GREEN)
                    .paint(ui, bounds());
            });
        },
    );
    let body = out
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            Shape::Vec(parts) if parts.len() == 4 => Some(parts),
            _ => None,
        })
        .unwrap();
    let Shape::Mesh(mesh) = &body[0] else {
        panic!("missing backdrop")
    };
    assert_eq!(mesh.texture_id, refracted);
    assert!(mesh.is_valid());
    for vertex in &mesh.vertices {
        let projected = screen.min + vertex.uv.to_vec2() * screen.size();
        assert!(projected.distance(vertex.pos) < 0.001);
    }
    for (shape, color) in
        body[1..]
            .iter()
            .zip([Color32::RED, Color32::BLUE.additive(), Color32::GREEN])
    {
        assert!(matches!(shape, Shape::Path(path) if path.fill == color));
    }
}

#[test]
fn hidden_effects_skip_deferred_strokes_and_do_not_swallow_content() {
    let _ = Context::default().run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let start = ui.cursor();
            let no_read = || -> Option<EdgeStroke> { panic!("unexpected stroke evaluation") };
            let value = GlassEffect::new()
                .enabled(false)
                .stroke_with(no_read)
                .paint_with(ui, bounds(), |_| 42);
            assert_eq!(value, 42);
            GlassEffect::new()
                .alpha(0.0)
                .stroke_with(no_read)
                .paint(ui, bounds());
            GlassEffect::new()
                .stroke_with(no_read)
                .paint(ui, Rect::NOTHING);
            glass_shadow(ui, bounds(), GlassShape::CAPSULE, None, 1.0);
            assert_eq!(ui.cursor(), start);
        });
    });
}
