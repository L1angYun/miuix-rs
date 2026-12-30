// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Frame, RawInput, pos2, vec2};

mod software;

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
fn shadow_uniforms_scale_lengths_once_and_keep_color_straight() {
    let shadow = GlassShadow {
        color: Color32::from_rgba_unmultiplied(255, 0, 0, 128),
        offset: vec2(0.75, -1.75),
        radius: 16.,
        dispersion: 0.5,
    };
    let rows = shadow.shader_uniforms(6., 0.5).unwrap();
    assert_eq!(std::mem::size_of_val(&rows), 32);
    assert_eq!(rows[0], [1.5, -3.5, 32., 0.5]);
    assert_eq!(rows[1], [1., 0., 0., 64. / 255.]);
    let tiny = shadow.shader_uniforms(0.125, 2.).unwrap();
    assert_eq!(tiny[0][2], 1.);
    assert_eq!(tiny[1][3], 128. / 255.);
    for density in [0., -1., f32::NAN, f32::INFINITY, f32::MAX] {
        assert!(shadow.shader_uniforms(density, 1.).is_none());
    }
    assert!(shadow.shader_uniforms(1., f32::NAN).is_none());
}

#[test]
fn shadow_uniforms_keep_faint_color_until_the_shader_premultiplies() {
    let shadow = GlassShadow {
        color: Color32::from_rgba_unmultiplied(255, 0, 255, 1),
        ..GlassShadow::REGULAR
    };
    // Sub-byte opacity must not be rounded into a Color32 a second time.
    let rgba = shadow.shader_uniforms(1.5, 0.25).unwrap()[1];
    assert_eq!(rgba, [1., 0., 1., 0.25 / 255.]);
    let off = shadow.shader_uniforms(1.5, -1.).unwrap()[1];
    assert_eq!(off, [1., 0., 1., 0.]);
    let clear = GlassShadow {
        color: Color32::TRANSPARENT,
        ..shadow
    };
    assert_eq!(clear.shader_uniforms(1.5, 1.).unwrap()[1], [0.; 4]);
}

