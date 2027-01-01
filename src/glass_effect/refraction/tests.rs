// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::glass_effect::{GlassColorBlendMode, GlassMaterial, GlassMaterialLayer, GlassShape};

const GRID: Vec2 = Vec2::new(64.0, 24.0);

fn request() -> GlassMaterialRequest {
    GlassMaterialRequest {
        rect: Rect::from_min_size(pos2(16.0, 4.0), vec2(32.0, 16.0)),
        screen_rect: Rect::from_min_size(pos2(0.0, 0.0), GRID),
        pixels_per_point: 1.0,
        alpha: 1.0,
        shape: GlassShape::RECTANGLE,
        right_to_left: false,
        shading: true,
        material: GlassMaterial::pured_thin_glass(false),
        underlay: None,
        noise_coefficient: 0.0,
    }
}

fn neutral() -> GlassStyle {
    let mut s = GlassStyle::default();
    s.blend.amount = 0.0;
    s.blend.saturation = 1.0;
    s.blend.brightness = 0.0;
    s.blend.darker = 0.0;
    s.inner.alpha = 1.0;
    s.inner.tint = Color32::WHITE;
    s.inner.tint_strength = 1.0;
    s.inner.color_mix = 0.0;
    s.inner.color_pow = 1.0;
    s.inner.bottom = 0.0;
    s.edge.width = 18.0;
    s.edge.thickness = 24.0;
    s.edge.reflect_offset = 48.0;
    s.edge.pow = 1.0;
    s.reflect.lighten = 0.0;
    s.reflect.strength = 0.0;
    s.refract.ior = 1.0;
    s.background.un_shade = 0.0;
    s.blur.big = 0.0;
    s
}

fn ramp() -> ColorImage {
    let mut image = ColorImage::filled([64, 24], Color32::TRANSPARENT);
    for y in 0..24 {
        for x in 0..64 {
            image[(x, y)] = Color32::from_gray((4 * x) as u8);
        }
    }
    image
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 2e-5, "{a} vs {b}");
}

fn check(sample: Sample, rgb: Rgb, alpha: f32) {
    for (a, b) in sample.rgb.into_iter().zip(rgb) {
        close(a, b);
    }
    close(sample.alpha, alpha);
}

fn clear_panel(rect: Rect) -> GlassMaterialRequest {
    GlassMaterialRequest {
        rect,
        screen_rect: rect,
        material: GlassMaterial::new(
            0.0,
            GlassMaterialLayer::from_argb(0, GlassColorBlendMode::SrcOver),
        ),
        ..request()
    }
}

#[test]
fn partial_layers_clamp_glass_taps_and_preserve_the_allocated_wide_radius() {
    for (size, scale, allocated, covered) in [
        (vec2(1175., 420.), 16., [74, 27], [73, 26]),
        (vec2(1221., 421.), 8., [153, 53], [152, 52]),
        (vec2(1220., 900.), 16., [77, 57], [76, 56]),
        (vec2(1220., 900.), 9.513_657, [129, 95], [128, 94]),
        (vec2(1280., 1080.), 16., [80, 68], [80, 67]),
        (vec2(4., 2.), 16., [1, 1], [1, 1]),
    ] {
        let mut panel = clear_panel(Rect::from_min_size(pos2(12., 24.), size));
        panel.pixels_per_point = 1. / scale;
        let extent = size / scale;
        let mut image = ColorImage::filled(allocated, Color32::RED);
        for row in image.pixels.chunks_exact_mut(allocated[0]).take(covered[1]) {
            row[..covered[0]].fill(Color32::BLUE);
        }
        let mut style = neutral();
        style.blur.big = 10_000.;
        let shader = Shader::new(&image, &panel, style, None, extent);
        assert_eq!(shader.wide_radius, extent.ceil() * 0.5);
        assert_eq!(shader.last_texel, covered.map(|n| n - 1));
        for at in [extent, extent * 2., extent.floor() - Vec2::splat(0.25)] {
            check(shader.backdrop(&image, at), [0., 0., 1.], 1.);
        }
        // The wide disc near the bottom edge reaches into the partial row.
        let mut disc = style;
        disc.blur.big = 1000.;
        disc.inner.tint_strength = 0.;
        disc.inner.color_mix = 1.;
        let sampler = Shader::new(&image, &panel, disc, None, extent);
        let expected = sampler.tint_from(Sample::opaque([0., 0., 1.]));
        check(
            sampler.glass_tint(&image, extent),
            expected.rgb,
            expected.alpha,
        );
        panel.with_style(style).apply_to_blurred(&mut image);
        assert!(image.pixels.iter().all(|&p| p == Color32::BLUE), "{size:?}");
    }
}

