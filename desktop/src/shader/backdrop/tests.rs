// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Color32, Context, Id, LayerId, Order, Pos2, RawInput, Shape, UiBuilder, pos2, vec2};

const SWAP: &str = "
    @group(0) @binding(3) var src: texture_2d<f32>;
    @group(0) @binding(1) var linear_sampler: sampler;
    fn shade(uv: vec2f) -> vec4f { return textureSample(src, linear_sampler, uv).bgra; }
";

impl BackdropInput<'_> {
    fn pixels<R>(&self, read: impl FnOnce(&ColorImage) -> R) -> R {
        let source = self.capture.source.lock().unwrap();
        let Source::Pixels(image) = &*source else {
            panic!("unexpected GPU upload")
        };
        read(image)
    }
}

fn frame(screen: Rect) -> RawInput {
    let mut input = RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(2.);
    input
}

#[test]
fn runtime_shader_backdrop_uses_the_current_tile_and_preserves_nested_size() {
    let ctx = Context::default();
    let screen = Rect::from_min_size(pos2(10., 20.), vec2(48., 48.));
    let source = LayerBackdrop::new(Id::new("layer"));
    let shader = RuntimeShader::new(SWAP).unwrap();
    let _ = ctx.run(frame(screen), |ctx| {
        let mut ui = Ui::new(ctx.clone(), Id::new("root"), UiBuilder::new().max_rect(screen));
        let layer = LayerId::new(Order::Foreground, Id::new("zoom"));
        let mut child = ui.new_child(UiBuilder::new().layer_id(layer));
        ctx.set_transform_layer(layer, TSTransform::new(vec2(-10., -20.), 2.));
        let surface = Rect::from_min_size(screen.min, vec2(16., 16.));
        let clip = Rect::from_min_size(pos2(14., 22.), vec2(8., 8.));
        child.set_clip_rect(clip);
        let tint = Color32::from_black_alpha(128);
        let effects = BackdropEffects::new().tint(tint);
        let capture = || BackdropInput::capture(&child, &source, surface, &effects, |_| None);
        let record = |ui: &mut Ui, color| {
            source.record_with_underlay(ui, screen, [Shape::rect_filled(screen, 0, color)], |_| {});
        };
        record(&mut ui, Color32::RED);
        let input = capture().unwrap();
        assert_eq!(input.rect(), clip);
        assert_eq!(input.size_px(), [32, 32]);
        assert_eq!(input.surface_uv(), [0.25, 0.125, 0.5, 0.5]);
        assert_eq!(input.pixels(|im| im[(12, 12)]), Color32::RED.blend(tint));
        assert!(shader.with_backdrop("missing", &input).is_err());
        let first = shader.with_backdrop("src", &input).unwrap();
        assert!(matches!(&first.brush.0.inputs[0], Some(Input::Backdrop(im)) if Arc::ptr_eq(im, &(input.capture.clone() as Arc<dyn CapturedView>))));
        let mut post = first.then("src", &shader).unwrap();
        assert!(matches!(&post.brush.0.inputs[0], Some(Input::Brush(brush, [32, 32])) if Arc::ptr_eq(&brush.0, &first.brush.0)));
        for _ in 1..16 {
            post = post.then("src", &shader).unwrap();
        }
        assert!(post.then("src", &shader).is_err());
        assert!(shader.as_brush().is_err());
        record(&mut ui, Color32::GREEN);
        let second = capture().unwrap();
        assert_eq!(second.pixels(|im| im[(12, 12)]), Color32::GREEN.blend(tint));
        assert!(!Arc::ptr_eq(&input.capture, &second.capture));
        assert_eq!(input.pixels(|im| im[(12, 12)]), Color32::RED.blend(tint));
        assert_eq!(first.paint(), Err(ShaderError::Unavailable));
        ctx.set_transform_layer(layer, TSTransform::IDENTITY);
        assert!(matches!(first.paint(), Err(ShaderError::Input(_))));
    });
}