#[test]
fn shadow_uniforms_clamp_only_reach_at_the_one_pixel_threshold() {
    let shadow = GlassShadow::REGULAR;
    for (density, reach) in [(3. / 128., 1.), (3. / 64., 1.), (3. / 32., 2.)] {
        let [params, color] = shadow.shader_uniforms(density, 1.).unwrap();
        assert_eq!(params, [0., 2. * density / 3., reach, 0.5]);
        assert_eq!(color, [0., 0., 0., 13. / 255.]);
    }
    for invalid in [
        GlassShadow {
            offset: vec2(f32::MAX, 0.),
            ..shadow
        },
        GlassShadow {
            radius: f32::NEG_INFINITY,
            ..shadow
        },
        GlassShadow {
            dispersion: f32::NAN,
            ..shadow
        },
    ] {
        assert!(invalid.shader_uniforms(6., 1.).is_none());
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
fn a_source_over_stroke_keeps_its_rgb_and_precedes_the_additive_rim() {
    let mut stroke = EdgeStroke::middle(false);
    stroke.color = Color32::from_rgb(32, 184, 87);
    stroke.primary.color = Color32::BLUE;
    stroke.secondary.color = Color32::RED;
    let draw = |mode: Option<EdgeBlendMode>, shaded| {
        let output = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut style = GlassDefaults::STYLE;
                style.background.un_shade = 0.;
                let mut effect = GlassEffect::new()
                    .style(style)
                    .alpha(0.5)
                    .backdrop_texture(TextureId::User(51))
                    .shading(shaded);
                if let Some(mode) = mode {
                    effect = effect.stroke_blend_mode(mode).stroke_with(|| Some(stroke));
                } else {
                    effect = effect.stroke(stroke);
                }
                effect.paint(ui, bounds());
            });
        });
        output
            .shapes
            .into_iter()
            .filter_map(|entry| match entry.shape {
                Shape::Mesh(mesh) => Some(mesh),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let plus = draw(None, false);
    let over = draw(Some(EdgeBlendMode::SrcOver), false);
    assert_eq!(plus.len(), 1);
    assert_eq!(over.len(), 1);
    assert_eq!(plus[0].indices, over[0].indices);
    assert!(over[0].vertices.iter().any(|v| v.color.a() > 0));
    for (a, b) in plus[0].vertices.iter().zip(&over[0].vertices) {
        assert_eq!(a.pos, b.pos);
        let [r, g, b0, alpha] = a.color.to_array();
        assert_eq!(alpha, 0);
        assert_eq!(b.color.to_array(), [r, g, b0, r.max(g).max(b0)]);
    }
    let shaded = draw(Some(EdgeBlendMode::SrcOver), true);
    assert_eq!(shaded.len(), 2);
    assert_eq!(shaded[0].vertices, over[0].vertices);
    assert!(shaded[1].vertices.iter().all(|v| v.color.a() == 0));
    assert_eq!(draw(Some(EdgeBlendMode::Plus), true).len(), 1);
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
fn tilt_shifts_the_uv_light_in_radians_without_changing_its_energy() {
    let light = EdgeLightSource::new(0.2, 0.6, -0.4, 0.8);
    assert_eq!(light.with_tilt(DeviceTilt::ZERO), light);
    let tilt = DeviceTilt::new(0.5, -0.25);
    let shifted = light.with_tilt(tilt);
    assert!((shifted.x - 0.175).abs() < 1e-6 && (shifted.y - 0.55).abs() < 1e-6);
    assert_eq!(
        shifted,
        EdgeLightSource {
            x: shifted.x,
            y: shifted.y,
            ..light
        }
    );
    assert_eq!(light.with_tilt_sensitivity(tilt, 0.), light);
    let custom = light.with_tilt_sensitivity(tilt, 0.2);
    assert!((custom.x - 0.15).abs() < 1e-6 && (custom.y - 0.5).abs() < 1e-6);
}

#[test]
fn scoped_corners_and_direction_reach_the_renderer_shadow_and_flat_fallback() {
    let shape = GlassShape::corners(0., 23., 13., 4.).extension(1.7);
    let ctx = Context::default();
    for enabled in [false, true] {
        for rtl in [false, true] {
            let expected = if enabled { shape } else { shape.extension(1.) };
            let mut request = None;
            let output = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let packing = if rtl {
                        egui::Layout::left_to_right(egui::Align::Min)
                    } else {
                        egui::Layout::right_to_left(egui::Align::Min)
                    };
                    let host = ui.new_child(
                        crate::Squircle::new(enabled).attach(
                            egui::UiBuilder::new()
                                .layout(packing)
                                .ui_stack_info(crate::menus::direction_info(rtl)),
                        ),
                    );
                    glass_shadow(&host, bounds(), expected, GlassShadow::REGULAR, 1.);
                    GlassEffect::new()
                        .shape(shape)
                        .fill(Color32::YELLOW)
                        .styled_material_with(None, |_, panel| {
                            request = Some((panel.request.shape, panel.request.right_to_left));
                            None
                        })
                        .paint(&host, bounds());
                });
            });
            assert_eq!(request, Some((expected, rtl)));
            let points = expected.contour(bounds(), rtl);
            let mut body = false;
            let mut shadow = false;
            for entry in output.shapes {
                match entry.shape {
                    Shape::Vec(parts) if matches!(parts.first(), Some(Shape::Path(p)) if p.fill == Color32::YELLOW && p.points == points) => {
                        body = true
                    }
                    Shape::Mesh(mesh)
                        if mesh.vertices == GlassShadow::REGULAR.mesh(&points, 1., 1.).vertices =>
                    {
                        shadow = true
                    }
                    _ => {}
                }
            }
            assert!(body && shadow);
        }
    }
}