#[test]
fn full_screen_glass_keeps_the_partial_output_corner_opaque_after_blur() {
    // At 16x the final centers of a 4.25 x 2.25 layer lie outside even
    // the 3px optical overspill. They still contribute to the last pixel.
    let mut panel = clear_panel(Rect::from_min_size(pos2(0., 0.), vec2(68., 36.)));
    panel.material.blur_radius = 100.;
    let mut image = ColorImage::filled([68, 36], Color32::BLUE);
    panel.with_style(neutral()).render_image(&mut image);
    assert_eq!(image[(67, 18)], Color32::BLUE);
    assert_eq!(image[(34, 35)], Color32::BLUE);
    assert_eq!(image[(67, 35)], Color32::BLUE);
}

#[test]
fn cached_and_pending_glass_preserve_fractional_recording_bounds_after_cropping() {
    use crate::backdrop::LayerBackdrop;
    use egui::{CentralPanel, Context, Frame, ImageData, RawInput};

    for (size, scale, expected_size) in [
        (vec2(1220., 900.), 1. / 16., [77, 57]),
        (vec2(1221., 421.), 1. / 8., [153, 53]),
    ] {
        let screen = Rect::from_min_size(pos2(12., 24.), size);
        let crop = screen.shrink(16.);
        let mut panel = clear_panel(crop);
        panel.screen_rect = screen;
        let panel = panel.with_style(neutral());
        let mut slot = None;
        let mut deferred = None;
        let output = Context::default().run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                ctx.tessellation_options_mut(|o| o.feathering = false);
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let source = LayerBackdrop::new(ui.id()).background(Color32::BLUE);
                    source.record(ui, crop, |ui| {
                        // Only partially covered cells can see this stripe.
                        let mut stripe = crop;
                        stripe.min.x = stripe.max.x - 4.;
                        ui.painter().rect_filled(stripe, 0, Color32::RED);
                    });
                    let id = panel
                        .texture_with_at_density(ui, &source, &mut slot, |_| None, scale)
                        .unwrap();
                    assert_eq!(
                        panel.texture_with_at_density(ui, &source, &mut slot, |_| None, scale),
                        Some(id)
                    );
                    deferred = panel.pending_at_density(ui, &source, |_| None, scale);
                });
            },
        );
        let pending = deferred.unwrap().render();
        let id = slot.unwrap().id();
        let (_, upload) = output
            .textures_delta
            .set
            .iter()
            .find(|(key, _)| *key == id)
            .unwrap();
        let ImageData::Color(cached) = &upload.image;
        assert_eq!(pending.size, expected_size);
        assert!(pending.pixels == cached.pixels, "{size:?}");
        let end = ((crop.max - screen.min) * scale).ceil();
        let x = end.x as usize - 1;
        let y = end.y as usize - 1;
        assert_eq!(pending[(x, y / 2)], Color32::BLUE);
        assert_eq!(pending[(x, y)], Color32::BLUE);
        assert_eq!(pending[(x + 1, y)], Color32::TRANSPARENT);
    }
}