#[test]
fn runtime_shader_backdrop_rejects_unresolved_sources_and_previous_passes() {
    let ctx = Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(40., 32.));
    let source = LayerBackdrop::new(Id::new("source"));
    let _ = ctx.run(frame(rect), |ctx| {
        let mut root = Ui::new(
            ctx.clone(),
            Id::new("root"),
            UiBuilder::new().max_rect(rect),
        );
        let effects = BackdropEffects::new();
        let callback = Shape::Callback(egui::PaintCallback {
            rect,
            callback: Arc::new(()),
        });
        source.record_with_underlay(&mut root, rect, [callback], |_| {});
        assert!(BackdropInput::capture(&root, &source, rect, &effects, |_| None).is_none());
        let id = TextureId::User(17);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        source.record(&mut root, rect, |ui| {
            ui.painter().image(id, rect, uv, Color32::WHITE);
        });
        assert!(BackdropInput::capture(&root, &source, rect, &effects, |_| None).is_none());
        let image = ColorImage::filled([4, 3], Color32::GREEN);
        let resolved = BackdropInput::capture(&root, &source, rect, &effects, |key| {
            (key == id).then_some(&image)
        })
        .unwrap();
        assert_eq!(resolved.pixels(|im| im[(8, 8)]), Color32::GREEN);
        let layer = LayerId::new(Order::Foreground, Id::new("moved"));
        let child = root.new_child(UiBuilder::new().layer_id(layer));
        let panel = Rect::from_min_size(rect.min, vec2(16., 16.));
        let stale = BackdropInput::capture(&child, &source, panel, &effects, |_| {
            ctx.set_transform_layer(layer, TSTransform::from_translation(vec2(20., 0.)));
            Some(&image)
        });
        assert!(stale.is_none());
        assert!(
            BackdropInput::capture(&child, &source, panel, &effects, |_| Some(&image)).is_some()
        );
    });
    let _ = ctx.run(frame(rect), |ctx| {
        let root = Ui::new(
            ctx.clone(),
            Id::new("root"),
            UiBuilder::new().max_rect(rect),
        );
        let effects = BackdropEffects::new();
        assert!(BackdropInput::capture(&root, &source, rect, &effects, |_| None).is_none());
    });
}

#[test]
fn runtime_shader_backdrop_keeps_region_storage_border_and_downsample_grid() {
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(2., 4.), vec2(40., 32.));
    let panel = rect.shrink2(vec2(4., 8.));
    let painter = Painter::new(ctx.clone(), LayerId::background(), rect);
    let image = ColorImage::filled([20, 16], Color32::BLUE);
    let pixels = image.pixels.as_ptr();
    let input =
        BackdropInput::from_region(&painter, panel, BackdropRegion { rect, image }).unwrap();
    assert_eq!(input.pixels(|im| im.pixels.as_ptr()), pixels);
    assert_eq!(input.size_px(), [20, 16]);
    assert_eq!(input.surface_uv(), [-0.125, -0.5, 1.25, 2.]);
    let shader = RuntimeShader::new(SWAP).unwrap();
    let brush = shader.with_backdrop("src", &input).unwrap();
    let _ = ctx.run(frame(rect), |_| {});
    assert!(matches!(brush.paint(), Err(ShaderError::Input(_))));
    let mut image = ColorImage::filled([1, 1], Color32::BLUE);
    image.pixels.clear();
    assert!(BackdropInput::from_region(&painter, panel, BackdropRegion { rect, image }).is_none());
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn runtime_shader_backdrop_fractional_viewport_keeps_last_column() -> crate::Result<()> {
    let mut gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
    let ctx = gpu.context();
    let shader = RuntimeShader::new(
        "
        @group(0) @binding(0) var src: texture_2d<f32>;
        @group(0) @binding(1) var bilinear: sampler;
        fn shade(uv: vec2f) -> vec4f { return textureSample(src, bilinear, uv); }
    ",
    )?;
    let surface = Rect::from_min_max(pos2(1., 3.), pos2(10., 13.));
    for tiled in [false, true] {
        let output = ctx.run(fractional_viewport(), |ctx| {
            let (ui, source) = clipped_poster(ctx);
            let effects = BackdropEffects::new();
            let input = if tiled {
                let limit = ctx.input(|i| i.max_texture_side);
                ctx.input_mut(|i| i.max_texture_side = 8);
                let input = BackdropInput::from_tiles(ui.painter(), surface, |emit| {
                    BackdropClip::new(GlassShape::RECTANGLE).render_tiles(
                        &ui,
                        &source,
                        surface,
                        &effects,
                        &BackdropPipeline::default(),
                        |_| None,
                        emit,
                    )
                });
                ctx.input_mut(|i| i.max_texture_side = limit);
                input.unwrap().unwrap()
            } else {
                BackdropInput::capture(&ui, &source, surface, &effects, |_| None).unwrap()
            };
            shader
                .with_backdrop("src", &input)
                .unwrap()
                .paint()
                .unwrap();
        });
        let bytes = gpu.readback([64, 48], &ctx, output)?;
        for x in 0usize..64 {
            let at = (12 * 64 + x) * 4;
            let expected = if (6..18).contains(&x) {
                Color32::RED
            } else {
                Color32::WHITE
            };
            assert_eq!(
                &bytes[at..at + 4],
                &expected.to_array(),
                "tiled={tiled}, x={x}"
            );
        }
    }
    Ok(())
}