#[test]
fn style_is_resolved_after_layout_and_material_radius_wins() {
    let mut style = GlassDefaults::STYLE;
    style.blur.small = 21.;
    style.edge.width = 42.;
    style.light.intensity = 3.;
    let rim = GlassRim::from(style);
    assert_eq!(rim.width, 42.);
    assert_eq!(rim.intensity, 3.);
    let material = GlassMaterial::new(
        3.,
        GlassMaterialLayer::from_argb(0, GlassColorBlendMode::SrcOver),
    );
    let _ = Context::default().run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let mut calls = 0;
            for (layer, radius) in [(None, 7.), (Some(material), 3.)] {
                GlassEffect::new()
                    .styled_material_with(layer, |ui, panel| {
                        calls += 1;
                        assert_eq!(panel.style, style);
                        assert_eq!(panel.tint, Some(Color32::BLUE));
                        assert!(panel.request.shading);
                        assert_eq!(
                            panel.request.blur_radius_px(),
                            radius * ui.pixels_per_point()
                        );
                        None
                    })
                    .style(style)
                    .tint(Color32::BLUE)
                    .paint(ui, bounds());
            }
            assert_eq!(calls, 2);
            GlassEffect::new()
                .styled_material_with(None, |_, _| panic!("hidden panel should not render"))
                .alpha(0.)
                .paint(ui, bounds());
        });
    });
}

#[test]
fn software_backdrop_owns_shading_tint_and_alpha_exactly_once() {
    let screen = Rect::from_min_size(pos2(12., 24.), vec2(96., 48.));
    let mut output = None;
    let mut style = GlassDefaults::STYLE;
    style.inner.alpha = 0.5;
    style.background.un_shade = 1.;
    style.blur.small = 0.;
    let out = Context::default().run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let source = LayerBackdrop::new(ui.id()).background(Color32::RED);
                source.record(ui, screen, |_| {});
                GlassEffect::new()
                    .software_backdrop(&source, None, &mut output)
                    .style(style)
                    .tint(Color32::GREEN)
                    .alpha(0.5)
                    .noise_coefficient(0.)
                    .paint(ui, screen.shrink(4.));
            });
        },
    );
    let id = output.unwrap().id();
    let (_, uploaded) = out
        .textures_delta
        .set
        .iter()
        .find(|(key, _)| *key == id)
        .unwrap();
    let egui::ImageData::Color(image) = &uploaded.image;
    assert_eq!(image[(48, 24)].to_array(), [0, 64, 0, 64]);
    assert!(out.shapes.iter().any(
        |entry| matches!(&entry.shape, Shape::Vec(parts) if matches!(parts.as_slice(),
            [Shape::Mesh(mesh)] if mesh.texture_id == id &&
            mesh.vertices.iter().any(|v| v.color == Color32::WHITE)))
    ));
    assert!(
        !out.shapes
            .iter()
            .any(|entry| matches!(&entry.shape, Shape::Mesh(_)))
    );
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

#[test]
fn unshaded_zero_alpha_retains_the_backdrop_and_full_strength_underlay() {
    let base = || {
        GlassEffect::new()
            .shading(false)
            .alpha(0.)
            .noise_coefficient(0.)
            .stroke_with(|| panic!("a zero-opacity edge is invisible"))
    };
    let material = |argb| {
        GlassMaterial::new(
            0.,
            GlassMaterialLayer::from_argb(argb, GlassColorBlendMode::SrcOver),
        )
    };
    let out = Context::default().run(Default::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            base()
                .backdrop_texture(TextureId::User(1))
                .material([GlassColorLayer::SrcOver(Color32::RED)])
                .paint(ui, bounds());
            base()
                .underlay_material(material(0x800000ff))
                .material_with(material(0xffff0000), |_, request| {
                    assert_eq!(request.alpha, 0.);
                    let mut image = egui::ColorImage::filled([1, 1], Color32::GREEN);
                    request.apply_to_blurred(&mut image);
                    assert_eq!(image[(0, 0)].to_array(), [0, 127, 128, 255]);
                    Some(TextureId::User(2))
                })
                .paint(ui, bounds());
        });
    });
    for id in [TextureId::User(1), TextureId::User(2)] {
        assert!(out.shapes.iter().any(|entry| matches!(&entry.shape,
            Shape::Vec(parts) if matches!(parts.as_slice(), [Shape::Mesh(mesh)]
                if mesh.texture_id == id && mesh.vertices.iter().any(|v| v.color == Color32::WHITE))
        )));
    }
}