#[test]
fn normal_integration_distinguishes_refraction_reflection_and_additive_light() {
    // GLASS_SHADER on a linear four-byte-per-pixel horizontal ramp.
    // At x=16 the center ray alone returns 84.971 in the refractive
    // case. Integrating the three rays gives 84.114 instead.
    for (ior, strength, lighten, expected) in [
        (1.0, 0.0, 0.0, [64, 68, 72]),
        (1.5, 0.0, 0.0, [84, 84, 82]),
        (1.5, 0.6, 0.0, [78, 84, 82]),
        (1.5, 0.6, 0.8, [97, 91, 82]),
    ] {
        let mut style = neutral();
        style.refract.ior = ior;
        style.reflect.strength = strength;
        style.reflect.lighten = lighten;
        let mut image = ramp();
        let area = shade(&mut image, &request(), style, None, GRID).unwrap();
        assert_eq!(area, Rect::from_min_max(pos2(13.0, 1.0), pos2(51.0, 23.0)));
        for (i, byte) in expected.into_iter().enumerate() {
            assert_eq!(image[(16 + i, 12)], Color32::from_gray(byte));
        }
        assert_eq!(image[(32, 12)], Color32::from_gray(128));
        assert_eq!(image[(10, 12)], Color32::from_gray(40));
    }
}

#[test]
fn shading_dithers_after_grading_but_before_rounding_the_premultiplied_result() {
    let mut panel = request();
    panel.alpha = 0.5;
    panel.noise_coefficient = 0.1;
    let mut style = neutral();
    let mut image = ColorImage::filled([64, 24], Color32::from_gray(127));
    shade(&mut image, &panel, style, None, GRID).unwrap();
    // HashDither(32.5, 12.5) = -0.2593994. The premultiplied gray
    // is still 63.5, so its noisy value rounds to 60. Rounding first
    // would have given 61. The shader uses coord, not coord - in_pad.
    assert_eq!(image[(32, 12)].to_array(), [60, 60, 60, 128]);
    style.background.un_shade = 1.0;
    style.inner.tint = Color32::from_gray(127);
    shade(&mut image, &panel, style, None, GRID).unwrap();
    // The flat-style early return in GlassShader.kt bypasses inline noise.
    assert_eq!(image[(32, 12)].to_array(), [64, 64, 64, 128]);
}

#[test]
fn glass_shades_in_blur_texels_before_bilinear_reconstruction() {
    let mut panel = request();
    panel.material = GlassMaterial::new(
        22.0,
        GlassMaterialLayer::from_argb(0, GlassColorBlendMode::SrcOver),
    );
    let mut style = neutral();
    style.inner.bottom = 0.4;
    let source = Color32::from_gray(70);
    let mut image = ColorImage::filled([64, 24], source);
    panel.with_style(style).render_image(&mut image);

    // A radius of 22 selects the 4x level. On a uniform background the
    // only spatial variation is the nonlinear glow and its integration.
    panel.pixels_per_point = 0.25;
    let mut layer = ColorImage::filled([16, 6], source);
    panel.with_style(style).apply_to_blurred(&mut layer);
    assert!(layer[(8, 4)].r() > layer[(8, 1)].r());
    for y in 0..24 {
        let p = ((y as f32 + 0.5) * 0.25 - 0.5).clamp(0.0, 5.0);
        let line = p as usize;
        let expected = layer[(8, line)].lerp_to_gamma(layer[(8, (line + 1).min(5))], p.fract());
        assert_eq!(image[(32, y)], expected, "row {y}");
    }
}

#[test]
fn continuous_and_round_corners_keep_their_diagonal_and_resolve_rtl() {
    let size = vec2(80.0, 32.0);
    let shape = GlassShape::corners(12.0, 0.0, 1.0, 4.0);
    let diagonal = Vec2::splat(12.0 * (1.0 - std::f32::consts::FRAC_1_SQRT_2));
    let round = GlassSilhouette::new(shape.extension(1.0), size, false, 1.0);
    let smooth = GlassSilhouette::new(shape, size, false, 1.0);
    let rtl = GlassSilhouette::new(shape, size, true, 1.0);
    let absolute = GlassSilhouette::new(shape.absolute(), size, true, 1.0);
    close(round.distance(diagonal), 0.0);
    close(smooth.distance(diagonal), 0.0);
    let p = vec2(0.0, 12.0);
    close(round.distance(p), 0.0);
    assert!(smooth.distance(p) > 0.0);
    close(rtl.distance(p), 0.0);
    close(absolute.distance(p), smooth.distance(p));
    close(rtl.distance(vec2(80.0, 12.0)), smooth.distance(p));
    let capsule = GlassSilhouette::new(GlassShape::CAPSULE, size, false, 1.0);
    assert_eq!(capsule.gradient(vec2(40.0, 0.0)), vec2(0.0, -1.0));
    assert_eq!(capsule.gradient(size * 0.5), Vec2::ZERO);
}

