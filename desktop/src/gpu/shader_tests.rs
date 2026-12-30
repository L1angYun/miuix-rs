// SPDX-License-Identifier: GPL-3.0-only

use super::{Gpu, NAV_BLUR, Result};
use crate::{RuntimeShader, ShaderError};
use egui::{Color32, ColorImage, LayerId, Pos2, Rect, pos2, vec2};

#[test]
#[ignore = "requires a wgpu adapter"]
fn runtime_shader_draws_independent_inputs_clips_and_replays() -> Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = gpu.context();
    assert!(RuntimeShader::is_supported(&ctx));
    let mut shader = RuntimeShader::new(
        "
        struct Style { tint: vec4f }
        @group(0) @binding(0) var<uniform> p: Style;
        @group(0) @binding(1) var src: texture_2d<f32>;
        @group(0) @binding(2) var bilinear: sampler;
        fn shade(uv: vec2f) -> vec4f {
            return textureSample(src, bilinear, uv) * p.tint;
        }
    ",
    )?;
    shader.set_image("src", ColorImage::filled([1, 1], Color32::WHITE))?;
    shader.set_color("tint", Color32::RED)?;
    let first = shader.as_brush()?;
    shader.set_color("tint", Color32::WHITE)?;
    shader.set_image("src", ColorImage::filled([1, 1], Color32::GREEN))?;
    let second = shader.as_brush()?;
    let mut parent = RuntimeShader::new(
        "
        @group(0) @binding(0) var layer: texture_2d<f32>;
        @group(0) @binding(1) var sample_layer: sampler;
        fn shade(uv: vec2f) -> vec4f {
            let c = textureSample(layer, sample_layer, uv);
            return select(vec4f(0.,0.,1.,1.), c, uv.x > 0.5);
        }
    ",
    )?;
    parent.set_input_shader("layer", &second, [8, 8])?;
    let nested = parent.as_brush()?;
    parent.set_input_shader("layer", &second, [u32::MAX, 1])?;
    let oversized = parent.as_brush()?;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(96., 64.));
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            let painter = ctx.layer_painter(LayerId::background());
            let band = |x| Rect::from_min_size(pos2(x, 0.), vec2(32., 64.));
            first.paint(&painter, band(0.)).unwrap();
            second.paint(&painter, band(32.)).unwrap();
            let clip = Rect::from_min_max(pos2(76., 0.), pos2(94., 64.));
            nested
                .paint(&painter.with_clip_rect(clip), band(64.))
                .unwrap();
            assert!(matches!(
                oversized.paint(&painter, screen),
                Err(ShaderError::Input(_))
            ));
            // Force prefix replays without covering the inspected row.
            let uv = egui::emath::RectTransform::from_to(
                screen,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            );
            for y in [24., 44.] {
                let rect = Rect::from_min_size(pos2(0., y), vec2(96., 16.));
                painter.image(NAV_BLUR, rect, uv.transform_rect(rect), Color32::WHITE);
            }
        },
    );
    let pixels = gpu.readback([96, 64], &ctx, output)?;
    let row = &pixels[8 * 96 * 4..9 * 96 * 4];
    for (x, color) in [
        (10usize, Color32::RED),
        (45, Color32::GREEN),
        (74, Color32::WHITE),
        (78, Color32::BLUE),
        (82, Color32::GREEN),
        (95, Color32::WHITE),
    ] {
        assert_eq!(&row[x * 4..x * 4 + 4], &color.to_array(), "x={x}");
    }
    drop(gpu);
    assert!(!RuntimeShader::is_supported(&ctx));
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn runtime_shader_material_blocks_preserve_underlay_opacity_beyond_three_layers() -> Result<()> {
    use miuix::{GlassColorBlendMode, GlassMaterial, GlassMaterialLayer};

    // GlassColorBlendTest.kt: the two modes used by the custom stack probe.
    // This is an application-supplied brush. The built-in blur uses fixed presets.
    let mut shader = RuntimeShader::new(
        "
        @group(0) @binding(0) var<uniform> layers: array<vec4f, 4>;
        @group(0) @binding(1) var child: texture_2d<f32>;
        fn shade(uv: vec2f) -> vec4f {
            var d = textureLoad(child, vec2i(0), 0).rgb;
            let modes = layers[3];
            for (var i = 0u; i < u32(modes.w); i++) {
                let s = layers[i];
                if modes[i] == 2.0 {
                    d = saturate(d + s.rgb * s.a);
                } else if modes[i] == 0.0 {
                    d = mix(d, s.rgb, s.a);
                } else {
                    return vec4f(1, 0, 1, 1);
                }
            }
            return vec4f(d, 1);
        }
    ",
    )?;
    shader.set_image("child", ColorImage::filled([1, 1], Color32::BLACK))?;
    let red = GlassMaterialLayer::from_argb(0x40ff0000, GlassColorBlendMode::PlusLighter);
    let green = GlassMaterialLayer::from_argb(0xff00ff00, GlassColorBlendMode::SrcOver);
    let stack = |layer, n, alpha| {
        let first = GlassMaterial::new(0., layer);
        let material = match n {
            1 => first,
            2 => first.with_overlays(layer, None),
            3 => first.with_overlays(layer, Some(layer)),
            _ => unreachable!(),
        };
        material.shader_uniforms(alpha)
    };

    // Single-block controls, then every 4–6 layer split. Use one submission so
    // later edits to either block cannot silently overwrite earlier draws.
    let cases = [
        (3u8, 0u8),
        (0, 1),
        (0, 3),
        (1, 3),
        (2, 2),
        (3, 1),
        (2, 3),
        (3, 2),
        (3, 3),
    ];
    let mut brushes = Vec::new();
    for (bottom, top) in cases {
        let mut draw = shader.clone();
        if bottom > 0 {
            draw.set_float("layers", stack(red, bottom, 1.).as_flattened())?;
        }
        if top > 0 {
            if bottom > 0 {
                let underlay = draw.as_brush()?;
                draw.set_input_shader("child", &underlay, [1, 1])?;
            }
            draw.set_float("layers", stack(green, top, 0.5).as_flattened())?;
        }
        brushes.push(draw.as_brush()?);
    }
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = gpu.context();
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(72., 8.))),
            ..Default::default()
        },
        |ctx| {
            let painter = ctx.layer_painter(LayerId::background());
            for (i, brush) in brushes.iter().enumerate() {
                let tile = Rect::from_min_size(pos2(i as f32 * 8., 0.), vec2(8., 8.));
                brush.paint(&painter, tile).unwrap();
            }
        },
    );
    let pixels = gpu.readback([72, 8], &ctx, output)?;
    // The 50% green control lies exactly between two 8-bit codes. The
    // framebuffer's sRGB transfer may round it either way. A two-pass
    // brush must give precisely the same code as that single-pass draw.
    let half = pixels[(4 * 72 + 12) * 4 + 1];
    assert!(matches!(half, 127 | 128), "half green: {half}");
    for (i, (bottom, top)) in cases.into_iter().enumerate() {
        let offset = (4 * 72 + i * 8 + 4) * 4;
        let transmission = 1. / f32::from(1u8 << top);
        let r = (bottom * 64) >> top;
        let g = if top == 1 {
            half
        } else {
            (255. * (1. - transmission)).round() as u8
        };
        assert_eq!(
            &pixels[offset..offset + 4],
            &[r, g, 0, 255],
            "{bottom}+{top}"
        );
    }
    Ok(())
}