#[test]
fn all_nine_shader_modes_match_straight_srgb_and_honor_layer_alpha() {
    use GlassColorBlendMode::*;
    // These channels span both thresholds of hard light vs overlay.
    let dst = Color32::from_rgb(24, 128, 216);
    let cases = [
        (SrcOver, [190, 64, 170]),
        (PlusDarker, [6, 0, 139]),
        (PlusLighter, [210, 166, 255]),
        (SoftLight, [56, 96, 220]),
        (HardLight, [175, 64, 224]),
        (Overlay, [40, 65, 224]),
        (Luminosity, [31, 135, 223]),
        (ColorDodge, [209, 152, 247]),
        (ColorBurn, [6, 26, 197]),
    ];
    for (id, (mode, [r, g, b])) in cases.into_iter().enumerate() {
        let layer = GlassMaterialLayer::from_argb(0xcce8309f, mode);
        let material = GlassMaterial::new(0.0, layer);
        assert_eq!(
            material.blend(dst, 1.0),
            Color32::from_rgb(r, g, b),
            "{mode:?}"
        );
        assert_eq!(material.blend(dst, -1.0), dst);
        assert_eq!(
            material.blend(Color32::TRANSPARENT, 1.0),
            Color32::TRANSPARENT
        );
        assert_eq!(
            layer.egui_layer().is_some(),
            matches!(mode, SrcOver | PlusLighter)
        );
        let u = material.shader_uniforms(0.5);
        assert_eq!(u[0], [232.0 / 255.0, 48.0 / 255.0, 159.0 / 255.0, 0.4]);
        assert_eq!(u[1..3], [[0.0; 4]; 2]);
        assert_eq!(u[3], [id as f32, 0.0, 0.0, 1.0]);
    }
}

#[test]
fn luminosity_preserves_tone_at_both_gamut_edges_and_burn_dodge_guard_zero() {
    use GlassColorBlendMode::*;
    let blend = |mode, src, dst| {
        GlassMaterial::new(0.0, GlassMaterialLayer::new(src, mode)).blend(dst, 1.0)
    };
    assert_eq!(
        blend(Luminosity, Color32::GREEN, Color32::RED),
        Color32::from_rgb(255, 106, 106)
    );
    assert_eq!(
        blend(Luminosity, Color32::from_gray(42), Color32::RED),
        Color32::from_rgb(140, 0, 0)
    );
    assert_eq!(
        blend(ColorBurn, Color32::BLACK, Color32::WHITE),
        Color32::WHITE
    );
    assert_eq!(
        blend(ColorDodge, Color32::WHITE, Color32::BLACK),
        Color32::BLACK
    );
    assert_eq!(
        blend(SoftLight, Color32::WHITE, Color32::from_gray(144)),
        Color32::from_gray(192)
    );
}

#[test]
fn static_materials_match_the_desktop_presets_and_preserve_coverage() {
    for (material, gray, radius) in [
        (GlassMaterial::pured_thin_glass(false), 102, 20.0),
        (GlassMaterial::pured_thin_glass(true), 24, 20.0),
        (GlassMaterial::popup_view_glass(false), 153, 60.0),
        (GlassMaterial::popup_view_glass(true), 37, 60.0),
        (GlassMaterial::action_bar_mask(false), 179, 40.0),
        (GlassMaterial::action_bar_mask(true), 0, 60.0),
    ] {
        assert_eq!(
            material.blend(Color32::BLACK, 1.0),
            Color32::from_gray(gray)
        );
        assert_eq!(material.blend(Color32::from_black_alpha(77), 1.0).a(), 77);
        assert_eq!(material.blur_radius_px(1.5), radius * 1.5);
    }
    for dark in [false, true] {
        assert_eq!(
            GlassMaterial::dialog_glass(dark),
            GlassMaterial::popup_view_glass(dark)
        );
    }
    let mask = GlassMaterial::action_bar_mask(false);
    let main = GlassMaterial::popup_view_glass(true);
    assert_eq!(main.shader_uniforms(1.0)[3], [1.0, 6.0, 3.0, 3.0]);
    assert_eq!(mask.shader_uniforms(1.0)[3], [5.0, 4.0, 0.0, 2.0]);
    let combined = main.with_underlay_blur(mask);
    assert!((combined.blur_radius.powi(2) - 5200.0).abs() < 0.001);
    assert_eq!(combined.shader_uniforms(1.0), main.shader_uniforms(1.0));
    let mut clamped = combined;
    clamped.blur_radius = 150.0;
    assert_eq!(clamped.blur_radius_px(2.0), 200.0);
    clamped.blur_radius = -1.0;
    assert_eq!(clamped.blur_radius_px(2.0), 0.0);
}