#[test]
fn custom_renderer_receives_the_same_scaled_corners_as_refraction() {
    let shape = GlassShape::corners(8.0, 2.0, 3.0, 1.0).extension(1.5);
    let size = vec2(44.0, 20.0);
    let field: crate::GlassSilhouette = shape.silhouette(size, true, 1.5).unwrap();
    assert_eq!(field.size(), vec2(66.0, 30.0));
    let rows = field.shader_uniforms();
    assert_eq!(rows[0], [66.0, 30.0, 1.0, 0.0]);
    assert_eq!(rows[1], [3.0, 12.0, 1.5, 4.5]);

    // RTL places the largest corner at the top right. Its vertical
    // span is limited by the short axis. Each term at 45 degrees
    // contributes one half to the implicit contour.
    let [width, height, x, y] = rows[3];
    assert_eq!([width, height], [18.0, 13.5]);
    assert!(x > y && y > 0.0);
    let inset = 12.0 * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
    close((1.0 - inset / width).powf(2.0 + x), 0.5);
    close((1.0 - inset / height).powf(2.0 + y), 0.5);
    close(field.distance(vec2(66.0 - inset, inset)), 0.0);
    assert_eq!(field.gradient(vec2(33.0, 0.0)), vec2(0.0, -1.0));

    let circular = shape
        .absolute()
        .extension(1.0)
        .silhouette(size, true, 1.5)
        .unwrap();
    let rows = circular.shader_uniforms();
    assert_eq!(rows[0], [66.0, 30.0, 0.0, 0.0]);
    assert_eq!(rows[1], [12.0, 3.0, 4.5, 1.5]);
    assert_eq!(&rows[2..], &[[0.0; 4]; 4]);
}