fn fractional_viewport() -> RawInput {
    frame(Rect::from_min_max(pos2(0.125, 0.), pos2(32., 24.)))
}

fn clipped_poster(ctx: &Context) -> (Ui, LayerBackdrop) {
    let screen = ctx.screen_rect();
    let mut ui = Ui::new(
        ctx.clone(),
        Id::new("root"),
        UiBuilder::new().max_rect(screen),
    );
    ui.painter().rect_filled(screen, 0, Color32::WHITE);
    let source = LayerBackdrop::new(Id::new("poster"));
    source.record_with_underlay(
        &mut ui,
        screen,
        [Shape::rect_filled(screen, 0, Color32::RED)],
        |_| {},
    );
    ui.set_clip_rect(Rect::from_min_max(pos2(2.8125, 4.), pos2(8.8125, 12.)));
    (ui, source)
}

#[test]
fn runtime_shader_backdrop_fractional_viewport_aligns_crop_and_mask() {
    let _ = Context::default().run(fractional_viewport(), |ctx| {
        let (ui, source) = clipped_poster(ctx);
        let input = BackdropInput::capture(
            &ui,
            &source,
            ui.clip_rect(),
            &BackdropEffects::new(),
            |_| None,
        )
        .unwrap();
        // The scissor spans [5.625, 17.625) before rounding. The panel
        // itself ends 5/8 of the way through the last covered column.
        assert_eq!(
            input.rect(),
            Rect::from_min_max(pos2(3., 4.), pos2(9., 12.))
        );
        assert_eq!(input.size_px(), [12, 16]);
        assert_eq!(input.pixels(|im| im[(11, 4)].a()), 159);
    });
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn runtime_shader_backdrop_registered_texels_capture() -> crate::Result<()> {
    check_registered_texels(false)
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn runtime_shader_backdrop_registered_texels_from_tiles() -> crate::Result<()> {
    check_registered_texels(true)
}

// Compare each path to a known source, never to the other path. An opposite
// shift on the way out must not conceal a shift during software capture.
fn check_registered_texels(tiled: bool) -> crate::Result<()> {
    let mut gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
    let ctx = gpu.context();
    let screen = Rect::from_min_max(pos2(0.125, 0.125), pos2(31.875, 23.875));
    let panel = Rect::from_min_max(pos2(-1., -1.), pos2(33., 25.));
    let source = LayerBackdrop::new(Id::new("texels"));
    let id = TextureId::User(37);
    let effects = BackdropEffects::new();
    let shader = RuntimeShader::new(
        "
        @group(0) @binding(0) var src: texture_2d<f32>;
        @group(0) @binding(1) var bilinear: sampler;
        fn shade(uv: vec2f) -> vec4f {
            let size = vec2f(textureDimensions(src));
            let p = vec2i(uv * size);
            let step_px = select(vec2f(0.), vec2f(1.), p == vec2i(7));
            return textureSample(src, bilinear, uv + step_px / size);
        }
    ",
    )?;
    for (phase, (clip, x0, y0)) in [
        (
            Rect::from_min_max(pos2(2.8125, 3.8125), pos2(10.8125, 11.8125)),
            6usize,
            8usize,
        ),
        (Rect::from_min_max(screen.min, pos2(8., 8.)), 0, 0),
        (Rect::from_min_max(pos2(24., 16.), screen.max), 48, 32),
    ]
    .into_iter()
    .enumerate()
    {
        // R/G encode absolute coordinates. A blue checkerboard exposes
        // subpixel blending, and each capture gets a distinct frame tag.
        let mut texels = ColorImage::filled([64, 64], Color32::BLACK);
        let stamp = 32 * u8::from(tiled) + 8 * phase as u8;
        for (i, pixel) in texels.pixels.iter_mut().enumerate() {
            let (x, y) = ((i % 64) as u8, (i / 64) as u8);
            *pixel = Color32::from_rgb(4 * x, 4 * y, 192 * ((x + y) % 2) + stamp);
        }
        let output = ctx.run(frame(screen), |ctx| {
            let mut ui = Ui::new(
                ctx.clone(),
                Id::new("root"),
                UiBuilder::new().max_rect(screen),
            );
            ui.painter().rect_filled(screen, 0, Color32::WHITE);
            let square = |side| Rect::from_min_max(Pos2::ZERO, pos2(side, side));
            let image = Shape::image(id, square(32.), square(1.), Color32::WHITE);
            source.record_with_underlay(&mut ui, screen, [image], |_| {});
            ui.set_clip_rect(clip);
            let lookup = |key| (key == id).then_some(&texels);
            let check = |im: &ColorImage, dx: usize, dy: usize, side: usize| {
                assert_eq!(im.size, [side, side]);
                for y in 0..side {
                    for x in 0..side {
                        assert_eq!(im[(x, y)], texels[(x0 + dx + x, y0 + dy + y)]);
                    }
                }
            };
            let input = if tiled {
                let limit = ctx.input(|i| i.max_texture_side);
                ctx.input_mut(|i| i.max_texture_side = 8);
                let mut count = 0;
                let input = BackdropInput::from_tiles(ui.painter(), panel, |emit| {
                    BackdropClip::new(GlassShape::RECTANGLE).render_tiles(
                        &ui,
                        &source,
                        panel,
                        &effects,
                        &BackdropPipeline::default(),
                        lookup,
                        |tile| {
                            check(&tile.image, count % 2 * 8, count / 2 * 8, 8);
                            count += 1;
                            emit(tile);
                        },
                    )
                });
                ctx.input_mut(|i| i.max_texture_side = limit);
                assert_eq!(count, 4);
                input.unwrap().unwrap()
            } else {
                let input = BackdropInput::capture(&ui, &source, panel, &effects, lookup).unwrap();
                input.pixels(|im| check(im, 0, 0, 16));
                input
            };
            assert_eq!(input.size_px(), [16, 16]);
            assert_eq!(input.rect().min, pos2(x0 as f32 / 2., y0 as f32 / 2.));
            shader
                .with_backdrop("src", &input)
                .unwrap()
                .paint()
                .unwrap();
        });
        let bytes = gpu.readback([64, 48], &ctx, output)?;
        for y in 0..48 {
            for x in 0..64 {
                // Local row/column 7 reads across the 8 px seam, including
                // the diagonal tap. All other samples stay at pixel centers.
                let tap = |p: usize, start| p + usize::from(p == start + 7);
                let expected = if (x0..x0 + 16).contains(&x) && (y0..y0 + 16).contains(&y) {
                    texels[(tap(x, x0), tap(y, y0))]
                } else {
                    Color32::WHITE
                };
                let i = 4 * (y * 64 + x);
                assert_eq!(
                    &bytes[i..i + 4],
                    &expected.to_array(),
                    "tiled={tiled} clip={clip:?} ({x},{y})"
                );
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn runtime_shader_backdrop_renders_current_pixels_through_two_wgsl_stages() -> crate::Result<()> {
    let mut gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
    let ctx = gpu.context();
    let source = LayerBackdrop::new(Id::new("live"));
    let swap = RuntimeShader::new(
        "
        @group(0) @binding(0) var src: texture_2d<f32>;
        fn shade(uv: vec2f) -> vec4f {
            let p = vec2i(uv * vec2f(textureDimensions(src)));
            let offset = select(0, 10, p.y >= 12 && p.y < 16);
            return textureLoad(src, p + vec2i(0, offset), 0).bgra;
        }
    ",
    )?;
    let post = RuntimeShader::new(
        "
        @group(0) @binding(0) var layer: texture_2d<f32>;
        @group(0) @binding(2) var linear_sampler: sampler;
        fn shade(uv: vec2f) -> vec4f { return textureSample(layer, linear_sampler, uv).rbga; }
    ",
    )?;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(32., 24.));
    let surface = screen.shrink2(vec2(4., 2.));
    let clip = screen.shrink2(vec2(8., 4.));
    let lower = Rect::from_min_max(pos2(0., 12.), screen.max);
    for (tiled, color, expected) in [
        (false, Color32::RED, Color32::GREEN),
        (true, Color32::GREEN, Color32::BLUE),
    ] {
        let output = ctx.run(frame(screen), |ctx| {
            let mut ui = Ui::new(
                ctx.clone(),
                Id::new("root"),
                UiBuilder::new().max_rect(screen),
            );
            ui.painter().rect_filled(screen, 0, Color32::WHITE);
            // Recorded only. Neither color is ever painted directly on the screen.
            source.record_with_underlay(
                &mut ui,
                screen,
                [
                    Shape::rect_filled(screen, 0, color),
                    Shape::rect_filled(lower, 0, Color32::BLUE),
                ],
                |_| {},
            );
            ui.set_clip_rect(clip);
            let effects = BackdropEffects::new().blur(vec2(1., 1.));
            let input = if tiled {
                let mut shape = BackdropClip::new(GlassShape::RECTANGLE);
                let limit = ctx.input(|i| i.max_texture_side);
                // Leave room for the recorder's 10 px filter halo on both sides.
                ctx.input_mut(|i| i.max_texture_side = 24);
                let mut count = 0;
                let input = BackdropInput::from_tiles(ui.painter(), surface, |emit| {
                    shape.render_tiles(
                        &ui,
                        &source,
                        surface,
                        &effects,
                        &BackdropPipeline::default(),
                        |_| None,
                        |tile| {
                            count += 1;
                            emit(tile);
                        },
                    )
                });
                ctx.input_mut(|i| i.max_texture_side = limit);
                let input = input.unwrap().unwrap();
                assert_eq!(count, 4);
                input
            } else {
                BackdropInput::capture(&ui, &source, surface, &effects, |_| None).unwrap()
            };
            assert_eq!(input.size_px(), [32, 32]);
            let view = || match &*input.capture.source.lock().unwrap() {
                Source::Uploaded(_, view) => view.clone(),
                _ => panic!("input was not uploaded"),
            };
            let first = swap.with_backdrop("src", &input).unwrap();
            first.paint().unwrap();
            let original = view();
            first.then("layer", &post).unwrap().paint().unwrap();
            assert_eq!(view(), original);
        });
        let bytes = gpu.readback([64, 48], &ctx, output)?;
        for (x, y, want) in [
            (12usize, 14usize, Color32::WHITE),
            (24, 14, expected),
            // Pixel 14 in the first row of tiles reads pixel 24 in the next.
            (24, 22, Color32::RED),
            (24, 34, Color32::RED),
        ] {
            let at = (y * 64 + x) * 4;
            assert_eq!(&bytes[at..at + 4], &want.to_array(), "({x}, {y})");
        }
    }
    Ok(())
}