#[test]
fn material_pass_applies_underlay_then_main_without_double_fading_the_blur() {
    let screen = Rect::from_min_size(pos2(12.0, 24.0), vec2(320.0, 240.0));
    let main = GlassMaterial::new(
        8.0,
        GlassMaterialLayer::new(Color32::RED, GlassColorBlendMode::SrcOver),
    );
    let underlay = GlassMaterial::new(
        60.0,
        GlassMaterialLayer::new(Color32::BLUE, GlassColorBlendMode::SrcOver),
    );
    let id = TextureId::User(789);
    let out = Context::default().run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                GlassEffect::new()
                    .backdrop_texture(TextureId::User(0))
                    .material([GlassColorLayer::SrcOver(Color32::GREEN)])
                    .material_with(main, |ui, request| {
                        assert_eq!(request.rect, bounds());
                        assert_eq!(request.screen_rect, screen);
                        assert_eq!(request.blur_radius_px(), 8.0 * ui.pixels_per_point());
                        assert_eq!(request.noise_coefficient, 0.0);
                        let mut image = egui::ColorImage::new(
                            [2, 1],
                            vec![Color32::from_black_alpha(80), Color32::TRANSPARENT],
                        );
                        request.apply_to_blurred(&mut image);
                        assert_eq!(image.pixels[0].to_array(), [20, 0, 60, 80]);
                        assert_eq!(image.pixels[1], Color32::TRANSPARENT);
                        Some(id)
                    })
                    .shading(false)
                    .alpha(0.25)
                    .noise_coefficient(-1.0)
                    .underlay_material(underlay)
                    .paint(ui, bounds());
            });
        },
    );
    let mesh = out
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            Shape::Vec(parts) if parts.len() == 1 => match &parts[0] {
                Shape::Mesh(m) if m.texture_id == id => Some(m),
                _ => None,
            },
            _ => None,
        })
        .expect("renderer texture without a second color layer");
    assert!(mesh.vertices.iter().any(|v| v.color == Color32::WHITE));
}

#[test]
fn noise_is_deterministic_and_preserves_premultiplied_coverage() {
    let src = Color32::from_rgba_premultiplied(48, 36, 64, 88);
    assert_eq!(dither_pixel(src, 0.5, 0.5, 0.0), src);
    let a = dither_pixel(src, 0.5, 0.5, 0.25);
    assert_eq!(a, dither_pixel(src, 0.5, 0.5, 0.25));
    assert_ne!(a, dither_pixel(src, 1.5, 0.5, 0.25));
    assert_eq!(a.a(), 88);
    // MaterialAgsl.HashDither uses the same triangular offset for every
    // channel. In particular, negative coordinates wrap with shader fract.
    assert_eq!(a.to_array(), [40, 28, 56, 88]);
    assert_eq!(
        dither_pixel(src, -0.5, -1.5, 0.25).to_array(),
        [64, 52, 80, 88]
    );
    for x in 0..64 {
        let gray = dither_pixel(Color32::from_gray(128), x as f32 + 0.5, 0.5, 0.25);
        assert_eq!(gray.r(), gray.g());
        assert_eq!(gray.g(), gray.b());
    }
    assert_eq!(
        dither_pixel(Color32::TRANSPARENT, 0.5, 0.5, 0.25),
        Color32::TRANSPARENT
    );
}