#[test]
fn runtime_shader_skips_empty_and_clipped_regions_before_resolving_a_device() -> Result<()> {
    let brush = RuntimeShader::new("fn shade(uv: vec2f) -> vec4f { return vec4f(uv, 0., 1.); }")?
        .as_brush()?;
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(64., 48.));
    let out = ctx.run(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            let painter = ctx.layer_painter(LayerId::background());
            let left = painter.with_clip_rect(Rect::from_min_max(Pos2::ZERO, pos2(32., 48.)));
            let right = Rect::from_min_max(pos2(32., 0.), screen.max);
            assert_eq!(brush.paint(&left, right), Ok(()));
            assert_eq!(
                brush.paint(&painter, screen.translate(vec2(64., 0.))),
                Ok(())
            );
            assert_eq!(
                brush.paint(&painter, Rect::from_min_size(Pos2::ZERO, vec2(0., 12.))),
                Ok(())
            );
            assert!(matches!(
                brush.paint(
                    &painter,
                    Rect::from_min_max(Pos2::ZERO, pos2(f32::INFINITY, 1.))
                ),
                Err(ShaderError::Input(_))
            ));
            assert_eq!(brush.paint(&painter, right), Err(ShaderError::Unavailable));
            ctx.set_transform_layer(
                painter.layer_id(),
                egui::emath::TSTransform::from_translation(vec2(-64., 0.)),
            );
            assert_eq!(brush.paint(&painter, right), Ok(()));
        },
    );
    assert!(
        out.shapes
            .iter()
            .all(|s| !matches!(&s.shape, egui::Shape::Callback(_)))
    );
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn runtime_shader_keeps_child_pixels_and_original_uv_across_dpi_and_devices() -> Result<()> {
    let child = RuntimeShader::new("fn shade(uv: vec2f) -> vec4f { return vec4f(uv, 0., 1.); }")?
        .as_brush()?;
    let mut parent = RuntimeShader::new(
        "
        @group(0) @binding(0) var tall: texture_2d<f32>;
        @group(0) @binding(1) var wide: texture_2d<f32>;
        fn shade(uv: vec2f) -> vec4f {
            if any(textureDimensions(tall) != vec2u(7, 11))
                || any(textureDimensions(wide) != vec2u(11, 7))
                || any(textureLoad(tall, vec2i(6, 10), 0).rg < vec2f(0.9))
                || any(textureLoad(wide, vec2i(10, 6), 0).rg < vec2f(0.9)) {
                return vec4f(1., 0., 1., 1.);
            }
            return vec4f(select(0., 1., uv.x >= 0.5), select(0., 1., uv.y >= 0.5), 0., 1.);
        }
    ",
    )?;
    parent.set_input_shader("tall", &child, [7, 11])?;
    parent.set_input_shader("wide", &child, [11, 7])?;
    let brush = parent.as_brush()?;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(64., 48.));
    let original = Rect::from_min_max(pos2(-16., -8.), pos2(64., 56.));
    let clip = Rect::from_min_max(pos2(8., 12.), pos2(56., 44.));
    // Reuse exactly the same snapshots after the first renderer is retired.
    for scales in [[1.25, 1.75, 2.], [2., 1.75, 1.25]] {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = gpu.context();
        let peer = gpu.context();
        miuix::RenderCapabilities::clear(&peer);
        assert!(!RuntimeShader::is_supported(&peer));
        assert!(RuntimeShader::is_supported(&ctx));
        gpu.install(&peer);
        assert!(RuntimeShader::is_supported(&peer));
        let other = miuix::RenderDevice::new(miuix::RenderCapabilities::current(&peer).unwrap());
        other.install(&peer);
        assert!(!RuntimeShader::is_supported(&peer));
        assert!(RuntimeShader::is_supported(&ctx));
        gpu.install(&peer);
        assert!(RuntimeShader::is_supported(&peer));
        for scale in scales {
            let mut raw = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            raw.viewports
                .get_mut(&raw.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let out = ctx.run(raw, |ctx| {
                let painter = ctx
                    .layer_painter(LayerId::background())
                    .with_clip_rect(clip);
                brush.paint(&painter, original).unwrap();
            });
            assert_eq!(out.pixels_per_point, scale);
            let px = |n: f32| (n * scale).round() as u32;
            let (width, height) = (px(64.), px(48.));
            let pixels = gpu.readback([width, height], &ctx, out)?;
            // Original center (24, 24) differs from clip center (32, 28).
            for y in 0..height {
                for x in 0..width {
                    let rgba: [u8; 4] =
                        if (px(8.)..px(56.)).contains(&x) && (px(12.)..px(44.)).contains(&y) {
                            [
                                if x < px(24.) { 0 } else { 255 },
                                if y < px(24.) { 0 } else { 255 },
                                0,
                                255,
                            ]
                        } else {
                            [255; 4]
                        };
                    let offset = ((y * width + x) * 4) as usize;
                    assert_eq!(
                        &pixels[offset..offset + 4],
                        &rgba,
                        "scale={scale} x={x} y={y}"
                    );
                }
            }
        }
        drop(gpu);
        assert!(!RuntimeShader::is_supported(&ctx));
        assert!(!RuntimeShader::is_supported(&peer));
    }
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn shader_fractional_scissor_preserves_pixel_centers() -> Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = gpu.context();
    let brush = RuntimeShader::new(
        "fn shade(uv: vec2f) -> vec4f { return vec4f(select(0., 1., uv.x > 1./3.), 0., 0., 1.); }",
    )?
    .as_brush()?;
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(16., 16.));
    let mut raw = egui::RawInput {
        screen_rect: Some(rect),
        ..Default::default()
    };
    raw.viewports
        .get_mut(&raw.viewport_id)
        .unwrap()
        .native_pixels_per_point = Some(1.25);
    let out = ctx.run(raw.clone(), |ctx| {
        let painter = ctx.layer_painter(LayerId::background());
        let clip = Rect::from_min_max(pos2(5., 0.), rect.max);
        brush.paint(&painter.with_clip_rect(clip), rect).unwrap();
    });
    let data = gpu.readback([20, 20], &ctx, out)?;
    // Pixel centers 6.5 and 7.5 straddle the original split at 20/3.
    for (x, color) in [
        (5usize, Color32::WHITE),
        (6, Color32::BLACK),
        (7, Color32::RED),
    ] {
        let i = (x + 20 * 10) * 4;
        assert_eq!(&data[i..i + 4], &color.to_array(), "x={x}");
    }
    let out = ctx.run(raw, |ctx| {
        let layer = LayerId::background();
        ctx.set_transform_layer(
            layer,
            egui::emath::TSTransform::from_translation(vec2(-8., 0.)),
        );
        brush.paint(&ctx.layer_painter(layer), rect).unwrap();
    });
    let data = gpu.readback([20, 20], &ctx, out)?;
    // The original left half moved off screen. The remaining UV range is
    // [0.5, 1], entirely to the right of the red/black split at 1/3.
    for x in 0..20usize {
        let color = if x < 10 { Color32::RED } else { Color32::WHITE };
        let i = (x + 20 * 10) * 4;
        assert_eq!(&data[i..i + 4], &color.to_array(), "translated x={x}");
    }
    Ok(())
}