#[test]
fn continuous_mask_follows_resolved_corners_before_layer_scaling() {
    let capsule = GlassShape::CAPSULE;
    let square = vec2(40., 40.);
    let wide = vec2(480., 160.);
    let mixed = GlassShape::corners(20., 8., 12., 0.);
    let near = vec2(300., 40.02);
    // An infinite top-start radius consumes its whole logical pair. The
    // finite bottom-start must not trigger a continuous mask on a square.
    let pair = GlassShape::corners(f32::INFINITY, 0., 0., 8.);
    for (shape, size, expected) in [
        (capsule, square, false),
        (capsule, wide, true),
        (capsule, vec2(160., 480.), true),
        (capsule, vec2(4096., 0.5), true),
        (capsule.extension(2.), vec2(0.5, 4096.), true),
        (capsule, vec2(16384., 96.), true),
        (mixed.extension(1.), near, false),
        (mixed.extension(1.001), near, true),
        (mixed.extension(2.), near, true),
        (capsule.extension(1.), wide, false),
        (GlassShape::RECTANGLE, wide, false),
        (pair, square, false),
        (GlassShape::corners(0., 8., 0., 20.), square, true),
    ] {
        assert_eq!(shape.requires_continuous_mask(size), expected);
        for rtl in [false, true] {
            let path = shape.contour(Rect::from_min_size(pos2(0., 0.), size), rtl);
            assert!(path.len() >= 3);
            for density in [0.375, 1.75, 3.] {
                let field = shape.silhouette(size, rtl, density).unwrap();
                let rows = field.shader_uniforms();
                assert_eq!(rows[0][2] > 0., expected);
                assert_eq!(rows[2..].iter().any(|r| r[2] > 0. || r[3] > 0.), expected);
                assert!(field.distance(field.size() * 0.5) < 0.);
                // Check the full clip, including the last join and the
                // transition from each straight edge to the sampled curve.
                // Keep the error below 1/8 texel, tighter for subpixel strips.
                let tolerance = (field.size().min_elem() / 32.).min(0.125);
                for (&a, &b) in path.iter().zip(path.iter().cycle().skip(1)) {
                    for t in [0., 0.25, 0.5, 0.75] {
                        let p = (a + (b - a) * t).to_vec2() * density;
                        let distance = field.distance(p);
                        assert!(
                            distance.abs() <= tolerance,
                            "{shape:?} {size:?} rtl={rtl} density={density} p={p:?} d={distance}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn invalid_layer_dimensions_do_not_create_glass_fields() {
    let shape = GlassShape::CAPSULE;
    for invalid in [0.0, -1.0, f32::INFINITY, f32::NAN] {
        assert!(!shape.requires_continuous_mask(vec2(invalid, 10.)));
        assert!(!shape.requires_continuous_mask(vec2(10., invalid)));
        assert!(shape.silhouette(vec2(invalid, 10.0), false, 1.0).is_none());
        assert!(shape.silhouette(vec2(8.0, 10.0), true, invalid).is_none());
    }
    assert!(shape.silhouette(vec2(f32::MAX, 10.0), false, 2.0).is_none());
}

#[test]
fn transparent_rays_retry_inside_and_bilinear_taps_use_premultiplied_channels() {
    let mut image = ColorImage::filled([64, 24], Color32::TRANSPARENT);
    image[(16, 12)] = Color32::from_rgba_premultiplied(80, 0, 0, 80);
    image[(17, 12)] = Color32::from_rgba_premultiplied(0, 0, 160, 160);
    let shader = Shader::new(&image, &request(), neutral(), None, GRID);
    check(
        shader.backdrop(&image, vec2(-3.5, 8.5)),
        [1.0, 0.0, 0.0],
        1.0,
    );
    check(
        shader.backdrop(&image, vec2(1.0, 8.5)),
        [1.0 / 3.0, 0.0, 2.0 / 3.0],
        1.0,
    );
    check(shader.backdrop(&image, vec2(8.0, 8.5)), [0.0; 3], 0.0);
    image[(18, 12)] = Color32::from_rgba_premultiplied(0, 1, 0, 1);
    close(shader.backdrop(&image, vec2(2.5, 8.5)).alpha, 1.0 / 255.0);
}

#[test]
fn wide_disc_uses_coverage_and_keeps_local_fallback_for_an_empty_disc() {
    let mut image = ColorImage::filled([64, 24], Color32::TRANSPARENT);
    let mut style = neutral();
    style.background.saturation = 1.0;
    style.inner.tint_strength = 0.0;
    style.inner.color_mix = 1.0;
    style.blur.big = 300.0;
    let shader = Shader::new(&image, &request(), style, None, GRID);
    assert_eq!(shader.wide_radius, vec2(32.0, 12.0));
    image[(32, 12)] = Color32::RED;
    assert!(shader.constant_tint(&image).is_none());
    let fallback = shader.glass_tint(&image, vec2(16.5, 8.5));
    let expected = shader.tint_from(Sample::opaque([1.0, 0.0, 0.0]));
    check(fallback, expected.rgb, expected.alpha);
    for y in 0..24 {
        for x in 34..64 {
            image[(x, y)] = Color32::from_rgba_premultiplied(0, 0, 80, 80);
        }
    }
    let wide = shader.constant_tint(&image).unwrap();
    let expected = shader.tint_from(Sample::opaque([0.0, 0.0, 1.0]));
    check(wide, expected.rgb, expected.alpha);
}

#[test]
fn partially_collapsed_disc_tracks_the_surface_point() {
    let mut style = neutral();
    style.background.saturation = 1.0;
    style.inner.tint_strength = 0.0;
    style.inner.color_mix = 1.0;
    style.blur.big = 12.0;
    let image = ramp();
    let shader = Shader::new(&image, &request(), style, None, GRID);
    assert!(shader.constant_tint(&image).is_none());
    close(shader.collapse, 0.25);
    // On the ramp the 25-tap average equals one lookup at the disc
    // centroid. Its normalized x displacement is 0.01803644.
    check(
        shader.glass_tint(&image, vec2(4.0, 8.0)),
        [0.6496923; 3],
        0.5423332,
    );
    check(
        shader.glass_tint(&image, vec2(28.0, 8.0)),
        [0.7575845; 3],
        0.6667566,
    );
}

#[test]
fn glass_tint_and_grade_keep_the_shader_order_and_separate_luma_weights() {
    let mut s = neutral();
    s.inner.tint = Color32::from_rgb(65, 143, 229);
    s.inner.tint_strength = 1.2;
    s.inner.color_mix = 0.67;
    s.inner.color_white = 0.2;
    s.inner.color_pow = 1.2;
    s.inner.bottom = 0.2;
    s.background.un_shade = 0.25;
    s.background.burn = 1.3;
    s.background.saturation = 0.7;
    s.background.brightness = 0.08;
    s.blend.curve_a = -0.3;
    s.blend.curve_b = 0.7;
    s.blend.curve_c = 0.45;
    s.blend.curve_d = 0.12;
    s.blend.amount = 0.57;
    s.blend.saturation = 1.34;
    s.blend.brightness = 0.06;
    let shader = Shader::new(&ramp(), &request(), s, None, GRID);
    let material = Sample {
        rgb: [0.18, 0.42, 0.8],
        alpha: 0.75,
    };
    let tint = Sample {
        rgb: [0.3, 0.6, 0.8],
        alpha: 0.23,
    };
    check(
        shader.tint_from(material),
        [0.1748394, 0.5256294, 0.9045763],
        0.4194461,
    );
    check(
        shader.grade(material, tint, 12.0),
        [0.2029978, 0.4625673, 0.9025115],
        0.7080656,
    );
}

#[test]
fn density_tint_and_flat_opacity_apply_once_even_to_an_empty_backdrop() {
    let mut panel = request();
    panel.pixels_per_point = 2.0;
    panel.screen_rect = Rect::from_min_size(pos2(8.0, 2.0), vec2(32.0, 12.0));
    panel.rect = Rect::from_min_size(pos2(16.0, 4.0), vec2(16.0, 8.0));
    panel.alpha = 0.5;
    let mut s = neutral();
    s.background.un_shade = 1.0;
    s.inner.alpha = 0.5;
    let mut image = ColorImage::filled([64, 24], Color32::TRANSPARENT);
    let tint = Some(Color32::from_rgba_premultiplied(0, 0, 128, 128));
    let shader = Shader::new(&image, &panel, s, tint, GRID);
    close(shader.style.inner.tint_strength, 128.0 / 255.0);
    close(shader.style.edge.width, 12.0);
    close(shader.style.edge.thickness, 16.0);
    close(shader.style.edge.reflect_offset, 32.0);
    assert_eq!(shader.origin, vec2(16.0, 4.0));
    assert_eq!(shader.shape.size, vec2(32.0, 16.0));
    let area = shade(&mut image, &panel, s, tint, GRID).unwrap();
    assert_eq!(area, Rect::from_min_max(pos2(10.0, 0.0), pos2(54.0, 24.0)));
    assert_eq!(image[(25, 10)].to_array(), [0, 0, 64, 64]);
    assert_eq!(image[(5, 5)], Color32::TRANSPARENT);
    panel.shading = false;
    let before = image.pixels.clone();
    assert!(shade(&mut image, &panel, s, None, GRID).is_none());
    assert_eq!(image.pixels, before);
    panel.shading = true;
    panel.alpha = 0.0;
    assert!(shade(&mut image, &panel, s, None, GRID).is_none());
    assert!(image.pixels.iter().all(|c| c.a() == 0));
}