#[test]
fn measured_panel_accepts_or_declines_the_host_after_layout() {
    use crate::GlassPanel;
    let main = GlassMaterial::pured_thin_glass(false);
    let ctx = Context::default();
    let out = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            for supported in [true, false] {
                let mut requested = None;
                let panel = GlassPanel::new()
                    .shadow(None)
                    .padding(4)
                    .shading(false)
                    .material_with(main, |_, request| {
                        assert_eq!(request.noise_coefficient, 0.0045);
                        assert_eq!(request.alpha, 0.5);
                        requested = Some(request.rect);
                        supported.then_some(TextureId::User(10))
                    })
                    .surface_alpha(0.5)
                    .fill(Color32::BLUE)
                    .show(ui, |ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(50.0, 32.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 0, Color32::RED);
                    });
                assert_eq!(requested, Some(panel.response.rect));
            }
            let never =
                || GlassEffect::new().material_with(main, |_, _| panic!("unexpected render"));
            never().alpha(0.0).paint(ui, bounds());
            never().enabled(false).paint(ui, bounds());
            never().paint(ui, Rect::NOTHING);
            never().material([]).paint(ui, bounds());
        });
    });
    // A rectangle crossing the panel corners becomes a clipped mesh.
    // Check the opaque interior of each child independently of batching.
    let content: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|entry| {
            ctx.tessellate(vec![entry.clone()], out.pixels_per_point)
                .into_iter()
                .flat_map(|job| match job.primitive {
                    egui::epaint::Primitive::Mesh(mesh) => mesh.vertices,
                    egui::epaint::Primitive::Callback(_) => Vec::new(),
                })
                .map(|v| v.color)
                .filter(|c| c.r() > 0 && c.g() == 0 && c.b() == 0)
                .max_by_key(|c| c.a())
        })
        .collect();
    assert_eq!(content, [Color32::RED, Color32::RED.gamma_multiply(0.5)]);
    assert!(out.shapes.iter().any(|entry| matches!(&entry.shape,
        Shape::Vec(parts) if matches!(parts.as_slice(), [Shape::Path(path)] if path.fill == Color32::BLUE.gamma_multiply(0.5))
    )));
}

#[test]
fn nested_content_keeps_its_uvs_and_only_enabled_glass_clips_the_corners() {
    use egui::epaint::Primitive;
    let ctx = Context::default();
    let rect = bounds();
    let child = TextureId::User(57);
    let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    let shape = GlassShape::corners(24., 0., 0., 0.).absolute();
    for enabled in [false, true] {
        let out = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                GlassEffect::new()
                    .shape(shape)
                    .backdrop_texture(TextureId::User(13))
                    .shading(false)
                    .enabled(enabled)
                    .paint_with(ui, rect, |_| {
                        GlassEffect::new()
                            .shape(GlassShape::RECTANGLE)
                            .paint_with(ui, rect, |p| p.image(child, rect, uv, Color32::WHITE));
                    });
            });
        });
        let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
        let mesh = jobs
            .iter()
            .find_map(|job| match &job.primitive {
                Primitive::Mesh(mesh) if mesh.texture_id == child => Some(mesh),
                _ => None,
            })
            .unwrap();
        assert!(mesh.is_valid() && !mesh.indices.is_empty());
        let has_corner = |point| mesh.vertices.iter().any(|v| v.pos == point);
        assert_eq!(has_corner(rect.left_top()), !enabled);
        assert!(has_corner(rect.right_top()));
        for v in &mesh.vertices {
            assert!(v.pos.distance(rect.min + v.uv.to_vec2() * rect.size()) < 0.001);
        }
    }
}

#[test]
fn measured_panel_clips_before_blending_and_preserves_the_clip_on_fallback() {
    use crate::{GlassPanel, backdrop::BackdropEffects};
    let screen = Rect::from_min_size(pos2(0., 0.), vec2(96., 48.));
    let mut called = false;
    let _ = Context::default().run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let source = LayerBackdrop::new(ui.id()).background(Color32::GREEN);
                source.record(ui, screen, |ui| {
                    let effect = GlassEffect::new()
                        .shape(GlassShape::CAPSULE)
                        .fill(Color32::BLUE)
                        .styled_material_with(None, |_, _| None)
                        .content_blend_with(|layers| {
                            let child = layers.content.image().unwrap();
                            assert_eq!(child[(2, 2)], Color32::TRANSPARENT);
                            assert_eq!(child[(48, 24)], Color32::RED);
                            called = true;
                            None
                        });
                    GlassPanel::new()
                        .effect(effect)
                        .shadow(None)
                        .show(ui, |ui| {
                            let rect = ui
                                .allocate_exact_size(screen.size(), egui::Sense::hover())
                                .0;
                            ui.painter().rect_filled(rect, 0, Color32::RED);
                        });
                });
                let result = source
                    .sample(ui, screen, &BackdropEffects::new(), |s| s.image())
                    .unwrap();
                assert_eq!(result[(2, 2)], Color32::GREEN);
                assert_eq!(result[(48, 24)], Color32::RED);
            });
        },
    );
    assert!(called);
}

#[test]
fn same_frame_materials_blur_a_recorded_edge_independently() {
    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(64.0, 40.0));
    let _ = Context::default().run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let source = LayerBackdrop::new(ui.id().with("edge")).background(Color32::BLACK);
                source.record(ui, screen, |ui| {
                    let right = Rect::from_min_max(pos2(32.0, 0.0), screen.max);
                    ui.painter().rect_filled(right, 0.0, Color32::WHITE);
                });
                let layer =
                    GlassMaterialLayer::new(Color32::TRANSPARENT, GlassColorBlendMode::SrcOver);
                let mut samples = Vec::new();
                for (index, radius) in [0.0, 4.0, 14.0].into_iter().enumerate() {
                    GlassEffect::new()
                        .material_with(GlassMaterial::new(radius, layer), |ui, request| {
                            let image = request.sample(ui, &source).expect("recorded edge");
                            let mut raw = egui::ColorImage::filled([64, 40], Color32::BLACK);
                            for line in raw.pixels.as_chunks_mut::<64>().0 {
                                line[32..].fill(Color32::WHITE);
                            }
                            request.render_image(&mut raw);
                            assert!(image[(28, 20)].r().abs_diff(raw[(28, 20)].r()) <= 1);
                            samples.push(image[(28, 20)].r());
                            Some(TextureId::User(index as u64 + 1))
                        })
                        .shading(false)
                        .noise_coefficient(0.0)
                        .paint(ui, screen);
                }
                assert_eq!(samples[0], 0);
                assert!(
                    samples[0] < samples[1] && samples[1] < samples[2],
                    "{samples:?}"
                );
            });
        },
    );
}

#[test]
fn dst_in_uses_combined_child_coverage_and_declined_blends_preserve_source_over() {
    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(64.0, 64.0));
    let ctx = Context::default();
    for supported in [true, false] {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let effect = GlassEffect::new()
                        .shape(GlassShape::RECTANGLE)
                        .fill(Color32::BLUE)
                        .shading(false)
                        .content_blend_with(|layers| {
                            let mask = layers.dst_in(|_| None);
                            if !supported {
                                assert!(mask.is_none());
                                return None;
                            }
                            let mask = mask.expect("software mask");
                            assert_eq!(mask[(4, 4)], Color32::TRANSPARENT);
                            assert_eq!(mask[(16, 16)].to_array(), [0, 0, 128, 128]);
                            assert_eq!(mask[(32, 32)].to_array(), [0, 0, 192, 192]);
                            Some(TextureId::User(88))
                        });
                    let effect = if supported {
                        effect
                    } else {
                        effect.backdrop_texture(TextureId::User(99))
                    };
                    effect.paint_with(ui, screen, |painter| {
                        for x in [8.0, 24.0] {
                            let rect = Rect::from_min_size(pos2(x, 8.0), vec2(32.0, 48.0));
                            painter.rect_filled(rect, 0.0, Color32::RED.gamma_multiply_u8(128));
                        }
                    });
                });
            },
        );
        let children = out
            .shapes
            .iter()
            .filter(|entry| matches!(&entry.shape, Shape::Rect(r) if r.fill.r() == 128))
            .count();
        assert_eq!(children, if supported { 0 } else { 2 });
        let target = TextureId::User(if supported { 88 } else { 99 });
        assert!(
            out.shapes
                .iter()
                .any(|entry| matches!(&entry.shape, Shape::Vec(parts)
                    if matches!(parts.as_slice(), [Shape::Mesh(m)] if m.texture_id == target)
                ))
        );
    }
}
